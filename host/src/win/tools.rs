use super::*;

// Resolve the current console capture device on every press. No recording stream is opened.
pub(super) fn microphone(hwnd: HWND) {
    use windows::Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
    };
    let lang = with(|s| s.settings.language).unwrap_or_default();
    let result = unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> windows::core::Result<bool> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = en.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let mic: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            mic.SetMute(!mic.GetMute()?.as_bool(), std::ptr::null())?;
            Ok(mic.GetMute()?.as_bool())
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    };
    let text = match result {
        Ok(true) => lang.pick("Đã tắt mic mặc định", "Default microphone muted"),
        Ok(false) => lang.pick("Đã bật mic mặc định", "Default microphone unmuted"),
        Err(_) => lang.pick("Không điều khiển được mic mặc định", "Default microphone unavailable"),
    };
    unsafe { tray(hwnd, NIM_MODIFY, Some(text)) };
}

mod icons;
mod layout;
mod shell;
use std::path::PathBuf;
use winapril::artwork;

struct Dialog {
    lang: Lang,
    colors: winapril::theme::Colors,
    images: Vec<PathBuf>,
}

mod view;
thread_local! { static MODEL: RefCell<Option<Box<Dialog>>> = const { RefCell::new(None) }; }

pub(super) fn create(owner: HWND, lang: Lang, colors: winapril::theme::Colors) -> HWND {
    let mut state = Box::new(Dialog { lang, colors:winapril::theme::panel(colors), images: vec![] });
    let h=unsafe{CreateDialogParamW(GetModuleHandleW(std::ptr::null()),310usize as _,owner,Some(proc),(&raw mut *state) as isize)};
    if !h.is_null(){MODEL.set(Some(state));}
    h
}
pub(super) fn palette(h:HWND,colors:winapril::theme::Colors){
    let colors=winapril::theme::panel(colors);
    MODEL.with_borrow_mut(|state|if let Some(d)=state && d.colors!=colors{
        d.colors=colors;
        unsafe{windows_sys::Win32::Graphics::Gdi::InvalidateRect(h,std::ptr::null(),1);}
    });
}
fn put(h: HWND, id: i32, s: &str) {
    unsafe {
        SetDlgItemTextW(h, id, wide(s).as_ptr());
    }
}
fn read(h: HWND, id: i32) -> String {
    let mut buf = [0u16; 2048];
    let n = unsafe { GetDlgItemTextW(h, id, buf.as_mut_ptr(), buf.len() as _) };
    String::from_utf16_lossy(&buf[..n as usize])
}
fn combo(h: HWND, id: i32, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendDlgItemMessageW(h, id, msg, w, l) }
}
fn confirm(h: HWND, text: &str) -> bool {
    unsafe { MessageBoxW(h, wide(text).as_ptr(), wide("WinApril").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        }
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
        if p.is_null() {
            return 0;
        }
        // Modal child pickers can pump messages. Do not retain a mutable state borrow across them.
        if matches!(msg, WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX) {
            use windows_sys::Win32::Graphics::Gdi::*;
            let dc = wp as HDC;
            let palette = (*p).colors;
            let rgb = |c: u32| c.swap_bytes() >> 8;
            let bg = rgb(if matches!(msg, WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX) { palette.card } else { palette.bg });
            SetTextColor(dc, rgb(palette.text));
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return GetStockObject(DC_BRUSH) as isize;
        }
        let lang = (*p).lang;
        let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
        let id = (wp & 65535) as i32;
        if msg == WM_DRAWITEM && wp == 117 && lp != 0 {
            preview_zones(h, &*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT), (*p).colors.accent);
            return 1;
        }
        if msg == WM_COMMAND && id == 104 && wp >> 16 == EN_CHANGE as usize {
            let preview = GetDlgItem(h, 117);
            if !preview.is_null() {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(preview, std::ptr::null(), 1);
            }
            return 1;
        }
        if msg == WM_INITDIALOG {
            put(h, 115, "1");
            combo(h, 102, CB_LIMITTEXT, 40, 0);
            combo(h, 104, windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT, 1024, 0);
            for (i, vi, en) in [
                (114, "Vùng số", "Zone number"),
                (116, "Gán ứng dụng • Màn hình này", "Assign app on this monitor"),
                (100, "Cửa sổ • Giữ Shift khi kéo", "Windows • Hold Shift while dragging"),
                (101, "Bố cục", "Layout"),
                (103, "X, Y, rộng, cao (%) • Dùng dấu ; giữa các vùng", "X, Y, width, height (%) • Use ; between zones"),
                (110, "Lưu và bật vùng", "Save and enable zones"),
                (111, "Tắt vùng", "Disable zones"),
                (112, "Lưu vị trí ứng dụng", "Save app positions"),
                (113, "Khôi phục vị trí", "Restore positions"),
                (120, "Biểu tượng • Xem trước", "Icons • Preview"),
                (122, "Nhập ảnh", "Import image"),
                (126, "WinApril • Thư mục, tệp TXT và nút Start", "WinApril • Folders, TXT files and Start button"),
                (127, "Áp dụng chủ đề", "Apply theme"),
                (128, "Chọn ứng dụng hoặc tệp", "Select apps or files"),
                (129, "Chọn thư mục", "Choose folder"),
                (130, "Hoàn tác trong WinApril", "Undo in WinApril"),
                (131, "Windows • .lnk", "Windows • .lnk"),
                (132, "Windows • Thư mục", "Windows • Folder"),
                (133, "Hoàn tác Windows", "Undo Windows"),
                (
                    134,
                    "Windows • Chỉ thay đổi mục đã chọn sau khi xác nhận.",
                    "Windows • Only selected items change after confirmation.",
                ),
                (2, "Đóng", "Close"),
            ] {
                put(h, i, t(vi, en));
            }
            if let Ok(db) = layout::Layouts::read() {
                for key in db.layouts.keys() {
                    combo(h, 102, CB_ADDSTRING, 0, wide(key).as_ptr() as _);
                }
                let name = db.active.as_deref().unwrap_or(t("Làm việc", "Work"));
                put(h, 102, name);
                put(h, 104, db.layouts.get(name).map_or("0,0,50,100;50,0,50,100", String::as_str));
                put(
                    h,
                    140,
                    if db.active.is_none() {
                        t("Vùng đang tắt", "Zones are off")
                    } else {
                        t("Đang bật vùng", "Zones enabled")
                    },
                );
            }
            for name in artwork::THEMES {
                combo(h, 121, CB_ADDSTRING, 0, wide(name).as_ptr() as _);
            }
            combo(h, 121, CB_SETCURSEL, 0, 0);
            if !icons::preview(h, &mut *p, None) {
                put(h, 140, t("Không thể xem trước", "Preview unavailable"));
            }
            return 1;
        }
        if msg == WM_DESTROY {
            icons::clear(h);
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            return 0;
        }
        if msg==WM_SIZE || msg==0x02E3 || msg==WM_MOUSEWHEEL || msg==WM_VSCROLL {
            let delta=if msg==WM_MOUSEWHEEL {-(wp as i32>>16)/2}
            else if msg==WM_VSCROLL {
                match (wp&65535) as i32 {
                    0=>-32,1=>32,2=>-200,3=>200,
                    4|5=> (wp>>16) as i32-GetScrollPos(h,SB_VERT),
                    6=>-1000,7=>1000,_=>0,
                }
            }else{0};
            view::arrange(h,delta);
            return 1;
        }
        if msg != WM_COMMAND {
            return 0;
        }
        if id == IDCANCEL {
            PostMessageW(GetParent(h),embedded::RETURN,0,0);
            return 1;
        }
        if id == 102 && wp >> 16 == CBN_SELCHANGE as usize {
            let i = combo(h, 102, CB_GETCURSEL, 0, 0);
            let mut key = [0u16; 128];
            let len = combo(h, 102, CB_GETLBTEXTLEN, i as usize, 0);
            if (1..128).contains(&len)
                && combo(h, 102, CB_GETLBTEXT, i as usize, key.as_mut_ptr() as _) == len
                && let Ok(db) = layout::Layouts::read()
                && let Some(rule) = db.layouts.get(&String::from_utf16_lossy(&key[..len as usize]))
            {
                put(h, 104, rule);
            }
            return 1;
        }
        if id == 121 && wp >> 16 != CBN_SELCHANGE as usize {
            return 0;
        }
        if !matches!(id,110..=113|116|121|122|127..=133) {
            return 0;
        }
        let result = if id <= 116 {
            let name = read(h, 102).trim().to_owned();
            let rule = read(h, 104);
            layout::Layouts::read().ok().and_then(|mut db| {
                if id == 116 {
                    if db.layouts.get(&name) != Some(&rule) {
                        return None;
                    }
                    let zone = read(h, 115).parse::<usize>().ok()?.checked_sub(1)?;
                    let path = sys::pick_file(
                        h,
                        t("Chọn ứng dụng để khôi phục vị trí", "Choose application for manual restore"),
                        "Application|*.exe",
                    )?;
                    return db.assign(&name, &path, &sys::window_display(h), zone);
                }
                if id == 112 && !db.layouts.contains_key(&name) {
                    return None;
                }
                if id == 112
                    && !confirm(
                        h,
                        t(
                            "Lưu đường dẫn ứng dụng và thay thế vị trí đã lưu trong bố cục này?",
                            "Save application paths and replace positions in this layout?",
                        ),
                    )
                {
                    return None;
                }
                let add = id == 110 && !db.layouts.contains_key(&name);
                let count = db.change(id, &name, &rule)?;
                if add {
                    combo(h, 102, CB_ADDSTRING, 0, wide(&name).as_ptr() as _);
                }
                Some(count)
            })
        } else if id == 121 || id == 122 {
            let custom = if id == 122 {
                let Some(path) = sys::pick_file(h, t("Chọn ảnh vuông", "Select square artwork"), "PNG, SVG, ICO|*.png;*.svg;*.ico")
                else {
                    return 1;
                };
                Some(PathBuf::from(path))
            } else {
                None
            };
            icons::preview(h, &mut *p, custom).then_some(1)
        } else {
            let images = (*p).images.clone();
            icons::apply(h, id, lang, &images)
        };
        let status = match result {
            Some(_) if id == 110 => t("Đã bật vùng • Giữ Shift khi kéo", "Zones enabled • Hold Shift while dragging").into(),
            Some(_) if id == 111 => t("Đã tắt vùng", "Zones disabled").into(),
            Some(n) if id == 112 || id == 113 => format!("{} {n}", t("Số cửa sổ xử lý", "Windows processed")),
            Some(_) if id == 121 || id == 122 => t("Chỉ xem trước", "Preview only").into(),
            Some(_) if (127..=130).contains(&id) => {
                t("Đã lưu. Mở lại Start hoặc làm mới desktop.", "Saved. Reopen Start or refresh the desktop.").into()
            }
            Some(_) => t("Đã xong", "Done").into(),
            None => t("Chưa áp dụng. Kiểm tra bố cục, tệp hoặc quyền.", "Not applied. Check the layout, files or permissions.").into(),
        };
        put(h, 140, &status);
        1
    }
}

fn preview_zones(h: HWND, item: &windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT, accent: u32) {
    use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
    unsafe {
        let r = item.rcItem;
        let dc = item.hDC;
        FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
        let Some(zones) = winapril::zones::parse(&read(h, 104)) else {
            FrameRect(dc, &r, GetSysColorBrush(COLOR_WINDOWTEXT));
            return;
        };
        let brush = CreateSolidBrush(accent.swap_bytes() >> 8);
        let old = SetBkMode(dc, TRANSPARENT as _);
        let fg = SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT));
        for (i, z) in zones.into_iter().enumerate() {
            let [left, top, right, bottom] = winapril::zones::scale([r.left, r.top, r.right, r.bottom], z);
            let mut cell = RECT { left, top, right, bottom };
            FrameRect(dc, &cell, GetSysColorBrush(COLOR_WINDOWTEXT));
            InflateRect(&mut cell, -1, -1);
            FrameRect(dc, &cell, brush);
            DrawTextW(dc, wide((i + 1).to_string()).as_ptr(), -1, &mut cell, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        SetTextColor(dc, fg);
        SetBkMode(dc, old);
        DeleteObject(brush);
    }
}
