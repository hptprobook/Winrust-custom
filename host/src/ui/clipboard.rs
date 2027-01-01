//! The settings page of the clipboard history.

use super::*;

pub(super) fn page(b: &mut Builder, v: &View) {
    let s = &v.settings;
    let intro = b.t("Lịch sử văn bản, ảnh và tệp đã sao chép. Chỉ lưu trên máy này, mã hoá cho tài khoản Windows của bạn.", "History of copied text, pictures and files. Kept on this PC only, encrypted for your Windows account.");
    b.label(LEFT, 137, BODY, Kind::Text, intro);
    b.push(LEFT, 166, BODY, 66, Kind::Toggle { on: s.clipboard }, b.t("Lưu lịch sử bộ nhớ tạm", "Keep clipboard history"), b.t("Tắt: không đọc bộ nhớ tạm. Bật: chỉ lưu những gì sao chép từ lúc này.", "Off: the clipboard is not read. On: only what you copy from now on."), Some(Cmd::Flip(Switch::Clipboard)));
    b.push(LEFT, 238, BODY, 66, Kind::Toggle { on: s.clipboard_skip_secrets }, b.t("Bỏ qua chuỗi giống khoá bí mật", "Skip likely secret keys"), b.t("Nhận biết theo mẫu, không đảm bảo bắt được hết.", "Recognised by pattern; it cannot catch everything."), Some(Cmd::Flip(Switch::ClipboardSecrets)));
    b.button(LEFT, 314, 190, b.t("Mở lịch sử", "Open history"), true, Cmd::ClipboardOpen);
    let pause = if s.clipboard_paused { b.t("Tiếp tục lưu", "Resume") } else { b.t("Tạm dừng lưu", "Pause") };
    b.button(LEFT + 200, 314, 160, pause, false, Cmd::ClipboardPause);
    b.button(LEFT + 370, 314, 160, b.t("Xoá lịch sử…", "Clear history…"), false, Cmd::ClipboardClear);
    let key = match s.clipboard_key.as_str() {
        "none" | "" => b.t("chưa đặt", "not set"),
        k => k.to_string(),
    };
    let text = format!("{}: {key}", b.t("Phím tắt", "Shortcut"));
    b.button(LEFT + 540, 314, 196, text, false, Cmd::Go(Page::Shortcuts));
    b.label(LEFT, 366, BODY, Kind::Heading, b.t("Không lưu bản sao từ các ứng dụng này", "Never keep copies from these programs"));
    for (i, name) in s.clipboard_excluded.iter().take(EXCLUDED_SHOWN).enumerate() {
        let (x, y) = (LEFT + (i % 3) as i32 * 246, 394 + (i / 3) as i32 * 40);
        b.push(x, y, 238, 34, Kind::Button { primary: false }, format!("{name}  ×"), String::new(), Some(Cmd::ClipboardRemove(i)));
    }
    if s.clipboard_excluded.len() < EXCLUDED_SHOWN {
        b.button(LEFT, 562, 220, b.t("Thêm ứng dụng…", "Add a program…"), false, Cmd::ClipboardAdd);
    }
    b.button(LEFT + 230, 562, 230, b.t("Khôi phục danh sách mẫu", "Restore the default list"), false, Cmd::ClipboardDefaults);
    b.label(LEFT, 614, BODY, Kind::Text, b.t("Tối đa 500 mục, 200 MB; tự xoá sau 30 ngày. Mục ghim không hết hạn (100 mục, 50 MB).", "Up to 500 entries, 200 MB; removed after 30 days. Pins do not expire (100, 50 MB)."));
    b.label(LEFT, 638, BODY, Kind::Text, b.t("Lịch sử Windows và Win+V không bị thay đổi. Không đồng bộ, không gửi lên mạng.", "Windows history and Win+V are left as they are. No sync, nothing leaves the PC."));
    if let Some(problem) = &v.clipboard_problem {
        b.label(LEFT, 672, BODY, Kind::Warning, problem.clone());
    }
}
