//! What is on every page: the grouped sidebar, the top bar, the title, and the popups over them.

use super::*;

/// A child page of a group: its label and what opens it.
type Tab = (&'static str, &'static str, Cmd);

struct Group {
    vi: &'static str,
    en: &'static str,
    /// Whose icon the sidebar row shows.
    icon: Page,
    tabs: &'static [Tab],
}

/// The seven rows of the sidebar. The first tab of a group is where its row leads.
const GROUPS: [Group; 7] = [
    Group { vi: "Tổng quan", en: "Overview", icon: Page::Overview, tabs: &[("Tổng quan", "Overview", Cmd::Go(Page::Overview))] },
    Group { vi: "Tải xuống", en: "Downloads", icon: Page::Downloads, tabs: &[("Tải xuống", "Downloads", Cmd::Go(Page::Downloads))] },
    Group {
        vi: "Hình nền",
        en: "Wallpaper",
        icon: Page::Wallpaper,
        tabs: &[("Hình nền", "Wallpaper", Cmd::Go(Page::Wallpaper)), ("Thư viện", "Library", Cmd::Go(Page::Library)), ("Canvas", "Canvas", Cmd::Go(Page::Canvas))],
    },
    Group {
        vi: "Chụp màn hình",
        en: "Screenshots",
        icon: Page::Capture,
        tabs: &[
            ("Chụp", "Capture", Cmd::Go(Page::Capture)),
            ("Thanh công cụ", "Toolbar", Cmd::Go(Page::Toolbar)),
            ("Phím tắt", "Shortcuts", Cmd::Go(Page::Shortcuts)),
            ("Clipboard", "Clipboard", Cmd::Go(Page::Clipboard)),
        ],
    },
    Group {
        vi: "Windows",
        en: "Windows",
        icon: Page::Components,
        tabs: &[
            ("Taskbar", "Taskbar", Cmd::Go(Page::Taskbar)),
            ("Explorer", "Explorer", Cmd::Go(Page::Explorer)),
            ("Thành phần Windows", "Components", Cmd::Go(Page::Components)),
            ("Window Manager & Icons", "Window Manager & Icons", Cmd::Go(Page::Tools)),
            ("Quản lý ứng dụng ↗", "Manage apps ↗", Cmd::ManageApps),
        ],
    },
    Group {
        vi: "Thiết bị & Hiệu năng",
        en: "Devices & Performance",
        icon: Page::Performance,
        tabs: &[("Pin thiết bị", "Device battery", Cmd::Go(Page::Devices)), ("Hiệu năng", "Performance", Cmd::Go(Page::Performance))],
    },
    Group {
        vi: "Hệ thống",
        en: "System",
        icon: Page::Recovery,
        tabs: &[("Khôi phục", "Recovery", Cmd::Go(Page::Recovery)), ("Cập nhật", "Updates", Cmd::Go(Page::Update))],
    },
];

/// Height of one sidebar row: all of them fit the shortest window.
const ROW: i32 = 44;

pub fn name(page: Page, lang: Lang) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| lang.pick(p.1, p.2))
}

