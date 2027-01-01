use super::{BODY, Builder, Cmd, Kind, LEFT, Lang, Switch};
use crate::downloads::{Action::*, BrowserView, Status::*, View as Data, bridge, seen};
use crate::settings::Settings;
fn progress(v: &Data) -> String {
    let amount = match v.bytes.saturating_mul(100).checked_div(v.total) {
        Some(n) => format!("{n}%"),
        None => format!("{:.1} MiB", v.bytes as f64 / 1048576.),
    };
    format!("{amount}  ·  {} KiB/s", v.speed / 1024)
}
pub fn summary(v: &Data, l: Lang) -> String {
    let name = l.pick("Tải xuống", "Downloads");
    if v.queue.jobs.iter().any(|j| j.status == Running) {
        format!("↓  {}", progress(v))
    } else {
        format!(
            "{name}  ·  {}",
            v.queue.jobs.iter().filter(|j| j.status == Queued).count()
        )
    }
}
/// How long since the extension last spoke; old news is not a working connection.
fn ago(b: &Builder, seconds: u64) -> String {
    let (n, vi, en) = match seconds {
        0..60 => return b.t("liên lạc vừa xong", "heard just now"),
        60..3600 => (seconds / 60, "phút", "min"),
        3600..86400 => (seconds / 3600, "giờ", "h"),
        _ => (seconds / 86400, "ngày", "days"),
    };
    format!("{} {n} {} {}", b.t("liên lạc", "heard"), b.t(vi, en), b.t("trước", "ago"))
}
/// Why a transfer failed, by the code the engine keeps with the job.
fn failure(b: &Builder, code: &str) -> String {
    match code {
        "name" => b.t("Tên tệp không hợp lệ", "Invalid file name"),
        "disk" => b.t("Không ghi được vào thư mục tải xuống", "Cannot write to the download folder"),
        "exists" => b.t("Đã có tệp khác cùng tên", "Another file already uses the name"),
        "dangerous" => b.t("Loại tệp chạy được: hãy tải bằng trình duyệt", "Runnable file: download it in the browser"),
        "html" => b.t("Máy chủ trả về trang web, không phải tệp", "The server sent a web page, not the file"),
        "size" => b.t("Kích thước không khớp", "The size does not match"),
        "auth" => b.t("Cần đăng nhập: hãy tải bằng trình duyệt", "Sign-in needed: use the browser"),
        "gone" => b.t("Liên kết không còn hoặc đã hết hạn", "The link is gone or expired"),
        "server" => b.t("Máy chủ báo lỗi, thử lại sau", "Server error, try again later"),
        "redirect" => b.t("Chuyển hướng không an toàn", "Unsafe redirect"),
        "network" => b.t("Lỗi mạng", "Network error"),
        "protected" => b.t("Nội dung được bảo vệ, không hỗ trợ", "Protected media is not supported"),
        _ => b.t("Lỗi tải hoặc ghép tệp", "Transfer or mux failed"),
    }
}
fn browser(b: &mut Builder, v: &Data, s: &Settings, tab: &BrowserView) {
    let intro = b.t(
        "Nhận tệp và video từ Chrome, Edge. Chỉ gửi liên kết công khai; không gửi cookie hay mật khẩu.",
        "Take files and videos from Chrome and Edge. Public links only; no cookies or passwords are sent.",
    );
    b.label(LEFT, 137, BODY, Kind::Text, intro);
    for (i, browser) in bridge::BROWSERS.into_iter().enumerate() {
        let y = 166 + i as i32 * 84;
        b.push(LEFT, y, BODY, 76, Kind::Panel, String::new(), String::new(), None);
        b.label(LEFT + 14, y + 6, 460, Kind::Heading, browser.name().into());
        let state = tab.states[i];
        let mut line = match state {
            bridge::State::Missing => b.t("Chưa đăng ký cầu nối", "Bridge not registered"),
            bridge::State::Connected => b.t("Đã đăng ký cầu nối", "Bridge registered"),
            bridge::State::Elsewhere => b.t("Đang trỏ tới bản WinApril khác", "Registered to another WinApril copy"),
            bridge::State::Broken => b.t("Thiếu hoặc sai tệp cầu nối, hãy cài lại", "Bridge files missing or wrong, reinstall"),
        };
        if i == 1 && state == bridge::State::Missing && tab.states[0] == bridge::State::Connected {
            line = b.t("Dùng chung đăng ký của Chrome", "Works through the Chrome registration");
        }
        b.label(LEFT + 14, y + 29, 470, Kind::Text, line);
        let seen = match &tab.seen[i] {
            Some(seen) => format!("{} {}  ·  {}", b.t("Tiện ích bản", "Extension version"), seen.version, ago(b, seen::now().saturating_sub(seen.at))),
            None => b.t("Chưa nhận tín hiệu từ tiện ích", "Nothing heard from the extension yet"),
        };
        b.label(LEFT + 14, y + 51, 470, Kind::Text, seen);
        let connect = match state {
            bridge::State::Missing => b.t("Kết nối", "Connect"),
            _ => b.t("Kết nối lại", "Reconnect"),
        };
        b.button(750, y + 18, 126, connect, state != bridge::State::Connected, Cmd::Downloads(Connect(browser)));
        if matches!(state, bridge::State::Connected | bridge::State::Broken) {
            b.button(884, y + 18, 104, b.t("Ngắt", "Disconnect"), false, Cmd::Downloads(Disconnect(browser)));
        }
    }
    b.button(LEFT, 336, 210, b.t("Kiểm tra cầu nối", "Check the bridge"), false, Cmd::Downloads(Check));
    if let Some(ok) = tab.check {
        let (kind, text) = if ok {
            (Kind::Text, b.t("WinAprilNative.exe phản hồi tốt.", "WinAprilNative.exe answers."))
        } else {
            (Kind::Warning, b.t("WinAprilNative.exe không phản hồi. Hãy cài lại.", "WinAprilNative.exe does not answer. Reinstall."))
        };
        b.label(LEFT + 224, 346, BODY - 224, kind, text);
    }
    b.label(LEFT, 388, BODY, Kind::Heading, b.t("Cài tiện ích (làm một lần cho mỗi trình duyệt)", "Install the extension (once per browser)"));
    let steps = [
        b.t("1. Mở chrome://extensions hoặc edge://extensions, bật Developer mode.", "1. Open chrome://extensions or edge://extensions and turn on Developer mode."),
        b.t("2. Bấm Load unpacked, dán đường dẫn bên dưới vào hộp chọn thư mục.", "2. Press Load unpacked and paste the path below into the folder picker."),
        b.t("3. Hộp chọn trống là bình thường (chỉ hiện thư mục): bấm Select Folder.", "3. An empty picker is normal (it lists folders only): press Select Folder."),
        b.t("4. Sau khi cập nhật WinApril, bấm ↻ trên thẻ tiện ích.", "4. After updating WinApril, press ↻ on the extension card."),
    ];
    for (i, step) in steps.into_iter().enumerate() {
        b.label(LEFT, 414 + i as i32 * 23, BODY, Kind::Text, step);
    }
    b.label(LEFT, 510, BODY, Kind::Heading, tab.folder.clone());
    b.button(LEFT, 538, 230, b.t("Mở thư mục tiện ích", "Open extension folder"), false, Cmd::Downloads(ExtensionFolder));
    let copy = if tab.copied { b.t("Đã sao chép ✓", "Copied ✓") } else { b.t("Sao chép đường dẫn", "Copy the path") };
    b.button(LEFT + 238, 538, 210, copy, false, Cmd::Downloads(CopyPath));
    b.push(
        LEFT,
        598,
        BODY,
        66,
        Kind::Toggle { on: s.download_clipboard },
        b.t("Phát hiện liên kết tải vừa sao chép", "Notice copied download links"),
        b.t("Bật: hiện thông báo khi bạn sao chép liên kết tệp; bấm thông báo mới tải.", "On: a notice appears when you copy a file link; it downloads only if you click it."),
        Some(Cmd::Flip(Switch::DownloadClipboard)),
    );
    if v.error {
        b.label(LEFT, 674, BODY, Kind::Warning, b.t("Không thực hiện được thao tác vừa rồi.", "That action did not work."));
    }
}
pub(super) fn page(b: &mut Builder, v: &Data, s: &Settings) {
    let q = &v.queue;
    if let Some(tab) = &v.browser {
        b.button(792, 82, 196, b.t("‹ Hàng đợi", "‹ Queue"), false, Cmd::Downloads(Browser(false)));
        return browser(b, v, s, tab);
    }
    b.button(792, 82, 196, b.t("Trình duyệt ›", "Browsers ›"), false, Cmd::Downloads(Browser(true)));
    let rate = if q.limit == 0 {
        b.t("Không giới hạn", "Unlimited")
    } else {
        format!("{} KiB/s", q.limit)
    };
    b.button(
        LEFT,
        137,
        240,
        b.t("Tải liên kết đã sao chép", "Download copied links"),
        true,
        Cmd::Downloads(Paste),
    );
    b.button(
        520,
        137,
        260,
        format!("{} · {rate}", b.t("Tốc độ", "Limit")),
        false,
        Cmd::Downloads(Limit),
    );
    b.button(
        792,
        137,
        196,
        b.t("Mở thư mục", "Open folder"),
        false,
        Cmd::Downloads(Folder),
    );
    if v.error {
        b.label(
            LEFT,
            191,
            BODY,
            Kind::Warning,
            b.t(
                "Kiểm tra liên kết HTTP(S) và quyền lưu tệp.",
                "Check the HTTP(S) link and folder permissions.",
            ),
        )
    } else {
        b.label(
            LEFT,
            191,
            BODY,
            Kind::Text,
            b.t(
                "Hàng đợi và lịch sử  ·  Chỉ tải nội dung bạn có quyền lưu.",
                "Queue and history  ·  Only download content you have permission to save.",
            ),
        )
    }
    if q.jobs.is_empty() {
        b.label(
            LEFT,
            270,
            BODY,
            Kind::Heading,
            b.t(
                "Chưa có lượt tải. Sao chép liên kết để bắt đầu.",
                "No downloads yet. Copy a link to start.",
            ),
        )
    }
    for (i, j) in q.jobs.iter().rev().skip(v.offset).take(6).enumerate() {
        let y = 227 + i as i32 * 68;
        b.push(
            LEFT,
            y,
            BODY,
            62,
            Kind::Panel,
            String::new(),
            String::new(),
            None,
        );
        b.label(LEFT + 14, y + 6, 340, Kind::Heading, j.name.clone());
        let state = match j.status {
            Queued => b.t("Đang chờ", "Queued"),
            Running => progress(v),
            Paused => b.t("Tạm dừng", "Paused"),
            Done => b.t("Đã tải", "Complete"),
            Cancelled => b.t("Đã hủy", "Cancelled"),
            Failed => failure(b, &j.error),
            Held => b.t("Đang chờ trình duyệt xác nhận", "Waiting for the browser to confirm"),
            Choose => b.t("Chọn chất lượng", "Choose quality"),
            Muxer => b.t(
                "Cần ffmpeg.exe cạnh WinApril.exe",
                "Place ffmpeg.exe beside WinApril.exe",
            ),
            Unsupported => b.t(
                "Không hỗ trợ định dạng, mã hóa hoặc trực tiếp",
                "Unsupported format, encryption or live stream",
            ),
        };
        b.label(LEFT + 14, y + 32, 350, Kind::Text, state);
        if matches!(j.status, Done | Cancelled) {
            continue;
        }
        if j.status == Choose
            && let Some(s) = j.qualities.get(j.choice)
        {
            b.button(
                624,
                y + 10,
                118,
                format!("{s} ›"),
                false,
                Cmd::Downloads(Quality(j.id)),
            )
        }
        let label = match j.status {
            Queued | Running => b.t("Tạm dừng", "Pause"),
            Paused => b.t("Tiếp tục", "Resume"),
            Choose | Held => b.t("Tải", "Download"),
            _ => b.t("Thử lại", "Retry"),
        };
        b.button(
            750,
            y + 10,
            126,
            label,
            j.status == Choose,
            Cmd::Downloads(Toggle(j.id)),
        );
        b.button(
            884,
            y + 10,
            92,
            b.t("Hủy", "Cancel"),
            false,
            Cmd::Downloads(Cancel(j.id)),
        );
    }
    if q.jobs.iter().any(|j| j.dir.is_empty() && j.status == Done) {
        b.button(LEFT + 320, 654, 160, b.t("Thư mục tệp cũ", "Older files"), false, Cmd::Downloads(OldFolder));
    }
    let count = q.jobs.len();
    if count > 6 {
        b.label(
            LEFT,
            662,
            300,
            Kind::Text,
            format!("{} / {}", v.offset / 6 + 1, count.div_ceil(6)),
        );
        if v.offset > 0 {
            b.button(
                742,
                654,
                116,
                b.t("‹ Trước", "‹ Previous"),
                false,
                Cmd::Downloads(Page(false)),
            )
        }
        if v.offset + 6 < count {
            b.button(
                870,
                654,
                118,
                b.t("Sau ›", "Next ›"),
                false,
                Cmd::Downloads(Page(true)),
            )
        }
    }
}
