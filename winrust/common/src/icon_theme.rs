//! Per-user display substitutions. No shell registry changes or replacement of application files.
use std::{cell::RefCell, collections::HashMap, path::PathBuf, time::{Duration,Instant}};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
struct Cache {
    checked: Option<Instant>,
    entries: HashMap<String,String>,
    handles: HashMap<(String,i32),usize>,
}
impl Drop for Cache {
    fn drop(&mut self) { for h in self.handles.values() { unsafe { DestroyIcon(*h as HICON); } } }
}
thread_local! { static CACHE: RefCell<Cache> = RefCell::new(Cache::default()); }

pub fn enabled() -> bool {
    CACHE.with_borrow_mut(|c| {
        if c.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            c.checked=Some(Instant::now());
            let Some(root) = std::env::var_os("APPDATA") else { return false };
            let dir=PathBuf::from(root).join(r"WinApril\art");
            c.entries=std::fs::read(dir.join("active.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
        !c.entries.is_empty()
    })
}

pub fn lookup(key:&str, role:&str) -> Option<PathBuf> {
    if !enabled() { return None; }
    CACHE.with_borrow(|c| {
        let digest=c.entries.get(&key.to_lowercase()).or_else(||c.entries.get(role))?;
        if digest.len()!=64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {return None;}
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"WinApril\art").join(format!("{digest}.ico")))
    })
}

/// Borrowed for one draw call only.
pub fn icon(key:&str, role:&str, px:i32) -> Option<HICON> {
    let path=lookup(key,role)?.to_str()?.to_owned();
    CACHE.with_borrow_mut(|c| {
        let size=px.clamp(16,256);
        if let Some(h)=c.handles.get(&(path.clone(),size)){return Some(*h as HICON);}
        if c.handles.len()>=128 {
            for (_,h) in c.handles.drain(){unsafe{DestroyIcon(h as HICON);}}
        }
        let w:Vec<_>=path.encode_utf16().chain([0]).collect();
        let h=unsafe{LoadImageW(std::ptr::null_mut(),w.as_ptr(),IMAGE_ICON,size,size,LR_LOADFROMFILE)};
        if h.is_null(){return None;}
        c.handles.insert((path,size),h as usize);
        Some(h)
    })
}