/// Everything under the popups.
pub(super) fn frame(b: &mut Builder, v: &View, page: Page) {
    b.push(22, 17, 36, 36, Kind::Logo, String::new(), String::new(), None);
    b.push(69, 21, 150, 30, Kind::Brand, "WinApril".into(), String::new(), None);
    let current = GROUPS.iter().find(|g| g.tabs.iter().any(|t| t.2 == Cmd::Go(page)));
    for (i, group) in GROUPS.iter().enumerate() {
        let on = current.is_some_and(|c| c.en == group.en);
        let text = b.t(group.vi, group.en);
        b.push(12, 69 + i as i32 * ROW, 208, ROW - 4, Kind::Side { on, page: group.icon }, text, String::new(), Some(group.tabs[0].2));
    }

    // what hangs at the right edge moves with it on a wider page
    let wide = size(page).0 - WIDTH;
    b.wide = wide;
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
        b.push(520 + wide, 17, 176, 40, Kind::Button { primary: true }, text, String::new(), Some(Cmd::Go(Page::Update)));
    }
    b.push(706 + wide, 16, 121, 42, Kind::Appearance, b.t("Giao diện", "Appearance"), String::new(), Some(Cmd::Appearance));
    b.push(833 + wide, 18, 96, 38, Kind::Quiet, b.t("Tiếng Việt", "English"), String::new(), Some(Cmd::Language));
    b.push(933 + wide, 18, 28, 36, Kind::Quiet, "–".into(), String::new(), Some(Cmd::Minimize));
    b.push(963 + wide, 18, 28, 36, Kind::Quiet, "×".into(), String::new(), Some(Cmd::Close));

    // A group with child pages shows them in the title's place; the empty title still marks
    // where the part that scrolls begins.
    match current.filter(|g| g.tabs.len() > 1) {
        Some(group) => {
            b.push(LEFT, 82, 1, 1, Kind::Title, String::new(), String::new(), None);
            let mut x = LEFT;
            for &(vi, en, cmd) in group.tabs {
                let text = b.t(vi, en);
                let w = text.chars().count() as i32 * 7 + 28;
                b.push(x, 80, w, 38, Kind::Tab { on: cmd == Cmd::Go(page) }, text, String::new(), Some(cmd));
                x += w + 2;
            }
        }
        None => b.push(LEFT, 82, 500, 42, Kind::Title, name(page, b.lang).into(), String::new(), None),
    }
}

/// Drawn last, over the page. The first item of a popup is its box.
pub(super) fn popups(b: &mut Builder, v: &View) {
    match &v.popup {
        Popup::None => {}
        Popup::Select(list) => select::open(b, v, *list),
        Popup::Entry { entry, text } => {
            let x = (size(Page::Canvas).0 - 560) / 2;
            b.push(x, 300, 560, 176, Kind::Popup, String::new(), String::new(), None);
            let title = match entry {
                Entry::Site => b.t("Địa chỉ web cần mở", "Web address to open"),
                Entry::Text => b.t("Chữ hiện trên ô", "Words to show on the tile"),
                Entry::Rename(_) => b.t("Tên mới của ô", "New name of the tile"),
                Entry::LayoutName => b.t("Tên bố cục (tên mới sẽ tạo bố cục mới)", "Layout name (a new name makes a new layout)"),
                Entry::LayoutRule => b.t("Các vùng: x,y,rộng,cao;…", "Zones: x,y,width,height;…"),
            };
            b.push(x + 24, 316, 512, 26, Kind::Heading, title, String::new(), None);
            // the end of a long line is what is being typed
            let shown: String = text.chars().skip(text.chars().count().saturating_sub(58)).collect();
            b.push(x + 24, 354, 512, 42, Kind::Input, shown, String::new(), None);
            let paste = b.t("Dán (Ctrl+V)", "Paste (Ctrl+V)");
            b.push(x + 24, 416, 150, 38, Kind::Button { primary: false }, paste, String::new(), Some(Cmd::EntryPaste));
            let cancel = b.t("Huỷ", "Cancel");
            b.push(x + 300, 416, 110, 38, Kind::Button { primary: false }, cancel, String::new(), Some(Cmd::EntryCancel));
            let done = b.t("Xong", "Done");
            b.push(x + 422, 416, 114, 38, Kind::Button { primary: true }, done, String::new(), Some(Cmd::EntryDone));
        }
        Popup::Appearance => {
            let x = 646 + b.wide;
            b.push(x, 66, 334, 226, Kind::Popup, String::new(), String::new(), None);
            b.push(x+20, 82, 290, 26, Kind::Heading, b.t("Giao diện","Appearance"), String::new(), None);
            b.push(x+20, 112, 290, 22, Kind::Field, b.t("Màu nhấn","Accent"), String::new(), None);
            for (i,accent) in ACCENTS.into_iter().enumerate() {
                let (vi,en)=accent.name();
                b.push(x+20+i as i32*60,140,42,42,Kind::Swatch{accent,on:accent==v.settings.accent},b.t(vi,en),String::new(),Some(Cmd::Accent(accent)));
            }
            b.push(x+20,196,294,1,Kind::Divider,String::new(),String::new(),None);
            let text=format!("{} · {}",b.t("Sáng / tối","Light / dark"),mode_name(v.settings.mode,b.lang));
            b.button(x+20,216,294,text,false,Cmd::Mode);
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
