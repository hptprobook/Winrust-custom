//! The theme WinApril's host writes to %ProgramData%\WinRust\winapril-theme.txt: finished colours, so every
//! part of the suite shows the same look. Only a program the host started (`WINAPRIL_MANAGED`) follows it.
use super::{Pal, Style, cache::Cached, rgb};
use std::{
    any::Any,
    cell::RefCell,
    sync::{Mutex, OnceLock},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WinApril {
    pub light: bool,
    pub bg: u32,
    pub card: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub text: u32,
    pub dim: u32,
    /// How opaque the background of the bar is, percent.
    pub alpha: u8,
    /// The same for Start and the flyouts.
    pub start: u8,
    /// Displays with an opacity of their own.
    pub see: &'static [(&'static str, u8)],
    pub see_start: &'static [(&'static str, u8)],
    /// A picture under the panels' wash.
    pub backdrop: Option<&'static str>,
    /// Displays that show something else, by device interface path in lower case.
    pub own: &'static [(&'static str, Own)],
}

/// What one display's panels have behind them instead of the shared background.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Own {
    Nothing,
    Image(&'static str),
    /// A video of its own: the frame memory with this number.
    Frames(u32),
}

impl WinApril {
    /// The picture and the video frames behind a panel on the display `screen`. 0 is the shared video.
    pub fn behind(&self, screen: &str) -> (Option<&'static str>, Option<u32>) {
        match self.own.iter().find(|(key, _)| *key == screen).map(|(_, own)| *own) {
            None => (self.backdrop, Some(0)),
            Some(Own::Nothing) => (None, None),
            Some(Own::Image(path)) => (Some(path), None),
            Some(Own::Frames(index)) => (None, Some(index)),
        }
    }
}

impl WinApril {
    /// How opaque the bar on the display `screen` is.
    pub fn alpha_on(&self, screen: &str) -> u8 {
        self.see.iter().find(|(key, _)| *key == screen).map_or(self.alpha, |(_, alpha)| *alpha)
    }
    /// How opaque Start and the flyouts on the display `screen` are.
    pub fn start_on(&self, screen: &str) -> u8 {
        self.see_start.iter().find(|(key, _)| *key == screen).map_or(self.start, |(_, alpha)| *alpha)
    }
    pub fn pal(&self) -> Pal {
        Pal { bg: self.bg, line: self.line, hover: self.hover, active: self.active, accent: self.accent, text: self.text, dim: self.dim }
    }
    /// The built-in style whose geometry and light/dark behaviour the theme borrows.
    pub fn style(&self) -> Style {
        if self.light { Style::Win11Light } else { Style::Normal }
    }
}

/// None unless every colour is there: a half written or foreign file leaves the shared style alone.
pub fn parse(text: &str) -> Option<WinApril> {
    let value = |key: &str| {
        text.lines().find_map(|l| l.trim().split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()))
    };
    let color = |key: &str| {
        let v = u32::from_str_radix(value(key)?, 16).ok().filter(|&v| v <= 0xFF_FFFF)?;
        Some(rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    };
    let percent = |v: &str| v.parse::<u8>().ok().map(|v| v.min(100));
    // a file from a host without separate surfaces has `alpha` and `alpha.<display>` only
    let shared = percent(value("alpha")?)?;
    Some(WinApril {
        light: value("mode")? == "light",
        bg: color("bg")?,
        card: color("card")?,
        line: color("line")?,
        hover: color("hover")?,
        active: color("active")?,
        accent: color("accent")?,
        on_accent: color("on_accent")?,
        text: color("text")?,
        dim: color("dim")?,
        alpha: value("alpha.taskbar").and_then(percent).unwrap_or(shared),
        start: value("alpha.start").and_then(percent).unwrap_or(shared),
        backdrop: value("backdrop").filter(|p| !p.is_empty()).map(intern),
        own: intern_list(text.lines().filter_map(own_line).collect()),
        see: intern_list(see_lines(text, "taskbar.")),
        see_start: intern_list(see_lines(text, "start.")),
    })
}

