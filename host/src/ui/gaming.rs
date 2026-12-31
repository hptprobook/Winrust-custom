//! "Màn hình game": what the display shows now, three profiles, and the game that switches between them.

use super::*;
use crate::profiles::{Action, Mode as Display, VALORANT};

pub fn names(lang: Lang) -> [&'static str; 3] {
    [lang.pick("Mặc định", "Default"), lang.pick("Thi đấu", "Competitive"), lang.pick("Tiết kiệm", "Saving")]
}

/// "1920 × 1080 · 240 Hz"
pub fn mode_text(m: &Display) -> String {
    format!("{} × {} · {}", m.w, m.h, rate(m))
}

/// The exact rate: whole numbers stay whole, 59.94 keeps its digits.
pub fn rate(m: &Display) -> String {
    let hz = format!("{:.3}", m.n as f64 / m.d.max(1) as f64);
    format!("{} Hz", hz.trim_end_matches('0').trim_end_matches('.'))
}

fn resolution(m: &Display) -> String {
    let aspect = [(16, 9), (16, 10), (4, 3), (5, 4), (21, 9)].iter().find(|(a, b)| m.w * b == m.h * a);
    match aspect {
        Some((a, b)) => format!("{} × {} ({a}:{b})", m.w, m.h),
        None => format!("{} × {}", m.w, m.h),
    }
}

/// The resolution and refresh lists, at the given (x, width).
pub(super) fn mode_selects(b: &mut Builder, v: &View, y: i32, at: &[(i32, i32); 2]) {
    let d = &v.display;
    let (size, hz) = if d.mode.valid() { (resolution(&d.mode), rate(&d.mode)) } else { ("—".into(), "—".into()) };
    let lists = [(b.t("Độ phân giải", "Resolution"), size, Action::Resolution), (b.t("Tần số quét", "Refresh rate"), hz, Action::Rate)];
    for (&(x, w), (label, value, action)) in at.iter().zip(lists) {
        b.label(x, y - 28, w, Kind::Field, label);
        b.push(x, y, w, 42, Kind::Dropdown, value, String::new(), Some(Cmd::Display(action)));
    }
}

/// The 15 second question after a change.
pub(super) fn confirm(b: &mut Builder, v: &View, y: i32) {
    let seconds = v.display.seconds.unwrap_or(0);
    b.push(LEFT, y, BODY, 92, Kind::Panel, String::new(), String::new(), None);
    b.push(LEFT + 18, y + 14, 340, 26, Kind::Heading, b.t("Giữ chế độ hiển thị này?", "Keep this display mode?"), String::new(), None);
    b.label(LEFT + 18, y + 50, 340, Kind::Text, b.t("Tự khôi phục nếu bạn không xác nhận.", "Reverts unless you confirm."));
    let keep = format!("{} ({seconds} s)", b.t("Giữ thay đổi", "Keep changes"));
    b.button(LEFT + 370, y + 26, 190, keep, true, Cmd::Display(Action::Keep));
    b.button(LEFT + 570, y + 26, 132, b.t("Hoàn tác", "Revert"), false, Cmd::Display(Action::Undo));
}

