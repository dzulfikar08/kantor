//! Moving tabs: dragged along the strip to another place, or out of it to a
//! window of their own.
//!
//! A window is a process of its own (see `crate::handover`), so a tab that
//! leaves is saved, closed here, and opened by another Kantor, with its
//! split panes. Undo doesn't go along. If that Kantor can't be started, the
//! tab comes back.
//!
//! Not on macOS, where a second process is a second app in the Dock: there
//! tabs only move along the strip.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_core::open_windows::WindowTabs;
use kantor_core::session::{PaneState, TabState};
use kantor_ui::components::dot;
use kantor_ui::i18n::{t, tf, tk};
use kantor_ui::metrics::*;
use kantor_ui::{office_password, tokens};
use serde::{Deserialize, Serialize};

use super::closing::Closing;
use super::read_only::ReadOnly;
use super::{AppKind, Workspace, placement};
use crate::{handover, launch};

/// The option that hands a tab to the Kantor started for it.
pub(crate) const MOVED_TAB: &str = "--moved-tab";

pub(super) const MOVE_TAB: &str = tk("Move Tab to New Window");

/// How far off the strip a tab is let go to leave the window.
const LEAVES_AFTER: Pixels = px(40.);
/// The longest a moved tab waits for its cloud locks to be released, so
/// that the new window can take them.
const UNLOCK_WAIT: Duration = Duration::from_secs(5);

/// A tab on its way to another Kantor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovedTab {
    /// `None` for a tab with only new, empty documents.
    tab: Option<TabState>,
    /// The documents the user made read-only.
    read_only: Vec<PathBuf>,
    /// The pointer's place on the desktop, where Kantor places windows.
    pub at: Option<(f32, f32)>,
}

impl MovedTab {
    pub fn from_arg(json: &OsStr) -> Result<Self> {
        let json = json.to_str().context("the moved tab isn't text")?;
        serde_json::from_str(json).context("reading the moved tab")
    }

    fn to_arg(&self) -> Result<OsString> {
        Ok(serde_json::to_string(self)?.into())
    }
}

/// The value of a tab drag: the tab's id.
pub(super) struct DraggedTab(pub u64);

/// Where a dragged tab goes when it is let go now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    /// Before the tab at this index (after the last one: their number).
    Gap(usize),
    NewWindow,
    Nowhere,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TabDrag {
    id: u64,
    target: Target,
}

/// The side of a tab where the dragged one goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Side {
    Before,
    After,
}

/// What a dragged tab shows under the pointer.
pub(super) struct TabPreview {
    pub ws: WeakEntity<Workspace>,
    pub name: SharedString,
    pub color: Hsla,
}

impl Render for TabPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let leaves = self.ws.upgrade().is_some_and(|ws| {
            ws.read(cx)
                .tab_drag
                .is_some_and(|d| d.target == Target::NewWindow)
        });
        let tk = tokens(cx);
        h_flex()
            .h(TAB_HEIGHT)
            .px(SPACE_4)
            .gap(SPACE_3)
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(tk.border_strong)
            .bg(tk.surface)
            .text_color(tk.fg)
            .text_size(FONT_SMALL)
            .shadow_md()
            .child(dot(self.color))
            .child(
                div()
                    .max_w(TAB_TITLE_WIDTH)
                    .truncate()
                    .child(self.name.clone()),
            )
            .when(leaves, |d| {
                d.child(div().text_color(tk.accent).child(t("New window")))
            })
    }
}

/// Whether a tab let go at `at` is off the strip, which is at the top of a
/// window `width` wide.
fn off_strip(at: Point<Pixels>, width: Pixels) -> bool {
    at.y < -LEAVES_AFTER
        || at.y > TITLE_BAR_HEIGHT + LEAVES_AFTER
        || at.x < -LEAVES_AFTER
        || at.x > width + LEAVES_AFTER
}

/// The gap between tabs nearest to `x`, given each tab's left edge and width.
fn gap_at(x: Pixels, tabs: impl Iterator<Item = (Pixels, Pixels)>) -> usize {
    tabs.take_while(|(left, width)| x > *left + *width / 2.)
        .count()
}

/// Whether the item at `from` stays where it is when put in `gap`.
fn stays(from: usize, gap: usize) -> bool {
    gap == from || gap == from + 1
}

