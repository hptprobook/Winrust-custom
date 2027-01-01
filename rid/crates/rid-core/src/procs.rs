//! Running processes that belong to a program (their executable lives in its folder).


use std::path::Path;

use serde::Serialize;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::{CloseHandle, HANDLE, UNICODE_STRING};
use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess,PROCESS_NAME_WIN32,PROCESS_QUERY_LIMITED_INFORMATION,QueryFullProcessImageNameW};
use windows::core::{HSTRING, PWSTR};

use crate::safety::{norm, within};

#[derive(Serialize, Debug)]
pub struct Proc {
    pub pid: u32,
    pub path: String,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful open call and is closed exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) fn image_path(pid: u32) -> Option<String> {
    // SAFETY: `buf` is valid for `len` UTF-16 units; the handle is owned by `Handle`.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Like `image_path`, also for processes this one may not open: without administrator rights those are the
/// services and all that runs as the system. Windows names their file by device, not by drive.
fn any_image_path(pid: u32) -> Option<String> {
    image_path(pid).or_else(|| drive_path(&device_image_path(pid)?))
}

/// `\Device\HarddiskVolume3\Windows\System32\svchost.exe`
fn device_image_path(pid: u32) -> Option<String> {
    /// SYSTEM_PROCESS_ID_INFORMATION
    #[repr(C)]
    struct Query {
        pid: usize,
        name: UNICODE_STRING,
    }
    const SYSTEM_PROCESS_ID_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
    let mut buf = [0u16; 1024];
    let name = UNICODE_STRING { Length: 0, MaximumLength: size_of_val(&buf) as u16, Buffer: PWSTR(buf.as_mut_ptr()) };
    let mut query = Query { pid: pid as usize, name };
    // SAFETY: `query` has the layout this class asks for and outlives the call, as does the buffer its name
    // points to, whose size is given in bytes.
    let status = unsafe {
        NtQuerySystemInformation(SYSTEM_PROCESS_ID_INFORMATION, (&raw mut query).cast(), size_of::<Query>() as u32, std::ptr::null_mut())
    };
    let len = query.name.Length as usize / 2;
    (status.is_ok() && len > 0).then(|| String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// The same path with the letter of the drive the device stands for.
fn drive_path(path: &str) -> Option<String> {
    ('A'..='Z').find_map(|letter| {
        let drive = format!("{letter}:");
        let mut buf = [0u16; 512];
        // SAFETY: the name is a valid string for the duration of the call, which knows the buffer's length.
        let len = unsafe { QueryDosDeviceW(&HSTRING::from(&drive), Some(&mut buf)) } as usize;
        // A list of names, the current one first, each ended by a zero.
        let device = String::from_utf16_lossy(buf[..len].split(|&c| c == 0).next()?);
        let rest = path.strip_prefix(&device).filter(|r| !device.is_empty() && r.starts_with('\\'))?;
        Some(format!("{drive}{rest}"))
    })
}

fn runs_in(pid: u32, dir: &str) -> Option<String> {
    let path = any_image_path(pid)?;
    within(&norm(Path::new(&path))?, dir).then_some(path)
}

/// Processes whose executable is inside `dir`. The few without a file of their own are skipped.
pub fn running_in(dir: &Path) -> std::io::Result<Vec<Proc>> {
    let Some(dir) = norm(dir) else { return Err(std::io::Error::other("Invalid folder")) };
    let mut out = Vec::new();
    // SAFETY: `entry.dwSize` is set as the API requires; the snapshot handle is owned by `Handle`.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Err(std::io::Error::last_os_error()) };
        let snapshot = Handle(snapshot);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid != std::process::id()
                && let Some(path) = runs_in(pid, &dir)
            {
                out.push(Proc { pid, path });
            }
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
    }
    Ok(out)
}
