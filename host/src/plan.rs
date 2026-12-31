//! What has to run, and when to give up restarting it.

use crate::{
    displays::{Desktop, Displays, Engine, Monitor},
    settings::{Settings, Taskbar},
};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    pub bar: bool,
    pub desktop_icons: bool,
    /// Windows' own wallpaper.
    pub desktop: Desktop,
    /// The `frame-tools` processes, when live backgrounds have to play.
    pub engines: Vec<Engine>,
}

/// `suspended`: a power rule stops live backgrounds for now.
pub fn plan(s: &Settings, displays: &Displays, monitors: &[Monitor], engine_config: &str, suspended: bool) -> Plan {
    let winapril = s.taskbar == Taskbar::WinApril;
    Plan {
        bar: winapril,
        desktop_icons: winapril && s.desktop_icons,
        desktop: displays.desktop(s, monitors),
        engines: displays.engines(s, monitors, engine_config, suspended),
    }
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
    use crate::settings::Background;

    fn simple(s: &Settings, suspended: bool) -> Plan {
        plan(s, &Displays::default(), &[], "c.json", suspended)
    }

    #[test]
    fn the_windows_taskbar_mode_starts_no_shell_part() {
        let s = Settings { desktop_icons: true, ..Settings::default() };
        let p = simple(&s, false);
        assert!(!p.bar && !p.desktop_icons && p.engines.is_empty() && p.desktop == Desktop::Keep);
    }

    #[test]
    fn a_live_background_starts_the_engine_unless_paused() {
        let mut s = Settings { windows_background: Background::Live("a b.mp4".into()), ..Settings::default() };
        let engines = simple(&s, false).engines;
        let args = engines[0].args.clone();
        assert!(simple(&s, true).engines.is_empty());
        s.taskbar = Taskbar::WinApril;
        assert_eq!(simple(&s, false).engines, engines, "the taskbar choice never changes the desktop background");
        assert_eq!(args[..2], ["run-wallpaper".to_string(), "a b.mp4".to_string()]);
        assert!(args.contains(&"--mute".to_string()) && args.ends_with(&["--config".into(), "c.json".into()]));
        s.paused = true;
        assert!(simple(&s, false).engines.is_empty());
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
