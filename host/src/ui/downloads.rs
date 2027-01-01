use super::{BODY, Builder, Cmd, Kind, LEFT, Lang, List, Rect, Switch, View, select};
use crate::downloads::{
    self, Action::*, BrowserView, Job, Live, Status::*, View as Data, bridge, names, seen, video,
};
use crate::settings::Settings;
fn progress(bytes: u64, total: u64, speed: u64) -> String {
    let amount = match bytes.saturating_mul(100).checked_div(total) {
        Some(n) => format!("{n}%"),
        None => format!("{:.1} MiB", bytes as f64 / 1048576.),
    };
    format!("{amount}  ·  {} KiB/s", speed / 1024)
}
pub fn summary(v: &Data, l: Lang) -> String {
    let name = l.pick("Tải xuống", "Downloads");
    let failed = match v.queue.jobs.iter().filter(|j| j.status == Failed).count() {
        0 => String::new(),
        n => format!("  ·  {n} {}", l.pick("lỗi", "failed")),
    };
    if v.queue.jobs.iter().any(|j| j.status == Running) {
        format!("↓  {}{failed}", progress(v.bytes, v.total, v.speed))
    } else {
        format!(
            "{name}  ·  {}{failed}",
            v.queue.jobs.iter().filter(|j| j.status == Queued).count()
        )
    }
}
/// The time left at the present speed, when the size is known.
fn remaining(b: &Builder, l: &Live) -> String {
    let Some(seconds) = l.total.checked_sub(l.bytes).filter(|_| l.total > 0).and_then(|left| left.checked_div(l.speed)) else {
        return String::new();
    };
    let (n, unit) = match seconds {
        0..60 => (seconds, b.t("giây", "s")),
        60..3600 => (seconds / 60, b.t("phút", "min")),
        _ => (seconds / 3600, b.t("giờ", "h")),
    };
    format!("  ·  {} {n} {unit}", b.t("còn", "left"))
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
fn failure(b: &Builder, j: &Job) -> String {
    let code = j.error.as_str();
    if !j.video.is_empty() && code == "auth" {
        return if url::Url::parse(&j.link).is_ok_and(|u| video::private_site(&u)) {
            b.t("Cần đăng nhập Google: WinApril không dùng tài khoản Google", "Needs a Google sign-in, which WinApril does not use")
        } else {
            b.t("Cần đăng nhập: bấm nút Tải bằng WinApril trong trình duyệt", "Sign-in needed: use the button in the browser")
        };
    }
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
        "unsupported" => b.t("Máy chủ nén kiểu lạ: hãy tải bằng trình duyệt", "Unknown compression: use the browser"),
        "protected" => b.t("Nội dung được bảo vệ, không hỗ trợ", "Protected media is not supported"),
        "blocked" => b.t("Trang đang chặn tải, thử lại sau", "The site is blocking downloads, try later"),
        "site" => b.t("Trang này chưa được hỗ trợ", "This site is not supported"),
        "novideo" => b.t("Không thấy video: mở video ở trang riêng rồi tải", "No video found: open it on its own page"),
        "live" => b.t("Không tải được buổi phát trực tiếp", "Live streams cannot be downloaded"),
        "playlist" => b.t("Chưa tải cả danh sách phát: mở từng video", "Playlists are not supported: open one video"),
        "tools" => b.t("Không tải được công cụ video, kiểm tra mạng", "Cannot fetch the video tools, check the network"),
        "video" => b.t("Không tải được video này", "This video could not be downloaded"),
        "page" => b.t("Liên kết là trang web, không phải tệp", "The link is a web page, not a file"),
        _ => b.t("Lỗi tải hoặc ghép tệp", "Transfer or mux failed"),
    }
}
pub(super) fn state(b: &Builder, j: &Job, live: Option<&Live>) -> String {
    match j.status {
        Queued => b.t("Đang chờ", "Queued"),
        Running => match live {
            Some(l) if l.stage == video::STAGE_TOOLS => {
                format!("{}  ·  {:.0} MiB", b.t("Đang tải công cụ video lần đầu", "Fetching the video tools"), l.bytes as f64 / 1048576.)
            }
            Some(l) if l.stage == video::STAGE_JOIN => b.t("Đang ghép tệp", "Joining the file"),
            Some(l) => format!("{}{}", progress(l.bytes, l.total, l.speed), remaining(b, l)),
            None => b.t("Đang tải", "Downloading"),
        },
        Paused => b.t("Tạm dừng", "Paused"),
        Done => b.t("Đã tải", "Complete"),
        Cancelled => b.t("Đã hủy", "Cancelled"),
        Failed => failure(b, j),
        Held => b.t("Đang chờ trình duyệt xác nhận", "Waiting for the browser to confirm"),
        Choose => b.t("Chọn chất lượng", "Choose quality"),
        Muxer => b.t("Không ghép được: thiếu ffmpeg.exe", "Cannot join: ffmpeg.exe is missing"),
        Unsupported => b.t("Không hỗ trợ định dạng, mã hóa hoặc trực tiếp", "Unsupported format, encryption or live stream"),
    }
}
/// The kind filter's entry: 0 = every kind, then the folders files are sorted into.
pub(super) fn kind_name(at: usize, l: Lang) -> &'static str {
    match at {
        0 => l.pick("Mọi loại", "All kinds"),
        1 => l.pick(names::CATEGORIES[0], "Video"),
        2 => l.pick(names::CATEGORIES[1], "Music"),
        3 => l.pick(names::CATEGORIES[2], "Pictures"),
        4 => l.pick(names::CATEGORIES[3], "Documents"),
        5 => l.pick(names::CATEGORIES[4], "Archives"),
        6 => l.pick(names::CATEGORIES[5], "Programs"),
        _ => l.pick(names::CATEGORIES[6], "Other"),
    }
}
pub(super) fn quality_name(at: usize, l: Lang) -> &'static str {
    match at {
        0 => l.pick("Tốt nhất", "Best"),
        1 => "1080p",
        2 => "720p",
        _ => l.pick("Chỉ âm thanh MP3", "Audio only (MP3)"),
    }
}
pub(super) fn since(b: &Builder, then: u64) -> String {
    let seconds = seen::now().saturating_sub(then);
    let (n, vi, en) = match seconds {
        0..60 => return b.t("vừa xong", "just now"),
        60..3600 => (seconds / 60, "phút", "min"),
        3600..86400 => (seconds / 3600, "giờ", "h"),
        _ => (seconds / 86400, "ngày", "days"),
    };
    format!("{n} {} {}", b.t(vi, en), b.t("trước", "ago"))
}
fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1048576 => format!("{:.0} KiB", bytes as f64 / 1024.),
        1048576..1073741824 => format!("{:.1} MiB", bytes as f64 / 1048576.),
        _ => format!("{:.2} GiB", bytes as f64 / 1073741824.),
    }
}
fn back(b: &mut Builder, cmd: downloads::Action) {
    b.button(792, 82, 196, b.t("‹ Hàng đợi", "‹ Queue"), false, Cmd::Downloads(cmd));
}
/// Whether the same request can end differently.
fn retry_helps(j: &Job) -> bool {
    !matches!(
        j.error.as_str(),
        "name" | "dangerous" | "html" | "auth" | "gone" | "redirect" | "unsupported" | "protected" | "site" | "novideo" | "live" | "playlist" | "page"
    )
}
/// Whether the browser, signed in and able to run the page, gets further than we did.
fn browser_helps(j: &Job) -> bool {
    matches!(j.error.as_str(), "auth" | "dangerous" | "unsupported" | "html" | "page" | "novideo" | "site")
        && (j.link.starts_with("https://") || j.link.starts_with("http://"))
}
fn detail(b: &mut Builder, v: &Data, j: &Job) {
    back(b, Detail(None));
    let live = v.live.iter().find(|l| l.id == j.id);
    let name = live.map(|l| l.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&j.name);
    b.label(LEFT, 137, BODY, Kind::Heading, name.into());
    let mut rows = vec![
        (b.t("Trạng thái", "State"), state(b, j, live)),
        (b.t("Loại", "Kind"), kind_name(names::category(&j.name) + 1, b.lang).to_string()),
    ];
    let size = if j.size > 0 { j.size } else { live.map_or(0, |l| l.total) };
    if size > 0 {
        rows.push((b.t("Dung lượng", "Size"), size_text(size)));
    }
    if !j.video.is_empty() {
        let at = video::QUALITIES.iter().position(|q| *q == j.video).unwrap_or(0);
        rows.push((b.t("Chất lượng", "Quality"), quality_name(at, b.lang).into()));
    }
    if !j.site.is_empty() {
        rows.push((b.t("Nguồn", "Source"), j.site.clone()));
    }
    if !j.link.is_empty() {
        rows.push((b.t("Liên kết", "Link"), j.link.clone()));
    }
    let file = downloads::file_of(j);
    let place = file.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| j.dir.clone());
    if !place.is_empty() {
        rows.push((b.t("Lưu tại", "Saved in"), place));
    }
    if j.added > 0 {
        rows.push((b.t("Thêm lúc", "Added"), since(b, j.added)));
    }
    if j.finished > 0 {
        rows.push((b.t("Xong lúc", "Finished"), since(b, j.finished)));
    }
    for (i, (label, value)) in rows.into_iter().enumerate() {
        let y = 170 + i as i32 * 30;
        b.label(LEFT, y, 130, Kind::Field, label);
        b.label(LEFT + 138, y, BODY - 138, Kind::Text, value);
    }
    if !j.detail.is_empty() && matches!(j.status, Failed | Unsupported) {
        b.push(LEFT, 466, BODY, 40, Kind::Notice, j.detail.clone(), String::new(), None);
    }
    let mut actions = Vec::new();
    let mut moved = false;
    if matches!(j.status, Failed | Unsupported | Muxer) {
        if retry_helps(j) {
            actions.push((b.t("Thử lại", "Retry"), true, Toggle(j.id)));
        }
        if browser_helps(j) {
            actions.push((b.t("Mở trong trình duyệt", "Open in browser"), true, OpenLink(j.id)));
        }
        if j.error == "disk" {
            actions.push((b.t("Đổi thư mục lưu", "Change folder"), false, ChooseFolder));
            moved = j.reload;
        }
    }
    if file.is_some() {
        actions.push((b.t("Mở tệp", "Open file"), true, OpenFile(j.id)));
    }
    if j.status == Done {
        actions.push((b.t("Mở thư mục", "Show in folder"), false, ShowFile(j.id)));
    }
    if !j.link.is_empty() {
        let copy = if v.copied { b.t("Đã sao chép ✓", "Copied ✓") } else { b.t("Sao chép liên kết", "Copy link") };
        actions.push((copy, false, CopyLink(j.id)));
        if j.reload && !matches!(j.status, Queued | Running | Held) {
            actions.push((b.t("Tải lại", "Download again"), false, Reload(j.id)));
        }
    }
    for (i, (text, primary, action)) in actions.into_iter().enumerate() {
        b.button(LEFT + i as i32 * 178, 520, 170, text, primary, Cmd::Downloads(action));
    }
    b.button(LEFT, 569, 230, b.t("Xóa khỏi danh sách", "Remove from list"), false, Cmd::Downloads(Remove(j.id)));
    if file.is_some() {
        b.button(LEFT + 238, 569, 200, b.t("Xóa cả tệp", "Delete the file"), false, Cmd::Downloads(DeleteFile(j.id)));
    }
    // a job keeps the folder it began with
    if moved {
        b.label(LEFT, 646, BODY, Kind::Text, b.t("Thư mục mới áp dụng cho lượt tải sau: đổi xong hãy bấm “Tải lại”.", "The new folder is for new downloads: change it, then press “Download again”."));
    }
    if v.error {
        b.label(LEFT, 620, BODY, Kind::Warning, b.t("Không thực hiện được thao tác vừa rồi.", "That action did not work."));
    }
}
fn options(b: &mut Builder, view: &View) {
    let v = &view.downloads;
    back(b, Options(false));
    b.label(LEFT, 137, BODY, Kind::Heading, b.t("Thư mục lưu", "Save folder"));
    let folder = if v.queue.folder.is_empty() { &v.folder } else { &v.queue.folder };
    b.push(LEFT, 164, BODY, 40, Kind::Text, folder.clone(), String::new(), None);
    b.button(LEFT, 208, 200, b.t("Chọn thư mục", "Choose folder"), false, Cmd::Downloads(ChooseFolder));
    if !v.queue.folder.is_empty() {
        b.button(LEFT + 208, 208, 200, b.t("Dùng mặc định", "Use the default"), false, Cmd::Downloads(DefaultFolder));
    }
    b.push(
        LEFT,
        268,
        BODY,
        66,
        Kind::Toggle { on: !v.queue.flat },
        b.t("Tự phân loại vào thư mục", "Sort into folders"),
        b.t("Video, Nhạc, Ảnh, Tài liệu, Tệp nén, Chương trình, Khác. Chỉ áp dụng cho tệp mới.", "Video, music, pictures, documents, archives, programs, other. New files only."),
        Some(Cmd::Downloads(Sort)),
    );
    b.label(LEFT, 352, BODY, Kind::Heading, b.t("Chất lượng video mặc định", "Default video quality"));
    select::field(b, view, List::VideoQuality, Rect { x: LEFT, y: 380, w: 240, h: 36 });
    b.label(LEFT, 436, BODY, Kind::Heading, b.t("Công cụ tải video", "Video tools"));
    let tools = match &v.tools {
        Some(version) => format!("yt-dlp {version}, Deno, ffmpeg  ·  {}", b.t("yt-dlp tự cập nhật mỗi ngày", "yt-dlp updates itself daily")),
        None => b.t(
            "Lần tải video đầu tiên sẽ tải khoảng 190 MB (yt-dlp, Deno, ffmpeg) từ GitHub.",
            "The first video download fetches about 190 MB (yt-dlp, Deno, ffmpeg) from GitHub.",
        ),
    };
    b.label(LEFT, 462, BODY, Kind::Text, tools);
    if v.error {
        b.label(LEFT, 500, BODY, Kind::Warning, b.t("Không thực hiện được thao tác vừa rồi.", "That action did not work."));
    }
}
fn browser(b: &mut Builder, v: &Data, s: &Settings, tab: &BrowserView) {
    let intro = b.t(
        "Nhận tệp và video từ Chrome, Edge. Cookie chỉ gửi khi máy chủ đòi đăng nhập; mật khẩu không gửi.",
        "Take files and videos from Chrome and Edge. Cookies are sent only when a sign-in is needed; no passwords.",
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
pub(super) fn page(b: &mut Builder, view: &View) {
    let (v, s) = (&view.downloads, &view.settings);
    let q = &v.queue;
    if let Some(tab) = &v.browser {
        back(b, Browser(false));
        return browser(b, v, s, tab);
    }
    if v.options {
        return options(b, view);
    }
    if let Some(j) = v.detail.and_then(|id| q.jobs.iter().find(|j| j.id == id)) {
        return detail(b, v, j);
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
            370,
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
            370,
            Kind::Text,
            b.t("Bấm vào tên tệp để xem chi tiết.", "Click a name for its details."),
        )
    }
    select::field(b, view, List::Kind, Rect { x: 648, y: 184, w: 136, h: 36 });
    b.push(792, 184, 196, 36, Kind::Button { primary: false }, b.t("Tùy chọn ›", "Options ›"), String::new(), Some(Cmd::Downloads(Options(true))));
    let count = q.jobs.iter().filter(|j| v.shows(j)).count();
    if !q.jobs.is_empty() && count == 0 {
        b.label(LEFT, 270, BODY, Kind::Heading, b.t("Không có tệp thuộc loại này.", "No file of this kind."))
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
    for (i, j) in q.jobs.iter().rev().filter(|j| v.shows(j)).skip(v.offset).take(6).enumerate() {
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
        let live = v.live.iter().find(|l| l.id == j.id);
        let name = live.map(|l| l.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&j.name);
        b.push(LEFT + 14, y + 4, 340, 28, Kind::Quiet, name.into(), "left".into(), Some(Cmd::Downloads(Detail(Some(j.id)))));
        b.label(LEFT + 14, y + 32, 350, Kind::Text, state(b, j, live));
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
