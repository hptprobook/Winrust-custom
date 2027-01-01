//! WinApril: the one entry point. It owns the tray, the settings, the global shortcuts and
//! the processes of the WinRust shell, the frame-rust wallpaper engine and Flameshot.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    {
        let args: Vec<_> = std::env::args().skip(1).collect();
        match args.first().map(String::as_str) {
            Some(rid_core::worker::SWITCH) => std::process::exit(rid_core::worker::serve(&args[1..])),
            Some("--apps") => win::apps::open(&args[1..]),
            Some(win::ALLOW_FPS) => std::process::exit(win::allow_fps(&args[1..])),
            _ => win::run(),
        }
    }
    #[cfg(not(windows))]
    eprintln!("WinApril runs on Windows only.");
}
