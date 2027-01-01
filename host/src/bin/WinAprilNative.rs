//! The program Chrome and Edge start for one message at a time.
use std::time::Duration;
use winapril::downloads::{default_destination, native, root};

fn main() {
    if let (Some(origin), Ok(dir)) = (std::env::args().nth(1), root()) {
        let host = native::Host {
            destination: default_destination(),
            launch: &launch,
            wait: Duration::from_secs(8),
        };
        let _ = native::serve_with(
            &origin,
            &dir,
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            &host,
        );
    }
}

/// WinApril, in the background. The browser ends the host's process tree after the reply, so the
/// app is started outside the browser's job where that is allowed, and with none of its pipes.
#[cfg(windows)]
fn launch() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
        System::{
            Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
            Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW},
        },
    };
    let Ok(app) = std::env::current_exe().map(|p| p.with_file_name("WinApril.exe")) else {
        return;
    };
    for handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe { SetHandleInformation(GetStdHandle(handle), HANDLE_FLAG_INHERIT, 0) };
    }
    for flags in [CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW] {
        let started = Command::new(&app)
            .arg("--background")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn();
        if started.is_ok() {
            break;
        }
    }
}
#[cfg(not(windows))]
fn launch() {}
