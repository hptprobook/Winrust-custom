//! A large number on every display for a moment, matching the cards on the wallpaper page.

use super::sys::wide;
use winapril::displays::Monitor;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

const CLASS: &str = "WinAprilIdentify";
const SIZE: i32 = 240;

pub fn show(monitors: &[Monitor]) {
    let class = wide(CLASS);
    unsafe {
        // registering again only fails, which changes nothing
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        for m in monitors {
            let number: String = m.device.chars().filter(char::is_ascii_digit).collect();
            let (x, y) = (m.x + (m.width as i32 - SIZE) / 2, m.y + (m.height as i32 - SIZE) / 2);
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(style, class.as_ptr(), wide(&number).as_ptr(), WS_POPUP, x, y, SIZE, SIZE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetTimer(hwnd, 1, 2500, None);
            }
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut area: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut area);
                let black = CreateSolidBrush(0x0028_1E1F);
                FillRect(dc, &area, black);
                DeleteObject(black);
                let font = CreateFontW(-180, 0, 0, 0, 700, 0, 0, 0, 0, 0, 0, 0, 0, wide("Segoe UI").as_ptr());
                let old = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, 0x00FF_FFFF);
                let mut text = [0u16; 8];
                GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
                DrawTextW(dc, text.as_ptr(), -1, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(dc, old);
                DeleteObject(font);
                EndPaint(hwnd, &paint);
                0
            }
            WM_TIMER => {
                DestroyWindow(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, message, wp, lp),
        }
    }
}
