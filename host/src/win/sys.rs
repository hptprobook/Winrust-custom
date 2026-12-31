//! Thin wrappers over the Win32 calls the host needs.

use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND},
    System::{JobObjects::*, Registry::*, Threading::*},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
};

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// A job whose processes die when the host's handle closes (also when the host crashes).
pub struct Job(HANDLE);

impl Job {
    /// `memory`: cap of the whole job in bytes, 0 = none. `breakaway`: programs that a member
    /// starts (Open with, a browser) are not part of the job and survive it.
    pub fn new(memory: usize, breakaway: bool) -> Job {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if breakaway {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            }
            if memory > 0 {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                info.JobMemoryLimit = memory;
            }
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32);
            Job(job)
        }
    }

    pub fn adopt(&self, child: &std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
    }
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

pub fn find_window(class: &str, title: Option<&str>) -> HWND {
    let class = wide(class);
    let title = title.map(wide);
    unsafe { FindWindowW(class.as_ptr(), title.as_ref().map_or(std::ptr::null(), |t| t.as_ptr())) }
}

/// Ends the process that owns `hwnd`.
pub fn kill_window_owner(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, window_pid(hwnd));
        if !process.is_null() {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}

pub fn wait_for_process(pid: u32) {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let process = OpenProcess(SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, INFINITE);
            CloseHandle(process);
        }
    }
}

/// The Run value of the signed-in user; written only for the autostart switch.
pub fn set_autostart(exe: Option<&Path>) {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("WinApril");
    unsafe {
        let mut h: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut h) != 0 {
            return;
        }
        // the entry written under the app's old name points at the old program
        RegDeleteValueW(h, wide("DragonDesktop").as_ptr());
        match exe {
            Some(exe) => {
                let value = wide(format!("\"{}\"", exe.display()));
                RegSetValueExW(h, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32);
            }
            None => {
                RegDeleteValueW(h, name.as_ptr());
            }
        }
        RegCloseKey(h);
    }
}

pub fn wallpaper() -> String {
    let mut buf = [0u16; 1024];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr().cast(), 0) };
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

pub fn set_wallpaper(path: &str) {
    let mut path = wide(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, path.as_mut_ptr().cast(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
}

pub fn pick_file(owner: HWND, title: &str, filter: &str) -> Option<String> {
    // "Name|*.a;*.b" -> the double-zero terminated pairs the dialog wants
    let filter: Vec<u16> = filter.split('|').flat_map(|p| p.encode_utf16().chain([0])).chain([0]).collect();
    let title = wide(title);
    let mut file = [0u16; 2048];
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrTitle = title.as_ptr();
        dialog.lpstrFile = file.as_mut_ptr();
        dialog.nMaxFile = file.len() as u32;
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let end = file.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&file[..end]))
}
