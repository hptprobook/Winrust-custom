//! The settings pages made of rows: what it is on the left, the control on the right.

use super::*;

/// The soft surface and the name of one row.
fn row(b: &mut Builder, y: i32, h: i32, text: String, sub: String) {
    b.push(LEFT, y, BODY, h, Kind::Panel, String::new(), String::new(), None);
    let top = if sub.is_empty() { y + (h - 24) / 2 } else { y + h / 2 - 24 };
    b.push(LEFT + 18, top, 300, 24, Kind::Heading, text, String::new(), None);
    if !sub.is_empty() {
        b.label(LEFT + 18, top + 26, 300, Kind::Text, sub);
    }
}

/// A whole row that turns something on or off.
fn toggle(b: &mut Builder, y: i32, text: String, sub: String, on: bool, cmd: Switch) {
    b.push(LEFT, y, BODY, 70, Kind::Toggle { on }, text, sub, Some(Cmd::Flip(cmd)));
}

/// On when every display pauses; turning it sets all of them.
fn all_pause(v: &View) -> bool {
    if v.wall.monitors.is_empty() { v.settings.pause_fullscreen } else { v.wall.monitors.iter().all(|t| t.pause) }
}

fn subtitle(b: &mut Builder, vi: &str, en: &str) {
    let text = b.t(vi, en);
    b.label(LEFT, 137, BODY, Kind::Text, text);
}

/// The shortcut `i` in a row: the key (press to change) and "off".
fn key_row(b: &mut Builder, v: &View, i: usize, y: i32, h: i32, vi: &str, en: &str) {
    let s = &v.settings;
    let key = [&s.capture_key, &s.screen_key, &s.pause_key, &s.panel_key, &s.clipboard_key, &s.mic_key][i];
    row(b, y, h, b.t(vi, en), String::new());
    let text = match key.as_str() {
        _ if v.editing_key == Some(i) => b.t("Nhấn phím… (Esc: huỷ)", "Press keys… (Esc: cancel)"),
        "none" | "" => b.t("Tắt", "Off"),
        k => k.to_string(),
    };
    let top = y + (h - 41) / 2;
    b.button(LEFT + 396, top, 222, text, v.editing_key == Some(i), Cmd::EditKey(i));
    b.button(LEFT + 628, top, 76, b.t("Tắt", "Off"), false, Cmd::ClearKey(i));
}

