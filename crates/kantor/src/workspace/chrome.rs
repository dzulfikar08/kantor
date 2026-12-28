//! Tab strip (doubles as the titlebar) and status bar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{IconName, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_theme::catalog::ThemeId;
use kantor_ui::components::{IconButtonExt as _, dot, icon_button, kbd};
use kantor_ui::i18n;
use kantor_ui::metrics::*;
use kantor_ui::ribbon::RibbonMode;
use kantor_ui::tokens;

use super::{AppKind, Workspace, moving};
use crate::actions::*;

/// Below this window width the tab strip drops its text labels.
const COMPACT_WINDOW: Pixels = px(900.);

/// A tab of the strip. The active one is a tab of `surface`, the colour of
/// what is under the strip: rounded at the top, open at the bottom.
fn strip_tab(
    tab: Stateful<Div>,
    active: bool,
    surface: Hsla,
    t: &kantor_ui::Tokens,
) -> Stateful<Div> {
    let tab = tab
        .flex_none()
        .self_end()
        .flex()
        .items_center()
        .cursor_pointer()
        .border_color(gpui_kit::transparent_black())
        .border_l_1()
        .border_r_1();
    if active {
        tab.h(TAB_ACTIVE_HEIGHT)
            .rounded_t(RADIUS_LG)
            .border_t_1()
            .border_color(t.border_strong)
            .bg(surface)
            .text_color(t.fg)
    } else {
        // Centred where the active tab's text is.
        let hover = t.hover;
        tab.h(TAB_HEIGHT)
            .mb((TAB_ACTIVE_HEIGHT - TAB_HEIGHT) / 2.)
            .rounded(RADIUS_MD)
            .text_color(t.fg_muted)
            .hover(move |s| s.bg(hover))
    }
}

impl Workspace {
    pub(super) fn render_tab_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let compact = window.viewport_size().width < COMPACT_WINDOW;
        let entity = cx.entity().downgrade();

        let sidebar_toggle = (!self.ui.sidebar_open).then(|| {
            let entity = entity.clone();
            icon_button("show-sidebar", IconName::PanelLeft, false, cx)
                .tip(i18n::t("Show sidebar"), Some("Ctrl+Shift+E"))
                .on_click(move |_, window, cx| {
                    let _ =
                        entity.update(cx, |ws, cx| ws.toggle_sidebar(&ToggleSidebar, window, cx));
                })
        });

        let home = {
            let entity = entity.clone();
            let selected = self.active.is_none();
            strip_tab(div().id("tab-home"), selected, t.bg, &t)
                .w(TAB_ACTIVE_HEIGHT)
                .justify_center()
                .child(img(self.logo.clone()).size(ICON_LG + SPACE_1))
                .on_click(move |_, window, cx| {
                    let _ = entity.update(cx, |ws, cx| ws.go_home(&GoHome, window, cx));
                })
        };

