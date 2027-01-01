//! What is on every page: the grouped sidebar, the top bar, the title, and the popups over them.

use super::*;

/// Sidebar groups: heading (none for the first) and pages.
const GROUPS: [(&str, &str, &[Page]); 5] = [
    ("", "", &[Page::Overview, Page::Downloads]),
    ("MÀN HÌNH", "DISPLAY", &[Page::Wallpaper, Page::Library, Page::Canvas]),
    ("CHỤP VÀ PHÍM TẮT", "CAPTURE AND KEYS", &[Page::Capture, Page::Toolbar, Page::Shortcuts, Page::Clipboard]),
    ("WINDOWS", "WINDOWS", &[Page::Taskbar, Page::Explorer, Page::Components]),
    ("HỆ THỐNG", "SYSTEM", &[Page::Performance, Page::Devices, Page::Recovery, Page::Update]),
];

pub fn name(page: Page, lang: Lang) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| lang.pick(p.1, p.2))
}

/// Everything under the popups.
pub(super) fn frame(b: &mut Builder, v: &View, page: Page) {
    b.push(22, 17, 36, 36, Kind::Logo, String::new(), String::new(), None);
    b.push(69, 21, 150, 30, Kind::Brand, "WinApril".into(), String::new(), None);
    let mut y = 69;
    for (vi, en, pages) in GROUPS {
        if !vi.is_empty() {
            b.push(25, y + 2, 200, 18, Kind::Group, b.t(vi, en), String::new(), None);
            y += 20;
        }
        for &p in pages {
            let text = name(p, b.lang).to_string();
            b.push(12, y, 208, 35, Kind::Side { on: p == page, page: p }, text, String::new(), Some(Cmd::Go(p)));
            y += 35;
        }
    }

    let news = v.update.news();
    let width = if news.is_some() { 244 } else { 374 };
    let typed = match &v.popup {
        Popup::Search(q) => Some(q.clone()),
        _ => None,
    };
    let shown = typed.clone().filter(|q| !q.is_empty()).unwrap_or_else(|| b.t("Tìm cài đặt", "Search settings"));
    b.push(LEFT, 16, width, 42, Kind::Search { active: typed.is_some() }, shown, "Ctrl K".into(), Some(Cmd::Search));
    if let Some(version) = news {
        let text = format!("{} {version}", b.t("Bản mới", "Update"));
        b.push(520, 17, 176, 40, Kind::Button { primary: true }, text, String::new(), Some(Cmd::Go(Page::Update)));
    }
    b.push(706, 16, 121, 42, Kind::Appearance, b.t("Giao diện", "Appearance"), String::new(), Some(Cmd::Appearance));
    b.push(833, 18, 96, 38, Kind::Quiet, b.t("Tiếng Việt", "English"), String::new(), Some(Cmd::Language));
    b.push(933, 18, 28, 36, Kind::Quiet, "–".into(), String::new(), Some(Cmd::Minimize));
    b.push(963, 18, 28, 36, Kind::Quiet, "×".into(), String::new(), Some(Cmd::Close));

    b.push(LEFT, 82, 500, 42, Kind::Title, name(page, b.lang).into(), String::new(), None);
}

/// Drawn last, over the page. The first item of a popup is its box.
pub(super) fn popups(b: &mut Builder, v: &View) {
    match &v.popup {
        Popup::None => {}
        Popup::Select(list) => select::open(b, v, *list),
        Popup::Appearance => {
            b.push(706, 62, 282, 138, Kind::Popup, String::new(), String::new(), None);
            b.push(724, 74, 240, 22, Kind::Field, b.t("Màu nhấn", "Accent"), String::new(), None);
            for (i, accent) in ACCENTS.into_iter().enumerate() {
                let (vi, en) = accent.name();
                let text = b.t(vi, en);
                let on = accent == v.settings.accent;
                b.push(724 + i as i32 * 40, 100, 32, 32, Kind::Swatch { accent, on }, text, String::new(), Some(Cmd::Accent(accent)));
            }
            let mode = mode_name(v.settings.mode, b.lang);
            let text = format!("{}: {mode}", b.t("Sáng / tối", "Light / dark"));
            b.push(724, 146, 246, 40, Kind::Button { primary: false }, text, String::new(), Some(Cmd::Mode));
        }
        Popup::Search(query) => {
            let found = crate::search::find(b.lang, query);
            let rows = found.len().clamp(1, 8) as i32;
            b.push(LEFT, 62, 374, rows * 38 + 16, Kind::Popup, String::new(), String::new(), None);
            if found.is_empty() {
                let text = if query.trim().is_empty() { b.t("Gõ tên cài đặt…", "Type a setting name…") } else { b.t("Không tìm thấy cài đặt", "No setting found") };
                b.push(LEFT + 16, 70, 340, 38, Kind::Text, text, String::new(), None);
            }
            for (i, (page, text)) in found.into_iter().take(8).enumerate() {
                b.push(LEFT + 8, 70 + i as i32 * 38, 358, 36, Kind::Nav { on: i == 0 }, text.into(), String::new(), Some(Cmd::Go(page)));
            }
        }
    }
}

/// Where the topmost popup's items start; 0 without one.
pub fn layer_start(items: &[Item]) -> usize {
    items.iter().rposition(|i| i.kind == Kind::Popup).unwrap_or(0)
}

/// A box that opens a popup works beside an open one, and replaces it.
fn opens(item: &Item) -> bool {
    item.cmd.is_some() && matches!(item.kind, Kind::Search { .. } | Kind::Appearance | Kind::Dropdown { .. })
}

/// The item a press at this place uses: in the topmost layer, or a box that opens a popup and is not covered.
pub fn hit(items: &[Item], x: i32, y: i32) -> Option<usize> {
    let start = layer_start(items);
    if let Some(i) = items.iter().skip(start).position(|i| i.cmd.is_some() && i.rect.contains(x, y)) {
        return Some(start + i);
    }
    let covered = start > 0 && items[start].rect.contains(x, y);
    items.iter().position(|i| !covered && opens(i) && i.rect.contains(x, y))
}

/// Whether a press at this place leaves the open popup, so it only closes it.
pub fn leaves(items: &[Item], popup: &Popup, x: i32, y: i32) -> bool {
    let inside = |i: &Item| i.rect.contains(x, y);
    *popup != Popup::None && !items.get(layer_start(items)).is_some_and(inside) && !items.iter().any(|i| opens(i) && inside(i))
}
