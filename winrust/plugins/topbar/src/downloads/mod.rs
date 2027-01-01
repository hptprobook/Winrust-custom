//! WinApril's downloads on the taskbar: a pill among the widgets and the popup over it. The bar only reads
//! `%LOCALAPPDATA%\WinApril\Downloads\bar.txt` and posts to the WinApril host, which owns the transfers.
//! Only a bar the host started shows them; without the pill the host's tray icon still does.
use super::*;
use std::io::Read;

mod popup;
mod state;
pub(crate) use popup::toggle as toggle_popup;
use state::{Job, State};

/// The widest pill: its room does not change with the numbers.
pub(crate) const WIDEST: &str = "↓ 100% · 999.0M";

fn host() -> HWND {
    unsafe { FindWindowW(wide("WinAprilHost").as_ptr(), null()) }
}

fn current() -> Option<Job> {
    std::env::var_os("WINAPRIL_MANAGED")?;
    if host().is_null() {
        return None; // the host is gone: its file would only be the last state
    }
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WinApril\Downloads\bar.txt");
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(1024).read_to_string(&mut text).ok()?;
    state::parse(&text)
}

fn state_text(s: State) -> &'static str {
    match s {
        State::Running => t!("Загрузка", "Downloading", vi: "Đang tải"),
        State::Paused => t!("Пауза", "Paused", vi: "Tạm dừng"),
        State::Queued => t!("В очереди", "Queued", vi: "Đang chờ"),
    }
}

pub(crate) fn pill() -> Option<String> {
    let job = current()?;
    Some(match job.state {
        State::Running => state::running_pill(&job),
        other => format!("↓ {}", state_text(other)),
    })
}

/// How far, how much and how fast, for the tooltip and the popup.
fn details(job: &Job) -> String {
    if job.state != State::Running {
        return state_text(job.state).into();
    }
    let amount = match state::percent(job) {
        Some(p) => format!("{p}%  ·  {} / {}", state::size(job.bytes), state::size(job.total)),
        None => state::size(job.bytes),
    };
    format!("{amount}  ·  {}/s", state::size(job.speed))
}

pub(crate) fn tip() -> String {
    current().map_or_else(String::new, |job| format!("{}  ·  {}", job.name, details(&job)))
}