/// Put the item at `from` in `gap`, counted with the item still in place.
fn move_to_gap<T>(items: &mut Vec<T>, from: usize, gap: usize) {
    if from >= items.len() || gap > items.len() || stays(from, gap) {
        return;
    }
    let item = items.remove(from);
    items.insert(if gap > from { gap - 1 } else { gap }, item);
}

/// Whether tabs can leave the window.
fn can_leave() -> bool {
    !cfg!(target_os = "macos") && !kantor_core::SANDBOXED
}

fn needs_password(path: &Path) -> bool {
    matches!(
        AppKind::for_path(path),
        Some(AppKind::Docs | AppKind::Sheets | AppKind::Slides)
    ) && !office_password::known(path)
        && office_password::is_protected(path)
}

impl Workspace {
    // ── dragging ───────────────────────────────────────────────────────────

    /// A tab is dragged: show it, as a click would.
    pub(super) fn show_tab(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.tab_index(id);
        if ix.is_some() && ix != self.active {
            self.activate(ix, window, cx);
        }
    }

    pub(super) fn tab_dragged(
        &mut self,
        id: u64,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let target = if !off_strip(at, window.viewport_size().width) {
            let scrolled = self.tab_scroll.offset().x;
            Target::Gap(gap_at(
                at.x,
                (0..self.tabs.len())
                    .map_while(|ix| self.tab_scroll.bounds_for_item(ix))
                    .map(|b| (b.origin.x + scrolled, b.size.width)),
            ))
        } else if can_leave() && self.tabs.len() > 1 {
            Target::NewWindow
        } else {
            Target::Nowhere
        };
        let drag = Some(TabDrag { id, target });
        if self.tab_drag != drag {
            self.tab_drag = drag;
            cx.notify();
        }
    }

    /// Where to mark that the dragged tab goes beside tab `ix`.
    pub(super) fn drop_marker(&self, ix: usize) -> Option<Side> {
        let drag = self.tab_drag?;
        let Target::Gap(gap) = drag.target else {
            return None;
        };
        if stays(self.tab_index(drag.id)?, gap) {
            None
        } else if gap == ix {
            Some(Side::Before)
        } else if gap == self.tabs.len() && ix + 1 == gap {
            Some(Side::After)
        } else {
            None
        }
    }

