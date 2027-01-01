use super::{BODY, Builder, Cmd, Kind, LEFT, Lang};
use crate::downloads::{Action::*, Status::*, View as Data};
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
pub(super) fn page(b: &mut Builder, v: &Data) {
    let q = &v.queue;
    let rate = if q.limit == 0 {
        b.t("Không giới hạn", "Unlimited")
    } else {
        format!("{} KiB/s", q.limit)
    };
    b.button(
        LEFT,
        137,
        240,
        b.t("Tải liên kết đã sao chép", "Download copied link"),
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
            Failed => b.t("Lỗi tải hoặc ghép tệp", "Transfer or mux failed"),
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
            Choose => b.t("Tải", "Download"),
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
