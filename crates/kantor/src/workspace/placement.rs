//! The window opens where it was last (`kantor_core::placement`).

use std::time::Duration;

use super::Workspace;
use gpui_kit::*;
use kantor_core::placement::{Placement, Rect};

/// How long after the last move or resize the placement is written.
const SETTLED: Duration = Duration::from_millis(400);

const DEFAULT_SIZE: Size<Pixels> = size(px(1280.), px(800.));

/// Position and monitor are the window manager's business on Linux (Wayland
/// doesn't tell them, and X11 ones place the frame, not the window, so it
/// would creep down with every start): only the size and maximized are kept.
pub(super) const KEEPS_POSITION: bool = cfg!(not(target_os = "linux"));

fn to_rect(b: Bounds<Pixels>) -> Rect {
    Rect {
        x: b.origin.x.into(),
        y: b.origin.y.into(),
        width: b.size.width.into(),
        height: b.size.height.into(),
    }
}

fn to_bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(point(px(r.x), px(r.y)), size(px(r.width), px(r.height)))
}

/// Where to open the window: as saved, else centred on the main monitor.
pub fn opening(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(saved) = Placement::load() else {
        return (WindowBounds::centered(DEFAULT_SIZE, cx), None);
    };
    let wrap = if saved.maximized {
        WindowBounds::Maximized
    } else {
        WindowBounds::Windowed
    };
    let saved_size = to_bounds(saved.rect).size;
    let display = cx
        .displays()
        .into_iter()
        .find(|d| saved.display.is_some() && display_key(&**d) == saved.display);
    match display {
        Some(display) if KEEPS_POSITION => {
            let origin = to_rect(display.bounds());
            let rect = Rect {
                x: saved.rect.x + origin.x,
                y: saved.rect.y + origin.y,
                ..saved.rect
            };
            let rect = rect.fit(to_rect(display.visible_bounds()));
            (wrap(to_bounds(rect)), Some(display.id()))
        }
        // That monitor isn't connected now.
        _ => (wrap(Bounds::centered(None, saved_size, cx)), None),
    }
}

/// Where a tab moved to a window of its own opens: as large as Kantor's
/// window was last, with the tab under `at`, the pointer's place on the
/// desktop when the tab was let go.
pub fn opening_moved(at: Option<(f32, f32)>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let size = Placement::load().map_or(DEFAULT_SIZE, |p| to_bounds(p.rect).size);
    if let Some((x, y)) = at.filter(|_| KEEPS_POSITION)
        && let Some(display) = cx
            .displays()
            .into_iter()
            .find(|d| d.bounds().contains(&point(px(x), px(y))))
    {
        let rect = under_pointer((x, y), size, to_rect(display.visible_bounds()));
        return (WindowBounds::Windowed(to_bounds(rect)), Some(display.id()));
    }
    (WindowBounds::centered(size, cx), None)
}

/// Where the pointer is on a window made for a moved tab.
pub(super) const GRAB: (f32, f32) = (120., 20.);

/// A window of `size` with the pointer on its tab, all of it on `area`.
fn under_pointer(at: (f32, f32), size: Size<Pixels>, area: Rect) -> Rect {
    let (width, height): (f32, f32) = (size.width.into(), size.height.into());
    let place = |at: f32, start: f32, room: f32| at.min(start + room).max(start);
    Rect {
        x: place(at.0 - GRAB.0, area.x, area.width - width),
        y: place(at.1 - GRAB.1, area.y, area.height - height),
        width,
        height,
    }
    .fit(area)
}

/// Windows resizes a window that is placed on a monitor with another scale
/// than the one it was created on: give it the size asked for back.
pub fn correct_size(asked: WindowBounds, window: &mut Window) {
    if !cfg!(windows) {
        return;
    }
    let WindowBounds::Windowed(asked) = asked else {
        return;
    };
    let now = window.viewport_size();
    if (now.width - asked.size.width).abs() > px(1.)
        || (now.height - asked.size.height).abs() > px(1.)
    {
        window.resize(asked.size);
    }
}

fn display_key(display: &dyn PlatformDisplay) -> Option<String> {
    display.uuid().ok().map(|id| id.to_string())
}

/// The window's placement now. `None` while there is none worth keeping: the
/// window is hidden or full screen. A minimized window on Windows has the
/// placement it goes back to. `last` is the placement known so far.
fn current(last: Option<&Placement>, window: &Window, cx: &App) -> Option<Placement> {
    let minimized = kantor_window::minimized(window);
    if minimized.is_none() && !window.is_visible() {
        return None;
    }
    let (mut bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        WindowBounds::Fullscreen(_) => return None,
    };
    let maximized = maximized || minimized == Some(true);
    if cfg!(target_os = "macos") {
        // The bounds include the title bar, but a window opens with its
        // content at the size given: it would grow with every start.
        bounds.size = window.viewport_size();
    }
    let display = window.display(cx);
    let mut rect = to_rect(bounds);
    if let Some(display) = &display {
        let origin = to_rect(display.bounds());
        rect.x -= origin.x;
        rect.y -= origin.y;
    }
    // X11 gives the maximized size, not the one to go back to.
    if cfg!(target_os = "linux")
        && maximized
        && let Some(last) = last
    {
        rect = last.rect;
    }
    Some(Placement {
        display: display.and_then(|d| display_key(&*d)),
        rect,
        maximized,
    })
}

/// The placement last written, and the write waiting for the window to
/// stop moving.
#[derive(Default)]
pub(super) struct WindowPlacement {
    saved: Option<Placement>,
    pending: Option<Task<()>>,
}

impl Workspace {
    pub(super) fn init_placement(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.placement.saved = Placement::load();
        cx.observe_window_bounds(window, |ws, window, cx| {
            // (Replacing the task cancels the one before.)
            ws.placement.pending = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SETTLED).await;
                let _ = this.update_in(cx, |ws, window, cx| ws.save_placement(window, cx));
            }));
        })
        .detach();
    }

    /// Write the window's placement if it changed.
    pub(super) fn save_placement(&mut self, window: &Window, cx: &App) {
        let Some(now) = current(self.placement.saved.as_ref(), window, cx) else {
            return;
        };
        if self.placement.saved.as_ref() == Some(&now) {
            return;
        }
        if let Err(err) = now.save() {
            log::warn!("saving the window's placement: {err:#}");
        }
        self.placement.saved = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn a_moved_tab_opens_under_the_pointer() {
        let area = Rect {
            x: 1920.,
            y: 0.,
            width: 1920.,
            height: 1040.,
        };
        let size = size(px(1000.), px(700.));
        let at = |x, y| {
            let r = under_pointer((x, y), size, area);
            assert_eq!((r.width, r.height), (1000., 700.));
            (r.x, r.y)
        };
        assert_eq!(at(2200., 200.), (2080., 180.));
        // Never partly off the screen.
        assert_eq!(at(1925., 5.), (1920., 0.));
        assert_eq!(at(3800., 1000.), (2840., 340.));
    }
}
