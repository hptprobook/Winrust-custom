//! WinApril: one authenticated uninstall per elevated process.
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::elevation::{self, User};
use crate::inventory::{self, App};
use crate::pipe::{self, Reader, Writer};
use crate::safety::{Roots, norm, within};
use crate::uninstall;
/// The command-line switch that starts a helper.
pub const SWITCH: &str = "--rid-worker";

/// A helper with nothing to do ends after this long.
const IDLE: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize)]
enum ToWorker {
    Hello { user: User },
    Uninstall { id: String, fingerprint: [u8; 32] },
}
#[derive(Serialize, Deserialize)]
enum FromWorker {
    Ready,
    Done(Result<uninstall::Outcome, String>),
}
fn fingerprint(app: &App) -> Result<[u8; 32], String> {
    use sha2::{Digest, Sha256};
    let identity = (
        &app.id,
        &app.name,
        &app.publisher,
        &app.version,
        &app.install_location,
        &app.uninstall_string,
        app.is_msi,
    );
    Ok(Sha256::digest(serde_json::to_vec(&identity).map_err(err)?).into())
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

/// Resolve a fresh registered command. Never execute command text from IPC.
fn verified(id: &str, expected: [u8; 32], machine: bool) -> Result<App, String> {
    let mut a = if id.starts_with("APPX:") && !machine {
        crate::policy::unique(inventory::list().apps.into_iter().filter(|a| a.id == id))
    } else {
        let (apps, _) = inventory::registry_apps();
        crate::policy::unique(apps.into_iter().filter(|a| a.id == id))
    }
    .ok_or("Missing or ambiguous application")?;
    inventory::complete(std::slice::from_mut(&mut a));
    if fingerprint(&a)? != expected
        || !matches!(
            a.category,
            inventory::Category::Apps | inventory::Category::Store
        )
        || a.broken
    {
        return Err("Application changed".into());
    }
    let route = crate::policy::route(&a.id).ok_or("Invalid identity")?;
    if route == crate::policy::Route::Package && !machine {
        return Ok(a);
    }
    if route
        != if machine {
            crate::policy::Route::Machine
        } else {
            crate::policy::Route::User
        }
    {
        return Err("Unsupported application scope".into());
    }
    let blocked = || "Unsafe or unsupported uninstall command".to_string();
    if a.is_msi {
        let code = a.id.splitn(3, ':').nth(2).ok_or_else(blocked)?;
        if !crate::policy::product(code) {
            return Err(blocked());
        }
        let mut buf = [0u16; 32768];
        let n = unsafe {
            windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf))
        } as usize;
        if n == 0 || n >= buf.len() {
            return Err(blocked());
        }
        a.uninstall_string = format!(
            "\"{}\\msiexec.exe\" /X{}",
            String::from_utf16_lossy(&buf[..n]),
            code
        );
    } else {
        let raw = a.uninstall_string.trim();
        let exe = crate::cmdline::exe_of(raw).ok_or_else(blocked)?;
        if raw.starts_with('"') && !raw[1..].contains('"') {
            return Err(blocked());
        }
        let path = Path::new(exe);
        let roots = Roots::for_acting_user();
        let base = norm(Path::new(&a.install_location)).ok_or_else(blocked)?;
        let resolved = norm(&crate::safety::resolve(path)).ok_or_else(blocked)?;
        if crate::policy::protected(&base)
            || !path.is_absolute()
            || !path.is_file()
            || !exe.to_ascii_lowercase().ends_with(".exe")
            || norm(path).as_ref() != Some(&resolved)
            || !within(&resolved, &base)
            || !if machine {
                roots
                    .program_files
                    .iter()
                    .any(|p| norm(p).is_some_and(|p| within(&base, &p) && base != p))
            } else {
                norm(&roots.local).is_some_and(|p| within(&base, &p) && base != p)
            }
        {
            return Err(blocked());
        }
        for parent in path.ancestors() {
            use std::os::windows::fs::MetadataExt;
            if std::fs::symlink_metadata(parent).map_or(true, |m| m.file_attributes() & 1024 != 0) {
                return Err(blocked());
            }
        }
        if machine && elevation::acting_for().is_none() {
            // Check the requesting token before asking for UAC. Opening an existing
            // handle never creates, truncates or writes anything. Fail closed on locks.
            use std::os::windows::fs::OpenOptionsExt;
            for p in path.ancestors().take_while(|p| p.parent().is_some()) {
                for access in [0x0001_0000, 0x0004_0000, 0x0008_0000, 0x2, 0x4, 0x40] {
                    if p == path && access == 0x40 {
                        continue;
                    }
                    let probe = std::fs::OpenOptions::new()
                        .read(true)
                        .access_mode(access)
                        .custom_flags(0x0200_0000 | 0x0020_0000)
                        .open(p);
                    if !matches!(probe,Err(ref e) if e.kind()==std::io::ErrorKind::PermissionDenied)
                    {
                        return Err(blocked());
                    }
                }
            }
        }
        let args = crate::cmdline::args_of(raw);
        if !crate::policy::interactive(args) {
            return Err(blocked());
        }
        a.uninstall_string = format!("\"{exe}\" {args}");
    }
    Ok(a)
}

