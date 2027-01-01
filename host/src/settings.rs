//! `%APPDATA%\WinApril\settings.ini`: one `key=value` per line, shared by the whole suite.

use crate::{
    clipboard::rules::DEFAULT_EXCLUDED,
    capture::{MAX_THICKNESS, Pen, Toolbar, parse_color},
    text::Lang,
    theme::{Accent, Glass, Mode, Surface},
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
    pub mic_key: String,
    /// The Windows desktop, with either taskbar. A theme change never touches it.
    pub windows_background: Background,
    /// Behind the WinApril (WinRust) panels only.
    pub winapril_background: Background,
    pub winapril_paused: bool,
    pub accent: Accent,
    pub mode: Mode,
    /// Percent of the surfaces that is see-through.
    pub transparency: Glass,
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
    /// Wireless devices whose battery is not to be shown or announced.
    pub battery_hidden: Vec<String>,
    /// Keep a clipboard history. Off until the user turns it on.
    pub clipboard: bool,
    pub clipboard_paused: bool,
    pub clipboard_key: String,
    /// Leave out texts that look like keys or passwords.
    pub clipboard_skip_secrets: bool,
    /// Offer to download a file link that has just been copied.
    pub download_clipboard: bool,
    /// Programs whose copies are never kept, as `name.exe`.
    pub clipboard_excluded: Vec<String>,
    /// WinRust's pinned texts have been taken over.
    pub clipboard_imported: bool,
    /// Widgets on a display other than the primary one. Off until the user turns it on.
    pub canvas: bool,
    /// Device path of the display chosen for it; empty = the first one that is not primary.
    pub canvas_display: String,
    /// The tray clicks have been explained.
    pub tray_hint_shown: bool,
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
            panel_key: "Ctrl+Shift+D".into(),
            mic_key: "none".into(),
            windows_background: Background::Keep,
            winapril_background: Background::Keep,
            winapril_paused: false,
            accent: Accent::Purple,
            mode: Mode::System,
            transparency: Glass::default(),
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
            battery_hidden: Vec::new(),
            clipboard: false,
            clipboard_paused: false,
            clipboard_key: "Alt+Shift+V".into(),
            clipboard_skip_secrets: true,
            download_clipboard: false,
            clipboard_excluded: DEFAULT_EXCLUDED.map(Into::into).to_vec(),
            clipboard_imported: false,
            canvas: false,
            canvas_display: String::new(),
            tray_hint_shown: false,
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
                "mic_key" => s.mic_key = v.into(),
                "panel_key" => s.panel_key = v.into(),
                "winapril_paused" | "dragon_paused" => s.winapril_paused = flag(s.winapril_paused),
                "accent" => s.accent = Accent::parse(v),
                "mode" => s.mode = Mode::parse(v),
                // 0.2 had one value for everything
                "transparency" => s.transparency = v.parse().map_or(s.transparency, Glass::all),
                "transparency_taskbar" | "transparency_start" | "transparency_panel" => {
                    let surface = match k.trim() {
                        "transparency_taskbar" => Surface::Taskbar,
                        "transparency_start" => Surface::Start,
                        _ => Surface::Panel,
                    };
                    if let Ok(value) = v.parse() {
                        s.transparency.set(surface, value);
                    }
                }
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
                "battery_hidden" => s.battery_hidden = v.split('|').filter(|n| !n.is_empty()).map(Into::into).collect(),
                "clipboard" => s.clipboard = flag(s.clipboard),
                "clipboard_paused" => s.clipboard_paused = flag(s.clipboard_paused),
                "clipboard_key" => s.clipboard_key = v.into(),
                "download_clipboard" => s.download_clipboard = flag(s.download_clipboard),
                "canvas" => s.canvas = flag(s.canvas),
                "canvas_display" => s.canvas_display = v.into(),
                "tray_hint_shown" => s.tray_hint_shown = flag(s.tray_hint_shown),
                "clipboard_skip_secrets" => s.clipboard_skip_secrets = flag(s.clipboard_skip_secrets),
                // an empty value is an emptied list, not the default one
                "clipboard_excluded" => s.clipboard_excluded = v.split('|').filter(|n| !n.is_empty()).map(Into::into).collect(),
                "clipboard_imported" => s.clipboard_imported = flag(s.clipboard_imported),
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
            "# WinApril\naccent={}\nmode={}\ntransparency_taskbar={}\ntransparency_start={}\ntransparency_panel={}\npause_fullscreen={}\npause_battery={}\n\
             pause_saver={}\npause_key={}\npanel_key={}\nmic_key={}\nwinapril_paused={}\nlanguage={}\ntaskbar={}\ndesktop_icons={}\nautostart={}\n\
             # Keys: PrintScreen, Ctrl+Shift+A, F9 ... or none\ncapture_key={}\nscreen_key={}\n\
             # keep, image|<path> or live|<path>\nwindows_background={}\nwinapril_background={}\n\
             volume={}\nfps={}\npaused={}\n\
             # Screenshots: tool order (-name hides it), pen, save folder\ntoolbar={}\npen_color=#{:06X}\npen_thickness={}\nsave_folder={}\n\
             # Updates\nskipped_version={}\n\
             # Wireless devices not shown, names separated by |\nbattery_hidden={}\n\
             # Clipboard history\nclipboard={}\nclipboard_paused={}\nclipboard_key={}\nclipboard_skip_secrets={}\n\
             clipboard_excluded={}\nclipboard_imported={}\n\
             # Downloads\ndownload_clipboard={}\n\
             # Canvas\ncanvas={}\ncanvas_display={}\ntray_hint_shown={}\n",
            self.accent.code(),
            self.mode.code(),
            self.transparency.taskbar,
            self.transparency.start,
            self.transparency.panel,
            self.pause_fullscreen,
            self.pause_battery,
            self.pause_saver,
            self.pause_key,
            self.panel_key,
            self.mic_key,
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
            self.battery_hidden.join("|"),
            self.clipboard,
            self.clipboard_paused,
            self.clipboard_key,
            self.clipboard_skip_secrets,
            self.clipboard_excluded.join("|"),
            self.clipboard_imported,
            self.download_clipboard,
            self.canvas,
            self.canvas_display,
            self.tray_hint_shown,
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
    fn the_clipboard_is_off_until_chosen_and_its_choices_are_kept() {
        let s = Settings::parse("");
        assert!(!s.clipboard && !s.clipboard_paused && s.clipboard_skip_secrets && !s.download_clipboard);
        assert_eq!((s.clipboard_key.as_str(), s.clipboard_excluded.len()), ("Alt+Shift+V", 4));
        let s = Settings { clipboard: true, clipboard_paused: true, clipboard_excluded: Vec::new(), ..Settings::default() };
        assert_eq!(Settings::parse(&s.text()), s);
    }

    #[test]
    fn hidden_devices_are_kept() {
        let s = Settings { battery_hidden: vec!["MX Master 3S".into(), "L30 Pro".into()], ..Default::default() };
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
        let s = Settings { accent: Accent::Teal, mode: Mode::Light, transparency: Glass { taskbar: 25, start: 40, panel: 0 }, pause_battery: true, ..Settings::default() };
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse("transparency=120\n").transparency, Glass::all(100));
        assert_eq!(Settings::parse("transparency=25\ntransparency_start=60\n").transparency, Glass { taskbar: 25, start: 60, panel: 25 });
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