pub(super) fn page(b: &mut Builder, v: &View, page: Page) {
    let s = &v.settings;
    let winapril = s.taskbar == Taskbar::WinApril;
    match page {
        Page::Capture => {
            subtitle(b, "Chụp, vẽ và lưu ảnh màn hình.", "Capture, draw and save screenshots.");
            for (i, (vi, en, whole)) in [("Chụp vùng chọn", "Capture region", false), ("Chụp toàn màn hình", "Capture full screen", true)].into_iter().enumerate() {
                let y = 169 + i as i32 * 76;
                key_row(b, v, i, y, 70, vi, en);
                b.button(LEFT + 280, y + 14, 106, b.t("Chụp", "Capture"), !whole, Cmd::Capture(whole));
            }
            row(b, 321, 70, b.t("Bút vẽ", "Pen"), String::new());
            for (i, (color, vi, en)) in PEN_COLORS.into_iter().enumerate() {
                let text = b.t(vi, en);
                b.push(LEFT + 200 + i as i32 * 40, 340, 32, 32, Kind::Dot { color, on: color == s.pen_color }, text, String::new(), Some(Cmd::PenColor(color)));
            }
            if !PEN_COLORS.iter().any(|c| c.0 == s.pen_color) {
                b.push(LEFT + 520, 340, 32, 32, Kind::Dot { color: s.pen_color, on: true }, b.t("Màu riêng", "Custom"), String::new(), Some(Cmd::PenCustom));
            }
            b.button(LEFT + 564, 336, 140, b.t("Màu khác…", "Other color…"), false, Cmd::PenCustom);
            let text = format!("{}: {} px", b.t("Độ dày nét", "Line thickness"), s.pen_thickness);
            b.push(LEFT, 397, BODY, 70, Kind::Slider { value: s.pen_thickness, max: MAX_THICKNESS }, text, String::new(), Some(Cmd::Thickness));
            let folder = if s.save_folder.is_empty() { b.t("Theo lần lưu gần nhất", "Wherever you saved last") } else { s.save_folder.clone() };
            row(b, 473, 70, b.t("Thư mục lưu ảnh", "Save folder"), folder);
            b.button(LEFT + 396, 488, 150, b.t("Chọn thư mục…", "Choose folder…"), false, Cmd::Folder);
            if !s.save_folder.is_empty() {
                b.button(LEFT + 554, 488, 150, b.t("Bỏ cố định", "Unfix folder"), false, Cmd::FolderDefault);
            }
            b.button(LEFT, 557, 260, b.t("Nút trên thanh công cụ…", "Toolbar buttons…"), false, Cmd::Go(Page::Toolbar));
            for (i, (kind, line)) in key_lines(v).into_iter().take(3).enumerate() {
                b.label(LEFT, 610 + i as i32 * 24, BODY, kind, line);
            }
        }
        Page::Toolbar => {
            subtitle(b, "Bật/tắt từng nút; mũi tên để đổi thứ tự. Phím tắt của nút ẩn vẫn dùng được.", "Show or hide buttons; arrows reorder them. Hidden tools keep their shortcuts.");
            let rows = TOOLS.len().div_ceil(2);
            let w = (BODY - 16) / 2;
            for (position, &(tool, shown)) in s.toolbar.0.iter().enumerate() {
                let x = LEFT + (position / rows) as i32 * (w + 16);
                let y = 169 + (position % rows) as i32 * 42;
                let text = format!("{}. {}", position + 1, b.t(TOOLS[tool].vi, TOOLS[tool].en));
                b.push(x, y, w - 88, 38, Kind::Toggle { on: shown }, text, String::new(), Some(Cmd::ToolShow(position)));
                b.push(x + w - 82, y, 38, 38, Kind::Button { primary: false }, "↑".into(), String::new(), Some(Cmd::ToolShift(position, false)));
                b.push(x + w - 40, y, 38, 38, Kind::Button { primary: false }, "↓".into(), String::new(), Some(Cmd::ToolShift(position, true)));
            }
            b.button(LEFT, 660, 260, b.t("Khôi phục mặc định", "Restore the defaults"), false, Cmd::ToolReset);
            b.button(LEFT + 272, 660, 200, b.t("Thử chụp", "Try a capture"), true, Cmd::Capture(false));
        }
        Page::Shortcuts => {
            subtitle(b, "Nhấn vào phím để đổi.", "Press a key box to change it.");
            let names = [
                ("Chụp vùng chọn", "Capture region"),
                ("Chụp toàn màn hình", "Capture full screen"),
                ("Tạm dừng hình nền", "Pause wallpaper"),
                ("Mở bảng điều khiển", "Open the control panel"),
                ("Lịch sử bộ nhớ tạm", "Clipboard history"),
                ("Bật/tắt mic mặc định", "Toggle default microphone"),
            ];
            for (i, (vi, en)) in names.into_iter().enumerate() {
                key_row(b, v, i, 164 + i as i32 * 54, 50, vi, en);
            }
            b.button(LEFT, 505, 260, b.t("Khôi phục cấu hình mẫu", "Restore the default keys"), false, Cmd::ResetKeys);
            for (i, (kind, line)) in key_lines(v).into_iter().take(4).enumerate() {
                b.label(LEFT, 553 + i as i32 * 23, BODY, kind, line);
            }
        }
        Page::Performance => {
            subtitle(b, "Khi nào hình nền động tạm dừng.", "When live wallpapers pause.");
            toggle(b, 185, b.t("Ứng dụng toàn màn hình", "Full-screen apps"), b.t("Tạm dừng video nền khi có ứng dụng toàn màn hình, cho mọi màn hình", "Pause video wallpapers behind a full-screen app, on every display"), all_pause(v), Switch::PauseFullscreen);
            toggle(b, 264, b.t("Dùng pin", "On battery"), b.t("Tạm dừng hình nền động khi rút sạc", "Pause live wallpapers when unplugged"), s.pause_battery, Switch::PauseBattery);
            toggle(b, 343, b.t("Chế độ tiết kiệm pin", "Battery saver"), b.t("Tạm dừng hình nền động; hiệu ứng luôn tự giảm", "Pause live wallpapers; effects are always reduced"), s.pause_saver, Switch::PauseSaver);
        }
        Page::Taskbar => {
            // a small drawing of the choices below
            b.push(LEFT, 141, BODY, 130, Kind::Panel, String::new(), String::new(), None);
            b.push(LEFT + 18, 153, 200, 18, Kind::Group, b.t("XEM TRƯỚC", "PREVIEW"), String::new(), None);
            let inset = if winapril && v.floating { 14 } else { 0 };
            let (x, y, w) = (LEFT + 18 + inset, 222 - inset / 2, BODY - 36 - 2 * inset);
            b.push(x, y, w, 36, Kind::Key, String::new(), String::new(), None);
            let start = if winapril && v.align_left { x + 12 } else { x + w / 2 - 66 };
            for i in 0..5 {
                b.push(start + i * 28, y + 8, 20, 20, Kind::Button { primary: i == 0 }, String::new(), String::new(), None);
            }
            toggle(b, 285, b.t("Thanh tác vụ WinApril", "WinApril taskbar"), b.t("Thay thanh tác vụ và menu Start bằng WinRust", "Replace the taskbar and Start with WinRust"), winapril, Switch::WinAprilShell);
            toggle(b, 364, b.t("Thanh tác vụ nổi", "Floating taskbar"), b.t("Tách khỏi mép màn hình, bo góc", "Detached from the screen edge, rounded"), v.floating, Switch::Floating);
            toggle(b, 443, b.t("Căn trái menu Start", "Start aligned left"), b.t("Tắt: nút Start và ứng dụng nằm giữa", "Off: Start and apps sit in the middle"), v.align_left, Switch::AlignLeft);
        }
        Page::Components => {
            subtitle(b, "Bật hoặc tắt từng phần.", "Turn parts on or off.");
            toggle(b, 169, b.t("Thanh tác vụ và Start WinApril", "WinApril taskbar and Start"), "WinRust".into(), winapril, Switch::WinAprilShell);
            toggle(b, 248, b.t("Biểu tượng desktop WinApril", "WinApril icons"), b.t("Cần thanh tác vụ WinApril", "Needs the WinApril taskbar"), s.desktop_icons, Switch::DesktopIcons);
            toggle(b, 327, b.t("Khởi động cùng Windows", "Start with Windows"), String::new(), s.autostart, Switch::Autostart);
            for (i, status) in v.status.iter().take(4).enumerate() {
                b.label(LEFT, 414 + i as i32 * 26, BODY, Kind::Text, status.clone());
            }
            b.button(LEFT, 578, 260, "Window Manager & Icons".into(), true, Cmd::Go(Page::Tools));
            b.button(LEFT + 422, 530, 230, b.t("Quản lý ứng dụng", "Manage apps"), true, Cmd::ManageApps);
            b.button(LEFT, 530, 220, b.t("Khởi động lại thành phần", "Restart the parts"), false, Cmd::RestartParts);
            b.button(LEFT + 232, 530, 180, b.t("Mở tệp cài đặt", "Open settings file"), false, Cmd::SettingsFile);
        }
        Page::Explorer => {
            subtitle(b, "Trình quản lý tệp rust-explorer, dùng chung màu chủ đề.", "The rust-explorer file manager, in the shared theme.");
            row(b, 185, 70, "Explorer".into(), String::new());
            b.button(LEFT + 464, 200, 240, b.t("Mở Explorer nâng cấp", "Open the upgraded Explorer"), true, Cmd::OpenExplorer);
            b.label(LEFT, 280, BODY, Kind::Text, b.t("Explorer mở ở cửa sổ riêng. Cũng mở được từ menu khay (chuột phải vào biểu tượng).", "Explorer opens in its own window. The tray menu (right click the icon) opens it too."));
        }
        Page::Recovery => {
            subtitle(b, "Trả lại thanh tác vụ, hình nền Windows và tắt tự khởi động.", "Give back the taskbar and Windows wallpaper, and turn off autostart.");
            row(b, 185, 70, b.t("Trở về Windows", "Back to Windows"), String::new());
            b.button(LEFT + 404, 200, 300, b.t("Trở về và tắt tự khởi động", "Restore, no autostart"), true, Cmd::Restore(true));
            b.label(LEFT, 280, BODY, Kind::Heading, b.t("Những gì được đặt lại", "What is reset"));
            for (i, (vi, en)) in [
                ("• Thanh tác vụ và menu Start trở về của Windows", "• The Windows taskbar and Start menu return"),
                ("• Hình nền Windows đã chọn trong WinApril bị bỏ, trên mọi màn hình", "• The Windows wallpaper chosen in WinApril is removed, on every display"),
                ("• WinApril không còn khởi động cùng Windows", "• WinApril no longer starts with Windows"),
                ("Bạn được hỏi lại trước khi đặt. Tệp ảnh, video và cài đặt khác được giữ nguyên.", "You are asked first. Your files and other settings are kept."),
            ]
            .into_iter()
            .enumerate()
            {
                b.label(LEFT, 316 + i as i32 * 28, BODY, Kind::Text, b.t(vi, en));
            }
        }
        Page::Update => update(b, &v.update),
        Page::Devices => devices(b, v),
        Page::Downloads | Page::Overview | Page::Wallpaper | Page::Library | Page::Clipboard | Page::Canvas | Page::Tools => {}
    }
}

