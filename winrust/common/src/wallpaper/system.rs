//! Windows' own picture for each display (`IDesktopWallpaper`), so the icon desktop shows what the desktop under it shows.
use std::{ffi::c_void, path::PathBuf, ptr};
use windows_sys::{
    Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    core::{GUID, HRESULT, PWSTR},
};

const CLASS: GUID = GUID { data1: 0xC2CF_3110, data2: 0x460E, data3: 0x4FC1, data4: [0xB9, 0xD0, 0x8A, 0x1C, 0x0C, 0x9C, 0xC4, 0xBD] };
const IID: GUID = GUID { data1: 0xB92B_56A9, data2: 0x8B55, data3: 0x4E14, data4: [0x9A, 0x89, 0x01, 0x99, 0xBB, 0xB6, 0xF9, 0x3B] };

/// The start of the interface's table; the methods after these are not used.
#[repr(C)]
struct Table {
    query: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    set: usize,
    get: unsafe extern "system" fn(*mut c_void, *const u16, *mut PWSTR) -> HRESULT,
    path_at: unsafe extern "system" fn(*mut c_void, u32, *mut PWSTR) -> HRESULT,
    count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

/// Takes the text and frees it.
unsafe fn take(p: PWSTR) -> String {
    if p.is_null() { return String::new(); }
    unsafe {
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        text
    }
}

fn all() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    unsafe {
        let inited = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut object: *mut c_void = ptr::null_mut();
        if CoCreateInstance(&CLASS, ptr::null_mut(), CLSCTX_ALL, &IID, &mut object) >= 0 && !object.is_null() {
            let table = &**object.cast::<*const Table>();
            let mut count = 0;
            if (table.count)(object, &mut count) >= 0 {
                for i in 0..count {
                    let mut id: PWSTR = ptr::null_mut();
                    if (table.path_at)(object, i, &mut id) < 0 || id.is_null() { continue; }
                    let mut picture: PWSTR = ptr::null_mut();
                    let got = (table.get)(object, id, &mut picture) >= 0;
                    let (key, path) = (take(id), if got { take(picture) } else { String::new() });
                    if !key.is_empty() && !path.is_empty() { out.push((key, PathBuf::from(path))); }
                }
            }
            (table.release)(object);
        }
        if inited { CoUninitialize(); }
    }
    out
}

/// The displays' pictures when Windows shows different ones on them; empty when they all share one.
pub(super) fn per_display() -> Vec<(String, PathBuf)> {
    if super::solid_color() || crate::live_wallpaper::displays().len() < 2 { return Vec::new(); }
    differing(all())
}

fn differing(all: Vec<(String, PathBuf)>) -> Vec<(String, PathBuf)> {
    let same = all.iter().all(|(_, p)| p.to_string_lossy().eq_ignore_ascii_case(&all[0].1.to_string_lossy()));
    if same { Vec::new() } else { all }
}

#[cfg(test)]
mod tests {
    use super::differing;

    #[test]
    fn one_picture_everywhere_is_not_a_picture_per_display() {
        let pair = |k: &str, p: &str| (k.to_string(), std::path::PathBuf::from(p));
        assert!(differing(vec![]).is_empty());
        assert!(differing(vec![pair("a", r"C:\x.jpg"), pair("b", r"c:\X.jpg")]).is_empty());
        assert_eq!(differing(vec![pair("a", r"C:\x.jpg"), pair("b", r"C:\y.jpg")]).len(), 2);
    }
}
