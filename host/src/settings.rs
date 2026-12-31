//! `%APPDATA%\WinApril\settings.ini`: one `key=value` per line, shared by the whole suite.

use crate::{
    capture::{MAX_THICKNESS, Pen, Toolbar, parse_color},
    text::Lang,
    theme::{Accent, MAX_TRANSPARENCY, Mode},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Taskbar {
    /// Explorer's own taskbar; WinRust is not running.
    #[default]
    Windows,
    /// The WinRust taskbar and Start next to Explorer.
    WinApril,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Background {
    /// Leave the Windows background as it is.
    #[default]
    Keep,
    Image(String),
    /// Anything the frame-rust engine plays: video, web page, scene folder.
    Live(String),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    pub language: Lang,
    pub taskbar: Taskbar,
    pub desktop_icons: bool,
    pub autostart: bool,
    pub capture_key: String,
    pub screen_key: String,
    pub pause_key: String,
    pub panel_key: String,
    pub gaming_key: String,
    pub restore_key: String,
    /// The Windows desktop, with either taskbar. A theme change never touches it.
    pub windows_background: Background,
    /// Behind the WinApril (WinRust) panels only.
    pub winapril_background: Background,
    pub winapril_paused: bool,
    pub accent: Accent,
    pub mode: Mode,
    /// Percent of the surfaces that is see-through.
    pub transparency: u8,
    pub pause_fullscreen: bool,
    pub pause_battery: bool,
    pub pause_saver: bool,
    pub volume: u8,
    pub fps: u8,
    pub paused: bool,
    pub toolbar: Toolbar,
    pub pen_color: u32,
    pub pen_thickness: u8,
    /// Where screenshots are saved; empty = wherever the last one went.
    pub save_folder: String,
    /// The one version the user does not want to hear about.
    pub skipped_version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: Lang::Vi,
            taskbar: Taskbar::Windows,
            desktop_icons: false,
            autostart: false,
            capture_key: "PrintScreen".into(),
            screen_key: "Ctrl+PrintScreen".into(),
            pause_key: "Ctrl+Shift+P".into(),
            gaming_key: "none".into(),
            restore_key: "none".into(),
            panel_key: "Ctrl+Shift+D".into(),
            windows_background: Background::Keep,
            winapril_background: Background::Keep,
            winapril_paused: false,
            accent: Accent::Purple,
            mode: Mode::System,
            transparency: 7,
            pause_fullscreen: true,
            pause_battery: false,
            pause_saver: true,
            volume: 0,
            fps: 30,
            paused: false,
            toolbar: Toolbar::default(),
            pen_color: 0xFF0000,
            pen_thickness: 3,
            save_folder: String::new(),
            skipped_version: String::new(),
        }
    }
}

impl Background {
    fn parse(s: &str) -> Background {
        match s.split_once('|') {
            Some(("image", p)) if !p.is_empty() => Background::Image(p.into()),
            Some(("live", p)) if !p.is_empty() => Background::Live(p.into()),
            _ => Background::Keep,
        }
    }

    fn text(&self) -> String {
        match self {
            Background::Keep => "keep".into(),
            Background::Image(p) => format!("image|{p}"),
            Background::Live(p) => format!("live|{p}"),
        }
    }
}

