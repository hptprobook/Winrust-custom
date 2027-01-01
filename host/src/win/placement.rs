//! Keep normal window bounds in the user's profile, independent of feature settings.
use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

fn file(name: &str) -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("WinApril")
            .join(format!("{name}-window.json")),
    )
}

pub fn save(h: HWND, name: &str) {
    let Some(path) = file(name) else { return };
    unsafe {
        if IsZoomed(h) != 0 || IsIconic(h) != 0 {
            return;
        }
        let mut r = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return;
        }
        let data = [r.left, r.top, r.right - r.left, r.bottom - r.top];
        if let Ok(bytes) = serde_json::to_vec(&data) {
            let _ = std::fs::write(path, bytes);
        }
    }
}

pub fn restore(name: &str) -> Option<(i32, i32, i32, i32)> {
    let bytes = std::fs::read(file(name)?).ok()?;
    let [x, y, w, h] = serde_json::from_slice::<[i32; 4]>(&bytes).ok()?;
    if !(420..=16384).contains(&w) || !(400..=16384).contains(&h) {
        return None;
    }
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            &mut m,
        ) == 0
        {
            return None;
        }
    }
    let a = m.rcWork;
    let (w, h) = (w.min(a.right - a.left), h.min(a.bottom - a.top));
    Some((
        x.clamp(a.left, a.right - w),
        y.clamp(a.top, a.bottom - h),
        w,
        h,
    ))
}
