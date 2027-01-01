//! Modeless child dialog. Reuse the resource control IDs and the existing command handlers.
use super::*;
use windows_sys::Win32::{Foundation::RECT, UI::Controls::SetScrollInfo};

pub(super) unsafe fn arrange(h: HWND, delta: i32) {
    unsafe {
        let mut area = RECT::default();
        GetClientRect(h, &mut area);
        let dpi = GetDpiForWindow(h).max(96) as i32;
        let px = |n: i32| n * dpi / 96;
        let width = area.right * 96 / dpi;
        if width < 280 {
            return;
        }
        let mut info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as _,
            fMask: SIF_ALL,
            ..Default::default()
        };
        GetScrollInfo(h, SB_VERT, &mut info);
        let narrow = width < 610;
        let height = if narrow { 960 } else { 704 };
        info.nMax = height - 1;
        info.nPage = (area.bottom * 96 / dpi) as u32;
        info.nPos = info.nPos.saturating_add(delta);
        info.fMask = SIF_PAGE | SIF_RANGE | SIF_POS | SIF_DISABLENOSCROLL;
        let scroll = SetScrollInfo(h, SB_VERT, &info, 1);
        let place = |id, x, y, w, ht| {
            MoveWindow(GetDlgItem(h, id), px(x), px(y - scroll), px(w), px(ht), 1);
        };
        let full = width - 48;
        let half = (full - 8) / 2;
        let pair = |id, y| {
            place(id, 24, y, half, 36);
            place(id + 1, 32 + half, y, half, 36);
        };
        let off = if narrow { 88 } else { 0 };
        place(100, 8, 4, width - 16, 310 + off);
        place(101, 24, 32, 80, 26);
        let span = if narrow { full } else { full - 144 };
        place(102, 104, 26, span - 80, 160);
        place(103, 24, 64, span, 38);
        place(104, 24, 106, span, 32);
        place(
            117,
            if narrow { 24 } else { width - 156 },
            if narrow { 144 } else { 26 },
            if narrow { full } else { 132 },
            if narrow { 80 } else { 112 },
        );
        pair(110, 152 + off);
        pair(112, 196 + off);
        place(114, 24, 251 + off, 80, 26);
        place(115, 104, 244 + off, 46, 34);
        place(116, 158, 244 + off, full - 134, 36);
        let y = 326 + off;
        let extra = if narrow { 164 } else { 0 };
        place(120, 8, y, width - 16, 304 + extra);
        place(121, 24, y + 28, if narrow { half } else { full - 314 }, 180);
        place(
            122,
            if narrow { 32 + half } else { width - 330 },
            y + 28,
            if narrow { half } else { 132 },
            34,
        );
        for k in 0..3 {
            place(
                123 + k,
                if narrow {
                    24 + k * 56
                } else {
                    width - 180 + k * 52
                },
                y + if narrow { 68 } else { 24 },
                48,
                44,
            );
        }
        let b = y + if narrow { 120 } else { 80 };
        place(126, 24, b, full, 32);
        if narrow {
            for i in 0..4 {
                place(127 + i, 24, b + 36 + 40 * i, full, 36);
            }
        } else {
            pair(127, b + 36);
            pair(129, b + 78);
        }
        let c = b + if narrow { 198 } else { 120 };
        let third = (full - 16) / 3;
        for i in 0..3 {
            place(131 + i, 24 + (third + 8) * i, c, third, 44);
        }
        place(134, 24, c + 54, full, 42);
        place(140, 16, height - 64, width - 156, 56);
        place(IDCANCEL, width - 132, height - 60, 116, 38);
    }
}
