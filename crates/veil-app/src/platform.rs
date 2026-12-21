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

/// Make the click-through window actually render.
///
/// `with_mouse_passthrough(true)` gives the window `WS_EX_LAYERED |
/// WS_EX_TRANSPARENT`. A layered window that never got
/// `SetLayeredWindowAttributes` is not composited on some drivers (seen on
/// an AMD RX 9070 XT): egui draws normally but the screen shows only an empty
/// frame. Setting full alpha once fixes it and keeps clicks passing through.
///
/// Returns `false` while our window is not found or not layered yet, so the
/// caller can retry on a later frame.
#[cfg(windows)]
pub fn fix_layered_window(title: &str) -> bool {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId,
        SetLayeredWindowAttributes, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
    };

    struct Search {
        title: Vec<u16>,
        pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam is the `&mut Search` passed to EnumWindows below,
        // alive for the whole enumeration.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: valid hwnd from EnumWindows; `pid` and `buf` are writable
        // and the buffer length is passed.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != search.pid {
            return 1;
        }
        let mut buf = [0u16; 64];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 && buf[..len as usize] == search.title[..] {
            search.found = hwnd;
            return 0; // stop
        }
        1
    }

    let mut search = Search {
        title: title.encode_utf16().collect(),
        pid: std::process::id(),
        found: std::ptr::null_mut(),
    };
    // SAFETY: `visit` only dereferences lparam as the `Search` we pass, which
    // outlives the call. The return value only says whether we stopped early.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    if search.found.is_null() {
        return false;
    }
    // SAFETY: `found` is a window of our own process that was just enumerated.
    unsafe {
        let ex_style = GetWindowLongW(search.found, GWL_EXSTYLE) as u32;
        if ex_style & WS_EX_LAYERED == 0 {
            return false;
        }
        SetLayeredWindowAttributes(search.found, 0, 255, LWA_ALPHA) != 0
    }
}

#[cfg(not(windows))]
pub fn fix_layered_window(_title: &str) -> bool {
    true
}

/// Show a folder in Explorer.
pub fn open_folder(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

/// Native "open file" dialog for a PoB build (`.xml`).
#[cfg(windows)]
pub fn pick_build_file(start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Выбери билд Path of Building")
        .add_filter("Path of Building build", &["xml"]);
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

#[cfg(not(windows))]
pub fn pick_build_file(_start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    None
}
