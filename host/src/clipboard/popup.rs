//! What the clipboard popup shows: which entries match, which is chosen, and the items to paint.
//! The window, the search box and the pictures are in `win/clipboard/popup.rs`.

use super::{Kind, Meta, rules};
use crate::{
    search::fold,
    text::Lang,
    ui::{self, Cmd, Item, Rect},
};

pub const WIDTH: i32 = 560;
pub const HEIGHT: i32 = 640;
/// Where the native search box sits.
pub const SEARCH: Rect = Rect { x: 26, y: 61, w: 508, h: 24 };
pub const LIST_TOP: i32 = 140;
pub const ROW: i32 = 54;
pub const ROWS: usize = 8;
/// The picture slot of a row, from the row's corner.
pub const SLOT: Rect = Rect { x: 8, y: 6, w: 58, h: 38 };

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Text,
    Images,
    Files,
    Pinned,
}

pub const FILTERS: [(Filter, &str, &str); 5] =
    [(Filter::All, "Tất cả", "All"), (Filter::Text, "Văn bản", "Text"), (Filter::Images, "Ảnh", "Images"), (Filter::Files, "Tệp", "Files"), (Filter::Pinned, "Ghim", "Pinned")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Filter(Filter),
    /// The entry with this id.
    Row(u64),
    Pin(u64),
    Delete(u64),
    Pause,
    Clear,
    Settings,
    Close,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Model {
    pub filter: Filter,
    pub query: String,
    /// Place in the shown list.
    pub selected: usize,
    /// The first row drawn.
    pub top: usize,
}

fn date(used: u64, now: u64, lang: Lang) -> String {
    let age = now.saturating_sub(used);
    let (n, vi, en) = match age {
        0..60 => return lang.pick("vừa xong", "just now").into(),
        60..3600 => (age / 60, "phút trước", "min ago"),
        3600..86400 => (age / 3600, "giờ trước", "h ago"),
        _ => (age / 86400, "ngày trước", "days ago"),
    };
    format!("{n} {}", lang.pick(vi, en))
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// One line for the list: breaks and runs of spaces become one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().flat_map(|w| [w, " "]).take(80).collect::<String>().chars().take(120).collect::<String>().trim_end().into()
}

fn file_name(path: &str) -> &str {
    let p = path.trim_end_matches(['\\', '/']);
    p.rsplit(['\\', '/']).next().filter(|n| !n.is_empty() && !n.ends_with(':')).unwrap_or(path)
}

/// The two lines of a row.
pub fn lines(e: &Meta, now: u64, lang: Lang) -> (String, String) {
    let when = date(e.used, now, lang);
    let pin = if e.pinned { format!("{} · ", lang.pick("Đã ghim", "Pinned")) } else { String::new() };
    match e.kind {
        Kind::Text => {
            let what = if rules::single_url(&e.preview).is_some() { lang.pick("Liên kết", "Link") } else { lang.pick("Văn bản", "Text") };
            (one_line(&e.preview), format!("{pin}{what} · {} {} · {when}", e.count, lang.pick("ký tự", "characters")))
        }
        Kind::Image => (format!("{} {} × {}", lang.pick("Ảnh", "Image"), e.width, e.height), format!("{pin}{} · {when}", size(e.bytes))),
        Kind::Files => {
            let first = file_name(e.preview.lines().next().unwrap_or_default()).to_string();
            let more = if e.count > 1 { format!(" +{}", e.count - 1) } else { String::new() };
            (format!("{first}{more}"), format!("{pin}{} {} · {when}", e.count, lang.pick("tệp", "files")))
        }
    }
}

/// What search reads. Pictures have no text: their kind and size only.
fn searched(e: &Meta) -> String {
    match e.kind {
        Kind::Image => fold(&format!("ảnh hình image picture {0}x{1} {0} × {1}", e.width, e.height)),
        _ => fold(&e.preview),
    }
}

/// Ids of the entries to list: pins first, then the newest. Every word typed must be there.
pub fn matching(entries: &[Meta], filter: Filter, query: &str) -> Vec<u64> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<&Meta> = entries
        .iter()
        .filter(|e| match filter {
            Filter::All => true,
            Filter::Text => e.kind == Kind::Text,
            Filter::Images => e.kind == Kind::Image,
            Filter::Files => e.kind == Kind::Files,
            Filter::Pinned => e.pinned,
        })
        .filter(|e| {
            words.is_empty() || {
                let text = searched(e);
                words.iter().all(|w| text.contains(w))
            }
        })
        .collect();
    // stable: within the pins and within the rest the store's order stays
    found.sort_by_key(|e| !e.pinned);
    found.into_iter().map(|e| e.id).collect()
}

impl Model {
    /// Keeps the selection inside the list and in view.
    pub fn settle(&mut self, count: usize) {
        self.selected = self.selected.min(count.saturating_sub(1));
        self.top = self.top.min(count.saturating_sub(ROWS)).min(self.selected).max((self.selected + 1).saturating_sub(ROWS));
    }

    pub fn step(&mut self, by: isize, count: usize) {
        self.selected = self.selected.saturating_add_signed(by);
        self.settle(count);
    }