fn devices(b: &mut Builder, v: &View) {
    subtitle(b, "Pin chuột, bàn phím, tai nghe và tay cầm không dây. Đọc mỗi 60 giây và khi kết nối lại.", "Batteries of wireless mice, keyboards, headsets and pads. Read every 60 s and on reconnect.");
    if v.devices.is_empty() {
        b.label(LEFT, 169, BODY, Kind::Text, b.t("Chưa thấy thiết bị nào cho biết pin.", "No device with a readable battery yet."));
    }
    for (i, d) in v.devices.iter().enumerate() {
        let shown = !v.settings.battery_hidden.contains(&d.name);
        let state = if d.charging {
            b.t(" · đang sạc", " · charging")
        } else if !d.fresh {
            b.t(" · không đọc được lúc này", " · not readable now")
        } else {
            String::new()
        };
        b.push(LEFT, 169 + i as i32 * 76, BODY, 70, Kind::Toggle { on: shown }, d.name.clone(), format!("{}{state}", d.level()), Some(Cmd::DeviceShow(i)));
    }
    // under the last device, however many there are
    let note = (180 + v.devices.len() as i32 * 76).max(636);
    b.label(LEFT, note, BODY, Kind::Text, b.t("Báo khi còn 20%, 10% và 5%. Tắt một thiết bị để ẩn pin và cảnh báo của nó.", "Notices at 20%, 10% and 5%. Turn a device off to hide its level and notices."));
    b.label(LEFT, note + 24, BODY, Kind::Text, b.t("L30 Pro: chỉ qua Bluetooth, chưa đọc được qua 2,4 GHz. RAWM V4 GT chưa hỗ trợ.", "L30 Pro: Bluetooth only, 2.4 GHz is not supported. RAWM V4 GT is not supported."));
}

