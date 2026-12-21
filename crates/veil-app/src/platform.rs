//! Thin OS layer. Everything Windows-specific lives here so the rest of the
//! app builds (and can be developed) on any platform.

/// Window title of the game client.
pub const GAME_WINDOW_TITLE: &str = "Path of Exile 2";

/// Cursor position in physical screen pixels.
#[cfg(windows)]
pub fn cursor_position() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a valid, writable POINT.
    let ok = unsafe { GetCursorPos(&mut p) };
    (ok != 0).then_some((p.x, p.y))
}

#[cfg(not(windows))]
pub fn cursor_position() -> Option<(i32, i32)> {
    None
}

/// Title of the foreground window, used to react only to copies made in game.
#[cfg(windows)]
pub fn foreground_window_title() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    // SAFETY: plain Win32 calls; the buffer outlives the call and its length is passed.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[cfg(not(windows))]
pub fn foreground_window_title() -> Option<String> {
    None
}

/// `true` when the game window is focused. On platforms where we cannot tell,
/// assume yes so the overlay can be developed outside Windows.
pub fn game_is_focused() -> bool {
    match foreground_window_title() {
        Some(title) => title == GAME_WINDOW_TITLE,
        None => !cfg!(windows),
    }
}

/// Changes every time anything is copied, even the same text twice, so the
/// player can press `Ctrl+C` again on the same item to bring the overlay back.
#[cfg(windows)]
pub fn clipboard_sequence() -> Option<u32> {
    // SAFETY: no arguments, no preconditions.
    Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() })
}

#[cfg(not(windows))]
pub fn clipboard_sequence() -> Option<u32> {
    None
}

/// Work area (left, top, right, bottom, physical pixels, taskbar excluded)
/// of the monitor that contains the given point.
#[cfg(windows)]
pub fn monitor_work_area(x: i32, y: i32) -> Option<[i32; 4]> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    // SAFETY: `info` is zeroed with `cbSize` set, as GetMonitorInfoW requires.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some([r.left, r.top, r.right, r.bottom])
    }
}

#[cfg(not(windows))]
pub fn monitor_work_area(_x: i32, _y: i32) -> Option<[i32; 4]> {
    None
}