        let mut tabs = Vec::with_capacity(self.tabs.len());
        for (ix, tab) in self.tabs.iter().enumerate() {
            let selected = self.active == Some(ix);
            let panes = tab.layout.panes();
            let Some(doc) = self.docs.get(&tab.focused) else {
                continue;
            };
            let name = SharedString::from(doc.view.doc_name(cx));
            let app_color = doc.view.kind().color(&t);
            let dirty = panes
                .iter()
                .any(|p| self.docs.get(p).is_some_and(|d| d.view.is_dirty(cx)));
            let extra = panes.len().saturating_sub(1);
            let group = SharedString::from(format!("tab-{}", tab.id));
            let (on_select, on_close) = (entity.clone(), entity.clone());
            let marker = self.drop_marker(ix);
            let dragged = moving::DraggedTab(tab.id);
            let (on_drag, drag_name) = (entity.clone(), name.clone());
            tabs.push(
                strip_tab(div().id(("tab", tab.id as usize)), selected, t.chrome, &t)
                    .relative()
                    .group(group.clone())
                    .pl(SPACE_5)
                    .pr(SPACE_3)
                    .gap(SPACE_3)
                    .text_size(FONT_SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .child(dot(if dirty { t.warning } else { app_color }))
                    .child(
                        div()
                            .w(if compact { px(96.) } else { TAB_TITLE_WIDTH })
                            .truncate()
                            .child(name),
                    )
                    .when(extra > 0, |d| {
                        d.child(
                            div()
                                .px(SPACE_2)
                                .rounded(RADIUS_SM)
                                .bg(t.surface)
                                .text_size(FONT_CAPTION)
                                .text_color(t.fg_muted)
                                .child(format!("+{extra}")),
                        )
                    })
                    .child(
                        div()
                            .id(("tab-close", tab.id as usize))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(RADIUS_SM)
                            .text_color(t.fg_dim)
                            .hover(|s| s.bg(t.hover).text_color(t.fg))
                            .when(!selected, |d| {
                                d.invisible().group_hover(group, |s| s.visible())
                            })
                            .child("×")
                            // A shaky click here closes, it doesn't drag.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let _ = on_close.update(cx, |ws, cx| ws.close_tab(ix, window, cx));
                            }),
                    )
                    .on_click(move |_, window, cx| {
                        let _ = on_select.update(cx, |ws, cx| ws.activate(Some(ix), window, cx));
                    })
                    .on_drag(dragged, move |tab, _, window, cx| {
                        let _ = on_drag.update(cx, |ws, cx| ws.show_tab(tab.0, window, cx));
                        let (ws, name) = (on_drag.clone(), drag_name.clone());
                        cx.new(|_| moving::TabPreview {
                            ws,
                            name,
                            color: app_color,
                        })
                    })
                    // Where a dragged tab goes when let go.
                    .children(marker.map(|side| {
                        let line = div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .w(px(2.))
                            .rounded_full()
                            .bg(t.accent);
                        match side {
                            moving::Side::Before => line.left(px(-2.)),
                            moving::Side::After => line.right(px(-2.)),
                        }
                    })),
            );
        }

        let new_tab = {
            let entity = entity.clone();
            icon_button("tab-new", IconName::Plus, false, cx)
                .tip(i18n::t("New spreadsheet"), Some("Ctrl+N"))
                .on_click(move |_, window, cx| {
                    let _ =
                        entity.update(cx, |ws, cx| ws.new_spreadsheet(&NewSpreadsheet, window, cx));
                })
        };

        let in_doc = self.active.is_some();
        let split_right = {
            let entity = entity.clone();
            icon_button(
                "split-right",
                gpui_kit::assets::IconName::Columns2,
                false,
                cx,
            )
            .tip(i18n::t("Split right"), Some("Ctrl+\\"))
            .on_click(move |_, window, cx| {
                let _ = entity.update(cx, |ws, cx| ws.split_right(&SplitRight, window, cx));
            })
        };
        let split_down = {
            let entity = entity.clone();
            icon_button("split-down", gpui_kit::assets::IconName::Rows2, false, cx)
                .tip(i18n::t("Split down"), Some("Ctrl+Alt+\\"))
                .on_click(move |_, window, cx| {
                    let _ = entity.update(cx, |ws, cx| ws.split_down(&SplitDown, window, cx));
                })
        };
        let inspector_toggle = {
            let entity = entity.clone();
            icon_button(
                "toggle-inspector",
                IconName::PanelRight,
                self.ui.inspector_open,
                cx,
            )
            .tip(
                if self.ui.inspector_open {
                    i18n::t("Hide inspector")
                } else {
                    i18n::t("Show inspector")
                },
                Some("Ctrl+Shift+I"),
            )
            .on_click(move |_, window, cx| {
                let _ = entity.update(cx, |ws, cx| {
                    ws.toggle_inspector(&ToggleInspector, window, cx)
                });
            })
        };

        let chat_toggle = {
            let entity = entity.clone();
            icon_button(
                "toggle-chat",
                gpui_kit::assets::IconName::Sparkles,
                self.ui.chat_open,
                cx,
            )
            .tip(
                if self.ui.chat_open {
                    i18n::t("Hide Paparan AI")
                } else {
                    i18n::t("Paparan AI: make a deck, a document or a workbook")
                },
                None,
            )
            .on_click(move |_, window, cx| {
                let _ = entity.update(cx, |ws, cx| ws.toggle_chat(&ToggleChat, window, cx));
            })
        };

        // The ribbon has its own File tab.
        let has_ribbon = self.ribbon_height().is_some();
        let file_menu = (!has_ribbon).then(|| {
            let trigger = Button::new("file-menu")
                .ghost()
                .small()
                .label(i18n::t("File"))
                .dropdown_caret(true);
            self.render_file_menu(trigger, cx)
        });
        // Word's quick access: Save, Undo, Redo.
        let quick = has_ribbon.then(|| {
            use gpui_kit::assets::IconName as Lucide;
            let button = |id, icon: Lucide, title: &'static str, keys| {
                let entity = entity.clone();
                icon_button(id, icon, false, cx)
                    .tip(i18n::t_dyn(title), Some(keys))
                    .on_click(move |_, window, cx| {
                        let _ = entity.update(cx, |ws, cx| ws.run_command(title, window, cx));
                    })
            };
            [
                button("quick-save", Lucide::Save, "Save", "Ctrl S"),
                button("quick-undo", Lucide::Undo2, "Undo", "Ctrl Z"),
                button("quick-redo", Lucide::Redo2, "Redo", "Ctrl Shift Z"),
            ]
        });
        // From the compact toolbar, a way to the ribbon.
        let show_ribbon = self
            .focused_view()
            .is_some_and(|v| {
                !has_ribbon && matches!(v.kind(), AppKind::Docs | AppKind::Sheets | AppKind::Slides)
            })
            .then(|| {
                icon_button(
                    "show-ribbon",
                    gpui_kit::assets::IconName::PanelTop,
                    false,
                    cx,
                )
                .tip(i18n::t("Show the Ribbon"), Some("Ctrl F1"))
                .on_click(cx.listener(|ws, _, _, cx| ws.set_ribbon_mode(RibbonMode::Ribbon, cx)))
            });

        let palette_hint = div()
            .id("palette-hint")
            .flex_none()
            .h(TAB_HEIGHT)
            .px(SPACE_4)
            .flex()
            .items_center()
            .gap(SPACE_3)
            .rounded(RADIUS_MD)
            .text_size(FONT_SMALL)
            .text_color(t.fg_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .when(!compact, |d| d.child(i18n::t("Commands")))
            .child(kbd("Ctrl K", cx))
            .on_click(move |_, window, cx| {
                let _ = entity.update(cx, |ws, cx| ws.toggle_palette(&TogglePalette, window, cx));
            });

        div()
            .size_full()
            .relative()
            .bg(t.strip)
            // The strip's lower edge; the active tab is drawn over it, so
            // the tab and the toolbar under it are one surface.
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(1.))
                    .bg(t.border),
            )
            .child(
                h_flex()
                    .size_full()
                    .px(SPACE_4)
                    .gap(SPACE_2)
                    .children(sidebar_toggle)
                    .children(quick.into_iter().flatten())
                    .child(home)
                    .child(
                        h_flex()
                            .id("tab-list")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(SPACE_1)
                            .overflow_x_scroll()
                            .track_scroll(&self.tab_scroll)
                            .on_drag_move::<moving::DraggedTab>(cx.listener(
                                |ws, ev: &DragMoveEvent<moving::DraggedTab>, window, cx| {
                                    let id = ev.drag(cx).0;
                                    ws.tab_dragged(id, ev.event.position, window, cx);
                                },
                            ))
                            .children(tabs)
                            .child(new_tab),
                    )
                    .when(in_doc, |d| d.child(split_right).child(split_down))
                    .child(inspector_toggle)
                    .child(chat_toggle)
                    .children(show_ribbon)
                    .children(file_menu)
                    .child(palette_hint),
            )
    }

    pub(super) fn render_status_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let (app, color, detail, status, summary, calc, pivot) = match self.focused_view() {
            Some(view) => {
                let kind = view.kind();
                (
                    kind.name(),
                    kind.color(&t),
                    view.location(cx),
                    view.status(cx),
                    view.selection_summary(cx),
                    view.calc_status(cx),
                    view.pivot_status(cx),
                )
            }
            None => (
                i18n::t("Home"),
                t.accent,
                String::new(),
                self.message.clone(),
                None,
                None,
                None,
            ),
        };
        // A cloud document whose sync failed keeps saying why (the sign-in
        // ended, the server refused) until it syncs again: its own status
        // ("Autosaved X") must not hide it once the error message was seen.
        let notice = self.notices.text();
        let failure = notice.is_none().then(|| self.cloud_failure()).flatten();
        let status = match (notice, &failure) {
            (Some(n), _) => n,
            (None, Some(f)) => f.clone().into(),
            (None, None) => status,
        };
        let cloud_chip = self.render_cloud_chip(cx);
        let panes = self
            .active
            .and_then(|i| self.tabs.get(i))
            .map_or(0, |tab| tab.layout.panes().len());
        let theme = match &crate::theme::current(cx).theme {
            ThemeId::FollowOmarchy => {
                kantor_theme::theme_name().unwrap_or_else(|| "default".to_owned())
            }
            ThemeId::Omarchy(name) | ThemeId::Ghostty(name) => name.clone(),
            id => super::palette::theme_label(id).to_owned(),
        };
        h_flex()
            .size_full()
            .px(SPACE_6)
            .gap(SPACE_6)
            .bg(t.chrome)
            .border_t_1()
            .border_color(t.border)
            .text_size(FONT_CAPTION)
            .text_color(t.fg_muted)
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .child(dot(color))
                    .child(div().text_color(t.fg).child(app)),
            )
            .when(!detail.is_empty(), |d| d.child(div().child(detail)))
            // A cloud document: synced, uploading, offline, read-only…
            .children(cloud_chip)
            // The active cell is in a pivot table.
            .when_some(pivot, |d, pivot| {
                let ws = cx.entity().downgrade();
                d.child(
                    div()
                        .id("status-pivot")
                        .cursor_pointer()
                        .hover(|s| s.bg(t.accent.opacity(0.24)))
                        .on_click(move |_, window, cx| {
                            let _ = ws.update(cx, |ws, cx| {
                                ws.with_sheets(window, cx, |v, w, cx| v.pivot_fields_doc(w, cx))
                            });
                        })
                        .flex_none()
                        .px(SPACE_3)
                        .rounded(RADIUS_SM)
                        .bg(t.accent.opacity(0.14))
                        .text_color(t.accent)
                        .child(pivot),
                )
            })
            .when(panes > 1, |d| {
                d.child(div().child(i18n::tf("{} panes", &[&panes])))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(failure.is_some(), |d| d.text_color(t.danger))
                    .child(status),
            )
            // Excel's Sum / Average / Count for a selected range.
            .when_some(summary, |d, summary| {
                d.child(div().flex_none().text_color(t.fg).child(summary))
            })
            // Manual calculation, like Excel's "Calculate" in its status bar.
            .when_some(calc, |d, calc| {
                d.child(div().flex_none().text_color(t.warning).child(calc))
            })
            .when_some(self.updates.status_text(), |d, text| {
                d.child(
                    div()
                        .id("update-notice")
                        .flex_none()
                        .text_color(t.accent)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(cx.listener(|ws, _, window, cx| ws.update_clicked(window, cx)))
                        .child(text),
                )
            })
            // Autosave switch, shown with a document in front.
            .when(self.focused_view().is_some(), |d| {
                let on = self.autosave_enabled();
                d.child(
                    div()
                        .id("autosave-toggle")
                        .flex_none()
                        .px(SPACE_3)
                        .rounded(RADIUS_SM)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .when(on, |d| d.text_color(t.fg))
                        .on_click(cx.listener(|ws, _, _, cx| ws.toggle_autosave(cx)))
                        .child(if on {
                            i18n::t("Autosave On")
                        } else {
                            i18n::t("Autosave Off")
                        }),
                )
            })
            .child(div().child(theme))
            // Opens What's New; a dot while the newest release is unread.
            .child({
                let unread = self.whats_new.unread;
                h_flex()
                    .id("status-version")
                    .flex_none()
                    .gap(SPACE_2)
                    .px(SPACE_3)
                    .rounded(RADIUS_SM)
                    .cursor_pointer()
                    .text_color(if unread { t.fg } else { t.fg_dim })
                    .hover(|s| s.bg(t.hover).text_color(t.fg))
                    .when(unread, |d| d.child(dot(t.accent)))
                    .on_click(cx.listener(|ws, _, window, cx| ws.open_whats_new(window, cx)))
                    .child(concat!("v", env!("CARGO_PKG_VERSION")))
            })
    }
}
