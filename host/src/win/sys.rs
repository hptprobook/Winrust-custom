//! Thin wrappers over the Win32 calls the host needs.

use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND},
    System::{Com::*, JobObjects::*, LibraryLoader::GetModuleHandleW, Registry::*, Threading::*},
    UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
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

/// WinApril's own icon, from the exe, at the system's large (SM_CXICON) or small (SM_CXSMICON) size.
pub fn app_icon(metric: SYSTEM_METRICS_INDEX) -> HICON {
    // SAFETY: resource 1 of this module is the icon group; a shared icon needs no release
    unsafe {
        let size = GetSystemMetrics(metric);
        LoadImageW(GetModuleHandleW(std::ptr::null()), std::ptr::without_provenance(1), IMAGE_ICON, size, size, LR_SHARED)
    }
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

pub fn set_wallpaper(path: &str) -> bool {
    let mut path = wide(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, path.as_mut_ptr().cast(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0 }
}

pub fn pick_file(owner: HWND, title: &str, filter: &str) -> Option<String> {
    pick_one(owner,title,filter,0)
}

pub fn shortcut(owner:HWND,title:&str)->Option<String>{
    pick_one(owner,title,"Windows|*.lnk",OFN_NODEREFERENCELINKS)
}

fn pick_one(owner:HWND,title:&str,filter:&str,flags:u32)->Option<String>{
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
        dialog.Flags = flags | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let end = file.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&file[..end]))
}

/// Several files with Ctrl or Shift. Empty when cancelled; `Err` when the choice was too large.
pub fn pick_files(owner: HWND, title: &str, filter: &str) -> Result<Vec<String>, ()> {
    pick_many(owner, title, filter, 0)
}

pub fn pick_icon_targets(owner: HWND, title: &str, filter: &str) -> Result<Vec<String>, ()> {
    pick_many(owner, title, filter, OFN_NODEREFERENCELINKS)
}

fn pick_many(owner: HWND, title: &str, filter: &str, flags:u32) -> Result<Vec<String>, ()> {
    let filter: Vec<u16> = filter.split('|').flat_map(|p| p.encode_utf16().chain([0])).chain([0]).collect();
    let title = wide(title);
    let mut files = vec![0u16; 1 << 18];
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrTitle = title.as_ptr();
        dialog.lpstrFile = files.as_mut_ptr();
        dialog.nMaxFile = files.len() as u32;
        dialog.Flags = flags | OFN_EXPLORER | OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return if CommDlgExtendedError() == FNERR_BUFFERTOOSMALL { Err(()) } else { Ok(Vec::new()) };
        }
    }
    Ok(winapril::library::selection(&files))
}

pub fn pick_folder(owner: HWND, title: &str) -> Option<String> {
    let title = wide(title);
    let mut path = [0u16; 1024];
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = owner;
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let item = SHBrowseForFolderW(&info);
        let found = !item.is_null() && SHGetPathFromIDListW(item, path.as_mut_ptr()) != 0;
        if !item.is_null() {
            CoTaskMemFree(item.cast());
        }
        if com >= 0 {
            CoUninitialize();
        }
        if !found {
            return None;
        }
    }
    let end = path.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&path[..end]))
}

/// Windows' colour dialog; colours are 0xRRGGBB.
pub fn pick_color(owner: HWND, current: u32) -> Option<u32> {
    // the dialog wants 0x00BBGGRR; the swap is its own inverse
    let swap = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let mut custom = [0x00FF_FFFF; 16];
    unsafe {
        let mut dialog: CHOOSECOLORW = std::mem::zeroed();
        dialog.lStructSize = size_of::<CHOOSECOLORW>() as u32;
        dialog.hwndOwner = owner;
        dialog.rgbResult = swap(current);
        dialog.lpCustColors = custom.as_mut_ptr();
        dialog.Flags = CC_RGBINIT | CC_FULLOPEN;
        (ChooseColorW(&mut dialog) != 0).then(|| swap(dialog.rgbResult))
    }
}

/// Opens a GitHub page in the user's browser.
pub fn open_github(url: &str) {
    if url.starts_with("https://github.com/") {
        let (verb, url) = (wide("open"), wide(url));
        unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    }
}

/// `\\.\DISPLAYn` of the display the window in front is on; empty when unknown.
pub fn foreground_display() -> String {
    window_display(unsafe { GetForegroundWindow() })
}

/// `\\.\DISPLAYn` of the monitor under a window; empty when there is none.
pub fn window_display(window: HWND) -> String {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if monitor.is_null() || GetMonitorInfoW(monitor, (&raw mut info).cast()) == 0 {
            return String::new();
        }
        String::from_utf16_lossy(info.szDevice.split(|c| *c == 0).next().unwrap_or_default())
    }
}

/// A list at the pointer; the chosen place in it.
pub fn menu(owner: HWND, labels: &[&str]) -> Option<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, label) in labels.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, i + 1, wide(label).as_ptr());
        }
        let mut at = std::mem::zeroed();
        GetCursorPos(&mut at);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, 0, owner, std::ptr::null());
        DestroyMenu(menu);
        (choice as usize).checked_sub(1).filter(|i| *i < labels.len())
    }
}