    /// Escape: the dragged tab stays where it was.
    pub(super) fn cancel_tab_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tab_drag.take().is_none() {
            return false;
        }
        cx.notify();
        cx.stop_active_drag(window)
    }

    pub(super) fn tab_let_go(
        &mut self,
        ev: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.button != MouseButton::Left {
            return;
        }
        let Some(drag) = self.tab_drag.take() else {
            return;
        };
        cx.notify();
        if !cx.has_active_drag() {
            return;
        }
        match drag.target {
            Target::Gap(gap) => self.put_tab(drag.id, gap, cx),
            Target::NewWindow => {
                let at = window.bounds().origin + ev.position;
                // GPUI ends the drag after this event; dialogs come later.
                cx.defer_in(window, move |ws, window, cx| {
                    ws.move_tab_out(drag.id, at, window, cx)
                });
            }
            Target::Nowhere => {}
        }
    }

    fn put_tab(&mut self, id: u64, gap: usize, cx: &mut Context<Self>) {
        let Some(from) = self.tab_index(id) else {
            return;
        };
        let active = self.active.and_then(|i| self.tabs.get(i)).map(|t| t.id);
        move_to_gap(&mut self.tabs, from, gap);
        self.active = active.and_then(|id| self.tab_index(id));
        self.persist(cx);
        cx.notify();
    }

    // ── to a window of its own ─────────────────────────────────────────────

    /// The palette's "Move Tab to New Window".
    pub(super) fn move_active_tab_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active.and_then(|i| self.tabs.get(i)).map(|t| t.id) else {
            return;
        };
        // A little below and right of this window, not exactly over it.
        let (x, y) = placement::GRAB;
        let at = window.bounds().origin + point(px(x + 32.), px(y + 32.));
        self.move_tab_out(id, at, window, cx);
    }

    /// Move tab `id` to a new window at `at` on the desktop, after asking
    /// about unsaved changes.
    fn move_tab_out(
        &mut self,
        id: u64,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ti) = self.tab_index(id) else {
            return;
        };
        if !can_leave() {
            return;
        }
        if self.tabs.len() < 2 {
            self.notice(t("This is the only tab in the window").into(), cx);
            return;
        }
        if self.refuse_to_move(ti, cx) {
            return;
        }
        let at = placement::KEEPS_POSITION.then(|| (at.x.into(), at.y.into()));
        self.request_close(Closing::Move { tab: id, at }, window, cx);
    }

    /// Say so if another window couldn't show tab `ti` as it is here.
    fn refuse_to_move(&mut self, ti: usize, cx: &mut Context<Self>) -> bool {
        let stuck = self.tabs[ti].layout.panes().into_iter().find_map(|pane| {
            let doc = self.docs.get(&pane)?;
            // An old or signed version, a comparison: made for this window.
            let made_here = matches!(
                doc.read_only,
                Some(
                    ReadOnly::SignedVersion
                        | ReadOnly::OldVersion { .. }
                        | ReadOnly::Comparison { .. }
                )
            );
            let opens_there = doc.view.path(cx).is_none_or(|p| {
                // A name JSON can't carry, or `--sheets data.txt`.
                p.to_str().is_some() && AppKind::for_path(&p) == Some(doc.view.kind())
            });
            (made_here || !opens_there).then(|| doc.view.doc_name(cx))
        });
        let Some(name) = stuck else {
            return false;
        };
        self.notice(tf("“{}” can't move to another window", &[&name]).into(), cx);
        true
    }

    /// Everything in tab `id` is saved: close it here and open it there.
    pub(super) fn move_tab_now(
        &mut self,
        id: u64,
        at: Option<(f32, f32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ti) = self.tab_index(id) else {
            return;
        };
        // Again: Save As may have changed what it is.
        if self.refuse_to_move(ti, cx) {
            return;
        }
        let tab = &self.tabs[ti];
        let mut panes = Vec::new();
        let mut read_only = Vec::new();
        // New, empty documents aren't worth taking along.
        let layout = tab.layout.map_panes(&mut |pane| {
            let doc = self.docs.get(&pane)?;
            let path = doc.view.path(cx)?;
            if doc.read_only == Some(ReadOnly::Manual) {
                read_only.push(path.clone());
            }
            panes.push(PaneState { id: pane, path });
            Some(pane)
        });
        let state = layout.map(|layout| TabState {
            focused: if layout.contains(tab.focused) {
                tab.focused
            } else {
                layout.panes()[0]
            },
            layout,
            panes,
        });
        // A tab with nothing else: a new document of the same kind there.
        let blank = match &state {
            Some(_) => None,
            None => self.docs.get(&tab.focused).map(|d| d.view.kind()),
        };
        let moved = MovedTab {
            tab: state,
            read_only,
            at,
        };
        let mut args = Vec::new();
        if let Some(kind) = blank {
            args.push(OsString::from(format!("--{}", handover::app_id(kind))));
        }
        match moved.to_arg() {
            Ok(json) => args.extend([MOVED_TAB.into(), json]),
            Err(e) => {
                self.notice(tf("Couldn't open a new window: {}", &[&e]).into(), cx);
                return;
            }
        }
        self.remove_tab(ti, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let step = Duration::from_millis(50);
            for _ in 0..UNLOCK_WAIT.as_millis() / step.as_millis() {
                if !this
                    .update(cx, |ws, _| ws.cloud_unlocking())
                    .unwrap_or(false)
                {
                    break;
                }
                cx.background_executor().timer(step).await;
            }
            let Err(e) = launch::start(args) else {
                return;
            };
            log::warn!("moving a tab: {e}");
            let _ = this.update_in(cx, |ws, window, cx| {
                match blank {
                    Some(kind) => ws.launch(kind, None, window, cx),
                    None => {
                        ws.open_moved(moved, window, cx);
                        ws.init_cloud(window, cx);
                    }
                }
                ws.notice(tf("Couldn't open a new window: {}", &[&e]).into(), cx);
            });
        })
        .detach();
    }

    /// Open a tab that comes from another window. Protected files ask for
    /// their password first (it is never handed over); without it they stay
    /// closed.
    pub(super) fn open_moved(
        &mut self,
        mut moved: MovedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = &moved.tab else {
            return;
        };
        let protected = tab
            .panes
            .iter()
            .map(|p| p.path.clone())
            .find(|p| needs_password(p));
        if let Some(path) = protected {
            // The question is a dialog: after the window is up.
            cx.defer_in(window, move |_, window, cx| {
                let ws = cx.entity().downgrade();
                office_password::ask(path.clone(), window, cx, move |password, window, cx| {
                    match (password, &mut moved.tab) {
                        (Some(password), _) => office_password::remember(&path, password),
                        (None, Some(tab)) => tab.panes.retain(|p| p.path != path),
                        (None, None) => {}
                    }
                    let _ = ws.update(cx, |ws, cx| {
                        ws.open_moved(moved, window, cx);
                        // The start looked for cloud documents before this.
                        ws.init_cloud(window, cx);
                    });
                });
            });
            return;
        }
        let Some(tab) = moved.tab.take() else {
            return;
        };
        let ti = self.tabs.len();
        let tabs = WindowTabs {
            tabs: vec![tab],
            active: Some(0),
        };
        self.restore_tabs(&tabs, window, cx);
        let Some(tab) = self.tabs.get(ti) else {
            return;
        };
        for pane in tab.layout.panes() {
            let path = self.docs.get(&pane).and_then(|d| d.view.path(cx));
            if path.is_some_and(|p| moved.read_only.contains(&p)) {
                self.set_read_only(pane, Some(ReadOnly::Manual), cx);
            }
        }
        self.activate(Some(ti), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_core::layout::{Axis, Layout};

    #[std::prelude::v1::test]
    fn tabs_go_to_the_gap_they_are_put_in() {
        let put = |from, gap| {
            let mut tabs = vec!['a', 'b', 'c', 'd'];
            move_to_gap(&mut tabs, from, gap);
            tabs.into_iter().collect::<String>()
        };
        assert_eq!(put(0, 2), "bacd");
        assert_eq!(put(0, 4), "bcda");
        assert_eq!(put(3, 0), "dabc");
        assert_eq!(put(2, 1), "acbd");
        // Either side of itself, and out of range.
        assert_eq!(put(1, 1), "abcd");
        assert_eq!(put(1, 2), "abcd");
        assert_eq!(put(9, 0), "abcd");
        assert_eq!(put(0, 9), "abcd");
    }

    #[std::prelude::v1::test]
    fn the_nearest_gap() {
        let tabs = || [(px(100.), px(200.)), (px(302.), px(200.))].into_iter();
        assert_eq!(gap_at(px(0.), tabs()), 0);
        assert_eq!(gap_at(px(199.), tabs()), 0);
        assert_eq!(gap_at(px(201.), tabs()), 1);
        assert_eq!(gap_at(px(401.), tabs()), 1);
        assert_eq!(gap_at(px(900.), tabs()), 2);
        assert_eq!(gap_at(px(5.), std::iter::empty()), 0);
    }

    #[std::prelude::v1::test]
    fn a_tab_leaves_well_off_the_strip_only() {
        let off = |x: f32, y: f32| off_strip(point(px(x), px(y)), px(1000.));
        assert!(!off(500., 20.));
        // Not held perfectly level.
        assert!(!off(500., 70.));
        assert!(!off(500., -30.));
        assert!(!off(1030., 20.));
        assert!(off(500., 90.));
        assert!(off(500., -50.));
        assert!(off(-50., 20.));
        assert!(off(1050., 20.));
    }

    #[std::prelude::v1::test]
    fn a_moved_tab_arrives_as_it_left() {
        let layout = Layout::Leaf(1).split(1, 2, Axis::Vertical).unwrap();
        let moved = MovedTab {
            tab: Some(TabState {
                layout,
                focused: 2,
                panes: vec![
                    PaneState {
                        id: 1,
                        path: "/home/a/Anggaran \"2026\".xlsx".into(),
                    },
                    PaneState {
                        id: 2,
                        path: r"C:\Users\a\Laporan é.docx".into(),
                    },
                ],
            }),
            read_only: vec!["/home/a/x.pdf".into()],
            at: Some((-120.5, 40.)),
        };
        let arg = moved.to_arg().unwrap();
        assert_eq!(MovedTab::from_arg(&arg).unwrap(), moved);
        assert!(MovedTab::from_arg(OsStr::new("")).is_err());
    }
}
