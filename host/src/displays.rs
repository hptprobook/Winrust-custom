//! Which background every display shows. A display is known by its device path, so a choice follows it
//! through reconnects and renumbering. A display without its own choice follows the shared one in
//! `settings.ini`, which is all an older version wrote.

use crate::{
    screen::Screen,
    settings::{Background, Settings, Taskbar},
    theme::{Glass, Surface},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FILE: &str = "wallpapers-displays.json";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    Each,
    /// The same pictures on every display.
    Sync,
    /// One Windows picture or video over the whole desktop.
    Span,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Windows,
    WinApril,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub windows: Background,
    pub winapril: Background,
    pub volume: u8,
    /// `None`, also for these two: the value in `settings.ini`, which is all an older version wrote.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transparency: Option<Glass>,
    /// Hold the video while a game covers this display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause: Option<bool>,
}

/// A connected display.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Monitor {
    /// Device path in lower case.
    pub key: String,
    /// `\\.\DISPLAYn`, what the wallpaper engine takes.
    pub device: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

/// The connected displays in the order Windows numbers them.
pub fn monitors(screens: &[Screen]) -> Vec<Monitor> {
    let mut list: Vec<Monitor> = screens
        .iter()
        .map(|s| Monitor {
            key: s.id.split('|').next().unwrap_or_default().to_lowercase(),
            device: s.name.clone(),
            x: s.x,
            y: s.y,
            width: s.mode.w,
            height: s.mode.h,
            hz: (s.mode.n as u64 + s.mode.d as u64 / 2).checked_div(s.mode.d as u64).unwrap_or(0) as u32,
        })
        .collect();
    let number = |d: &str| d.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().unwrap_or(u32::MAX);
    list.sort_by_key(|m| (number(&m.device), m.device.clone()));
    list
}

/// Web pages and scene folders need a browser engine and cannot be painted behind the panels.
pub fn panel_playable(path: &str) -> bool {
    let lower = path.to_lowercase();
    ![".html", ".htm", ".json"].iter().any(|end| lower.ends_with(end))
}

/// What Windows' own wallpaper has to be.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Desktop {
    /// The user's own.
    #[default]
    Keep,
    All(String),
    Span(String),
    /// Device path and picture; the displays not named keep the user's own.
    Each(Vec<(String, String)>),
}

/// One wallpaper engine process.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Engine {
    /// The display it draws on; empty for all of them.
    pub key: String,
    pub args: Vec<String>,
}

/// One video drawn behind WinRust panels.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Stream {
    /// Index of the shared memory it is written to; 0 is the one every panel without its own reads.
    pub index: usize,
    pub path: String,
    pub paused: bool,
}

