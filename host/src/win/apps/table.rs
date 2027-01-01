use super::*;
use std::{
    collections::HashMap,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    UI::Shell::ExtractIconExW,
};

pub(super) struct Icon(isize);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0 as HICON);
        }
    }
}
// Only inspect files on fixed local drives. Never follow installer-provided links.
pub(super) fn icon(source: &str) -> Option<Icon> {
    let (file, index) = source
        .rsplit_once(',')
        .and_then(|(f, n)| Some((f, n.trim().parse::<i32>().ok()?)))
        .unwrap_or((source, 0));
    let path = Path::new(file.trim().trim_matches('"'));
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let root = path.ancestors().last()?;
    if unsafe { GetDriveTypeW(wide(root).as_ptr()) } != 3 {
        return None;
    }
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if std::fs::symlink_metadata(part).ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return None;
        }
    }
    if !path.is_file() || index == -1 {
        return None;
    }
    let mut handle = null_mut();
    unsafe {
        ExtractIconExW(wide(path).as_ptr(), index, &mut handle, null_mut(), 1);
    }
    (!handle.is_null()).then(|| Icon(handle as isize))
}

pub(super) fn scope(a: &App, l: Lang) -> &'static str {
    if a.id.starts_with("HKCU:") {
        l.pick("Cá nhân", "User")
    } else if a.id.starts_with("HKLM:") {
        l.pick("Toàn máy", "Machine")
    } else if a.id.starts_with("APPX:") {
        "Store"
    } else {
        "—"
    }
}
pub(super) unsafe fn images(
    list: HWND,
    icons: &HashMap<String, Option<Icon>>,
) -> HashMap<String, i32> {
    let size = scale(list, 28);
    let images = ImageList_Create(size, size, ILC_COLOR32 | ILC_MASK, 1, 16);
    let mut indices = HashMap::new();
    if images != 0 {
        ImageList_ReplaceIcon(images, -1, LoadIconW(null_mut(), IDI_APPLICATION));
        for (key, icon) in icons {
            if let Some(icon) = icon {
                let i = ImageList_ReplaceIcon(images, -1, icon.0 as HICON);
                indices.insert(key.clone(), i.max(0));
            }
        }
    }
    let old = SendMessageW(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, images);
    if old != 0 {
        ImageList_Destroy(old);
    }
    indices
}
pub(super) unsafe fn headers(list: HWND, l: Lang, sort: u8, desc: bool, init: bool) {
    for (i, label) in [
        l.pick("Ứng dụng", "Application"),
        l.pick("Nhà phát hành", "Publisher"),
        l.pick("Phiên bản", "Version"),
        l.pick("Phạm vi", "Scope"),
    ]
    .iter()
    .enumerate()
    {
        let mut text = wide(format!(
            "{label}{}",
            if i != sort as usize {
                ""
            } else if desc {
                " ↓"
            } else {
                " ↑"
            }
        ));
        let mut col = LVCOLUMNW {
            mask: LVCF_TEXT,
            pszText: text.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(
            list,
            if init {
                LVM_INSERTCOLUMNW
            } else {
                LVM_SETCOLUMNW
            },
            i,
            &mut col as *mut _ as _,
        );
    }
}
pub(super) unsafe fn row(
    list: HWND,
    i: usize,
    a: &App,
    l: Lang,
    image: i32,
    selected: bool,
) -> bool {
    for (j, value) in [a.name.as_str(), &a.publisher, &a.version, scope(a, l)]
        .iter()
        .enumerate()
    {
        let mut text = wide(*value);
        let mut item = LVITEMW {
            mask: LVIF_TEXT | LVIF_IMAGE,
            iItem: i as i32,
            iSubItem: j as i32,
            iImage: image,
            pszText: text.as_mut_ptr(),
            ..Default::default()
        };
        if j == 0 && selected {
            item.mask |= LVIF_STATE;
            item.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
            item.state = item.stateMask;
        }
        let result = SendMessageW(
            list,
            if j == 0 {
                LVM_INSERTITEMW
            } else {
                LVM_SETITEMTEXTW
            },
            i,
            &mut item as *mut _ as _,
        );
        if j == 0 && result != i as isize {
            return false;
        }
    }
    if selected {
        SendMessageW(list, LVM_ENSUREVISIBLE, i, 0);
    }
    true
}
pub(super) unsafe fn scale(h: HWND, n: i32) -> i32 {
    n * GetDpiForWindow(h).max(96) as i32 / 96
}
pub(super) unsafe fn layout(h: HWND) {
    if GetDlgItem(h, 13).is_null() {
        return;
    }
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let s = |n| scale(h, n);
    if r.right<s(360) || r.bottom<s(256) {return}
    let width = r.right - s(48);
    let bottom = r.bottom - s(20);
    let place = |id, x, y, w, ht| {
        MoveWindow(GetDlgItem(h, id), x, y, w, ht, 1);
    };
    if r.right<s(760) || r.bottom<s(560) {
        let pad=s(12);
        let full=r.right-pad*2;
        let half=(full-s(8))/2;
        let short=r.bottom<s(430);
        let top=s(if short{4}else{12});
        place(1,pad,top,full-s(102),s(32));
        place(13,r.right-pad-s(98),top,s(98),s(32));
        place(12,pad,top+s(36),half,s(30));
        place(3,pad+half+s(8),top+s(36),half,s(30));
        place(4,pad,top+s(72),full-s(142),s(30));
        place(5,r.right-pad-s(136),top+s(72),s(136),s(190));
        let footer=r.bottom-s(if short{116}else{166});
        let list_top=top+s(108);
        place(6,pad,list_top,full,(footer-list_top).max(s(30)));
        place(7,pad,top+s(72),full,footer-top-s(72));
        place(8,pad,footer+s(4),full,r.bottom-footer-s(78));
        place(9,pad,r.bottom-s(72),full,s(24));
        place(11,pad,r.bottom-s(44),half,s(36));
        place(10,pad+half+s(8),r.bottom-s(44),half,s(36));
        for (i,pct) in [37,25,18,20].iter().enumerate() {
            SendMessageW(GetDlgItem(h,6),LVM_SETCOLUMNWIDTH,i,((full-s(24))*pct/100) as _);
        }
        return
    }
    place(1, s(24), s(16), width - s(150), s(36));
    place(13, r.right - s(154), s(16), s(130), s(34));
    place(12, s(24), s(60), s(148), s(34));
    place(3, s(180), s(60), s(160), s(34));
    place(4, s(24), s(106), width - s(188), s(32));
    place(5, r.right - s(200), s(106), s(176), s(190));
    for (id, y) in [(7, 106), (6, 150)] {
        place(id, s(24), s(y), width, bottom - s(180 + y));
    }
    let list = GetDlgItem(h, 6);
    let available = width - s(26);
    for (i, pct) in [37, 27, 20, 16].iter().enumerate() {
        SendMessageW(list, LVM_SETCOLUMNWIDTH, i, (available * pct / 100) as _);
    }
    place(8, s(24), bottom - s(168), width, s(104));
    place(
        9,
        s(24),
        bottom - s(52),
        width
            - s(if IsWindowVisible(GetDlgItem(h, 11)) != 0 {
                388
            } else {
                200
            }),
        s(52),
    );
    place(11, r.right - s(400), bottom - s(40), s(184), s(40));
    place(10, r.right - s(208), bottom - s(40), s(184), s(40));
}
pub(super) unsafe fn fonts(h: HWND) -> [HFONT; 2] {
    let make = |size, weight| {
        CreateFontW(
            -scale(h, size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    };
    let fonts = [make(16, 400), make(24, 600)];
    for id in 1..=13 {
        SendMessageW(
            GetDlgItem(h, id),
            WM_SETFONT,
            fonts[usize::from(id == 1)] as _,
            1,
        );
    }
    fonts
}