fn update(b: &mut Builder, u: &UpdateView) {
    let y = 141;
    b.label(LEFT, y, BODY, Kind::Text, format!("{} {}", b.t("Phiên bản đang dùng:", "Installed version:"), u.current));
    let status = match &u.status {
        UpdateStatus::Idle => b.t("Kiểm tra khi khởi động và mỗi 24 giờ.", "Checked at startup and every 24 hours."),
        UpdateStatus::Checking => b.t("Đang kiểm tra…", "Checking…"),
        UpdateStatus::UpToDate => b.t("Không có bản mới.", "You are up to date."),
        UpdateStatus::Downloading(percent) => format!("{} {percent}%", b.t("Đang tải bộ cài…", "Downloading the installer…")),
        UpdateStatus::Installing => b.t("SHA-256 khớp. Đang cài: WinApril sẽ đóng rồi mở lại.", "SHA-256 matches. Installing: WinApril closes and opens again."),
        UpdateStatus::Failed(message) => message.clone(),
    };
    let kind = if matches!(u.status, UpdateStatus::Failed(_)) { Kind::Warning } else { Kind::Text };
    b.label(LEFT, y + 24, BODY, kind, status);
    let busy = matches!(u.status, UpdateStatus::Downloading(_) | UpdateStatus::Installing);
    if let Some(offer) = &u.offer {
        let pre = if offer.prerelease { b.t(" (bản thử nghiệm)", " (pre-release)") } else { String::new() };
        b.label(LEFT, y + 56, BODY, Kind::Heading, format!("WinApril {}{pre}", offer.version));
        for (i, line) in offer.notes.iter().take(9).enumerate() {
            b.label(LEFT, y + 82 + i as i32 * 22, BODY, Kind::Text, line.clone());
        }
        if !busy {
            b.button(LEFT, y + 290, 160, b.t("Tải và cài đặt", "Download and install"), true, Cmd::UpdateNow);
            b.button(LEFT + 170, y + 290, 110, b.t("Để sau", "Later"), false, Cmd::UpdateLater);
            b.button(LEFT + 290, y + 290, 170, b.t("Bỏ qua phiên bản", "Skip this version"), false, Cmd::UpdateSkip);
            b.button(LEFT + 470, y + 290, 190, b.t("Ghi chú đầy đủ", "Full release notes"), false, Cmd::ReleasePage);
        }
    }
    b.label(LEFT, y + 350, BODY, Kind::Text, b.t("Lấy từ bản phát hành công khai trên GitHub, không cần đăng nhập.", "From the public releases on GitHub. No sign-in."));
    if !busy {
        b.button(LEFT, y + 384, 200, b.t("Kiểm tra ngay", "Check now"), false, Cmd::CheckUpdate);
    }
}
