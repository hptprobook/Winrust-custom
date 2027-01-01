//! What the widgets show. The Windows side reads it; a widget without its value says so.

use super::super::{App, Pomodoro, clock::Stopwatch, fps::Stats};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Level {
    pub name: String,
    /// Percent.
    pub volume: u8,
    pub muted: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds; `duration` 0 when the player does not say.
    pub position: u32,
    pub duration: u32,
    pub art: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FpsState {
    /// No game in front.
    #[default]
    Idle,
    /// Windows does not let this user measure.
    Denied,
    /// The right was given and counts from the next sign in.
    SignOut,
    Failed,
    Running(Stats),
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Fps {
    pub state: FpsState,
    pub game: String,
    /// One value a second, oldest first.
    pub history: Vec<u32>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Data {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// 0 is Sunday.
    pub weekday: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
    /// Seconds since 1970 in UTC.
    pub utc: i64,
    pub cpu: Option<u8>,
    pub gpu: Option<u8>,
    /// Used and total bytes.
    pub ram: Option<(u64, u64)>,
    /// Percent once a second, oldest first.
    pub cpu_history: Vec<u8>,
    pub ram_history: Vec<u8>,
    /// Bytes a second received and sent.
    pub network: Option<(u64, u64)>,
    pub network_history: Vec<(u64, u64)>,
    /// Name, used and total bytes.
    pub disks: Vec<(String, u64, u64)>,
    /// Name and share of the processors in tenths of a percent.
    pub processes: Vec<(String, u32)>,
    /// Seconds since Windows started.
    pub uptime: u64,
    pub windows: String,
    pub ip: String,
    /// The display Canvas is on: width, height, refresh rate.
    pub screen: (u32, u32, u32),
    /// Name, percent, charging.
    pub batteries: Vec<(String, Option<u8>, bool)>,
    pub levels: Vec<Level>,
    /// `None` without a microphone.
    pub mic_muted: Option<bool>,
    pub media: Option<Media>,
    /// How loud the sound was, in percent, newest last.
    pub wave: Vec<u8>,
    pub fps: Fps,
    pub todos: Vec<(bool, String)>,
    pub notes: Vec<String>,
    /// The newest texts of the clipboard history; `None` while the history is off.
    pub clips: Option<Vec<String>>,
    /// Text of the countdown file.
    pub countdown: String,
    pub stopwatch: u64,
    pub stopwatch_running: bool,
    /// A folder for the photo frame was chosen, and the picture of it to show.
    pub photos: bool,
    pub photo: Option<PathBuf>,
    pub wallpaper_paused: bool,
    /// Bytes and items in the recycle bin.
    pub recycle: Option<(u64, u64)>,
    /// Name and percent of the running downloads.
    pub downloads: Vec<(String, u8)>,
    /// Bytes a second.
    pub speed: u64,
    pub pomodoro_left: u32,
    pub pomodoro_running: bool,
    pub apps: Vec<App>,
    /// The first line of each file a number widget reads, by definition id.
    pub numbers: Vec<(u32, String)>,
}

impl Data {
    /// The timer fields for the clock `now`.
    pub fn timer(&mut self, pomodoro: &Pomodoro, stopwatch: &Stopwatch, now: u64) {
        self.pomodoro_left = pomodoro.left(now);
        self.pomodoro_running = pomodoro.running(now);
        self.stopwatch = stopwatch.seconds(now);
        self.stopwatch_running = stopwatch.running();
    }
}
