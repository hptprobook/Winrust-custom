//! The Canvas page: turning it on, choosing its display, and arranging its widgets on a preview that is
//! the same picture as the second display.

use super::*;
use crate::canvas::{Action, Group, Item as Tile, MAX_APPS, MAX_CUSTOM, Make, Scene, Shelf, Status, Theme, Widget};

/// Where the preview sits, 16 by 9.
pub const BOARD: Rect = Rect { x: LEFT, y: 222, w: 744, h: 418 };
/// The library, right of the preview.
const SHELF: i32 = LEFT + 756;
const SHELF_WIDTH: i32 = 220;

/// A button lower than the usual one. Without a command it shows faded.
fn small(b: &mut Builder, x: i32, y: i32, w: i32, text: impl Into<String>, primary: bool, action: Option<Action>) {
    b.push(x, y, w, 32, Kind::Button { primary }, text.into(), String::new(), action.map(Cmd::Canvas));
}

pub(super) fn page(b: &mut Builder, v: &View) {
    let c = &v.canvas;
    let enabled = v.settings.canvas;
    let text = b.t("Bật Canvas", "Show Canvas");
    b.push(LEFT, 132, 150, 36, Kind::Switch { on: enabled }, text, String::new(), Some(Cmd::Flip(Switch::Canvas)));
    for (i, display) in c.displays.iter().take(3).enumerate() {
        small(b, LEFT + 162 + i as i32 * 156, 134, 150, display.clone(), i == c.chosen, Some(Action::Monitor(i as u8)));
    }
    let status = match () {
        () if c.displays.is_empty() => b.t("Chỉ có một màn hình: Canvas không hiện gì.", "Only one display: nothing is shown."),
        () if !enabled => b.t("Đang tắt.", "Off."),
        () if !c.running => b.t("Chưa hiện được trên màn hình này.", "Could not be shown there."),
        () if c.hidden => b.t("Đang ẩn: màn đó có cửa sổ toàn màn hình.", "Hidden: a full screen window is there."),
        () => b.t("Đang hiện. Sửa ở đây, màn phụ đổi ngay.", "Showing. Changes here appear at once."),
    };
    let x = LEFT + 162 + c.displays.len().min(3) as i32 * 156 + 8;
    b.push(x, 140, LEFT + 976 - x, 22, Kind::Text, status, String::new(), None);
    if !c.running {
        let text = b.t("Bật Canvas với hai màn hình để sắp xếp widget ở đây.", "Turn Canvas on with two displays to arrange widgets here.");
        b.label(LEFT, 196, 720, Kind::Text, text);
        return;
    }
    bar(b, c);
    b.push(BOARD.x, BOARD.y, BOARD.w, BOARD.h, Kind::Board, String::new(), String::new(), None);
    properties(b, c);
    library(b, c);
}

/// Scenes, undo and the layout as a whole.
fn bar(b: &mut Builder, c: &Status) {
    for (i, scene) in Scene::ALL.into_iter().enumerate() {
        let text = scene.name(b.lang).to_string();
        small(b, LEFT + i as i32 * 96, 180, 90, text, scene == c.layout.scene, Some(Action::Scene(scene)));
    }
    small(b, LEFT + 398, 180, 38, "↶", false, c.can_undo.then_some(Action::Undo));
    small(b, LEFT + 440, 180, 38, "↷", false, c.can_redo.then_some(Action::Redo));
    let text = b.t("Tự xếp", "Tidy");
    small(b, LEFT + 486, 180, 76, text, false, (!c.layout.items().is_empty()).then_some(Action::Tidy));
    let text = b.t("Đặt lại", "Reset");
    small(b, LEFT + 568, 180, 76, text, false, Some(Action::Reset));
    small(b, LEFT + 650, 180, 94, b.t("Xuất JSON", "Export JSON"), false, Some(Action::Export));
}

