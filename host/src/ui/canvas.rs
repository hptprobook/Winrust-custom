//! The Canvas page: turning it on, choosing its display and arranging its widgets.

use super::*;
use crate::canvas::{Action, LAYERS, MAX_APPS, Scene, Status, Theme, Widget};

/// A button lower than the usual one. Without a command it shows faded.
fn small(b: &mut Builder, x: i32, y: i32, w: i32, text: String, primary: bool, action: Option<Action>) {
    b.push(x, y, w, 34, Kind::Button { primary }, text, String::new(), action.map(Cmd::Canvas));
}

pub(super) fn page(b: &mut Builder, v: &View) {
    let c = &v.canvas;
    let enabled = v.settings.canvas;
    let text = b.t("Tiện ích trên màn hình phụ. Tự ẩn khi màn đó có cửa sổ phóng to hoặc toàn màn hình.", "Widgets on a second display. Hidden while a window there is maximized or full screen.");
    b.label(LEFT, 137, BODY, Kind::Text, text);
    let text = b.t("Bật Canvas", "Show Canvas");
    b.push(LEFT, 165, 164, 36, Kind::Switch { on: enabled }, text, String::new(), Some(Cmd::Flip(Switch::Canvas)));
    for (i, display) in c.displays.iter().take(3).enumerate() {
        let x = LEFT + 190 + i as i32 * 176;
        small(b, x, 166, 170, display.clone(), i == c.chosen, Some(Action::Monitor(i as u8)));
    }
    let status = match () {
        () if c.displays.is_empty() => b.t("Chỉ có một màn hình: Canvas không hiện gì.", "There is only one display: Canvas shows nothing."),
        () if !enabled => b.t("Đang tắt. Bật để hiện trên màn hình đã chọn.", "Off. Turn it on to show it on the chosen display."),
        () if !c.running => b.t("Chưa hiện được trên màn hình này.", "Could not be shown on this display."),
        () if c.hidden => b.t("Đang ẩn: màn đó có cửa sổ phóng to hoặc toàn màn hình.", "Hidden: a window there is maximized or full screen."),
        () if c.layout.locked => b.t("Đang hiện. Bấm “Sửa bố cục” để sắp xếp widget.", "Showing. Press “Edit layout” to arrange the widgets."),
        () => b.t("Đang sửa: kéo để chuyển chỗ, kéo góc để đổi cỡ. Ctrl+mũi tên, Ctrl+Z, Delete.", "Editing: drag to move, drag a corner to resize. Ctrl+arrows, Ctrl+Z, Delete."),
    };
    b.label(LEFT, 207, BODY, Kind::Text, status);
    if c.running {
        bar(b, c);
        look(b, c);
        if c.layout.locked { content(b, c) } else { editor(b, c) }
    }
}

/// Scenes, edit, undo and the layout as a file.
fn bar(b: &mut Builder, c: &Status) {
    for (i, scene) in Scene::ALL.into_iter().enumerate() {
        let text = scene.name(b.lang).to_string();
        small(b, LEFT + i as i32 * 94, 232, 88, text, scene == c.layout.scene, Some(Action::Scene(scene)));
    }
    let locked = c.layout.locked;
    let text = if locked { b.t("Sửa bố cục", "Edit layout") } else { b.t("Xong", "Done") };
    small(b, LEFT + 384, 232, 104, text, !locked, Some(Action::Lock));
    small(b, LEFT + 494, 232, 42, "↶".into(), false, (!locked && c.can_undo).then_some(Action::Undo));
    small(b, LEFT + 540, 232, 42, "↷".into(), false, (!locked && c.can_redo).then_some(Action::Redo));
    let text = b.t("Đặt lại", "Reset");
    small(b, LEFT + 588, 232, 66, text, false, (!locked).then_some(Action::Reset));
    small(b, LEFT + 660, 232, 60, "JSON".into(), false, Some(Action::Export));
}

/// The five colour sets, and whether the scene follows the app in front.
fn look(b: &mut Builder, c: &Status) {
    for (i, theme) in Theme::ALL.into_iter().enumerate() {
        small(b, LEFT + i as i32 * 108, 272, 102, theme.name().into(), theme == c.layout.theme, Some(Action::Theme(theme)));
    }
    let text = b.t("Tự đổi cảnh", "Auto scenes");
    b.push(LEFT + 548, 272, 172, 34, Kind::Switch { on: c.layout.auto }, text, String::new(), Some(Cmd::Canvas(Action::Auto)));
}

