//! Explicit, per-user Windows edits. Never replace an existing desktop.ini.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use winapril::files::{file, write};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::Threading::*,
};

#[derive(Serialize, Deserialize)]
struct Entry {
    target: PathBuf,
    original: Option<Vec<u8>>,
    attributes: u32,
    expected: String,
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn journal() -> Option<Vec<Entry>> {
    let p = file("art/windows.json");
    if !p.try_exists().ok()? {
        return Some(vec![]);
    }
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}
fn owner(path: &Path) -> bool {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut data = [0usize; 128];
        let mut n = 0;
        let ok = GetTokenInformation(token, TokenUser, data.as_mut_ptr().cast(), size_of_val(&data) as _, &mut n);
        CloseHandle(token);
        if ok == 0 {
            return false;
        }
        let mut sid = null_mut();
        let mut sd = null_mut();
        if GetNamedSecurityInfoW(
            wide(path).as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut sid,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        ) != 0
        {
            return false;
        }
        let yes = !sid.is_null() && EqualSid(sid, (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid) != 0;
        LocalFree(sd);
        yes
    }
}
fn allowed(p: &Path, folder: bool) -> Option<u32> {
    let root = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let relative = p.strip_prefix(&root).ok()?;
    if relative.as_os_str().is_empty() || relative.to_string_lossy().contains(':') || relative.starts_with("AppData") {
        return None;
    }
    let mut path = root;
    for part in relative.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return None;
        }
        path.push(part);
        if fs::symlink_metadata(&path).ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    let m = fs::metadata(p).ok()?;
    if folder != m.is_dir() || !owner(p) || (!folder && !p.extension()?.eq_ignore_ascii_case("lnk")) {
        return None;
    }
    Some(m.file_attributes())
}
fn shortcut(path: &Path, icon: &Path) -> Option<Vec<u8>> {
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{Interface, PCWSTR},
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let tmp = file(&format!("art/preview-{}.lnk", std::process::id()));
        if tmp.try_exists().unwrap_or(true) {
            if init.is_ok() {
                CoUninitialize();
            }
            return None;
        }
        let result = (|| {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let pf: IPersistFile = sl.cast().ok()?;
            pf.Load(PCWSTR(wide(path).as_ptr()), STGM_READ).ok()?;
            sl.SetIconLocation(PCWSTR(wide(icon).as_ptr()), 0).ok()?;
            pf.Save(PCWSTR(wide(&tmp).as_ptr()), false).ok()?;
            fs::read(&tmp).ok()
        })();
        let _ = fs::remove_file(tmp);
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}
fn replace(path: &Path, expected: &str, bytes: &[u8]) -> Option<()> {
    let mut f =
        fs::OpenOptions::new().read(true).write(true).share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return None;
    }
    let mut old = vec![];
    (&mut f).take(1048577).read_to_end(&mut old).ok()?;
    if digest(&old) != expected {
        return None;
    }
    let save = |f: &mut fs::File, buf: &[u8]| -> std::io::Result<()> {
        f.rewind()?;
        f.write_all(buf)?;
        f.set_len(buf.len() as _)?;
        f.sync_all()
    };
    if save(&mut f, bytes).is_err() {
        let _ = save(&mut f, &old);
        return None;
    }
    Some(())
}
fn notify(path: &Path) {
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM as _, SHCNF_PATHW, wide(path).as_ptr().cast(), std::ptr::null());
    }
}
pub(super) fn apply(h: HWND, lang: Lang, path: &Path, icon: &Path) -> Option<usize> {
    let folder = path.is_dir();
    let attrs = allowed(path, folder)?;
    let mut entries = journal()?;
    if entries.len() >= 64 || entries.iter().any(|e| e.target == path) {
        return None;
    }
    let ini = path.join("desktop.ini");
    if folder && ini.try_exists().ok()? {
        return None;
    }
    if !confirm(
        h,
        &format!(
            "{}\n{}",
            lang.pick(
                "Đổi biểu tượng trong Windows? Sẽ lưu bản sao trước khi đổi.",
                "Change this Windows icon? A backup will be saved first."
            ),
            path.display()
        ),
    ) {
        return None;
    }
    if allowed(path, folder)? != attrs {
        return None;
    }
    let (original, bytes) = if folder {
        let s = format!("\u{feff}[.ShellClassInfo]\r\nIconResource={},0\r\n", icon.display());
        (None, s.encode_utf16().flat_map(u16::to_le_bytes).collect())
    } else {
        if fs::metadata(path).ok()?.len() > 1048576 {
            return None;
        }
        (Some(fs::read(path).ok()?), shortcut(path, icon)?)
    };
    entries.push(Entry { target: path.into(), original, attributes: attrs, expected: digest(&bytes) });
    let log = file("art/windows.json");
    write(&log, &entries).ok()?;
    let last = entries.last()?;
    let done = if let Some(old) = &last.original {
        replace(path, &digest(old), &bytes).is_some()
    } else {
        let created =
            fs::OpenOptions::new().write(true).create_new(true).attributes(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).open(&ini);
        created.is_ok_and(|mut f| {
            if f.write_all(&bytes).and_then(|_| f.sync_all()).is_ok()
                && unsafe { SetFileAttributesW(wide(path).as_ptr(), attrs | FILE_ATTRIBUTE_READONLY) } != 0
            {
                return true;
            }
            drop(f);
            let _ = fs::remove_file(&ini);
            false
        })
    };
    if !done {
        entries.pop();
        write(&log, &entries).ok()?;
        return None;
    }
    notify(path);
    Some(1)
}
pub(super) fn undo(h: HWND, lang: Lang) -> Option<usize> {
    let mut entries = journal()?;
    let e = entries.last()?;
    let p = &e.target;
    if !confirm(
        h,
        &format!("{}\n{}", lang.pick("Khôi phục biểu tượng Windows gần nhất?", "Restore the last Windows icon?"), p.display()),
    ) {
        return None;
    }
    let attrs = allowed(p, e.original.is_none())?;
    if let Some(orig) = &e.original {
        if attrs != e.attributes {
            return None;
        }
        replace(p, &e.expected, orig)?;
    } else {
        let ini = p.join("desktop.ini");
        let meta = fs::symlink_metadata(&ini).ok()?;
        if attrs != (e.attributes | FILE_ATTRIBUTE_READONLY)
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || meta.len() > 65536
            || !owner(&ini)
            || digest(&fs::read(&ini).ok()?) != e.expected
        {
            return None;
        }
        if unsafe { SetFileAttributesW(wide(p).as_ptr(), e.attributes) } == 0 {
            return None;
        }
        if fs::remove_file(&ini).is_err() {
            unsafe {
                SetFileAttributesW(wide(p).as_ptr(), attrs);
            };
            return None;
        }
    }
    notify(p);
    entries.pop();
    write(&file("art/windows.json"), &entries).ok()?;
    Some(1)
}
