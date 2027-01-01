//! "Tổng quan": each display's wallpaper, and the capture key.

use super::*;

pub(super) fn page(b: &mut Builder, v: &View) {
    let s = &v.settings;
    let wall = &v.wall;
    b.push(848, 84, 140, 38, Kind::Button { primary: false }, b.t("Xem desktop", "Show desktop"), String::new(), Some(Cmd::ShowDesktop));

    b.push(LEFT, 137, 300, 26, Kind::Heading, b.t("Hình nền", "Wallpaper"), String::new(), None);
    b.push(808, 136, 180, 28, Kind::Link, b.t("Quản lý hình nền ›", "Manage wallpapers ›"), String::new(), Some(Cmd::Go(Page::Wallpaper)));
    for (j, tile) in wall.monitors.iter().take(2).enumerate() {
        let x = LEFT + j as i32 * 370;
        let number = tile.number;
        let picture = wallpaper::path(&tile.windows);
        b.push(x, 169, 350, 139, Kind::Screen { number, on: false }, String::new(), picture, Some(Cmd::Wallpaper(j)));
        b.push(x, 318, 170, 30, Kind::Heading, format!("{} {number}", b.t("Màn hình", "Display")), String::new(), None);
        b.push(x + 200, 319, 150, 28, Kind::Link, b.t("Đổi hình nền ›", "Change ›"), String::new(), Some(Cmd::Wallpaper(j)));
    }
    if wall.monitors.is_empty() {
        b.label(LEFT, 225, BODY, Kind::Text, b.t("Chưa đọc được màn hình nào.", "No display reported yet."));
    }
    b.push(LEFT, 368, BODY, 1, Kind::Divider, String::new(), String::new(), None);

    b.push(LEFT - 12, 604, BODY + 24, 80, Kind::Panel, String::new(), String::new(), None);
    b.push(LEFT, 626, 270, 26, Kind::Heading, b.t("Phím chụp vùng", "Capture region key"), String::new(), None);
    b.label(LEFT, 656, 270, Kind::Text, b.t("Chụp một phần màn hình", "Capture part of the screen"));
    let key = match s.capture_key.as_str() {
        _ if v.editing_key == Some(0) => b.t("Nhấn phím… (Esc: huỷ)", "Press keys… (Esc: cancel)"),
        "none" | "" => b.t("Tắt", "Off"),
        k => k.into(),
    };
    b.push(550, 621, 238, 42, Kind::Key, key, String::new(), None);
    b.button(808, 621, 180, b.t("Đổi phím tắt", "Change key"), false, Cmd::EditKey(0));
    for (i, (kind, line)) in key_lines(v).into_iter().take(1).enumerate() {
        b.label(LEFT, 686 + i as i32 * 22, BODY, kind, line);
    }
}
