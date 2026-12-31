//! What has to run, and when to give up restarting it.

use crate::settings::{Background, Settings, Taskbar};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    pub bar: bool,
    pub desktop_icons: bool,
    pub image: Option<String>,
    /// Arguments of `frame-tools`, when a live background has to play.
    pub engine: Option<Vec<String>>,
}

/// `suspended`: a power rule stops live backgrounds for now.
pub fn plan(s: &Settings, engine_config: &str, suspended: bool) -> Plan {
    let winapril = s.taskbar == Taskbar::WinApril;
    let (image, engine) = match &s.windows_background {
        Background::Keep => (None, None),
        Background::Image(p) => (Some(p.clone()), None),
        Background::Live(_) if s.paused || suspended => (None, None),
        Background::Live(p) => {
            let mut a: Vec<String> = ["run-wallpaper", p, "--no-tray", "--all-displays", "--fps"].map(String::from).into();
            a.push(s.fps.to_string());
            if s.volume == 0 {
                a.push("--mute".into());
            } else {
                a.extend(["--unmute".into(), "--volume".into(), s.volume.to_string()]);
            }
            a.extend(["--config".into(), engine_config.into()]);
            if !s.pause_fullscreen {
                a.push("--no-pause".into());
            }
            (None, Some(a))
        }
    };
    Plan { bar: winapril, desktop_icons: winapril && s.desktop_icons, image, engine }
}

/// The video to play behind the WinRust panels and whether it holds its picture. Web pages and scene
/// folders need a browser engine and cannot be painted there. `busy`: something covers the screen.
pub fn panel_video(s: &Settings, suspended: bool, busy: bool) -> Option<(&str, bool)> {
    let Background::Live(path) = &s.winapril_background else { return None };
    let lower = path.to_lowercase();
    if s.taskbar != Taskbar::WinApril || [".html", ".htm", ".json"].iter().any(|end| lower.ends_with(end)) {
        return None;
    }
    Some((path, s.winapril_paused || suspended || (busy && s.pause_fullscreen)))
}

/// What to do with the wallpaper engine, given the desktop window it has to draw in.
#[derive(PartialEq, Eq, Debug)]
pub enum Gate {
    /// WinApril's desktop is starting: an engine started now would draw under it.
    Wait,
    Run,
    /// The desktop window changed (icons switched on or off, or it came back): start again in it.
    Restart,
}

#[derive(Default)]
pub struct EngineGate {
    /// The desktop window the engine was started for; 0 = Explorer's.
    target: isize,
    waiting_since: Option<Instant>,
}

impl EngineGate {
    /// After this long without its window, the wallpaper starts on Explorer's desktop.
    pub const PATIENCE: Duration = Duration::from_secs(15);

    /// `starting`: the icon desktop's process runs. `window`: its window, 0 while there is none.
    pub fn step(&mut self, starting: bool, window: isize, now: Instant) -> Gate {
        if starting && window == 0 {
            if now.saturating_duration_since(*self.waiting_since.get_or_insert(now)) < Self::PATIENCE {
                return Gate::Wait;
            }
        } else {
            self.waiting_since = None;
        }
        if std::mem::replace(&mut self.target, window) == window { Gate::Run } else { Gate::Restart }
    }
}

/// At most `LIMIT` restarts inside `WINDOW`; then the part stays off until the user restarts it.
#[derive(Default)]
pub struct Restarts {
    recent: Vec<Instant>,
}

impl Restarts {
    pub const LIMIT: usize = 3;
    pub const WINDOW: Duration = Duration::from_secs(120);

    pub fn allow(&mut self, now: Instant) -> bool {
        self.recent.retain(|t| now.saturating_duration_since(*t) < Self::WINDOW);
        if self.recent.len() >= Self::LIMIT {
            return false;
        }
        self.recent.push(now);
        true
    }

    pub fn reset(&mut self) {
        self.recent.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_taskbar_mode_starts_no_shell_part() {
        let s = Settings { desktop_icons: true, ..Settings::default() };
        let p = plan(&s, "c.json", false);
        assert!(!p.bar && !p.desktop_icons && p.engine.is_none() && p.image.is_none());
    }

    #[test]
    fn a_live_background_starts_the_engine_unless_paused() {
        let mut s = Settings { windows_background: Background::Live("a b.mp4".into()), ..Settings::default() };
        let args = plan(&s, "c.json", false).engine.unwrap();
        assert!(plan(&s, "c.json", true).engine.is_none());
        s.taskbar = Taskbar::WinApril;
        assert_eq!(plan(&s, "c.json", false).engine.unwrap(), args, "the taskbar choice never changes the desktop background");
        assert_eq!(args[..2], ["run-wallpaper".to_string(), "a b.mp4".to_string()]);
        assert!(args.contains(&"--mute".to_string()) && args.ends_with(&["--config".into(), "c.json".into()]));
        s.paused = true;
        assert!(plan(&s, "c.json", false).engine.is_none());
    }

    #[test]
    fn the_panel_video_needs_the_winapril_taskbar_and_holds_when_told() {
        let mut s = Settings { winapril_background: Background::Live("w.MP4".into()), ..Settings::default() };
        assert_eq!(panel_video(&s, false, false), None);
        s.taskbar = Taskbar::WinApril;
        assert_eq!(panel_video(&s, false, false), Some(("w.MP4", false)));
        assert_eq!(panel_video(&s, true, false), Some(("w.MP4", true)));
        assert_eq!(panel_video(&s, false, true), Some(("w.MP4", true)));
        s.pause_fullscreen = false;
        assert_eq!(panel_video(&s, false, true), Some(("w.MP4", false)));
        assert!(plan(&s, "c.json", false).engine.is_none(), "it never reaches the Windows desktop");
        s.winapril_background = Background::Live("page.html".into());
        assert_eq!(panel_video(&s, false, false), None);
    }

    #[test]
    fn the_engine_waits_for_the_icon_desktop_and_follows_it() {
        let mut gate = EngineGate::default();
        let t = Instant::now();
        assert_eq!(gate.step(false, 0, t), Gate::Run, "Explorer's desktop");
        assert_eq!(gate.step(true, 0, t), Gate::Wait);
        assert_eq!(gate.step(true, 0, t + Duration::from_secs(14)), Gate::Wait);
        assert_eq!(gate.step(true, 7, t + Duration::from_secs(14)), Gate::Restart);
        assert_eq!(gate.step(true, 7, t + Duration::from_secs(15)), Gate::Run);
        assert_eq!(gate.step(true, 9, t + Duration::from_secs(16)), Gate::Restart, "the desktop came back");
        assert_eq!(gate.step(false, 0, t + Duration::from_secs(17)), Gate::Restart, "icons off");
        assert_eq!(gate.step(true, 0, t + Duration::from_secs(20)), Gate::Wait);
        assert_eq!(gate.step(true, 0, t + Duration::from_secs(20) + EngineGate::PATIENCE), Gate::Run, "it never came");
    }

    #[test]
    fn restarts_stop_after_three_and_come_back_later() {
        let mut r = Restarts::default();
        let t = Instant::now();
        assert!((0..3).all(|_| r.allow(t)));
        assert!(!r.allow(t));
        assert!(r.allow(t + Restarts::WINDOW));
    }
}
