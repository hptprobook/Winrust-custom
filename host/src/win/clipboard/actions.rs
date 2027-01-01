//! What the popup does on a click, a key or a menu choice.

use super::{
    describe, now,
    paste::{self, Use},
    popup::{MODAL, close, dismiss, notice, on, reload},
    service,
};
use crate::win::sys;
use winapril::{
    clipboard::popup::{Action, ROWS},
    ui::{Cmd, Page},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Enter, Ctrl+Enter, Shift+Enter, a double click or the menu.
pub(super) fn activate(id: u64, how: Use) {
    let Some((hwnd, target, lang)) = on(|w| (w.hwnd, w.target, w.look.lang)) else { return };
    match paste::copy(hwnd, id, how, target, lang) {
        Err(why) => {
            reload();
            notice(why);
        }
        Ok(told) => {
            close();
            if let Some(why) = told {
                crate::win::report(crate::win::host(), &[why]);
            } else if let (false, Some(target)) = (how == Use::Copy, target) {
                paste::paste_into(target, lang);
            }
        }
    }
}

fn pin(id: u64) {
    let lang = on(|w| w.look.lang).unwrap_or_default();
    let done = service().store.as_mut().map(|s| {
        let pinned = s.get(id).is_some_and(|e| e.pinned);
        s.set_pinned(id, !pinned, now())
    });
    on(|w| w.notice.clear());
    reload();
    if let Some(Err(e)) = done {
        notice(describe(e, lang).into());
    }
}

fn delete(id: u64) {
    let lang = on(|w| w.look.lang).unwrap_or_default();
    let done = service().store.as_mut().map(|s| s.delete(id));
    reload();
    if let Some(Err(e)) = done {
        notice(describe(e, lang).into());
    }
}

/// The menu of one row.
pub(super) fn menu(id: u64) {
    let Some((hwnd, lang, pinned)) = on(|w| (w.hwnd, w.look.lang, w.entries.iter().any(|e| e.id == id && e.pinned))) else { return };
    // offered only with a downloader in the build and an entry that is one link
    let download = crate::win::clipboard::offer(id, lang);
    let mut labels = vec![
        lang.pick("Dán\tEnter", "Paste\tEnter"),
        lang.pick("Dán dạng chữ thuần\tShift+Enter", "Paste as plain text\tShift+Enter"),
        lang.pick("Chỉ sao chép\tCtrl+Enter", "Copy only\tCtrl+Enter"),
        if pinned { lang.pick("Bỏ ghim\tCtrl+P", "Unpin\tCtrl+P") } else { lang.pick("Ghim\tCtrl+P", "Pin\tCtrl+P") },
        lang.pick("Xoá\tCtrl+Del", "Delete\tCtrl+Del"),
    ];
    if download.is_some() {
        labels.push(lang.pick("Tải bằng WinApril", "Download with WinApril"));
    }
    MODAL.set(true);
    let choice = sys::menu(hwnd, &labels);
    MODAL.set(false);
    match choice {
        Some(0) => activate(id, Use::Paste),
        Some(1) => activate(id, Use::Plain),
        Some(2) => activate(id, Use::Copy),
        Some(3) => pin(id),
        Some(4) => delete(id),
        Some(5) => {
            if let Some((downloader, url)) = download {
                // downloading shows the server this computer's address, so name it first
                MODAL.set(true);
                let agreed = crate::win::clipboard::confirm_download(hwnd, lang, &url);
                MODAL.set(false);
                if !agreed {
                    return;
                }
                match downloader.add(&url) {
                    Ok(()) => notice(lang.pick("Đã thêm vào danh sách tải.", "Added to the downloads.").into()),
                    Err(why) => notice(why),
                }
            }
        }
        _ => {}
    }
}

pub(super) fn act(action: Action) {
    match action {
        Action::Filter(filter) => {
            on(|w| {
                w.model.filter = filter;
                w.model.restart();
                w.notice.clear();
                w.update();
            });
        }
        Action::Row(id) => {
            on(|w| {
                if let Some(at) = w.shown.iter().position(|s| *s == id) {
                    w.model.selected = at;
                }
                w.update();
            });
        }
        Action::Pin(id) => pin(id),
        Action::Delete(id) => delete(id),
        Action::Pause => crate::win::command(Cmd::ClipboardPause, None),
        Action::Clear => {
            let Some((hwnd, lang)) = on(|w| (w.hwnd, w.look.lang)) else { return };
            MODAL.set(true);
            let choice = crate::win::clipboard::ask_clear(hwnd, lang);
            MODAL.set(false);
            if let Some(all) = choice {
                crate::win::clipboard::clear(all);
            }
        }
        Action::Settings => {
            close();
            crate::win::open_panel(Some(Page::Clipboard));
        }
        Action::Close => dismiss(),
    }
}

/// Keys of the list, taken from the search box. False: the box handles it.
pub(super) fn key(vk: u16) -> bool {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(k)) } < 0;
    let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
    let chosen = on(|w| w.chosen()).flatten();
    match vk {
        VK_UP => _ = on(|w| w.step(-1)),
        VK_DOWN => _ = on(|w| w.step(1)),
        VK_PRIOR => _ = on(|w| w.step(-(ROWS as isize))),
        VK_NEXT => _ = on(|w| w.step(ROWS as isize)),
        VK_HOME if ctrl => _ = on(|w| w.step(isize::MIN)),
        VK_END if ctrl => _ = on(|w| w.step(isize::MAX)),
        VK_TAB => _ = on(|w| w.filter(if shift { -1 } else { 1 })),
        VK_ESCAPE => dismiss(),
        VK_RETURN => {
            if let Some(id) = chosen {
                activate(id, if ctrl { Use::Copy } else if shift { Use::Plain } else { Use::Paste });
            }
        }
        VK_APPS => _ = chosen.map(menu),
        VK_F10 if shift => _ = chosen.map(menu),
        VK_DELETE if ctrl => _ = chosen.map(delete),
        0x50 if ctrl => _ = chosen.map(pin),
        _ => return false,
    }
    true
}