/// While locked: what the widgets show that is the user's own.
fn content(b: &mut Builder, c: &Status) {
    let text = b.t("Nội dung", "Content");
    b.label(LEFT, 322, 300, Kind::Field, text);
    let text = b.t("Mở tệp ghi chú", "Open the notes file");
    small(b, LEFT, 348, 200, text, false, Some(Action::OpenNotes));
    let text = b.t("Mở tệp việc hôm nay", "Open the to-do file");
    small(b, LEFT + 208, 348, 200, text, false, Some(Action::OpenTodo));
    let text = b.t("Thư viện tiện ích", "Widget gallery");
    small(b, LEFT + 416, 348, 200, text, false, Some(Action::Gallery));
    let text = b.t("Ứng dụng của bạn trong “Mở nhanh”", "Your apps in the launcher");
    b.label(LEFT, 400, 400, Kind::Field, text);
    for (i, app) in c.layout.apps.iter().take(MAX_APPS).enumerate() {
        let y = 426 + i as i32 * 38;
        b.push(LEFT, y + 6, 300, 22, Kind::Text, app.name.clone(), String::new(), None);
        let text = b.t("Bỏ", "Remove");
        small(b, LEFT + 308, y, 100, text, false, Some(Action::RemoveApp(i as u8)));
    }
    if c.layout.apps.len() < MAX_APPS {
        let text = b.t("Thêm ứng dụng…", "Add an app…");
        small(b, LEFT, 426 + c.layout.apps.len() as i32 * 38, 200, text, false, Some(Action::AddApp));
    }
}

/// While unlocked: the gallery, auto-arrange, the layer list and the properties of the selected one.
fn editor(b: &mut Builder, c: &Status) {
    let text = b.t("Thư viện tiện ích", "Widget gallery");
    small(b, LEFT, 322, 200, text, true, Some(Action::Gallery));
    let text = b.t("Tự sắp xếp", "Auto-arrange");
    small(b, LEFT + 208, 322, 160, text, false, (!c.layout.items().is_empty()).then_some(Action::Tidy));
    let text = b.t("Thư viện mở trên màn hình phụ: gõ để tìm.", "The gallery opens on the second display: type to search.");
    b.push(LEFT + 380, 328, 340, 22, Kind::Text, text, String::new(), None);
    layers(b, c);
    let x = LEFT + 324;
    let Some(item) = c.selected.and_then(|i| c.layout.items().get(i)) else {
        let text = b.t("Chọn một widget trên màn hình phụ hoặc trong danh sách.", "Select a widget on the second display or in the list.");
        b.label(x, 388, 396, Kind::Text, text);
        return;
    };
    b.push(x, 384, 166, 24, Kind::Heading, item.widget.name(b.lang).into(), String::new(), None);
    for (i, color) in c.layout.theme.palette().accents.into_iter().enumerate() {
        let on = usize::from(item.color) == i;
        let text = format!("#{color:06X}");
        b.push(x + 178 + i as i32 * 36, 380, 32, 32, Kind::Dot { color, on }, text, String::new(), Some(Cmd::Canvas(Action::Color(i as u8))));
    }
    let size = (item.size * 100.0).round() as i32;
    let sliders = [
        (format!("{}: {size}%", b.t("Kích thước", "Size")), (size - 50).clamp(0, 130) as u8, 130, Action::Size),
        (format!("{}: {}%", b.t("Độ đậm của nền", "Card opacity"), item.background), item.background, 100, Action::Background),
        (format!("{}: {}", b.t("Bo góc", "Corner"), item.corner), item.corner, 48, Action::Corner),
    ];
    for (i, (text, value, max, action)) in sliders.into_iter().enumerate() {
        b.push(x, 420 + i as i32 * 50, 396, 46, Kind::Slider { value, max }, text, String::new(), Some(Cmd::Canvas(action)));
    }
    let buttons = [("Lên trước", "To front", Action::Front), ("Ra sau", "To back", Action::Back), ("Xoá", "Delete", Action::Delete)];
    for (i, (vi, en, action)) in buttons.into_iter().enumerate() {
        let text = b.t(vi, en);
        small(b, x + i as i32 * 134, 576, 128, text, false, Some(action));
    }
    let text = match item.widget {
        Widget::Notes => Some((b.t("Mở tệp ghi chú", "Open the notes file"), Action::OpenNotes)),
        Widget::Todo => Some((b.t("Mở tệp việc hôm nay", "Open the to-do file"), Action::OpenTodo)),
        _ => None,
    };
    if let Some((text, action)) = text {
        small(b, x, 620, 262, text, false, Some(action));
    }
}

/// The front widget first, as it lies on the display.
fn layers(b: &mut Builder, c: &Status) {
    let text = b.t("Lớp", "Layers");
    b.label(LEFT, 384, 300, Kind::Field, text);
    let items = c.layout.items();
    let pages = items.len().div_ceil(LAYERS).max(1);
    let page = c.page.min(pages - 1);
    for (row, (index, item)) in items.iter().enumerate().rev().skip(page * LAYERS).take(LAYERS).enumerate() {
        let y = 410 + row as i32 * 32;
        let on = c.selected == Some(index);
        let text = item.widget.name(b.lang).to_string();
        b.push(LEFT, y, 240, 30, Kind::Nav { on }, text, String::new(), Some(Cmd::Canvas(Action::Select(index as u8))));
        b.push(LEFT + 248, y + 1, 50, 28, Kind::Switch { on: !item.hidden }, String::new(), String::new(), Some(Cmd::Canvas(Action::ShowHide(index as u8))));
    }
    if pages > 1 {
        small(b, LEFT, 640, 48, "‹".into(), false, (page > 0).then_some(Action::Layers(-1)));
        small(b, LEFT + 56, 640, 48, "›".into(), false, (page + 1 < pages).then_some(Action::Layers(1)));
        b.push(LEFT + 118, 646, 80, 22, Kind::Text, format!("{}/{pages}", page + 1), String::new(), None);
    }
}