pub(super) fn page(b: &mut Builder, v: &View) {
    let d = &v.display;
    let names = names(b.lang);
    let cmd = |a| Some(Cmd::Display(a));
    let waiting = d.seconds.is_some();

    b.push(LEFT, 141, BODY, 86, Kind::Panel, String::new(), String::new(), None);
    b.push(LEFT + 20, 168, 32, 32, Kind::Icon { page: Page::Gaming }, String::new(), String::new(), None);
    let monitor = if d.number == 0 {
        b.t("Không có màn hình phù hợp", "No eligible monitor")
    } else {
        format!("{} {} · DISPLAY{}  ▾", b.t("Màn hình", "Monitor"), d.number, d.number)
    };
    b.push(LEFT + 70, 152, 260, 28, Kind::Quiet, monitor, "left".into(), cmd(Action::Monitor).filter(|_| !waiting));
    if d.current.valid() {
        let text = format!("{} {}", b.t("Đang dùng", "Using"), mode_text(&d.current));
        b.push(LEFT + 70, 186, 450, 28, Kind::Heading, text, String::new(), None);
    }
    if !waiting {
        b.button(835, 163, 133, b.t("Quét lại", "Rescan"), false, Cmd::Display(Action::Scan));
    }

    let preset = &d.presets[d.slot.min(2)];
    let saved = preset.mode.valid();
    if waiting {
        confirm(b, v, 262);
    } else {
        b.label(LEFT, 256, 225, Kind::Field, b.t("Cấu hình đã lưu", "Saved profile"));
        let active = if d.active[d.slot.min(2)] { b.t(" · đang dùng", " · in use") } else { String::new() };
        b.push(LEFT, 284, 225, 42, Kind::Dropdown, format!("{}{active}", names[d.slot.min(2)]), String::new(), Some(Cmd::ProfileMenu));
        mode_selects(b, v, 284, &[(513, 225), (758, 230)]);
        let stored = if saved { format!("{} {}", b.t("Đã lưu", "Saved"), mode_text(&preset.mode)) } else { b.t("Cấu hình chưa lưu", "Profile is empty") };
        b.label(LEFT, 348, 350, Kind::Text, stored);
        if d.mode.valid() {
            let chosen = format!("{} {}", b.t("Đang chọn", "Selected"), mode_text(&d.mode));
            b.label(638, 348, 350, Kind::Warning, chosen);
        }
        b.push(LEFT, 390, 206, 41, Kind::Link, b.t("Khôi phục ban đầu", "Restore original"), String::new(), cmd(Action::Undo));
        b.button(613, 390, 175, b.t("Lưu cấu hình", "Save profile"), false, Cmd::Display(Action::Save));
        b.button(808, 390, 180, b.t("Áp dụng", "Apply"), true, Cmd::Display(Action::Apply));
    }
    b.push(LEFT, 462, BODY, 1, Kind::Divider, String::new(), String::new(), None);

    let still = |a| cmd(a).filter(|_| !waiting);
    let bound = crate::profiles::Presets { slots: d.presets.clone(), selected: d.slot }.bound();
    let auto = &d.presets[bound];
    let game = auto.game.rsplit(['\\', '/']).next().unwrap_or_default();
    let game = if game.is_empty() || game.eq_ignore_ascii_case(VALORANT) { "VALORANT" } else { game };
    b.push(LEFT, 488, 300, 28, Kind::Heading, b.t("Tự động và phím tắt", "Automation and keys"), String::new(), None);
    let text = format!("{} {game}", b.t("Tự áp dụng khi mở", "Apply when opening"));
    b.push(638, 487, 350, 32, Kind::Switch { on: auto.auto }, text, String::new(), still(Action::Auto));
    b.push(LEFT, 520, 124, 26, Kind::Link, b.t("Chọn trò chơi ›", "Choose game ›"), String::new(), still(Action::GameMenu));

    b.label(LEFT, 550, 350, Kind::Field, b.t("Phím áp dụng cấu hình", "Apply-profile key"));
    let key = match v.settings.gaming_key.as_str() {
        _ if v.editing_key == Some(4) => b.t("Nhấn phím… (Esc: huỷ)", "Press keys… (Esc: cancel)"),
        "none" | "" => b.t("Tắt", "Off"),
        k => k.into(),
    };
    b.push(LEFT, 576, 350, 42, Kind::Dropdown, key, String::new(), (!waiting).then_some(Cmd::EditKey(4)));
    let label = format!("{} {game}", b.t("Cấu hình cho", "Profile for"));
    b.label(638, 550, 350, Kind::Field, label);
    b.push(638, 576, 350, 42, Kind::Dropdown, names[bound].into(), String::new(), still(Action::AutoSlot));

    let hint = b.t("Kéo giãn đặt trong phần mềm GPU:", "Stretching is set in the GPU software:");
    b.label(LEFT, 630, BODY, Kind::Text, format!("{hint} NVIDIA · Full-screen   AMD · Full panel   Intel · Stretched"));
    let note = b.t("WinApril chỉ đổi chế độ màn hình Windows. Trò chơi quyết định góc nhìn và tỉ lệ nhân vật.", "WinApril only changes the Windows display mode. The game decides view and proportions.");
    b.label(LEFT, 652, BODY, Kind::Text, note);
    if !waiting && !d.notice.is_empty() {
        b.push(LEFT, 678, BODY, 36, Kind::Notice, d.notice.clone(), String::new(), None);
    } else if let Some((kind, line)) = key_lines(v).into_iter().next() {
        b.label(LEFT, 684, BODY, kind, line);
    }
}