/// The selected tile, then the colours of the whole Canvas, or the apps of the launcher.
fn properties(b: &mut Builder, c: &Status) {
    let item = c.selected.and_then(|i| c.layout.items().get(i));
    match item {
        Some(item) => selected(b, c, item),
        None => {
            let text = b.t("Bấm một ô: kéo để chuyển chỗ, kéo chấm tròn ở góc để đổi cỡ.", "Click a tile: drag it to move, drag the round handle to resize.");
            b.label(LEFT, 656, 744, Kind::Text, text);
            let text = b.t("Phím: Ctrl+mũi tên, Ctrl+Z, Ctrl+Y, Delete.", "Keys: Ctrl+arrows, Ctrl+Z, Ctrl+Y, Delete.");
            b.label(LEFT, 680, 744, Kind::Text, text);
        }
    }
    if item.is_some_and(|i| i.widget == Widget::Launcher) {
        apps(b, c);
        return;
    }
    for (i, theme) in Theme::ALL.into_iter().enumerate() {
        small(b, LEFT + i as i32 * 108, 762, 102, theme.name(), theme == c.layout.theme, Some(Action::Theme(theme)));
    }
    let text = b.t("Tự đổi cảnh", "Auto scenes");
    b.push(LEFT + 572, 762, 172, 32, Kind::Switch { on: c.layout.auto }, text, String::new(), Some(Cmd::Canvas(Action::Auto)));
}

fn selected(b: &mut Builder, c: &Status, item: &Tile) {
    let definition = c.layout.definition(item.custom).filter(|_| item.widget == Widget::Custom);
    let name = definition.map_or_else(|| item.widget.name(b.lang).to_string(), |d| d.name.clone());
    b.push(LEFT, 656, 180, 24, Kind::Heading, name, String::new(), None);
    for (i, &(cols, rows)) in item.widget.sizes().iter().take(6).enumerate() {
        let on = (cols, rows) == (item.cols, item.rows);
        small(b, LEFT + 188 + i as i32 * 54, 652, 48, format!("{cols}×{rows}"), on, Some(Action::Size(i as u8)));
    }
    for (i, color) in c.layout.theme.palette().accents.into_iter().enumerate() {
        let on = usize::from(item.color) == i;
        let text = format!("#{color:06X}");
        b.push(LEFT + 532 + i as i32 * 36, 652, 32, 32, Kind::Dot { color, on }, text, String::new(), Some(Cmd::Canvas(Action::Color(i as u8))));
    }
    let text = format!("{}: {}%", b.t("Độ đậm của nền", "Tile opacity"), item.background);
    let slider = Kind::Slider { value: item.background, max: 100 };
    b.push(LEFT, 696, 340, 46, slider, text, String::new(), Some(Cmd::Canvas(Action::Background)));
    let text = b.t("Xoá ô", "Remove tile");
    small(b, LEFT + 356, 704, 96, text, false, Some(Action::Delete));
    let extra = match item.widget {
        Widget::Notes => Some((b.t("Mở tệp ghi chú", "Open the notes file"), Action::OpenNotes)),
        Widget::Todo => Some((b.t("Mở tệp việc hôm nay", "Open the to-do file"), Action::OpenTodo)),
        Widget::Fps => Some((b.t("Cấp quyền đo FPS", "Allow measuring FPS"), Action::AllowFps)),
        Widget::Custom => Some((b.t("Đổi tên", "Rename"), Action::Rename)),
        _ => None,
    };
    if let Some((text, action)) = extra {
        small(b, LEFT + 460, 704, 170, text, false, Some(action));
    }
    if item.widget == Widget::Fps {
        b.label(LEFT, 742, 744, Kind::Field, fps_status(b, &c.fps));
    }
}

