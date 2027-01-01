//! "Tổng quan": quick actions, what is on, what happened lately, and every display.

use super::*;
use crate::settings::Taskbar;

/// Where the displays start, and how far apart their rows are.
pub(super) const DISPLAYS: i32 = 606;
pub(super) const DISPLAY_ROW: i32 = 150;

pub(super) fn page(b: &mut Builder, v: &View) {
    let s = &v.settings;
    b.push(848, 84, 140, 38, Kind::Button { primary: false }, b.t("Xem desktop", "Show desktop"), String::new(), Some(Cmd::ShowDesktop));

    b.push(LEFT, 130, 300, 24, Kind::Heading, b.t("Thao tác nhanh", "Quick actions"), String::new(), None);
    let clipboard = if s.clipboard { Cmd::ClipboardOpen } else { Cmd::Go(Page::Clipboard) };
    for (i, (vi, en, cmd)) in [
        ("Chụp một vùng", "Capture region", Cmd::Capture(false)),
        ("Chụp toàn màn hình", "Capture screen", Cmd::Capture(true)),
        ("Tải xuống", "Downloads", Cmd::Go(Page::Downloads)),
        ("Lịch sử clipboard", "Clipboard history", clipboard),
    ]
    .into_iter()
    .enumerate()
    {
        let text = b.t(vi, en);
        b.button(LEFT + i as i32 * 185, 160, 177, text, i == 0, cmd);
    }

    b.push(LEFT, 212, 300, 24, Kind::Heading, b.t("Tính năng", "Features"), String::new(), None);
    let on = |b: &Builder, yes: bool| if yes { b.t("Đang bật", "On") } else { b.t("Đang tắt", "Off") };
    let shell = s.taskbar == Taskbar::WinApril;
    let running = if s.paused { b.t("Tạm dừng", "Paused") } else { b.t("Đang chạy", "Running") };
    for (i, (vi, en, good, state, page)) in [
        ("Thanh tác vụ WinApril", "WinApril taskbar", shell, on(b, shell), Page::Taskbar),
        ("Lịch sử clipboard", "Clipboard history", s.clipboard && !s.clipboard_paused, on(b, s.clipboard && !s.clipboard_paused), Page::Clipboard),
        ("Hình nền động", "Live wallpaper", !s.paused, running, Page::Wallpaper),
        ("Khởi động cùng Windows", "Start with Windows", s.autostart, on(b, s.autostart), Page::Components),
        ("Vùng cửa sổ", "Window zones", v.tools.zones_on, on(b, v.tools.zones_on), Page::Tools),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = (LEFT + (i as i32 % 2) * 370, 240 + (i as i32 / 2) * 50);
        b.push(x, y, 362, 44, Kind::Panel, String::new(), String::new(), None);
        b.push(x + 12, y + 10, 190, 24, Kind::Text, b.t(vi, en), String::new(), None);
        b.push(x + 204, y + 8, 90, 28, Kind::Badge { good }, state, String::new(), None);
        b.push(x + 298, y + 8, 60, 28, Kind::Link, b.t("Mở ›", "Open ›"), String::new(), Some(Cmd::Go(page)));
    }

    b.push(LEFT, 402, 270, 26, Kind::Heading, b.t("Phím chụp vùng", "Capture region key"), String::new(), None);
    let key = match s.capture_key.as_str() {
        _ if v.editing_key == Some(0) => b.t("Nhấn phím… (Esc: huỷ)", "Press keys… (Esc: cancel)"),
        "none" | "" => b.t("Tắt", "Off"),
        k => k.into(),
    };
    b.push(550, 394, 238, 42, Kind::Key, key, String::new(), None);
    b.button(808, 394, 180, b.t("Đổi phím tắt", "Change key"), false, Cmd::EditKey(0));
    for (kind, line) in key_lines(v).into_iter().take(1) {
        b.label(LEFT, 442, BODY, kind, line);
    }

    b.push(LEFT, 470, 300, 24, Kind::Heading, b.t("Hoạt động gần đây", "Recent activity"), String::new(), None);
    let jobs = &v.downloads.queue.jobs;
    if jobs.is_empty() {
        b.label(
            LEFT,
            502,
            BODY,
            Kind::Text,
            b.t(
                "Chưa có gì. Sao chép một liên kết, mở Tải xuống rồi bấm “Tải liên kết đã sao chép”.",
                "Nothing yet. Copy a link, open Downloads and press “Download copied links”.",
            ),
        );
    }
    // the latest thing that happened, not the latest added
    let when = |job: &crate::downloads::Job| job.added.max(job.finished);
    let mut recent: Vec<_> = jobs.iter().collect();
    recent.sort_by_key(|job| std::cmp::Reverse(when(job)));
    for (i, job) in recent.into_iter().take(3).enumerate() {
        let y = 498 + i as i32 * 30;
        let live = v.downloads.live.iter().find(|l| l.id == job.id);
        let name = live.map(|l| l.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&job.name);
        b.push(LEFT, y, 372, 28, Kind::Quiet, name.into(), "left".into(), Some(Cmd::Go(Page::Downloads)));
        let mut state = downloads::state(b, job, live);
        if when(job) > 0 {
            state = format!("{state}  ·  {}", downloads::since(b, when(job)));
        }
        b.push(LEFT + 384, y + 4, BODY - 384, 22, Kind::Text, state, String::new(), None);
    }

    let monitors = &v.wall.monitors;
    b.push(LEFT, 574, 300, 26, Kind::Heading, b.t("Màn hình", "Displays"), String::new(), None);
    b.push(808, 573, 180, 28, Kind::Link, b.t("Quản lý hình nền ›", "Manage wallpapers ›"), String::new(), Some(Cmd::Go(Page::Wallpaper)));
    for (j, tile) in monitors.iter().enumerate() {
        let (x, y) = (LEFT + (j as i32 % 2) * 370, DISPLAYS + (j as i32 / 2) * DISPLAY_ROW);
        let number = tile.number;
        let picture = wallpaper::path(&tile.windows);
        b.push(x, y, 362, 104, Kind::Screen { number, on: false }, String::new(), picture, Some(Cmd::Wallpaper(j)));
        b.push(x, y + 110, 170, 30, Kind::Heading, format!("{} {number}", b.t("Màn hình", "Display")), String::new(), None);
        b.push(x + 212, y + 111, 150, 28, Kind::Link, b.t("Đổi hình nền ›", "Change ›"), String::new(), Some(Cmd::Wallpaper(j)));
    }
    if monitors.is_empty() {
        b.label(LEFT, 630, BODY, Kind::Text, b.t("Chưa đọc được màn hình nào.", "No display reported yet."));
    }
}