impl Settings {
    /// Unknown keys and bad values keep the default, so a hand-edited file never stops the start.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let flag = |old| match v {
                "true" => true,
                "false" => false,
                _ => old,
            };
            match k {
                "language" => s.language = Lang::parse(v),
                "taskbar" => s.taskbar = if v == "winapril" || v == "dragon" { Taskbar::WinApril } else { Taskbar::Windows },
                "desktop_icons" => s.desktop_icons = flag(s.desktop_icons),
                "autostart" => s.autostart = flag(s.autostart),
                "capture_key" => s.capture_key = v.into(),
                "screen_key" => s.screen_key = v.into(),
                "pause_key" => s.pause_key = v.into(),
                "gaming_key" => s.gaming_key = v.into(),
                "restore_key" => s.restore_key = v.into(),
                "panel_key" => s.panel_key = v.into(),
                "winapril_paused" | "dragon_paused" => s.winapril_paused = flag(s.winapril_paused),
                "accent" => s.accent = Accent::parse(v),
                "mode" => s.mode = Mode::parse(v),
                "transparency" => s.transparency = v.parse().map_or(s.transparency, |n: u8| n.min(MAX_TRANSPARENCY)),
                "pause_fullscreen" => s.pause_fullscreen = flag(s.pause_fullscreen),
                "pause_battery" => s.pause_battery = flag(s.pause_battery),
                "pause_saver" => s.pause_saver = flag(s.pause_saver),
                "windows_background" => s.windows_background = Background::parse(v),
                "winapril_background" | "dragon_background" => s.winapril_background = Background::parse(v),
                "volume" => s.volume = v.parse().map_or(s.volume, |n: u8| n.min(100)),
                "fps" => s.fps = v.parse().map_or(s.fps, |n: u8| n.clamp(1, 240)),
                "paused" => s.paused = flag(s.paused),
                "toolbar" => s.toolbar = Toolbar::parse(v),
                "pen_color" => s.pen_color = parse_color(v).unwrap_or(s.pen_color),
                "pen_thickness" => s.pen_thickness = v.parse().map_or(s.pen_thickness, |n: u8| n.clamp(1, MAX_THICKNESS)),
                "save_folder" => s.save_folder = v.into(),
                "skipped_version" => s.skipped_version = v.into(),
                _ => {}
            }
        }
        s.adopt_old(text);
        s
    }

    /// Files from before the shared theme (no `accent`) kept one desktop wallpaper per taskbar, and
    /// with the WinApril taskbar `winapril_background` was what the Windows desktop showed. It stays there.
    fn adopt_old(&mut self, text: &str) {
        let themed = text.lines().any(|l| l.trim_start_matches('\u{feff}').trim_start().starts_with("accent="));
        if !themed && self.taskbar == Taskbar::WinApril {
            self.windows_background = self.winapril_background.clone();
        }
    }

    pub fn pen(&self) -> Pen {
        Pen { color: self.pen_color, thickness: self.pen_thickness }
    }

    pub fn text(&self) -> String {
        format!(
            "# WinApril\naccent={}\nmode={}\ntransparency={}\npause_fullscreen={}\npause_battery={}\n\
             pause_saver={}\npause_key={}\npanel_key={}\ngaming_key={}\nrestore_key={}\nwinapril_paused={}\nlanguage={}\ntaskbar={}\ndesktop_icons={}\nautostart={}\n\
             # Keys: PrintScreen, Ctrl+Shift+A, F9 ... or none\ncapture_key={}\nscreen_key={}\n\
             # keep, image|<path> or live|<path>\nwindows_background={}\nwinapril_background={}\n\
             volume={}\nfps={}\npaused={}\n\
             # Screenshots: tool order (-name hides it), pen, save folder\ntoolbar={}\npen_color=#{:06X}\npen_thickness={}\nsave_folder={}\n\
             # Updates\nskipped_version={}\n",
            self.accent.code(),
            self.mode.code(),
            self.transparency,
            self.pause_fullscreen,
            self.pause_battery,
            self.pause_saver,
            self.pause_key,
            self.panel_key,
            self.gaming_key,
            self.restore_key,
            self.winapril_paused,
            self.language.code(),
            if self.taskbar == Taskbar::WinApril { "winapril" } else { "windows" },
            self.desktop_icons,
            self.autostart,
            self.capture_key,
            self.screen_key,
            self.windows_background.text(),
            self.winapril_background.text(),
            self.volume,
            self.fps,
            self.paused,
            self.toolbar.text(),
            self.pen_color,
            self.pen_thickness,
            self.save_folder,
            self.skipped_version,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_vietnamese_print_screen_and_no_autostart() {
        let s = Settings::parse("");
        assert_eq!(s.language, Lang::Vi);
        assert_eq!(s.capture_key, "PrintScreen");
        assert!(!s.autostart);
        assert_eq!(s.taskbar, Taskbar::Windows);
    }

    #[test]
    fn settings_saved_under_the_old_name_are_kept() {
        let s = Settings::parse("accent=teal\ntaskbar=dragon\ndragon_background=live|D:\\a.mp4\ndragon_paused=true");
        assert_eq!(s.taskbar, Taskbar::WinApril);
        assert_eq!(s.winapril_background, Background::Live("D:\\a.mp4".into()));
        assert!(s.winapril_paused);
        assert_eq!(s.windows_background, Background::Keep);
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut s = Settings { language: Lang::En, taskbar: Taskbar::WinApril, volume: 40, ..Settings::default() };
        s.windows_background = Background::Image(r"C:\a = b|c.png".into());
        s.winapril_background = Background::Live(r"D:\wall.mp4".into());
        assert_eq!(Settings::parse(&s.text()), s);
    }

    #[test]
    fn capture_and_update_choices_are_kept() {
        let mut s = Settings { pen_color: 0x00B050, pen_thickness: 12, save_folder: r"D:\Ảnh chụp".into(), skipped_version: "0.3.0".into(), ..Settings::default() };
        s.toolbar.shift(3, true);
        s.toolbar.flip(0);
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse("pen_thickness=0\npen_color=red\n").pen(), Pen { color: 0xFF0000, thickness: 1 });
    }

    #[test]
    fn theme_choices_are_kept() {
        let s = Settings { accent: Accent::Teal, mode: Mode::Light, transparency: 25, pause_battery: true, ..Settings::default() };
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse("transparency=99\n").transparency, MAX_TRANSPARENCY);
    }

    #[test]
    fn an_old_file_keeps_the_desktop_it_showed() {
        let old = "taskbar=winapril\nwindows_background=image|a.png\nwinapril_background=live|b.mp4\n";
        let s = Settings::parse(old);
        assert_eq!(s.windows_background, Background::Live("b.mp4".into()));
        assert_eq!(s.winapril_background, s.windows_background);
        assert_eq!(Settings::parse(&s.text()), s, "written once in the new form");
        let s = Settings::parse("taskbar=winapril\nwindows_background=image|a.png\nwinapril_background=keep\n");
        assert_eq!(s.windows_background, Background::Keep);
        let s = Settings::parse("taskbar=windows\nwindows_background=image|a.png\nwinapril_background=live|b.mp4\n");
        assert_eq!(s.windows_background, Background::Image("a.png".into()));
    }

    #[test]
    fn bad_values_keep_the_defaults() {
        let s = Settings::parse("volume=900\nfps=abc\nautostart=yes\nwindows_background=live|\n");
        assert_eq!((s.volume, s.fps, s.autostart), (0, 30, false));
        assert_eq!(s.windows_background, Background::Keep);
    }
}