/// What a display's panels show instead of the shared background.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Panel {
    None,
    Image(String),
    Frames(usize),
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Panels {
    pub streams: Vec<Stream>,
    pub own: Vec<(String, Panel)>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Displays {
    pub layout: Layout,
    pub entries: BTreeMap<String, Choice>,
}

fn shared(s: &Settings) -> Choice {
    Choice { windows: s.windows_background.clone(), winapril: s.winapril_background.clone(), volume: s.volume, transparency: None, pause: None }
}

impl Displays {
    /// `None`: the file is damaged and must be set aside before anything is saved over it.
    pub fn parse(text: Option<&str>) -> Option<Displays> {
        text.map_or(Some(Displays::default()), |t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
    }

    pub fn effective(&self, s: &Settings, key: &str) -> Choice {
        match self.entries.get(key) {
            Some(own) if self.layout == Layout::Each => own.clone(),
            _ => shared(s),
        }
    }

    /// Gives every connected display its own entry, so that changing one never changes another.
    fn pin(&mut self, s: &Settings, monitors: &[Monitor]) {
        for m in monitors {
            self.entries.entry(m.key.clone()).or_insert_with(|| shared(s));
        }
    }

    /// Sets `target` on the display `key`, or on all of them when the layout shares one choice.
    pub fn assign(&mut self, s: &mut Settings, monitors: &[Monitor], key: &str, target: Target, bg: Background) {
        if self.layout == Layout::Each && monitors.iter().any(|m| m.key == key) {
            self.pin(s, monitors);
            let own = self.entries.get_mut(key).expect("pinned above");
            match target {
                Target::Windows => own.windows = bg,
                Target::WinApril => own.winapril = bg,
            }
        } else {
            match target {
                Target::Windows => s.windows_background = bg,
                Target::WinApril => s.winapril_background = bg,
            }
        }
    }

    /// The choice of `key` to write to; `None` when the value is the shared one.
    fn own(&mut self, s: &Settings, monitors: &[Monitor], key: &str) -> Option<&mut Choice> {
        if self.layout != Layout::Each || !monitors.iter().any(|m| m.key == key) {
            return None;
        }
        self.pin(s, monitors);
        self.entries.get_mut(key)
    }

    pub fn set_volume(&mut self, s: &mut Settings, monitors: &[Monitor], key: &str, volume: u8) {
        match self.own(s, monitors, key) {
            Some(own) => own.volume = volume,
            None => s.volume = volume,
        }
    }

    pub fn set_transparency(&mut self, s: &mut Settings, monitors: &[Monitor], key: &str, surface: Surface, value: u8) {
        match self.own(s, monitors, key) {
            Some(own) => own.transparency.get_or_insert(s.transparency).set(surface, value),
            None => s.transparency.set(surface, value),
        }
    }

    /// Gives every display, also the unplugged ones, what `key` has.
    pub fn transparency_to_all(&mut self, s: &mut Settings, key: &str) {
        s.transparency = self.transparency(s, key);
        self.entries.values_mut().for_each(|c| c.transparency = None);
    }

    pub fn set_pause(&mut self, s: &mut Settings, monitors: &[Monitor], key: &str, on: bool) {
        match self.own(s, monitors, key) {
            Some(own) => own.pause = Some(on),
            None => s.pause_fullscreen = on,
        }
    }

    /// The Performance page's switch: every display, also the unplugged ones.
    pub fn set_pause_all(&mut self, s: &mut Settings, on: bool) {
        s.pause_fullscreen = on;
        self.entries.values_mut().for_each(|c| c.pause = None);
    }

    pub fn transparency(&self, s: &Settings, key: &str) -> Glass {
        self.effective(s, key).transparency.unwrap_or(s.transparency)
    }

    pub fn pauses(&self, s: &Settings, key: &str) -> bool {
        self.effective(s, key).pause.unwrap_or(s.pause_fullscreen)
    }

    /// The displays that are not as see-through as the shared value says.
    pub fn see_through(&self, s: &Settings, monitors: &[Monitor]) -> Vec<(String, Glass)> {
        monitors.iter().map(|m| (m.key.clone(), self.transparency(s, &m.key))).filter(|(_, t)| *t != s.transparency).collect()
    }

    /// Going from per display to a shared layout spreads the selected display's choice; the per-display
    /// choices stay for the way back.
    pub fn set_layout(&mut self, s: &mut Settings, layout: Layout, selected: &str) {
        if self.layout == Layout::Each && layout != Layout::Each {
            // what a display inherited stays its own, whatever the shared value becomes now
            for own in self.entries.values_mut() {
                own.transparency.get_or_insert(s.transparency);
                own.pause.get_or_insert(s.pause_fullscreen);
            }
            if let Some(own) = self.entries.get(selected).cloned() {
                (s.windows_background, s.winapril_background, s.volume) = (own.windows, own.winapril, own.volume);
                s.transparency = own.transparency.unwrap_or(s.transparency);
                s.pause_fullscreen = own.pause.unwrap_or(s.pause_fullscreen);
            }
        }
        self.layout = layout;
    }

    /// The user wants Windows' own wallpaper back on every display.
    pub fn clear_windows(&mut self, s: &mut Settings) {
        s.windows_background = Background::Keep;
        self.entries.values_mut().for_each(|c| c.windows = Background::Keep);
    }

    pub fn desktop(&self, s: &Settings, monitors: &[Monitor]) -> Desktop {
        let image = |bg: Background| match bg {
            Background::Image(p) => Some(p),
            _ => None,
        };
        let all = image(s.windows_background.clone());
        match self.layout {
            Layout::Span => all.map_or(Desktop::Keep, Desktop::Span),
            Layout::Each if !monitors.is_empty() => {
                let own: Vec<_> = monitors
                    .iter()
                    .filter_map(|m| Some((m.key.clone(), image(self.effective(s, &m.key).windows)?)))
                    .collect();
                match own.first() {
                    None => Desktop::Keep,
                    Some((_, first)) if own.len() == monitors.len() && own.iter().all(|(_, p)| p == first) => Desktop::All(first.clone()),
                    Some(_) => Desktop::Each(own),
                }
            }
            _ => all.map_or(Desktop::Keep, Desktop::All),
        }
    }

    /// `suspended`: a power rule stops live backgrounds for now.
    pub fn engines(&self, s: &Settings, monitors: &[Monitor], config: &str, suspended: bool) -> Vec<Engine> {
        if s.paused || suspended {
            return Vec::new();
        }
        let args = |path: &str, volume: u8, pause: bool, place: &[&str]| {
            let mut a: Vec<String> = vec!["run-wallpaper".into(), path.into(), "--no-tray".into()];
            a.extend(place.iter().map(|p| p.to_string()));
            a.extend(["--fps".into(), s.fps.to_string()]);
            if volume == 0 {
                a.push("--mute".into());
            } else {
                a.extend(["--unmute".into(), "--volume".into(), volume.to_string()]);
            }
            a.extend(["--config".into(), config.into()]);
            if !pause {
                a.push("--no-pause".into());
            }
            a
        };
        let everywhere = |place: &[&str]| match &s.windows_background {
            Background::Live(p) => vec![Engine { key: String::new(), args: args(p, s.volume, s.pause_fullscreen, place) }],
            _ => Vec::new(),
        };
        // one decoder for several displays would only pause when all of them are covered
        let each_display = ["--all-displays", "--no-single-decode"];
        match self.layout {
            // one picture: a game on any display holds all of it
            Layout::Span => everywhere(&["--span", "--pause-mode", "all"]),
            Layout::Each if !monitors.is_empty() => {
                let live: Vec<(&Monitor, String, u8, bool)> = monitors
                    .iter()
                    .filter_map(|m| {
                        let c = self.effective(s, &m.key);
                        match c.windows {
                            Background::Live(p) => Some((m, p, c.volume, self.pauses(s, &m.key))),
                            _ => None,
                        }
                    })
                    .collect();
                if let Some((_, path, volume, pause)) = live.first()
                    && live.len() == monitors.len()
                    && live.iter().all(|(_, p, v, h)| p == path && v == volume && h == pause)
                {
                    return vec![Engine { key: String::new(), args: args(path, *volume, *pause, &each_display) }];
                }
                live.iter()
                    .enumerate()
                    .map(|(i, (m, path, volume, pause))| {
                        // the same video twice would be heard as an echo: only the loudest copy sounds
                        let louder = live.iter().enumerate().any(|(j, (_, p, v, _))| p == path && (v > volume || (v == volume && j < i)));
                        let volume = if louder { 0 } else { *volume };
                        Engine { key: m.key.clone(), args: args(path, volume, *pause, &["--monitor", &m.device]) }
                    })
                    .collect()
            }
            _ => everywhere(&each_display),
        }
    }

    /// The backgrounds behind the WinRust panels. `busy`: the display a full-screen program covers,
    /// empty when it is not known which.
    pub fn panels(&self, s: &Settings, monitors: &[Monitor], suspended: bool, busy: Option<&str>) -> Panels {
        let mut panels = Panels::default();
        if s.taskbar != Taskbar::WinApril {
            return panels;
        }
        let video = |bg: &Background| match bg {
            Background::Live(p) if panel_playable(p) => Some(p.clone()),
            _ => None,
        };
        let choices: Vec<(&str, Background, bool)> =
            monitors.iter().map(|m| (m.key.as_str(), self.effective(s, &m.key).winapril, self.pauses(s, &m.key))).collect();
        let users = |path: &str| choices.iter().filter(|(_, bg, _)| video(bg).as_deref() == Some(path)).collect::<Vec<_>>();
        // separate displays showing one video each get their own, so that only the covered one holds
        let apart = |path: &str| self.layout == Layout::Each && users(path).len() > 1 && users(path).iter().any(|u| u.2);
        let held = |covered: bool, pause: bool| s.winapril_paused || suspended || (pause && covered);
        let paused = |path: &str, shared_too: bool| {
            let users = users(path);
            let pause = if users.is_empty() { s.pause_fullscreen } else { users.iter().any(|u| u.2) };
            let covered = busy.is_some_and(|b| {
                // unknown display, or no display to tell apart: any full-screen program holds it
                b.is_empty() || (users.is_empty() && shared_too) || users.iter().all(|u| u.0 == b)
            });
            held(covered, pause)
        };
        let shared_video = video(&s.winapril_background);
        if let Some(path) = &shared_video {
            panels.streams.push(Stream { index: 0, path: path.clone(), paused: paused(path, true) });
        }
        let mut shared_taken = false;
        for (key, bg, pause) in &choices {
            let separate = video(bg).filter(|p| apart(p));
            let covered = busy.is_some_and(|b| b.is_empty() || b == *key);
            if *bg == s.winapril_background {
                match &separate {
                    None => continue,
                    // the first display keeps the shared memory
                    Some(_) if !shared_taken => {
                        panels.streams[0].paused = held(covered, *pause);
                        shared_taken = true;
                        continue;
                    }
                    Some(_) => {}
                }
            }
            let own = match bg {
                Background::Image(p) => Panel::Image(p.clone()),
                _ => match video(bg) {
                    Some(path) => {
                        let found = panels.streams.iter().find(|x| x.path == path && separate.is_none()).map(|x| x.index);
                        let index = found.unwrap_or_else(|| {
                            let index = panels.streams.iter().map(|x| x.index).max().unwrap_or(0) + 1;
                            let paused = if separate.is_some() { held(covered, *pause) } else { paused(&path, false) };
                            panels.streams.push(Stream { index, path: path.clone(), paused });
                            index
                        });
                        Panel::Frames(index)
                    }
                    None => Panel::None,
                },
            };
            panels.own.push((key.to_string(), own));
        }
        panels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Mode;

    fn screen(n: u32, id: &str, hz: u32) -> Screen {
        Screen {
            id: format!("{id}|0:1:{n}"),
            name: format!(r"\\.\DISPLAY{n}"),
            x: 0,
            y: 0,
            rotation: 1,
            mode: Mode { w: 1920, h: 1080, n: hz * 1000 - 40, d: 1000 },
        }
    }
    fn two() -> Vec<Monitor> {
        monitors(&[screen(2, r"\\?\DISPLAY#B", 60), screen(1, r"\\?\DISPLAY#A", 240)])
    }
    fn live(p: &str) -> Background {
        Background::Live(p.into())
    }
    fn image(p: &str) -> Background {
        Background::Image(p.into())
    }

    #[test]
    fn displays_are_known_by_their_path_and_listed_by_number() {
        let m = two();
        assert_eq!((m[0].key.as_str(), m[0].hz), (r"\\?\display#a", 240));
        assert_eq!(m[1].device, r"\\.\DISPLAY2");
        // the same screen after a reconnect with another number, adapter and letter case
        let again = monitors(&[screen(5, r"\\?\display#b", 60)]);
        assert_eq!(again[0].key, m[1].key);
    }

    #[test]
    fn an_old_setup_looks_the_same_on_every_display() {
        let d = Displays::parse(None).unwrap();
        let s = Settings { windows_background: image("a.png"), ..Settings::default() };
        assert_eq!(d.desktop(&s, &two()), Desktop::All("a.png".into()));
        let s = Settings { windows_background: live("v.mp4"), ..Settings::default() };
        let engines = d.engines(&s, &two(), "c.json", false);
        assert_eq!(engines.len(), 1);
        assert!(engines[0].args.contains(&"--all-displays".to_string()));
        assert!(Displays::parse(Some("{broken")).is_none());
    }

    #[test]
    fn choosing_for_one_display_leaves_the_others_and_survives_saving() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { windows_background: image("old.png"), ..Settings::default() };
        d.assign(&mut s, &m, &m[1].key, Target::Windows, image("new.png"));
        d.assign(&mut s, &m, &m[0].key, Target::Windows, live("v.mp4"));
        assert_eq!(d.effective(&s, &m[1].key).windows, image("new.png"));
        assert_eq!(s.windows_background, image("old.png"), "the shared choice stays for unknown displays");
        assert_eq!(d.desktop(&s, &m), Desktop::Each(vec![(m[1].key.clone(), "new.png".into())]));
        let engines = d.engines(&s, &m, "c.json", false);
        assert_eq!(engines.len(), 1);
        assert_eq!(engines[0].key, m[0].key);
        assert!(engines[0].args.windows(2).any(|w| w == ["--monitor", r"\\.\DISPLAY1"]));
        let back = Displays::parse(Some(&serde_json::to_string(&d).unwrap())).unwrap();
        assert_eq!(back, d);
        // display 2 unplugged: its choice stays
        assert_eq!(back.desktop(&s, &m[1..]), Desktop::All("new.png".into()));
        assert_eq!(back.effective(&s, &m[0].key).windows, live("v.mp4"));
    }

    #[test]
    fn sync_and_span_share_one_choice_and_keep_the_per_display_ones() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings::default();
        d.assign(&mut s, &m, &m[0].key, Target::Windows, live("v.mp4"));
        d.set_volume(&mut s, &m, &m[0].key, 40);
        d.set_layout(&mut s, Layout::Span, &m[0].key);
        assert_eq!((s.windows_background.clone(), s.volume), (live("v.mp4"), 40));
        let engines = d.engines(&s, &m, "c.json", false);
        assert!(engines.len() == 1 && engines[0].args.contains(&"--span".to_string()));
        d.assign(&mut s, &m, &m[1].key, Target::Windows, image("wide.png"));
        assert_eq!(d.desktop(&s, &m), Desktop::Span("wide.png".into()));
        d.set_layout(&mut s, Layout::Sync, &m[1].key);
        assert_eq!(d.desktop(&s, &m), Desktop::All("wide.png".into()));
        d.set_layout(&mut s, Layout::Each, &m[1].key);
        assert_eq!(d.effective(&s, &m[0].key).windows, live("v.mp4"));
        d.clear_windows(&mut s);
        assert!(d.desktop(&s, &m) == Desktop::Keep && d.engines(&s, &m, "c.json", false).is_empty());
    }

    #[test]
    fn two_videos_get_two_engines_and_one_video_is_heard_once() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { windows_background: live("a.mp4"), volume: 30, ..Settings::default() };
        d.assign(&mut s, &m, &m[1].key, Target::Windows, live("b.mp4"));
        let engines = d.engines(&s, &m, "c.json", false);
        assert_eq!(engines.iter().filter(|e| e.args.contains(&"--unmute".to_string())).count(), 2);
        d.assign(&mut s, &m, &m[1].key, Target::Windows, live("a.mp4"));
        d.set_volume(&mut s, &m, &m[1].key, 50);
        let engines = d.engines(&s, &m, "c.json", false);
        assert!(engines.len() == 2 && engines[0].args.contains(&"--mute".to_string()), "the quieter copy");
        assert!(d.engines(&s, &m, "c.json", true).is_empty());
    }

    #[test]
    fn panels_get_their_own_streams_and_only_the_covered_one_holds() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { winapril_background: live("a.mp4"), taskbar: Taskbar::WinApril, ..Settings::default() };
        assert_eq!(d.panels(&s, &m, false, None).streams.len(), 2);
        assert!(d.panels(&s, &m, false, Some("")).streams.iter().all(|x| x.paused));
        d.assign(&mut s, &m, &m[1].key, Target::WinApril, live("b.mp4"));
        let p = d.panels(&s, &m, false, Some(&m[1].key));
        assert_eq!(p.own, vec![(m[1].key.clone(), Panel::Frames(1))]);
        assert_eq!(p.streams.iter().map(|x| x.paused).collect::<Vec<_>>(), [false, true]);
        d.assign(&mut s, &m, &m[1].key, Target::WinApril, image("p.png"));
        assert_eq!(d.panels(&s, &m, false, None).own, vec![(m[1].key.clone(), Panel::Image("p.png".into()))]);
        s.taskbar = Taskbar::Windows;
        assert_eq!(d.panels(&s, &m, false, None), Panels::default());
    }

    #[test]
    fn one_display_gives_its_transparency_to_all_and_old_files_still_read() {
        let m = monitors(&[]);
        let old = Displays::parse(Some(r#"{"entries":{"a":{"transparency":25}}}"#)).unwrap();
        assert_eq!(old.entries["a"].transparency, Some(Glass::all(25)));
        let mut s = Settings::default();
        let mut d = old;
        assert!(m.is_empty());
        d.transparency_to_all(&mut s, "a");
        assert_eq!((s.transparency, d.entries["a"].transparency), (Glass::all(25), None));
    }

    #[test]
    fn transparency_pause_and_volume_belong_to_one_display() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { windows_background: live("a.mp4"), transparency: Glass::all(12), volume: 20, ..Settings::default() };
        // a file written before these choices existed: the old shared values apply
        let old = Displays::parse(Some(r#"{"layout":"Each","entries":{"\\\\?\\display#a":{"volume":20}}}"#)).unwrap();
        assert_eq!((old.transparency(&s, &m[0].key).taskbar, old.pauses(&s, &m[0].key)), (12, true));
        d.set_transparency(&mut s, &m, &m[1].key, Surface::Taskbar, 30);
        d.set_pause(&mut s, &m, &m[1].key, false);
        d.set_volume(&mut s, &m, &m[1].key, 60);
        assert_eq!((d.transparency(&s, &m[0].key).taskbar, d.pauses(&s, &m[0].key), d.effective(&s, &m[0].key).volume), (12, true, 20));
        assert_eq!((s.transparency.taskbar, s.pause_fullscreen, s.volume), (12, true, 20));
        assert_eq!(d.see_through(&s, &m), vec![(m[1].key.clone(), Glass { taskbar: 30, start: 12, panel: 12 })]);
        // saved, and found again after a reconnect under another number
        let back = Displays::parse(Some(&serde_json::to_string(&d).unwrap())).unwrap();
        let again = monitors(&[screen(7, r"\\?\display#b", 60)]);
        assert_eq!((back.transparency(&s, &again[0].key).taskbar, back.pauses(&s, &again[0].key)), (30, false));
    }

    #[test]
    fn a_shared_layout_takes_the_selected_displays_values_and_each_gets_its_own_back() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { windows_background: live("a.mp4"), transparency: Glass::all(12), ..Settings::default() };
        d.set_transparency(&mut s, &m, &m[1].key, Surface::Taskbar, 30);
        d.set_pause(&mut s, &m, &m[1].key, false);
        d.set_layout(&mut s, Layout::Span, &m[1].key);
        assert_eq!((s.transparency.taskbar, s.pause_fullscreen), (30, false));
        assert!(d.see_through(&s, &m).is_empty());
        d.set_transparency(&mut s, &m, &m[0].key, Surface::Taskbar, 5);
        assert_eq!(d.transparency(&s, &m[1].key).taskbar, 5);
        d.set_layout(&mut s, Layout::Each, &m[1].key);
        assert_eq!((d.transparency(&s, &m[0].key).taskbar, d.pauses(&s, &m[0].key)), (12, true));
        assert_eq!((d.transparency(&s, &m[1].key).taskbar, d.pauses(&s, &m[1].key)), (30, false));
        d.set_pause_all(&mut s, true);
        assert!(m.iter().all(|m| d.pauses(&s, &m.key)));
    }

    #[test]
    fn only_the_display_that_pauses_gets_a_pausing_engine() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { windows_background: live("a.mp4"), volume: 30, ..Settings::default() };
        let has = |e: &Engine, a: &str| e.args.iter().any(|x| x == a);
        let one = d.engines(&s, &m, "c.json", false);
        assert!(one.len() == 1 && has(&one[0], "--no-single-decode") && !has(&one[0], "--no-pause"));
        d.set_pause(&mut s, &m, &m[1].key, false);
        let two = d.engines(&s, &m, "c.json", false);
        assert_eq!(two.iter().map(|e| has(e, "--no-pause")).collect::<Vec<_>>(), [false, true]);
        d.set_volume(&mut s, &m, &m[1].key, 80);
        let two = d.engines(&s, &m, "c.json", false);
        assert_eq!(two.iter().map(|e| has(e, "--mute")).collect::<Vec<_>>(), [true, false], "the louder copy sounds");
        d.set_layout(&mut s, Layout::Span, &m[0].key);
        let span = d.engines(&s, &m, "c.json", false);
        assert!(span[0].args.windows(2).any(|w| w == ["--pause-mode", "all"]) && !has(&span[0], "--no-pause"));
    }

    #[test]
    fn one_panel_video_on_two_displays_holds_only_the_covered_one() {
        let (mut d, m) = (Displays::default(), two());
        let mut s = Settings { winapril_background: live("a.mp4"), taskbar: Taskbar::WinApril, ..Settings::default() };
        let held = |p: &Panels| p.streams.iter().map(|x| x.paused).collect::<Vec<_>>();
        let p = d.panels(&s, &m, false, Some(&m[1].key));
        assert_eq!(p.own, vec![(m[1].key.clone(), Panel::Frames(1))]);
        assert_eq!(held(&p), [false, true]);
        assert_eq!(held(&d.panels(&s, &m, false, Some(&m[0].key))), [true, false]);
        d.set_pause(&mut s, &m, &m[1].key, false);
        assert_eq!(held(&d.panels(&s, &m, false, Some(&m[1].key))), [false, false]);
        d.set_pause(&mut s, &m, &m[0].key, false);
        assert_eq!(d.panels(&s, &m, false, Some("")).streams.len(), 1, "nothing pauses, so one decoder");
        d.set_layout(&mut s, Layout::Sync, &m[0].key);
        assert_eq!(d.panels(&s, &m, false, None).streams.len(), 1);
    }
}
