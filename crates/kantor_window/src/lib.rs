//! What GPUI doesn't tell about a minimized window on Windows: it reports the
//! change a moment late, and a minimized window as not maximized.

use raw_window_handle::HasWindowHandle;

/// `None` if `window` isn't minimized now, else whether it goes back to being
/// maximized. Always `None` on macOS and Linux.
pub fn minimized(window: &impl HasWindowHandle) -> Option<bool> {
    platform::minimized(window)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, IsIconic, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
    };

    pub(super) fn minimized(window: &impl HasWindowHandle) -> Option<bool> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        let hwnd = handle.hwnd.get() as HWND;
        // SAFETY: both calls only read the window's state, and `placement` is
        // a valid WINDOWPLACEMENT with its length set, as the call asks for.
        // `window` is borrowed, so its handle is alive.
        unsafe {
            if IsIconic(hwnd) == 0 {
                return None;
            }
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut placement) == 0 {
                return None;
            }
            Some(placement.flags & WPF_RESTORETOMAXIMIZED != 0)
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub(super) fn minimized(_: &impl raw_window_handle::HasWindowHandle) -> Option<bool> {
        None
    }
}