/// Why the frame rate shows or does not.
fn fps_status(b: &Builder, state: &crate::canvas::view::FpsState) -> String {
    use crate::canvas::view::FpsState;
    match state {
        FpsState::Idle => b.t("FPS: chờ game toàn màn hình.", "FPS: waiting for a full screen game."),
        FpsState::Running(_) => b.t("FPS: đang đo.", "FPS: measuring."),
        FpsState::Denied => b.t("FPS: chưa có quyền. Bấm “Cấp quyền đo FPS”.", "FPS: no permission. Press “Allow measuring FPS”."),
        FpsState::SignOut => b.t("FPS: đã cấp quyền. Đăng xuất rồi đăng nhập lại.", "FPS: allowed. Sign out and in again."),
        FpsState::Failed => b.t("FPS: Windows không mở được bộ đo.", "FPS: Windows' meter would not start."),
    }
}

/// The user's apps in the launcher.
fn apps(b: &mut Builder, c: &Status) {
    for (i, app) in c.layout.apps.iter().take(MAX_APPS).enumerate() {
        let text = format!("{} ×", app.name.chars().take(9).collect::<String>());
        small(b, LEFT + i as i32 * 106, 762, 100, text, false, Some(Action::RemoveApp(i as u8)));
    }
    if c.layout.apps.len() < MAX_APPS {
        let text = b.t("+ App…", "+ App…");
        small(b, LEFT + c.layout.apps.len() as i32 * 106, 762, 90, text, true, Some(Action::AddApp));
    }
}

/// Widgets by group, and the user's own.
fn library(b: &mut Builder, c: &Status) {
    let shelves = Group::ALL.into_iter().map(Shelf::Group).chain([Shelf::Own]);
    for (i, shelf) in shelves.enumerate() {
        let text = match shelf {
            Shelf::Group(group) => group.name(b.lang).to_string(),
            Shelf::Own => b.t("Của bạn", "Yours"),
        };
        let (x, y) = (SHELF + (i % 3) as i32 * 74, 180 + (i / 3) as i32 * 36);
        small(b, x, y, 72, text, shelf == c.shelf, Some(Action::Shelf(shelf)));
    }
    let items = c.layout.items();
    match c.shelf {
        Shelf::Group(group) => {
            for (i, widget) in Widget::ALL.into_iter().filter(|w| w.group() == group).enumerate() {
                let on = items.iter().any(|item| item.widget == widget);
                let room = c.layout.room(widget);
                let text = if room { format!("+ {}", widget.name(b.lang)) } else { format!("{} · {}", widget.name(b.lang), b.t("hết chỗ", "no room")) };
                let y = 262 + i as i32 * 38;
                b.push(SHELF, y, SHELF_WIDTH, 34, Kind::Nav { on }, text, String::new(), room.then_some(Cmd::Canvas(Action::Add(widget))));
            }
        }
        Shelf::Own => {
            let room = c.layout.custom.len() < MAX_CUSTOM;
            let makes = [
                (b.t("+ Mở app", "+ App"), Make::App),
                (b.t("+ Web", "+ Web"), Make::Site),
                (b.t("+ Chữ", "+ Text"), Make::Text),
                (b.t("+ Ảnh", "+ Image"), Make::Image),
                (b.t("+ Số từ tệp", "+ Number"), Make::Number),
            ];
            for (i, (text, make)) in makes.into_iter().enumerate() {
                let (x, y) = (SHELF + (i % 2) as i32 * 112, 262 + (i / 2) as i32 * 36);
                small(b, x, y, 108, text, false, room.then_some(Action::Create(make)));
            }
            for (i, custom) in c.layout.custom.iter().take(MAX_CUSTOM).enumerate() {
                let y = 380 + i as i32 * 38;
                let on = items.iter().any(|item| item.widget == Widget::Custom && item.custom == custom.id);
                let text = format!("+ {}", custom.name);
                b.push(SHELF, y, SHELF_WIDTH - 36, 34, Kind::Nav { on }, text, String::new(), Some(Cmd::Canvas(Action::AddCustom(custom.id))));
                small(b, SHELF + SHELF_WIDTH - 32, y + 1, 32, "×", false, Some(Action::DeleteCustom(custom.id)));
            }
        }
    }
}
