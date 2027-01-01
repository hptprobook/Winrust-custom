//! The shared theme: the user's choices become finished colours, written to the one file every part reads
//! (%ProgramData%\WinRust\winapril-theme.txt: the WinRust shell, rust-explorer and Flameshot).

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent {
    #[default]
    Purple,
    Blue,
    Teal,
    Orange,
    Pink,
}

pub const ACCENTS: [Accent; 5] = [Accent::Purple, Accent::Blue, Accent::Teal, Accent::Orange, Accent::Pink];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    Light,
    Dark,
    /// Whatever Windows' app mode says.
    #[default]
    System,
}

/// How far a background may be made see-through, percent. Text and icons stay solid.
pub const MAX_TRANSPARENCY: u8 = 100;
pub const DEFAULT_TRANSPARENCY: u8 = 7;

/// The backgrounds that are made see-through on their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    Taskbar,
    /// Start and the flyouts of the bar.
    Start,
    /// The control panel and the tray popup.
    Panel,
}

pub const SURFACES: [Surface; 3] = [Surface::Taskbar, Surface::Start, Surface::Panel];

/// How see-through each of them is, percent.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(from = "Stored")]
pub struct Glass {
    pub taskbar: u8,
    pub start: u8,
    pub panel: u8,
}

/// One number for all three is what 0.2 wrote.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Stored {
    One(u8),
    Each { taskbar: u8, start: u8, panel: u8 },
}

impl From<Stored> for Glass {
    fn from(stored: Stored) -> Glass {
        match stored {
            Stored::One(all) => Glass::all(all),
            Stored::Each { taskbar, start, panel } => {
                let mut g = Glass::all(0);
                for (surface, value) in SURFACES.into_iter().zip([taskbar, start, panel]) {
                    g.set(surface, value);
                }
                g
            }
        }
    }
}

impl Default for Glass {
    fn default() -> Glass {
        Glass::all(DEFAULT_TRANSPARENCY)
    }
}

impl Glass {
    pub fn all(value: u8) -> Glass {
        let value = value.min(MAX_TRANSPARENCY);
        Glass { taskbar: value, start: value, panel: value }
    }
    pub fn get(self, surface: Surface) -> u8 {
        match surface {
            Surface::Taskbar => self.taskbar,
            Surface::Start => self.start,
            Surface::Panel => self.panel,
        }
    }
    pub fn set(&mut self, surface: Surface, value: u8) {
        let value = value.min(MAX_TRANSPARENCY);
        match surface {
            Surface::Taskbar => self.taskbar = value,
            Surface::Start => self.start = value,
            Surface::Panel => self.panel = value,
        }
    }
}

/// The opacity of a background, percent; battery saver keeps it solid.
pub fn opacity(transparency: u8, battery_saver: bool) -> u8 {
    if battery_saver { 100 } else { 100 - transparency.min(MAX_TRANSPARENCY) }
}

impl Accent {
    pub fn code(self) -> &'static str {
        ["purple", "blue", "teal", "orange", "pink"][self as usize]
    }
    pub fn parse(s: &str) -> Accent {
        ACCENTS.into_iter().find(|a| a.code() == s).unwrap_or_default()
    }
    /// Vietnamese and English name.
    pub fn name(self) -> (&'static str, &'static str) {
        [("Tím", "Purple"), ("Xanh dương", "Blue"), ("Xanh ngọc", "Teal"), ("Cam", "Orange"), ("Hồng", "Pink")][self as usize]
    }
    /// 0xRRGGBB: the accent on dark, on light, and the hue the dark surfaces are washed with.
    fn values(self) -> [u32; 3] {
        [
            [0xC1ADFF, 0x5936B6, 0x593B99],
            [0x94CBFF, 0x124FA4, 0x125CA7],
            [0x77E6D2, 0x006357, 0x006C62],
            [0xFFC083, 0x953900, 0xA44812],
            [0xFFADD8, 0x9E205E, 0x9D2865],
        ][self as usize]
    }
}

impl Mode {
    pub fn code(self) -> &'static str {
        ["light", "dark", "system"][self as usize]
    }
    pub fn parse(s: &str) -> Mode {
        match s {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => Mode::System,
        }
    }
    pub fn next(self) -> Mode {
        match self {
            Mode::Light => Mode::Dark,
            Mode::Dark => Mode::System,
            Mode::System => Mode::Light,
        }
    }
    pub fn light(self, system_light: bool) -> bool {
        match self {
            Mode::Light => true,
            Mode::Dark => false,
            Mode::System => system_light,
        }
    }
}

/// `a` moved toward `b` by `t`, both 0xRRGGBB.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t).round() as u32
    };
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// How much of the theme background lies over a wallpaper behind the panels, percent.
const WASH: u32 = 74;

/// Lays `bg` (0xRRGGBB) over BGRX pixels.
pub fn wash(pixels: &mut [u8], bg: u32) {
    let [r, g, b] = [16, 8, 0].map(|s| ((bg >> s) & 255) * WASH + 50);
    for p in pixels.as_chunks_mut::<4>().0 {
        for (value, over) in p.iter_mut().zip([b, g, r]) {
            *value = ((u32::from(*value) * (100 - WASH) + over) / 100) as u8;
        }
    }
}

