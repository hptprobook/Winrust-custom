//! WinApril: the one entry point. It owns the tray, the settings, the global shortcuts and
//! the processes of the WinRust shell, the frame-rust wallpaper engine and Flameshot.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    win::run();
    #[cfg(not(windows))]
    eprintln!("WinApril runs on Windows only.");
}
