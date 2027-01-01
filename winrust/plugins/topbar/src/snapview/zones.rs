use super::*;
use winrust_common::zones::{ordinary, parse, scale, Box4};
thread_local! { static ACTIVE: RefCell<Vec<Box4>> = const { RefCell::new(Vec::new()) }; }

pub(super) fn begin(w: HWND) -> bool {
    let read = || {
        let path = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"WinApril\zones.json");
        let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let rules = parse(data["layouts"][data["active"].as_str()?].as_str()?)?;
        ordinary(w).then_some(rules)
    };
    let rules = read().unwrap_or_default();
    let enabled = !rules.is_empty();
    ACTIVE.set(rules);
    enabled
}

pub(super) unsafe fn target(w: HWND) -> Option<(Edge, RECT)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_SHIFT};
    if ACTIVE.with_borrow(Vec::is_empty) || GetAsyncKeyState(VK_SHIFT as i32) >= 0 || crate::tiler::owns(w) { return None; }
    let _pm = super::overlay::Pmv2::enter();
    let mut p = POINT::default();
    if GetCursorPos(&mut p) == 0 { return None; }
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
    if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONULL), &mut m) == 0 { return None; }
    let a = m.rcWork;
    ACTIVE.with_borrow(|rules| rules.iter().find_map(|&z| {
        let [left,top,right,bottom] = scale([a.left,a.top,a.right,a.bottom],z);
        ((left..right).contains(&p.x) && (top..bottom).contains(&p.y)).then_some((Edge::Left, RECT {left,top,right,bottom}))
    }))
}
