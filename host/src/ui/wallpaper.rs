//! "Hình nền": the connected displays, the layout across them, and both backgrounds of the chosen one.

use super::*;
use crate::displays::{Displays, Monitor};

/// One connected display and what it shows.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Tile {
    pub number: u32,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub windows: Background,
    pub winapril: Background,
    pub volume: u8,
    pub transparency: Glass,
    pub pause: bool,
}

#[derive(Clone, Default)]
pub struct Wall {
    pub layout: Layout,
    pub monitors: Vec<Tile>,
    pub selected: usize,
}

impl Wall {
    pub fn new(displays: &Displays, s: &Settings, monitors: &[Monitor], selected: &str) -> Wall {
        let tiles = monitors
            .iter()
            .map(|m| {
                let c = displays.effective(s, &m.key);
                let digits: String = m.device.chars().filter(char::is_ascii_digit).collect();
                Tile { number: digits.parse().unwrap_or(0), width: m.width, height: m.height, hz: m.hz, windows: c.windows, winapril: c.winapril, volume: c.volume, transparency: displays.transparency(s, &m.key), pause: displays.pauses(s, &m.key) }
            })
            .collect();
        Wall { layout: displays.layout, monitors: tiles, selected: monitors.iter().position(|m| m.key == selected).unwrap_or(0) }
    }

    /// The chosen display; the shared choice while Windows reports none.
    pub fn chosen(&self, s: &Settings) -> Tile {
        self.monitors.get(self.selected).cloned().unwrap_or_else(|| Tile { windows: s.windows_background.clone(), winapril: s.winapril_background.clone(), volume: s.volume, transparency: s.transparency, pause: s.pause_fullscreen, ..Tile::default() })
    }
}

pub(super) fn path(bg: &Background) -> String {
    match bg {
        Background::Keep => String::new(),
        Background::Image(p) | Background::Live(p) => p.clone(),
    }
}

/// "Apply to display N": the chips on the library page.
pub(super) fn targets(b: &mut Builder, v: &View, x: i32, y: i32) {
    let wall = &v.wall;
    if wall.monitors.len() < 2 || wall.layout != Layout::Each {
        return;
    }
    let number = wall.chosen(&v.settings).number;
    b.label(x, y, 278, Kind::Text, format!("{} {number}", b.t("Áp dụng cho màn hình", "Applies to display")));
    for (i, tile) in wall.monitors.iter().take(4).enumerate() {
        b.button(x + i as i32 * 52, y + 24, 46, tile.number.to_string(), i == wall.selected, Cmd::Screen(i));
    }
}

pub fn layout_name(layout: Layout, lang: Lang) -> &'static str {
    match layout {
        Layout::Each => lang.pick("Riêng từng màn", "Each display"),
        Layout::Sync => lang.pick("Đồng bộ", "Same on all"),
        Layout::Span => lang.pick("Trải dài", "Span"),
    }
}

pub fn layer_name(layer: Target, lang: Lang) -> &'static str {
    match layer {
        Target::Windows => lang.pick("Nền Windows", "Windows background"),
        Target::WinApril => lang.pick("Nền WinApril", "WinApril background"),
    }
}

