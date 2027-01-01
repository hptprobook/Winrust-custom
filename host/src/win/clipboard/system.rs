//! The Windows calls under the history: encryption for the user, the clipboard itself, and which
//! program a window belongs to.

use super::super::sys::wide;
use std::ptr::{null, null_mut};
use winapril::clipboard::{MAX_FILES, MAX_RAW_IMAGE_BYTES, MAX_TEXT_UNITS, Seal, dib};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, LocalFree},
    Security::{Cryptography::*, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel},
    System::{DataExchange::*, Memory::*, Threading::*},
    UI::Shell::{DragQueryFileW, HDROP},
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
/// On what WinApril itself puts on the clipboard, so that it is not kept again.
const OWN: &str = "WinApril.ClipboardWrite";
const HISTORY: &str = "CanIncludeInClipboardHistory";
const CLOUD: &str = "CanUploadToCloudClipboard";

/// DPAPI: only this Windows account on this PC can read the result.
#[derive(Clone, Copy)]
pub struct Dpapi;

fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

impl Seal for Dpapi {
    fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        crypt(plain, true)
    }
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        crypt(sealed, false)
    }
}

/// The program file of the process behind a window; `None` when Windows will not say.
pub fn program_of(window: HWND) -> Option<String> {
    let pid = super::super::sys::window_pid(window);
    if pid == 0 {
        return None;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| String::from_utf16_lossy(&path[..len as usize]))
    }
}

/// The integrity level of a process (0x2000 medium, 0x3000 elevated); `None` when it cannot be read.
pub fn integrity(pid: u32) -> Option<u32> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut token: HANDLE = null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        CloseHandle(process);
        if opened == 0 {
            return None;
        }
        // u64: aligned for the structure at its start
        let mut buffer = [0u64; 16];
        let mut len = 0;
        let ok = GetTokenInformation(token, TokenIntegrityLevel, buffer.as_mut_ptr().cast(), size_of_val(&buffer) as u32, &mut len);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        (count > 0).then(|| *GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

fn format(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

/// The open clipboard; closed when dropped.
struct Open;

impl Open {
    /// Another program may hold it for a moment.
    fn new(owner: HWND) -> Option<Open> {
        for _ in 0..5 {
            if unsafe { OpenClipboard(owner) } != 0 {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        None
    }

    /// A copy of one format, refused before copying when it is over `limit` bytes.
    fn bytes(&self, format: u32, limit: usize) -> Option<Vec<u8>> {
        unsafe {
            let data = GetClipboardData(format);
            if data.is_null() {
                return None;
            }
            let size = GlobalSize(data);
            if size == 0 || size > limit {
                return None;
            }
            let at = GlobalLock(data);
            if at.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(at.cast::<u8>(), size).to_vec();
            GlobalUnlock(data);
            Some(copy)
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

pub enum Raw {
    Text(String),
    Dib(Vec<u8>),
    Files(Vec<String>),
}

/// What is on the clipboard, unless its source asks for it not to be kept.
pub fn read(owner: HWND) -> Option<Raw> {
    let open = Open::new(owner)?;
    // the markers password managers and Windows' own history honour
    if ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore", OWN].into_iter().any(|name| has(format(name))) {
        return None;
    }
    let history = format(HISTORY);
    // an unreadable answer counts as "no"
    if has(history) && !open.bytes(history, 64).is_some_and(|b| b.first_chunk::<4>().is_some_and(|v| u32::from_le_bytes(*v) != 0)) {
        return None;
    }
    if has(CF_UNICODETEXT) {
        // over the limit: nothing is kept, rather than a cut text
        let bytes = open.bytes(CF_UNICODETEXT, (MAX_TEXT_UNITS + 4096) * 2)?;
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
        return (units.len() <= MAX_TEXT_UNITS).then(|| Raw::Text(String::from_utf16_lossy(&units)));
    }
    if has(CF_DIB) {
        return open.bytes(CF_DIB, MAX_RAW_IMAGE_BYTES).map(Raw::Dib);
    }
    if has(CF_HDROP) {
        let drop = unsafe { GetClipboardData(CF_HDROP) } as HDROP;
        if drop.is_null() {
            return None;
        }
        let count = unsafe { DragQueryFileW(drop, u32::MAX, null_mut(), 0) };
        if count == 0 || count as usize > MAX_FILES {
            return None;
        }
        let files = (0..count)
            .map(|i| {
                let len = unsafe { DragQueryFileW(drop, i, null_mut(), 0) };
                let mut name = vec![0u16; len as usize + 1];
                let got = unsafe { DragQueryFileW(drop, i, name.as_mut_ptr(), name.len() as u32) };
                String::from_utf16_lossy(&name[..got as usize])
            })
            .collect();
        return Some(Raw::Files(files));
    }
    None
}

fn put(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if memory.is_null() {
            return false;
        }
        let at = GlobalLock(memory);
        if at.is_null() {
            GlobalFree(memory);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
        GlobalUnlock(memory);
        // the clipboard owns it from here, unless it refuses
        if SetClipboardData(format, memory).is_null() {
            GlobalFree(memory);
            return false;
        }
        true
    }
}

/// Puts content on the clipboard, marked so that neither Windows' history, its cloud clipboard nor
/// WinApril keeps it again.
pub fn write(owner: HWND, content: &Raw) -> bool {
    let Some(_open) = Open::new(owner) else { return false };
    if unsafe { EmptyClipboard() } == 0 {
        return false;
    }
    // the marks first: a listener must never see the content without them
    let marked = put(format(OWN), &[1]) && put(format(HISTORY), &0u32.to_le_bytes()) && put(format(CLOUD), &0u32.to_le_bytes());
    let done = marked
        && match content {
            Raw::Text(text) => put(CF_UNICODETEXT, &text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>()),
            Raw::Dib(data) => put(CF_DIB, data),
            Raw::Files(files) => {
                // 1 = copy: pasting in Explorer must never move the originals
                put(CF_HDROP, &dib::drop_block(files)) && put(format("Preferred DropEffect"), &1u32.to_le_bytes())
            }
        };
    if !done {
        unsafe { EmptyClipboard() };
    }
    done
}
