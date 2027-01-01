use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use winapril::{
    files,
    zones::{self, Box4},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, RECT},
    Graphics::Gdi::*,
    System::Threading::*,
};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Layouts {
    pub active: Option<String>,
    pub layouts: BTreeMap<String, String>,
    #[serde(default)]
    places: BTreeMap<String, Vec<Place>>,
}
#[derive(Serialize, Deserialize)]
struct Place {
    app: String,
    display: String,
    area: Box4,
}
impl Layouts {
    pub fn read() -> std::io::Result<Self> {
        let path = files::file("zones.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }
    pub fn assign(&mut self, name: &str, exe: &str, display: &str, zone: usize) -> Option<usize> {
        let area = *zones::parse(self.layouts.get(name)?)?.get(zone)?;
        let screens = screens::list();
        let monitor = screens.iter().find(|s| s.name == display)?;
        let places = self.places.entry(name.into()).or_default();
        let app = exe.to_lowercase();
        places.retain(|p| p.app != app);
        places.push(Place { app, display: id(monitor).into(), area });
        files::write(&files::file("zones.json"), self).ok()?;
        Some(1)
    }
    pub fn change(&mut self, action: i32, name: &str, rule: &str) -> Option<usize> {
        if name.is_empty() || name.len() > 120 {
            return None;
        }
        let mut count = 1;
        match action {
            110 => {
                zones::parse(rule)?;
                self.layouts.insert(name.into(), rule.into());
                self.active = Some(name.into());
            }
            111 => self.active = None,
            112 | 113 => {
                let _dpi = Dpi::new();
                let mut windows = Vec::<HWND>::new();
                unsafe {
                    if EnumWindows(Some(collect), (&raw mut windows) as isize) == 0 {
                        return None;
                    }
                }
                let screens = screens::list();
                let mut live: Vec<_> = windows.into_iter().filter_map(|w| unsafe { identify(w, &screens) }).collect();
                if action == 112 {
                    if live.is_empty() {
                        return None;
                    }
                    count = live.len();
                    self.places.insert(name.into(), live.into_iter().map(|(_, place)| place).collect());
                } else {
                    count = 0;
                    for saved in self.places.get(name)? {
                        let Some(idx) = live
                            .iter()
                            .position(|(_, p)| p.app == saved.app && p.display == saved.display)
                            .or_else(|| live.iter().position(|(_, p)| p.app == saved.app))
                        else {
                            continue;
                        };
                        let Some(screen) = screens.iter().find(|s| id(s) == saved.display) else { continue };
                        let (w, _) = live.remove(idx);
                        let Some(work) = work_area(screen) else { continue };
                        let [l, t, r, b] = saved.area;
                        if !(0..100).contains(&l)
                            || !(0..100).contains(&t)
                            || !(l + 1..=100).contains(&r)
                            || !(t + 1..=100).contains(&b)
                        {
                            continue;
                        }
                        let [x, y, u, v] = zones::scale(work, saved.area);
                        if zones::ordinary(w)
                            && unsafe {
                                SetWindowPos(w, null_mut(), x, y, u - x, v - y, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
                            } != 0
                        {
                            count += 1;
                        }
                    }
                    return Some(count);
                }
            }
            _ => return None,
        }
        files::write(&files::file("zones.json"), self).ok()?;
        Some(count)
    }
}

struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    fn new() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}
unsafe extern "system" fn collect(w: HWND, data: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(w) != 0
            && IsIconic(w) == 0
            && IsZoomed(w) == 0
            && GetWindow(w, GW_OWNER).is_null()
            && GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME != 0
            && GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
        {
            (*(data as *mut Vec<HWND>)).push(w);
        }
    }
    1
}
use winapril::screen::Screen;
fn id(screen: &Screen) -> &str {
    screen.id.split('|').next().unwrap_or("")
}
fn work_area(screen: &Screen) -> Option<Box4> {
    unsafe {
        let m = MonitorFromPoint(POINT { x: screen.x, y: screen.y }, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
        if GetMonitorInfoW(m, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        (r.right > r.left && r.bottom > r.top).then_some([r.left, r.top, r.right, r.bottom])
    }
}
unsafe fn identify(w: HWND, screens: &[Screen]) -> Option<(HWND, Place)> {
    unsafe {
        if !zones::ordinary(w) || IsHungAppWindow(w) != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        use windows_sys::Win32::Graphics::Dwm::*;
        if DwmGetWindowAttribute(w, DWMWA_CLOAKED as _, (&raw mut cloaked).cast(), 4) < 0 || cloaked != 0 {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(w, &mut r) == 0 {
            return None;
        }
        let name = sys::window_display(w);
        let screen = screens.iter().find(|s| s.name == name)?;
        if r.left <= screen.x
            && r.top <= screen.y
            && r.right >= screen.x.saturating_add(screen.mode.w as i32)
            && r.bottom >= screen.y.saturating_add(screen.mode.h as i32)
        {
            return None;
        }
        let work = work_area(screen)?;
        let [x, y, u, v] = work;
        let norm = |a: i32, b: i32, c: i32| ((i64::from(a) - i64::from(b)) * 100 / i64::from(c - b)).clamp(0, 100) as i32;
        let area = [norm(r.left, x, u), norm(r.top, y, v), norm(r.right, x, u), norm(r.bottom, y, v)];
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, sys::window_pid(w));
        if p.is_null() {
            return None;
        }
        let mut buf = [0u16; 2048];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 {
            return None;
        }
        let app = String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
        if app.ends_with("\\applicationframehost.exe") {
            return None;
        }
        Some((w, Place { app, display: id(screen).into(), area }))
    }
}