/// Finished colours, 0xRRGGBB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Colors {
    pub light: bool,
    pub bg: u32,
    pub side: u32,
    pub card: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub text: u32,
    pub dim: u32,
    /// Opacity of surfaces, percent.
    pub alpha: u8,
    /// False in battery saver: no transparency, no transitions.
    pub effects: bool,
}

pub fn colors(accent: Accent, light: bool, transparency: u8, battery_saver: bool) -> Colors {
    let [dark_accent, light_accent, hue] = accent.values();
    let wash = if light { mix(0xFFFFFF, dark_accent, 0.48) } else { mix(0x100F20, hue, 0.54) };
    let accent = if light { light_accent } else { dark_accent };
    let (card, line, hover, side) = if light {
        (mix(wash, 0xFFFFFF, 0.53), mix(wash, 0x24143C, 0.19), mix(wash, 0xFFFFFF, 0.30), mix(wash, 0xFFFFFF, 0.20))
    } else {
        (mix(wash, 0xFFFFFF, 0.07), mix(wash, 0xFFFFFF, 0.19), mix(wash, 0xFFFFFF, 0.11), mix(wash, 0x000000, 0.14))
    };
    Colors {
        light,
        bg: wash,
        side,
        card,
        line,
        hover,
        active: mix(wash, accent, 0.18),
        accent,
        on_accent: if light { 0xFFFFFF } else { 0x151225 },
        text: if light { 0x221C39 } else { 0xF9F8FF },
        dim: if light { 0x353044 } else { 0xEBE9FA },
        alpha: opacity(transparency, battery_saver),
        effects: !battery_saver,
    }
}

/// The control panel itself: calm neutral surfaces, the accent only marks what is chosen or can be pressed.
pub fn panel(c: Colors) -> Colors {
    let (bg, side, card, line, hover, text, dim) = if c.light {
        (0xFFFFFF, 0xFAFAFD, 0xFAFAFD, 0xC3C2D0, 0xF0EFF6, 0x1D2030, 0x525B70)
    } else {
        (0x16161D, 0x1C1C25, 0x21212B, 0x474758, 0x2D2D3A, 0xF5F5FA, 0xB9BDCC)
    };
    Colors { bg, side, card, line, hover, text, dim, active: mix(bg, c.accent, 0.12), ..c }
}

impl Colors {
    /// The file the parts read. `backdrop`: a picture behind the WinRust panels, "" for none.
    pub fn file(&self, backdrop: &str) -> String {
        format!(
            "# written by WinApril\nmode={}\nbg={:06X}\ncard={:06X}\nline={:06X}\nhover={:06X}\nactive={:06X}\n\
             accent={:06X}\non_accent={:06X}\ntext={:06X}\ndim={:06X}\nalpha={}\nbackdrop={backdrop}\n",
            if self.light { "light" } else { "dark" },
            self.bg,
            self.card,
            self.line,
            self.hover,
            self.active,
            self.accent,
            self.on_accent,
            self.text,
            self.dim,
            self.alpha,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: u32, b: u32) -> f32 {
        let lum = |c: u32| {
            let ch = |s: u32| {
                let x = ((c >> s) & 255) as f32 / 255.0;
                if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
        };
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    fn the_wash_moves_pixels_towards_the_background() {
        let mut p = [0, 0, 0, 0, 255, 255, 255, 0];
        wash(&mut p, 0x102030);
        assert_eq!(p, [36, 24, 12, 0, 102, 90, 78, 0]);
    }

    #[test]
    fn every_accent_is_readable_in_both_modes() {
        for accent in ACCENTS {
            for light in [false, true] {
                let c = colors(accent, light, 0, false);
                for surface in [c.bg, c.side, c.card, c.hover, c.active] {
                    assert!(contrast(c.text, surface) >= 4.5, "{accent:?} {light} text on {surface:06X}");
                    assert!(contrast(c.dim, surface) >= 4.5, "{accent:?} {light} dim on {surface:06X}");
                }
                assert!(contrast(c.accent, c.bg) >= 3.0, "{accent:?} {light} accent");
                assert!(contrast(c.on_accent, c.accent) >= 4.5, "{accent:?} {light} button");
            }
        }
    }

    #[test]
    fn the_panel_is_readable_in_both_modes() {
        for accent in ACCENTS {
            for light in [false, true] {
                let c = panel(colors(accent, light, 0, false));
                for surface in [c.bg, c.side, c.card, c.hover, c.active] {
                    assert!(contrast(c.text, surface) >= 4.5 && contrast(c.dim, surface) >= 4.5, "{accent:?} {light}");
                    assert!(contrast(c.accent, surface) >= 3.0, "{accent:?} {light} accent on {surface:06X}");
                }
            }
        }
    }

    #[test]
    fn accents_recolour_the_surfaces_not_only_the_accent() {
        for light in [false, true] {
            let (a, b) = (colors(Accent::Purple, light, 0, false), colors(Accent::Orange, light, 0, false));
            assert!(a.bg != b.bg && a.card != b.card && a.line != b.line && a.side != b.side);
        }
    }

    #[test]
    fn battery_saver_removes_the_effects_and_system_mode_follows_windows() {
        assert_eq!((colors(Accent::Blue, false, 20, false).alpha, colors(Accent::Blue, false, 100, false).alpha), (80, 0));
        let saver = colors(Accent::Blue, false, 20, true);
        assert!(saver.alpha == 100 && !saver.effects);
        assert!(Mode::System.light(true) && !Mode::System.light(false) && !Mode::Dark.light(true));
    }
}