pub(super) fn page(b: &mut Builder, v: &View) {
    let s = &v.settings;
    let wall = &v.wall;
    let lib = &v.library;
    let layer = v.layer.unwrap_or(Target::Windows);
    let tile = wall.chosen(s);
    b.button(788, 84, 200, b.t("Nhận diện màn hình", "Identify displays"), false, Cmd::Identify);

    let count = wall.monitors.len().clamp(1, 6) as i32;
    let width = if count < 3 { 350 } else { (BODY - 20 * (count - 1)) / count };
    for (i, m) in wall.monitors.iter().take(6).enumerate() {
        let x = LEFT + i as i32 * (width + 20);
        let value = if layer == Target::Windows { &m.windows } else { &m.winapril };
        let on = i == wall.selected;
        b.push(x, 142, width, 122, Kind::Screen { number: m.number, on }, String::new(), path(value), Some(Cmd::Screen(i)));
        let rate = if m.hz == 0 { String::new() } else { format!(" · {} Hz", m.hz) };
        let size = format!("{} × {}{rate}", m.width, m.height);
        if count < 3 {
            b.push(x, 272, 122, 24, Kind::Heading, format!("{} {}", b.t("Màn hình", "Display"), m.number), String::new(), None);
            b.label(x + 124, 273, width - 124, Kind::Text, size);
        } else {
            b.label(x, 273, width, Kind::Text, size);
        }
    }
    if wall.monitors.is_empty() {
        b.label(LEFT, 190, BODY, Kind::Text, b.t("Chưa đọc được màn hình nào.", "No display reported yet."));
    }

    if v.glass {
        return glass(b, v, &tile);
    }

    b.label(LEFT, 305, 350, Kind::Field, b.t("Chế độ", "Layout"));
    b.push(LEFT, 331, 350, 42, Kind::Dropdown, layout_name(wall.layout, s.language).into(), String::new(), Some(Cmd::LayoutMenu));
    b.label(638, 305, 350, Kind::Field, b.t("Lớp hình nền", "Wallpaper layer"));
    b.push(638, 331, 350, 42, Kind::Dropdown, layer_name(layer, s.language).into(), String::new(), Some(Cmd::LayerMenu));

    b.push(LEFT, 392, 100, 26, Kind::Heading, b.t("Thư viện", "Library"), String::new(), None);
    let hint = if lib.count == 0 { b.t("Chưa có tệp. Mở thư viện để thêm.", "Empty. Open the library to add files.") } else { b.t("Chọn hoặc kéo vào màn hình.", "Select, or drag onto a display.") };
    b.label(LEFT + 110, 395, 300, Kind::Text, hint);
    b.push(778, 391, 120, 30, Kind::Link, b.t("Mở thư viện ›", "Open library ›"), String::new(), Some(Cmd::Go(Page::Library)));
    let previous = (lib.page > 0).then_some(Cmd::Library(crate::library::Action::Previous));
    let next = ((lib.page + 1) * 6 < lib.count).then_some(Cmd::Library(crate::library::Action::Next));
    b.push(914, 391, 34, 30, Kind::Button { primary: false }, "‹".into(), String::new(), previous);
    b.push(954, 391, 34, 30, Kind::Button { primary: false }, "›".into(), String::new(), next);
    let picked = v.pick.as_ref();
    for (k, (i, p, missing, ready)) in lib.cards.iter().take(6).enumerate() {
        let x = LEFT + k as i32 * 122;
        let name = file_name(&Background::Image(p.clone()), s.language);
        let name = if *missing { format!("! {name}") } else { name };
        let selected = picked.is_some_and(|x| x.0 == *i);
        let cmd = (!missing).then_some(Cmd::Pick(*i));
        b.push(x, 427, 110, 90, Kind::Thumbnail { selected, ready: *ready }, name, p.clone(), cmd);
    }

    let text = format!("{}: {}%", b.t("Âm lượng video", "Video volume"), tile.volume);
    b.push(LEFT, 528, 170, 62, Kind::Slider { value: tile.volume, max: 100 }, text, String::new(), Some(Cmd::Volume));
    b.push(453, 543, 170, 32, Kind::Link, b.t("Độ trong suốt ›", "Transparency ›"), String::new(), Some(Cmd::GlassView(true)));
    b.push(638, 544, 350, 32, Kind::Switch { on: tile.pause }, b.t("Tạm dừng video khi chơi game", "Pause video while gaming"), String::new(), Some(Cmd::Flip(Switch::PauseDisplay)));
    b.push(LEFT, 610, BODY, 1, Kind::Divider, String::new(), String::new(), None);

    let value = if layer == Target::Windows { &tile.windows } else { &tile.winapril };
    let now = match value {
        Background::Keep => b.t("nền của Windows", "Windows' own background"),
        other => file_name(other, s.language),
    };
    b.label(LEFT, 632, 270, Kind::Text, format!("{} {now}", b.t("Đang dùng", "In use:")));
    if let Some((_, p)) = picked {
        let name = file_name(&Background::Image(p.clone()), s.language);
        b.label(LEFT, 658, 270, Kind::Warning, format!("{} {name}", b.t("Đã chọn", "Selected:")));
    }
    let shared = if wall.layout == Layout::Each { b.t("Lưu riêng cho từng màn hình", "Saved for each display") } else { b.t("Dùng chung cho mọi màn hình", "Shared by all displays") };
    b.label(LEFT, 686, 400, Kind::Text, shared);
    b.button(548, 641, 140, b.t("Tuỳ chọn…", "Options…"), false, Cmd::Menu(layer));
    let chosen = picked.is_some();
    b.push(698, 641, 100, 41, Kind::Button { primary: false }, b.t("Hủy", "Cancel"), String::new(), chosen.then_some(Cmd::CancelPick));
    b.push(818, 641, 170, 41, Kind::Button { primary: true }, b.t("Áp dụng", "Apply"), String::new(), chosen.then_some(Cmd::ApplyPick));
}

/// The transparency part: the displays above choose whose values these are.
fn glass(b: &mut Builder, v: &View, tile: &Tile) {
    b.push(LEFT, 310, 450, 30, Kind::Heading, b.t("Độ trong suốt thanh và menu", "Bar and menu transparency"), String::new(), None);
    b.push(848, 310, 140, 30, Kind::Link, b.t("‹ Hình nền", "‹ Wallpaper"), String::new(), Some(Cmd::GlassView(false)));
    let own = v.wall.layout == Layout::Each && v.wall.monitors.len() > 1;
    let whose = match own {
        true => format!("{} {}", b.t("Đang chỉnh màn hình", "Changing display"), tile.number),
        false => b.t("Dùng chung cho mọi màn hình", "Shared by all displays"),
    };
    b.label(LEFT, 344, BODY, Kind::Text, whose);
    let names = [("Thanh tác vụ", "Taskbar"), ("Start và menu bật lên", "Start and flyouts"), ("Bảng điều khiển", "Control panel")];
    for (i, (surface, (vi, en))) in SURFACES.into_iter().zip(names).enumerate() {
        let value = tile.transparency.get(surface);
        let text = format!("{}: {value}%", b.t(vi, en));
        b.push(LEFT, 378 + i as i32 * 72, BODY, 62, Kind::Slider { value, max: MAX_TRANSPARENCY }, text, String::new(), Some(Cmd::Transparency(surface)));
    }
    if own {
        b.button(LEFT, 598, 300, b.t("Áp dụng cho mọi màn hình", "Apply to all displays"), false, Cmd::TransparencyAll);
    }
    let note = if v.saver {
        Some((Kind::Warning, b.t("Đang tiết kiệm pin: mọi nền tạm thời đặc.", "Battery saver is on: every background is solid for now.")))
    } else if v.solid_when_maximized {
        Some((Kind::Text, b.t("Khi có cửa sổ phóng to, thanh tác vụ đặc (tắt trong Cài đặt thanh).", "Under a maximized window the taskbar is solid (turn off in bar settings).")))
    } else {
        None
    };
    if let Some((kind, text)) = note {
        b.label(LEFT, 652, BODY, kind, text);
    }
    b.label(LEFT, 680, BODY, Kind::Text, b.t("Chữ và biểu tượng luôn rõ. Thanh tác vụ và Start của Windows không đổi.", "Text and icons stay solid. Windows' own taskbar and Start are untouched."));
}