/// Runs as the helper: joins the window's pipe and works until idle or the window goes. Returns the exit code.
pub fn serve(args: &[String]) -> i32 {
    match serve_inner(args) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn serve_inner(args: &[String]) -> io::Result<()> {
    let [name, window] = args else {
        return Err(io::Error::other("usage: --rid-worker <pipe> <window pid>"));
    };
    let window: u32 = window.parse().map_err(io::Error::other)?;
    if !elevation::elevated()? {
        return Err(io::Error::other("the helper must run elevated"));
    }
    let channel = pipe::connect(name, window)?;
    let (mut reader, mut writer) = (channel.reader, channel.writer);
    let hello = reader
        .receive_within(Duration::from_secs(30))?
        .ok_or_else(|| io::Error::other("the window went away"))?;
    let Ok(ToWorker::Hello { user }) = serde_json::from_str(&hello) else {
        return Err(io::Error::other("expected a greeting"));
    };
    let user = checked_user(user, window)?;
    elevation::act_for(user)?;
    send(&mut writer, &FromWorker::Ready)?;

    let line = reader
        .receive_within(IDLE)?
        .ok_or_else(|| io::Error::other("Manager disconnected"))?;
    let ToWorker::Uninstall { id, fingerprint } = serde_json::from_str(&line)? else {
        return Err(io::Error::other("Unsupported request"));
    };
    let result = verified(&id, fingerprint, true)
        .and_then(|app| uninstall::uninstall(&app, &AtomicBool::new(false)).map_err(err));
    send(&mut writer, &FromWorker::Done(result))
}

/// The window says whose files and registry the helper works on. Taken only if it is the account the
/// window's process runs as, with that account's profile folder; the other folders must lie within it.
fn checked_user(mut user: User, window: u32) -> io::Result<User> {
    if elevation::sid_of_process(window)? != user.sid {
        return Err(io::Error::other("the window runs as another user"));
    }
    let profile = elevation::profile_of(&user.sid)?;
    if norm(&profile).is_none() || norm(&profile) != norm(&user.profile) {
        return Err(io::Error::other(
            "the profile folder does not match the user",
        ));
    }
    let profile_norm = norm(&profile).unwrap_or_default();
    let inside = |p: &Path| norm(p).is_some_and(|p| within(&p, &profile_norm));
    let fallback = |p: &mut std::path::PathBuf, default: &[&str]| {
        if !inside(p) {
            *p = default
                .iter()
                .fold(profile.clone(), |acc, part| acc.join(part));
        }
    };
    fallback(&mut user.roaming, &["AppData", "Roaming"]);
    fallback(&mut user.local, &["AppData", "Local"]);
    fallback(&mut user.local_low, &["AppData", "LocalLow"]);
    fallback(&mut user.desktop, &["Desktop"]);
    fallback(
        &mut user.start_menu,
        &[
            "AppData",
            "Roaming",
            "Microsoft",
            "Windows",
            "Start Menu",
            "Programs",
        ],
    );
    user.profile = profile;
    Ok(user)
}

fn send<T: Serialize>(writer: &mut Writer, message: &T) -> io::Result<()> {
    writer.send(&serde_json::to_string(message)?)
}

// ---------------------------------------------------------------------------------------------------
// The window's side.

struct Conn {
    reader: Reader,
    writer: Writer,
    _process: OwnedHandle,
}
pub fn run_machine(app: &App, parent: isize) -> Result<uninstall::Outcome, String> {
    if elevation::elevated().map_err(err)? {
        return Err("Manager must be unelevated".into());
    }
    let fingerprint = fingerprint(app)?;
    verified(&app.id, fingerprint, true)?;
    let mut conn = start(parent)?;
    send(
        &mut conn.writer,
        &ToWorker::Uninstall {
            id: app.id.clone(),
            fingerprint,
        },
    )
    .map_err(err)?;
    let line = conn
        .reader
        .receive()
        .map_err(err)?
        .ok_or("Helper exited before reporting the result")?;
    match serde_json::from_str(&line).map_err(err)? {
        FromWorker::Done(result) => result,
        _ => Err("Unexpected response".into()),
    }
}

/// Error 1223: the user said no to the UAC prompt.
pub const DECLINED: &str = "Administrator rights were not granted.";

/// Starts a helper through UAC and waits for it to join.
fn start(parent: isize) -> Result<Conn, String> {
    use windows::Win32::Foundation::{HANDLE, HWND, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetProcessId, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{HSTRING, PCWSTR, w};

    let name = pipe::new_name().map_err(err)?;
    let listener = pipe::Listener::create(&name).map_err(err)?;
    let exe = std::env::current_exe().map_err(err)?;
    let file = HSTRING::from(exe.as_os_str());
    let parameters = HSTRING::from(format!("{SWITCH} {name} {}", std::process::id()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(parent as *mut _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to outlive the call; the process handle it returns is owned below.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        if e.code().0 as u32 & 0xFFFF == 1223 {
            DECLINED.to_string()
        } else {
            err(e)
        }
    })?;
    if info.hProcess.is_invalid() {
        return Err("the administrator helper did not start".into());
    }
    // SAFETY: a process handle from ShellExecuteExW that nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    // SAFETY: a valid process handle.
    let pid = unsafe { GetProcessId(HANDLE(process.as_raw_handle())) };
    // The watcher below gets a handle of its own, so it never waits on one this function has closed.
    let watched = process.try_clone().map_err(err)?;

    // `accept` blocks until someone joins. Should the helper end before it does, this joins instead, so
    // that the wait ends (and fails: it is not the expected process).
    let joined = Arc::new(AtomicBool::new(false));
    std::thread::spawn({
        let (joined, name) = (joined.clone(), name.clone());
        move || {
            for _ in 0..600 {
                // SAFETY: `watched` is owned by this thread and open until it ends.
                let ended = unsafe { WaitForSingleObject(HANDLE(watched.as_raw_handle()), 100) }
                    == WAIT_OBJECT_0;
                if joined.load(Ordering::SeqCst) {
                    return;
                }
                if ended {
                    break;
                }
            }
            if !joined.load(Ordering::SeqCst) {
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&name);
            }
        }
    });
    let channel = listener.accept(pid);
    joined.store(true, Ordering::SeqCst);
    let channel =
        channel.map_err(|e| format!("the administrator helper could not be reached: {e}"))?;
    let (mut reader, mut writer) = (channel.reader, channel.writer);
    let user = User::current().map_err(err)?;
    send(&mut writer, &ToWorker::Hello { user }).map_err(err)?;
    match reader.receive_within(Duration::from_secs(30)) {
        Ok(Some(line)) if matches!(serde_json::from_str(&line), Ok(FromWorker::Ready)) => {}
        _ => return Err("the administrator helper refused to work for this window".into()),
    }
    Ok(Conn {
        reader,
        writer,
        _process: process,
    })
}

pub fn run_user(expected: &App) -> Result<uninstall::Outcome, String> {
    if elevation::elevated().map_err(err)? {
        return Err("Manager must be unelevated".into());
    }
    let app = verified(&expected.id, fingerprint(expected)?, false)?;
    uninstall::uninstall(&app, &AtomicBool::new(false)).map_err(err)
}
