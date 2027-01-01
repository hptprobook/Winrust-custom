//! The five colour themes. A widget keeps the number of an accent, the theme gives it its colour.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Tokyo,
    Catppuccin,
    Dracula,
    Nord,
    Gruvbox,
}

#[derive(Debug)]
pub struct Palette {
    /// Behind things inside a card: tracks of bars, empty pictures, dark text on an accent.
    pub bg: u32,
    pub card: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub accents: [u32; 6],
}

const TOKYO: Palette = Palette { bg: 0x16161e, card: 0x1f2335, line: 0x3b4261, text: 0xc0caf5, muted: 0x9099c0, accents: [0x7aa2f7, 0x7dcfff, 0xbb9af7, 0x9ece6a, 0xff9e64, 0xf7768e] };
const CATPPUCCIN: Palette = Palette { bg: 0x11111b, card: 0x1e1e2e, line: 0x45475a, text: 0xcdd6f4, muted: 0xa6adc8, accents: [0xcba6f7, 0x89b4fa, 0x94e2d5, 0xa6e3a1, 0xfab387, 0xf38ba8] };
const DRACULA: Palette = Palette { bg: 0x21222c, card: 0x282a36, line: 0x44475a, text: 0xf8f8f2, muted: 0xa5abc9, accents: [0xbd93f9, 0x8be9fd, 0xff79c6, 0x50fa7b, 0xffb86c, 0xff5555] };
const NORD: Palette = Palette { bg: 0x2e3440, card: 0x3b4252, line: 0x4c566a, text: 0xeceff4, muted: 0xb8c2d6, accents: [0x88c0d0, 0x81a1c1, 0xb48ead, 0xa3be8c, 0xebcb8b, 0xd08770] };
const GRUVBOX: Palette = Palette { bg: 0x1d2021, card: 0x282828, line: 0x504945, text: 0xebdbb2, muted: 0xbdae93, accents: [0xfabd2f, 0x83a598, 0x8ec07c, 0xb8bb26, 0xfe8019, 0xfb4934] };

impl Theme {
    pub const ALL: [Theme; 5] = [Theme::Tokyo, Theme::Catppuccin, Theme::Dracula, Theme::Nord, Theme::Gruvbox];

    pub fn name(self) -> &'static str {
        match self {
            Theme::Tokyo => "Tokyo Night",
            Theme::Catppuccin => "Catppuccin",
            Theme::Dracula => "Dracula",
            Theme::Nord => "Nord",
            Theme::Gruvbox => "Gruvbox",
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Theme::Tokyo => &TOKYO,
            Theme::Catppuccin => &CATPPUCCIN,
            Theme::Dracula => &DRACULA,
            Theme::Nord => &NORD,
            Theme::Gruvbox => &GRUVBOX,
        }
    }
}
