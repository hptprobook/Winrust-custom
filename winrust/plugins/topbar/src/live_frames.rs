//! Repaints the bar and its open panels as frames of the WinApril theme's video wallpaper arrive.
use crate::blink::Blink;
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Gdi::InvalidateRect,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
};

unsafe extern "system" fn repaint(hwnd: HWND, process: LPARAM) -> i32 {
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == process as u32 && IsWindowVisible(hwnd) != 0 {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
    1
}

/// Runs for the life of the process. A paused or absent video costs one look a second half.
pub(crate) fn watch() {
    let mut shown = None;
    loop {
        let now = winrust_common::style::live::seq();
        // also once when the video ends: the picture or tint takes its place
        if now != shown {
            if now.is_some() != shown.is_some() {
                crate::blink::count(if now.is_some() { Blink::VideoStarted } else { Blink::VideoStopped });
            }
            shown = now;
            unsafe { EnumWindows(Some(repaint), GetCurrentProcessId() as LPARAM) };
        }
        thread::sleep(Duration::from_millis(if now.is_some() { 50 } else { 500 }));
    }
}
