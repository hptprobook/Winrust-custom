//! "Window Manager & Icons": window zones and the WinApril / Windows icon themes, drawn by the panel.

use super::*;

/// What the page shows; filled by `win/tools.rs`.
#[derive(Clone, Default)]
pub struct ToolsView {
    /// The saved layouts by name.
    pub layouts: Vec<String>,
    pub name: String,
    /// `x,y,w,h;…` in percent.
    pub rule: String,
    /// The zone an application is assigned to, from 0.
    pub zone: usize,
    pub zones_on: bool,
    /// Index into `artwork::THEMES`; out of range for imported artwork.
    pub theme: usize,
    /// Picture files of the chosen theme: folder, text file, Start.
    pub previews: Vec<String>,
    pub status: String,
    pub failed: bool,
}

/// Something pressed on the page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// A saved layout.
    Pick(usize),
    Theme(usize),
    Name,
    Rule,
    Zone(bool),
    Assign,
    Save,
    Disable,
    SavePlaces,
    RestorePlaces,
    Import,
    ApplyTheme,
    ApplyFiles,
    ApplyFolder,
    UndoTheme,
    WindowsShortcut,
    WindowsFolder,
    UndoWindows,
}

pub(super) fn page(b: &mut Builder, v: &View) {
    let t = &v.tools;
    let use_tool = |tool| Some(Cmd::Tool(tool));
    let button = |b: &mut Builder, x: i32, y: i32, w: i32, vi: &str, en: &str, primary: bool, tool: Tool| {
        let text = b.t(vi, en);
        b.button(x, y, w, text, primary, Cmd::Tool(tool));
    };

    let text = b.t("Cửa sổ • Giữ Shift khi kéo để xếp vào vùng", "Windows • Hold Shift while dragging to snap");
    b.push(LEFT, 130, 500, 24, Kind::Heading, text, String::new(), None);
    let text = if t.zones_on { b.t("Đang bật vùng", "Zones on") } else { b.t("Vùng đang tắt", "Zones off") };
    b.push(LEFT + 560, 128, 160, 28, Kind::Badge { good: t.zones_on }, text, String::new(), None);

    // the layout and its rule on one line
    if t.layouts.is_empty() {
        b.push(LEFT, 162, 180, 38, Kind::Key, t.name.clone(), String::new(), None);
    } else {
        let open = v.popup == Popup::Select(List::ZoneLayout);
        b.push(LEFT, 162, 180, 38, Kind::Dropdown { open }, t.name.clone(), String::new(), Some(Cmd::List(List::ZoneLayout)));
    }
    let text = b.t("Đổi tên…", "Rename…");
    b.push(LEFT + 188, 162, 106, 38, Kind::Button { primary: false }, text, String::new(), use_tool(Tool::Name));
    b.push(LEFT + 306, 162, 320, 38, Kind::Key, t.rule.clone(), String::new(), None);
    let text = b.t("Sửa…", "Edit…");
    b.push(LEFT + 634, 162, 86, 38, Kind::Button { primary: false }, text, String::new(), use_tool(Tool::Rule));

    b.push(LEFT, 210, 260, 140, Kind::Zones, String::new(), t.rule.clone(), None);
    let text = b.t("X, Y, rộng, cao theo %; dấu ; ngăn các vùng.", "X, Y, width, height in %; ; between zones.");
    b.label(LEFT + 278, 212, 442, Kind::Text, text);
    let text = b.t("Vùng số", "Zone number");
    b.label(LEFT + 278, 250, 110, Kind::Text, text);
    b.push(LEFT + 396, 242, 38, 38, Kind::Button { primary: false }, "−".into(), String::new(), use_tool(Tool::Zone(false)));
    b.push(LEFT + 440, 242, 56, 38, Kind::Key, (t.zone + 1).to_string(), String::new(), None);
    b.push(LEFT + 502, 242, 38, 38, Kind::Button { primary: false }, "+".into(), String::new(), use_tool(Tool::Zone(true)));
    button(b, LEFT + 278, 296, 340, "Gán ứng dụng cho vùng • Màn hình này", "Assign an app on this display", false, Tool::Assign);

    button(b, LEFT, 360, 190, "Lưu và bật vùng", "Save and enable", true, Tool::Save);
    button(b, LEFT + 198, 360, 130, "Tắt vùng", "Disable", false, Tool::Disable);
    button(b, LEFT + 336, 360, 188, "Lưu vị trí ứng dụng", "Save app positions", false, Tool::SavePlaces);
    button(b, LEFT + 532, 360, 188, "Khôi phục vị trí", "Restore positions", false, Tool::RestorePlaces);
    if !t.status.is_empty() {
        let kind = if t.failed { Kind::Warning } else { Kind::Text };
        b.label(LEFT, 406, BODY, kind, t.status.clone());
    }
    b.push(LEFT, 434, BODY, 1, Kind::Divider, String::new(), String::new(), None);

    let text = b.t("Biểu tượng • Xem trước", "Icons • Preview");
    b.push(LEFT, 448, 260, 26, Kind::Heading, text, String::new(), None);
    let theme = crate::artwork::THEMES.get(t.theme).map_or_else(|| b.t("Ảnh đã nhập", "Imported image"), |n| n.to_string());
    let open = v.popup == Popup::Select(List::IconTheme);
    b.push(LEFT + 390, 442, 180, 38, Kind::Dropdown { open }, theme, String::new(), Some(Cmd::List(List::IconTheme)));
    button(b, LEFT + 578, 442, 142, "Nhập ảnh…", "Import image…", false, Tool::Import);
    for (i, path) in t.previews.iter().take(3).enumerate() {
        b.push(LEFT + i as i32 * 64, 488, 52, 52, Kind::Art, String::new(), path.clone(), None);
    }
    let text = b.t("WinApril: thư mục, tệp TXT và nút Start.", "WinApril: folders, TXT files and the Start button.");
    b.label(LEFT + 206, 504, 510, Kind::Text, text);
    button(b, LEFT, 550, 160, "Áp dụng chủ đề", "Apply theme", true, Tool::ApplyTheme);
    button(b, LEFT + 168, 550, 220, "Chọn ứng dụng hoặc tệp…", "Select apps or files…", false, Tool::ApplyFiles);
    button(b, LEFT + 396, 550, 146, "Chọn thư mục…", "Choose folder…", false, Tool::ApplyFolder);
    button(b, LEFT + 550, 550, 170, "Hoàn tác WinApril", "Undo in WinApril", false, Tool::UndoTheme);
    let text = b.t("Windows: chỉ đổi mục bạn chọn, sau khi xác nhận.", "Windows: only the item you pick changes, after you confirm.");
    b.label(LEFT, 606, BODY, Kind::Text, text);
    button(b, LEFT, 634, 220, "Đổi biểu tượng .lnk…", "Change a .lnk icon…", false, Tool::WindowsShortcut);
    button(b, LEFT + 228, 634, 240, "Đổi biểu tượng thư mục…", "Change a folder icon…", false, Tool::WindowsFolder);
    button(b, LEFT + 476, 634, 244, "Hoàn tác trong Windows", "Undo in Windows", false, Tool::UndoWindows);
}