/// `on.<display>=none`, `=image|<path>` or `=frames|<number>`; anything else is skipped.
fn own_line(line: &str) -> Option<(&'static str, Own)> {
    let (key, value) = line.trim().strip_prefix("on.")?.split_once('=')?;
    let own = match value.split_once('|') {
        None if value == "none" => Own::Nothing,
        Some(("image", path)) if !path.is_empty() => Own::Image(intern(path)),
        Some(("frames", number)) => Own::Frames(number.parse().ok().filter(|&n| n < 16)?),
        _ => return None,
    };
    Some((intern(&key.to_lowercase()), own))
}

/// `alpha.<surface><display>=<percent>`, then the older `alpha.<display>=<percent>`; the first line of a display counts.
fn see_lines(text: &str, surface: &'static str) -> Vec<(&'static str, u8)> {
    let entries = |wanted: &'static str| {
        text.lines().filter_map(move |line| {
            let (key, value) = line.trim().strip_prefix("alpha.")?.split_once('=')?;
            let key = if wanted.is_empty() {
                // the surfaces' own lines are not displays
                (!matches!(key, "taskbar" | "start") && !key.starts_with("taskbar.") && !key.starts_with("start.")).then_some(key)?
            } else {
                key.strip_prefix(wanted)?
            };
            Some((key, value.parse::<u8>().ok()?.min(100)))
        })
    };
    entries(surface).chain(entries("")).map(|(key, value)| (intern(&key.to_lowercase()), value)).collect()
}

/// One leaked copy per distinct list, so `WinApril` stays `Copy`.
fn intern_list<T: PartialEq + Send + Sync + 'static>(list: Vec<T>) -> &'static [T] {
    static SEEN: Mutex<Vec<Box<dyn Any + Send>>> = Mutex::new(Vec::new());
    if list.is_empty() {
        return &[];
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = seen.iter().filter_map(|b| b.downcast_ref::<&'static [T]>()).find(|s| **s == list.as_slice()) {
        return found;
    }
    let kept: &'static [T] = Box::leak(list.into_boxed_slice());
    seen.push(Box::new(kept));
    kept
}

/// One leaked copy per picture the user tried, so `WinApril` stays `Copy`.
fn intern(path: &str) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = seen.iter().find(|p| **p == path) {
        return p;
    }
    let p: &'static str = Box::leak(path.into());
    seen.push(p);
    p
}

static FILE: Cached<Option<WinApril>> = Cached::new("winapril-theme.txt", None);

fn managed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WINAPRIL_MANAGED").is_some())
}

pub fn current() -> Option<WinApril> {
    if !managed() {
        return None;
    }
    FILE.get(|t| t.and_then(parse))
}

thread_local! {
    /// The display of the window this thread is painting; empty when all displays look alike.
    static SCREEN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Call when painting of `hwnd` starts, so that the backdrop is that of the display it is on.
pub fn on_window(hwnd: HWND) {
    let screen = match current() {
        Some(theme) if !theme.own.is_empty() || !theme.see.is_empty() || !theme.see_start.is_empty() => screen_of(hwnd),
        _ => String::new(),
    };
    SCREEN.set(screen);
}

/// The bar's opacity for the window last named to `on_window`.
pub fn opacity() -> Option<u8> {
    current().map(|theme| SCREEN.with_borrow(|screen| theme.alpha_on(screen)))
}

/// The opacity of Start and the flyouts for the window last named to `on_window`.
pub fn start_opacity() -> Option<u8> {
    current().map(|theme| SCREEN.with_borrow(|screen| theme.start_on(screen)))
}

/// The picture and video frames for the window last named to `on_window`.
pub fn behind() -> (Option<&'static str>, Option<u32>) {
    current().map_or((None, None), |theme| SCREEN.with_borrow(|screen| theme.behind(screen)))
}

/// The device interface path of the display under a window, as WinApril's host names it.
fn screen_of(hwnd: HWND) -> String {
    const INTERFACE_NAME: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME
    unsafe {
        let mut monitor: MONITORINFOEXW = std::mem::zeroed();
        monitor.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut device: DISPLAY_DEVICEW = std::mem::zeroed();
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), (&raw mut monitor).cast()) == 0
            || EnumDisplayDevicesW(monitor.szDevice.as_ptr(), 0, &mut device, INTERFACE_NAME) == 0
        {
            return String::new();
        }
        let length = device.DeviceID.iter().position(|&c| c == 0).unwrap_or(device.DeviceID.len());
        String::from_utf16_lossy(&device.DeviceID[..length]).to_lowercase()
    }
}

