//! topbar: the windows the bar leaves alone (the rules: `hold.rs`), and a short log of what it did about them, for a game
//! that still loses full screen. `%APPDATA%\topbar-fullscreen.log` holds the time, the program's file name, the window's
//! bounds and state, and what the bar did. It stays on this computer.

use super::*;
use super::exclusive::{owns_the_screen, quns_counts};
use super::hold::{Hold, Reach, Shrunk, Win, next_hold};
use crate::placement::{frontmost_zoomed, strip_overlap};
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;

const LOG: &str = "topbar-fullscreen.log";
const LOG_MAX: u64 = 256 * 1024;

thread_local! {
    static HOLD: Cell<Option<Hold>> = const { Cell::new(None) };
    static SHRUNK: RefCell<Shrunk> = RefCell::new(Shrunk::default());
    static SEEN: Cell<[Option<[i32; 4]>; 2]> = const { Cell::new([None; 2]) };
}

unsafe fn win_of(w: HWND) -> Win {
    (w as isize, tray::window_pid(w))
}

unsafe fn alive((w, pid): Win) -> bool {
    tray::window_pid(w as HWND) == pid
}

unsafe fn shown(w: HWND) -> bool {
    IsWindow(w) != 0 && IsWindowVisible(w) != 0 && IsIconic(w) == 0
}

unsafe fn monitor_rect(w: HWND) -> Option<[i32; 4]> {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let ok = GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) != 0;
    ok.then_some([mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom])
}

/// The app window in front, if it is one: not the desktop, the shell or a window of the bar.
unsafe fn app_in_front() -> Option<HWND> {
    let fg = GetForegroundWindow();
    if fg.is_null() || !shown(fg) || tray::window_pid(fg) == std::process::id() {
        return None;
    }
    let mut cls = [0u16; 32];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 32).max(0) as usize;
    let cls = String::from_utf16_lossy(&cls[..n]);
    let shell = is_desktop_class(&cls) || matches!(cls.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "WinRustClip" | "WinRustBarSettings");
    (!shell).then_some(fg)
}

/// Whether `w` could be a game that owns its screen. A small ordinary window is not, so the graphics kernel is not
/// asked about it (#4025).
unsafe fn could_own(w: HWND) -> bool {
    let style = GetWindowLongW(w, GWL_STYLE) as u32;
    if IsZoomed(w) != 0 || style & WS_POPUP != 0 || bare(style) {
        return true;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(w, &mut r) != 0 && monitor_rect(w).is_some_and(|m| r.left <= m[0] && r.top <= m[1] && r.right >= m[2] && r.bottom >= m[3])
}

/// The monitor of the game that owns the screen, and for `HOLD_MS` after it let go.
unsafe fn game_monitor() -> Option<[i32; 4]> {
    let prev = HOLD.get();
    let front = app_in_front();
    if prev.is_none() && !front.is_some_and(|w| could_own(w)) {
        return None;
    }
    let mut quns = 0;
    let quns = (SHQueryUserNotificationState(&mut quns) >= 0).then_some(quns);
    let style = front.map_or(0, |w| GetWindowLongW(w, GWL_STYLE) as u32);
    let owned = owns_the_screen(quns.filter(|&q| quns_counts(q, style, true)), exclusive_ownership());
    let front = front.and_then(|w| monitor_rect(w).map(|m| (w as isize, m)));
    let prev_shown = prev.is_some_and(|h| shown(h.win as HWND));
    let next = next_hold(prev, owned, front, prev_shown, now_ms());
    HOLD.set(next);
    match (prev, next) {
        (p, Some(n)) if p.map(|p| p.win) != Some(n.win) => log(n.win as HWND, "a game owns the screen: bar hidden"),
        (Some(p), None) => log(p.win as HWND, "the game let go of the screen"),
        _ => {}
    }
    // read again while the window is there: the monitor's rect is in the caller's DPI context
    next.map(|h| Some(h.win as HWND).filter(|&w| shown(w)).and_then(|w| monitor_rect(w)).unwrap_or(h.monitor))
}

/// A game owns a screen now: no window is resized.
pub(crate) unsafe fn game_on_screen() -> bool {
    game_monitor().is_some()
}

/// The monitor of the window in front when that window grew back into the bar's strip and is still there.
unsafe fn stubborn_monitor() -> Option<[i32; 4]> {
    let fg = GetForegroundWindow();
    if fg.is_null() {
        return None;
    }
    // an overlay or a popup of ours in front: the maximized window under it decides
    let w = if GetWindowLongW(fg, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 { frontmost_zoomed(fg) } else { fg };
    let there = !w.is_null() && shown(w) && IsZoomed(w) != 0 && grows_back(w) && strip_overlap(w).is_some();
    if there { monitor_rect(w) } else { None }
}

/// `found` (the monitors with a full screen window) and the monitors where the bar keeps out of the way anyway.
pub(super) unsafe fn with_left_alone(mut found: Vec<[i32; 4]>) -> Vec<[i32; 4]> {
    for m in [game_monitor(), stubborn_monitor()].into_iter().flatten() {
        if !found.contains(&m) {
            found.push(m);
        }
    }
    found
}

/// Whether the monitors of `with_left_alone` changed since the last look.
pub(crate) unsafe fn left_alone_changed() -> bool {
    let now = [game_monitor(), stubborn_monitor()];
    SEEN.replace(now) != now
}

pub(crate) unsafe fn reaching(w: HWND, work: [i32; 4]) -> Reach {
    let reach = SHRUNK.with_borrow_mut(|s| s.reach(win_of(w), work, now_ms(), |x| alive(x)));
    match reach {
        Reach::Shrink => log(w, "shrunk the maximized window out of the bar's strip"),
        Reach::GaveUp => log(w, "the window grew back: left alone, bar hides over it"),
        Reach::Wait | Reach::Leave => {}
    }
    reach
}

pub(crate) unsafe fn note_shrunk(w: HWND, work: [i32; 4]) {
    SHRUNK.with_borrow_mut(|s| s.note(win_of(w), work, now_ms(), |x| alive(x)));
    log(w, "work area changed: resized the maximized window");
}

pub(crate) unsafe fn grows_back(w: HWND) -> bool {
    SHRUNK.with_borrow(|s| s.stubborn(win_of(w)))
}

unsafe fn log(w: HWND, what: &str) {
    let exe = exe_of(w);
    let exe = exe.rsplit('\\').next().filter(|e| !e.is_empty()).unwrap_or("?");
    let mut r: RECT = zeroed();
    GetWindowRect(w, &mut r);
    let mut quns = 0;
    SHQueryUserNotificationState(&mut quns);
    append(&format!(
        "{exe} [{},{},{},{}] style={:08x} zoomed={} quns={quns} exclusive={} | {what}",
        r.left, r.top, r.right, r.bottom,
        GetWindowLongW(w, GWL_STYLE) as u32, (IsZoomed(w) != 0) as u8, cached_exclusive_ownership() as u8,
    ));
}

/// What made a bar blink since the last line, if anything did.
pub(crate) unsafe fn note_blinks() {
    if let Some(counts) = crate::blink::take(now_ms()) {
        let front = GetForegroundWindow();
        log(front, &counts);
    }
}

unsafe fn append(entry: &str) {
    let path = crate::options::appdata_file(LOG);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let mut t = zeroed();
    windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
    let line = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {entry}\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}
