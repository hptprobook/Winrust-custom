//! The theme WinApril's host writes to %ProgramData%\WinRust\winapril-theme.txt: finished colours, so every
//! part of the suite shows the same look. Only a program the host started (`WINAPRIL_MANAGED`) follows it.
use super::{Pal, Style, cache::Cached, rgb};
use std::sync::{Mutex, OnceLock};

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
    /// How opaque the bar and the panels are, percent.
    pub alpha: u8,
    /// A picture under the panels' wash.
    pub backdrop: Option<&'static str>,
}

impl WinApril {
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
        alpha: value("alpha")?.parse::<u8>().ok()?.clamp(40, 100),
        backdrop: value("backdrop").filter(|p| !p.is_empty()).map(intern),
    })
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
    fn a_broken_file_changes_nothing() {
        assert!(parse("").is_none());
        assert!(parse(&TEXT.replace("accent=5936B6", "accent=purple")).is_none());
        assert!(parse(&TEXT.replace("dim=353044\n", "")).is_none());
    }
}