    /// The mouse wheel: the list moves and the selection stays in it.
    pub fn scroll(&mut self, rows: isize, count: usize) {
        self.top = self.top.saturating_add_signed(rows).min(count.saturating_sub(ROWS));
        self.selected = self.selected.clamp(self.top, self.top + ROWS - 1);
        self.settle(count);
    }

    pub fn restart(&mut self) {
        (self.selected, self.top) = (0, 0);
    }
}

pub struct View<'a> {
    pub model: &'a Model,
    pub entries: &'a [Meta],
    pub shown: &'a [u64],
    pub lang: Lang,
    pub now: u64,
    pub paused: bool,
    /// Why the last thing asked did not happen, or what happened.
    pub notice: &'a str,
}

pub fn items(v: &View) -> Vec<Item> {
    let t = |vi: &str, en: &str| v.lang.pick(vi, en).to_string();
    let mut out = Vec::new();
    let mut push = |x, y, w, h, kind, text: String, sub: String, cmd: Option<Action>| {
        out.push(Item { rect: Rect { x, y, w, h }, kind, text, sub, cmd: cmd.map(Cmd::Clip) });
    };
    push(18, 14, 226, 30, ui::Kind::Heading, t("Lịch sử bộ nhớ tạm", "Clipboard history"), String::new(), None);
    let pause = if v.paused { t("Tiếp tục lưu", "Resume") } else { t("Tạm dừng", "Pause") };
    push(250, 12, 106, 34, ui::Kind::Button { primary: v.paused }, pause, String::new(), Some(Action::Pause));
    push(362, 12, 82, 34, ui::Kind::Button { primary: false }, t("Xoá…", "Clear…"), String::new(), Some(Action::Clear));
    push(450, 12, 62, 34, ui::Kind::Button { primary: false }, t("Cài đặt", "Setup"), String::new(), Some(Action::Settings));
    push(518, 12, 28, 34, ui::Kind::Quiet, "×".into(), String::new(), Some(Action::Close));
    push(16, 54, 528, 38, ui::Kind::Key, String::new(), String::new(), None);
    for (i, (filter, vi, en)) in FILTERS.into_iter().enumerate() {
        push(16 + i as i32 * 107, 100, 100, 32, ui::Kind::Button { primary: v.model.filter == filter }, t(vi, en), String::new(), Some(Action::Filter(filter)));
    }
    if v.shown.is_empty() {
        let text = if !v.model.query.is_empty() || v.model.filter != Filter::All {
            t("Không có mục nào khớp.", "Nothing matches.")
        } else if v.paused {
            t("Đang tạm dừng: bản sao mới không được lưu.", "Paused: new copies are not kept.")
        } else {
            t("Chưa có gì. Sao chép văn bản, ảnh hoặc tệp để bắt đầu.", "Nothing yet. Copy text, a picture or files to begin.")
        };
        push(16, LIST_TOP + 60, 528, 30, ui::Kind::Text, text, String::new(), None);
    }
    for (row, id) in v.shown.iter().skip(v.model.top).take(ROWS).enumerate() {
        let Some(e) = v.entries.iter().find(|e| e.id == *id) else { continue };
        let (first, second) = lines(e, v.now, v.lang);
        let on = v.model.top + row == v.model.selected;
        let y = LIST_TOP + row as i32 * ROW;
        let mark = match e.kind {
            Kind::Text if rules::single_url(&e.preview).is_some() => "URL",
            Kind::Text => "Aa",
            // the window draws the picture over the slot
            Kind::Image => "",
            Kind::Files => v.lang.pick("TỆP", "FILE"),
        };
        push(12, y, 454, ROW - 4, ui::Kind::Clip { on, mark }, first, second, Some(Action::Row(e.id)));
        let pin = if e.pinned { t("Bỏ", "Unpin") } else { t("Ghim", "Pin") };
        push(470, y + 9, 44, 32, ui::Kind::Button { primary: e.pinned }, pin, String::new(), Some(Action::Pin(e.id)));
        push(518, y + 9, 30, 32, ui::Kind::Button { primary: false }, "×".into(), String::new(), Some(Action::Delete(e.id)));
    }
    push(16,575,528,1,ui::Kind::Divider,String::new(),String::new(),None);
    let count = format!("{} / {}", v.shown.len(), v.entries.len());
    let foot = if v.notice.is_empty() { t("Enter dán · Ctrl+Enter chỉ sao chép · Shift+Enter dán chữ thuần", "Enter paste · Ctrl+Enter copy only · Shift+Enter plain text") } else { v.notice.to_string() };
    push(18, 578, 524, 22, if v.notice.is_empty() { ui::Kind::Text } else { ui::Kind::Warning }, foot, String::new(), None);
    push(18, 604, 430, 22, ui::Kind::Text, t("Esc đóng · Ctrl+P ghim · Ctrl+Del xoá · Tab đổi loại", "Esc close · Ctrl+P pin · Ctrl+Del delete · Tab filter"), String::new(), None);
    push(452, 604, 90, 22, ui::Kind::Text, count, String::new(), None);
    out
}
