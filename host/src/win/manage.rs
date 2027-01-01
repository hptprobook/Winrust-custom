//! "Manage apps" runs as a WinApril window of its own process: the app inventory stays unelevated, and closing
//! the panel does not cut an uninstall or a quarantine short.
use super::*;

pub fn apps(settings: &Settings, light: bool) {
    let started = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(["--apps", settings.language.code(), settings.accent.code(), if light { "light" } else { "dark" }])
            .spawn()
    });
    match started {
        // the new process, or the one already open, may come to the front
        Ok(child) => unsafe {
            AllowSetForegroundWindow(child.id());
        },
        Err(error) => unsafe {
            let text = format!("{}\n{error}", settings.language.pick("Không mở được Quản lý ứng dụng.", "Cannot open Manage apps."));
            MessageBoxW(null_mut(), wide(text).as_ptr(), wide("WinApril").as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
        },
    }
}

/// To the apps window: the host is ending, so go as soon as no job runs.
pub(super) const QUIT: u32 = WM_APP + 84;
/// To the apps window: `wparam` is 1 for light, `lparam` the accent's place in `ACCENTS`.
pub(super) const THEME: u32 = WM_APP + 85;

fn tell(message: u32, wparam: usize, lparam: isize) {
    let window = sys::find_window(super::apps::CLASS, None);
    if !window.is_null() {
        unsafe { PostMessageW(window, message, wparam, lparam) };
    }
}

pub fn quit() {
    tell(QUIT, 0, 0);
}

pub fn theme(accent: winapril::theme::Accent, light: bool) {
    let index = winapril::theme::ACCENTS.iter().position(|&a| a == accent).unwrap_or(0);
    tell(THEME, light as usize, index as isize);
}
