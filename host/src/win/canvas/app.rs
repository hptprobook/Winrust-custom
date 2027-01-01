//! The window the user is working in: which program, whether it fills a display, and how long the mouse
//! and keyboard have been quiet. Only names and sizes are read, never what a window shows.

use std::path::Path;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{SystemInformation::GetTickCount, Threading::*},
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::*,
    },
};

#[derive(Default)]
pub struct Front {
    pub pid: u32,
    /// The program's file name in lower case, without `.exe`; empty for the desktop and the taskbar.
    pub exe: String,
    pub fullscreen: bool,
}

pub fn front() -> Front {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return Front::default();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let class = super::class_name(window);
        if super::SHELL.contains(&class.as_str()) || class == "Shell_TrayWnd" {
            return Front::default();
        }
        let exe = program(pid).unwrap_or_default();
        let mut rect: RECT = std::mem::zeroed();
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let read = GetWindowRect(window, &mut rect) != 0 && GetMonitorInfoW(monitor, &mut info) != 0;
        let all = info.rcMonitor;
        // a maximized window keeps its caption, even when an auto-hidden taskbar lets it fill the display
        let caption = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
        let fullscreen = read && !caption && rect.left <= all.left && rect.top <= all.top && rect.right >= all.right && rect.bottom >= all.bottom;
        Front { pid, exe, fullscreen }
    }
}

fn program(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if read == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        // the path is a Windows one whatever builds this
        Path::new(&path).file_stem().map(|n| n.to_string_lossy().to_lowercase())
    }
}

/// Seconds since the last mouse or keyboard input. A game controller does not count.
pub fn idle() -> u32 {
    unsafe {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut last) == 0 {
            return 0;
        }
        GetTickCount().wrapping_sub(last.dwTime) / 1000
    }
}
