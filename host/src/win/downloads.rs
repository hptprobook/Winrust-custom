use winapril::downloads::{self, Action};
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
fn clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13);
        let mut s = None;
        if !h.is_null() {
            let size = GlobalSize(h) / 2;
            let ptr = GlobalLock(h).cast::<u16>();
            if !ptr.is_null() {
                let data = std::slice::from_raw_parts(ptr, size.min(8193));
                s = data
                    .iter()
                    .position(|&c| c == 0)
                    .and_then(|n| String::from_utf16(&data[..n]).ok());
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        s
    }
}
pub fn apply(a: Action) {
    if a == Action::Folder {
        if let Ok(root) = downloads::root() {
            let dir = root.join("files");
            if std::fs::create_dir_all(&dir).is_ok() {
                let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
            }
        }
    } else {
        downloads::action(
            a,
            if a == Action::Paste {
                clipboard()
            } else {
                None
            },
        )
    }
}