pub(super) fn invalidate() {
    FILE.invalidate();
}

/// `pal()` hands out a reference: one leaked palette per distinct theme the user tried.
pub(super) fn pal_of(d: WinApril) -> &'static Pal {
    static SEEN: Mutex<Vec<(WinApril, &'static Pal)>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = seen.iter().find(|e| e.0 == d) {
        return e.1;
    }
    let p: &'static Pal = Box::leak(Box::new(d.pal()));
    seen.push((d, p));
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "mode=light\nbg=E1D7FF\ncard=EFEAFF\nline=C0B8DD\nhover=D5CBF0\nactive=CBBEF0\n\
                        accent=5936B6\non_accent=FFFFFF\ntext=221C39\ndim=353044\nalpha=93\n";

    #[test]
    fn a_full_file_is_read_with_colorref_byte_order() {
        let d = parse(TEXT).unwrap();
        assert!(d.light);
        assert_eq!(d.accent, rgb(0x59, 0x36, 0xB6));
        assert_eq!(d.style(), Style::Win11Light);
        assert_eq!(d.alpha, 93);
        assert_eq!(d.backdrop, None);
        assert_eq!(parse(&format!("{TEXT}backdrop=C:\\a b.png\n")).unwrap().backdrop, Some("C:\\a b.png"));
        assert_eq!(parse(&format!("{TEXT}backdrop=\n")).unwrap().backdrop, None);
    }

    #[test]
    fn each_display_gets_its_own_line_and_the_rest_the_shared_picture() {
        let d = parse(&format!("{TEXT}backdrop=C:\\s.png\non.\\\\?\\A=none\non.b=image|C:\\b.png\non.c=frames|2\non.d=junk\n")).unwrap();
        assert_eq!(d.behind(""), (Some("C:\\s.png"), Some(0)));
        assert_eq!(d.behind("\\\\?\\a"), (None, None));
        assert_eq!(d.behind("b"), (Some("C:\\b.png"), None));
        assert_eq!(d.behind("c"), (None, Some(2)));
        assert_eq!(d.behind("d"), d.behind(""));
    }

    #[test]
    fn each_display_can_be_see_through_differently() {
        let d = parse(&format!("{TEXT}alpha.\\\\?\\A=60\nalpha.b=5\nalpha.c=junk\n")).unwrap();
        assert_eq!(d.alpha, 93);
        assert_eq!((d.alpha_on("\\\\?\\a"), d.alpha_on("b"), d.alpha_on("c"), d.alpha_on("")), (60, 5, 93, 93));
        assert_eq!(d.start_on("b"), 5);
    }

    #[test]
    fn the_bar_and_the_flyouts_have_their_own_opacity() {
        let d = parse(&format!("{TEXT}alpha.taskbar=0\nalpha.start=50\nalpha.taskbar.A=100\nalpha.start.b=0\n")).unwrap();
        assert_eq!((d.alpha, d.start), (0, 50));
        assert_eq!((d.alpha_on("a"), d.alpha_on("b"), d.alpha_on("start")), (100, 0, 0));
        assert_eq!((d.start_on("a"), d.start_on("b"), d.start_on("")), (50, 0, 50));
        let d = parse(TEXT).unwrap();
        assert_eq!((d.alpha, d.start), (93, 93));
    }

    #[test]
    fn a_broken_file_changes_nothing() {
        assert!(parse("").is_none());
        assert!(parse(&TEXT.replace("accent=5936B6", "accent=purple")).is_none());
        assert!(parse(&TEXT.replace("dim=353044\n", "")).is_none());
    }
}
