//! Canvas: widgets on a display other than the primary one. The rules here are platform independent:
//! which display, when it hides, where widgets are, and how the editor changes them.

pub mod arrange;
pub mod clock;
pub mod detect;
pub mod editor;
pub mod fps;
pub mod theme;
pub mod view;
pub mod widgets;
#[cfg(test)]
mod tests;

pub use arrange::Cells;
pub use editor::Editor;
pub use theme::Theme;
pub use widgets::{Group, Widget};

use crate::{displays::Monitor, files, text::Lang};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const FILE: &str = "canvas.json";
pub const NOTES: &str = "canvas-notes.txt";
pub const TODO: &str = "canvas-todo.txt";
pub const COUNTDOWN: &str = "canvas-countdown.txt";
/// The design size every layout is written in.
pub const STAGE: (f32, f32) = (1280.0, 720.0);
/// Accents of a theme; a widget keeps the number of one.
pub const ACCENTS: u8 = 6;
/// Apps the user can add to the launcher.
pub const MAX_APPS: usize = 6;
/// Widgets the user can make.
pub const MAX_CUSTOM: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    #[default]
    Gaming,
    Developer,
    Music,
    Ambient,
}

impl Scene {
    pub const ALL: [Scene; 4] = [Scene::Gaming, Scene::Developer, Scene::Music, Scene::Ambient];

    pub fn name(self, lang: Lang) -> &'static str {
        let (vi, en) = match self {
            Scene::Gaming => ("Chơi game", "Gaming"),
            Scene::Developer => ("Lập trình", "Developer"),
            Scene::Music => ("Âm nhạc", "Music"),
            Scene::Ambient => ("Thư giãn", "Ambient"),
        };
        lang.pick(vi, en)
    }

    /// Each widget with its cell, size and accent.
    pub fn default_items(self) -> Vec<Item> {
        use Widget::*;
        let places: &[(Widget, u8, u8, u8, u8)] = match self {
            Scene::Gaming => &[
                (Clock, 0, 0, 3, 4),
                (Mixer, 0, 4, 3, 4),
                (Fps, 3, 0, 6, 4),
                (History, 3, 4, 6, 2),
                (Music, 3, 6, 6, 2),
                (System, 9, 0, 3, 6),
                (Switches, 9, 6, 3, 2),
            ],
            Scene::Developer => &[
                (Clock, 0, 0, 3, 3),
                (System, 3, 0, 6, 3),
                (Network, 9, 0, 3, 3),
                (Todo, 0, 3, 3, 5),
                (History, 3, 3, 6, 3),
                (Processes, 9, 3, 3, 5),
                (Music, 3, 6, 6, 2),
            ],
            Scene::Music => &[(Album, 0, 0, 5, 8), (Music, 5, 0, 7, 2), (Wave, 5, 2, 7, 3), (Clock, 5, 5, 3, 3), (Mixer, 8, 5, 4, 3)],
            Scene::Ambient => &[(BigClock, 2, 1, 8, 4), (Photo, 0, 5, 4, 3), (World, 4, 5, 4, 3), (Countdown, 8, 5, 4, 3)],
        };
        places
            .iter()
            .map(|&(widget, col, row, cols, rows)| {
                let background = if self == Scene::Ambient && widget == BigClock { 0 } else { background() };
                Item { cols, rows, background, ..Item::new(widget, col, row) }
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub widget: Widget,
    /// Cell and size on the grid of `arrange`.
    pub col: u8,
    pub row: u8,
    pub cols: u8,
    pub rows: u8,
    /// Opacity of the tile in percent.
    #[serde(default = "background")]
    pub background: u8,
    /// One of the theme's accents.
    #[serde(default)]
    pub color: u8,
    /// The definition a `Widget::Custom` shows.
    #[serde(default)]
    pub custom: u32,
}

fn background() -> u8 {
    88
}

impl Item {
    pub fn new(widget: Widget, col: u8, row: u8) -> Item {
        let (cols, rows) = widget.sizes()[0];
        // the frame rate reads green, as game overlays show it
        let color = if widget == Widget::Fps { 3 } else { 0 };
        Item { widget, col, row, cols, rows, background: background(), color, custom: 0 }
    }

    pub fn cells(&self) -> Cells {
        Cells { col: self.col, row: self.row, cols: self.cols, rows: self.rows }
    }

    pub fn put(&mut self, cells: Cells) {
        (self.col, self.row, self.cols, self.rows) = (cells.col, cells.row, cells.cols, cells.rows);
    }

    /// Values a hand-edited file may hold are brought into range.
    fn checked(mut self) -> Item {
        if !self.widget.sizes().contains(&(self.cols, self.rows)) {
            (self.cols, self.rows) = self.widget.sizes()[0];
        }
        self.col = self.col.min(arrange::COLS - self.cols);
        self.row = self.row.min(arrange::ROWS - self.rows);
        self.background = self.background.min(100);
        self.color = self.color.min(ACCENTS - 1);
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomKind {
    /// Opens an app, a file or a web page.
    Shortcut,
    Text,
    Image,
    /// The first line of a file, large.
    Number,
}

/// A widget the user made. `value` is a path, an address or the text itself.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Custom {
    pub id: u32,
    pub name: String,
    pub kind: CustomKind,
    pub value: String,
}

/// A launcher entry the user added.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    pub name: String,
    pub path: String,
}

impl App {
    /// The launcher shows the user's apps first, then WinApril's own actions, six in all.
    pub fn launcher(user: &[App], lang: Lang) -> Vec<App> {
        let built = [
            ("explorer", "Thư mục", "Files"),
            ("capture", "Chụp", "Capture"),
            ("downloads", "Tải xuống", "Downloads"),
            ("panel", "WinApril", "WinApril"),
        ];
        let built = built.map(|(id, vi, en)| App { name: lang.pick(vi, en).into(), path: format!("winapril:{id}") });
        user.iter().cloned().chain(built).take(MAX_APPS).collect()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Layout {
    pub version: u32,
    pub scene: Scene,
    pub scenes: BTreeMap<Scene, Vec<Item>>,
    pub apps: Vec<App>,
    pub theme: Theme,
    /// The scene follows the program in front.
    pub auto: bool,
    /// Folder of the photo frame, empty until one is chosen.
    pub photos: String,
    pub custom: Vec<Custom>,
}

/// 3 is the grid of tiles.
const VERSION: u32 = 3;
/// Where the layout of the version before the grid is kept.
const BEFORE_GRID: &str = "canvas.v2.json";

impl Default for Layout {
    fn default() -> Self {
        let scenes = Scene::ALL.into_iter().map(|s| (s, s.default_items())).collect();
        let (theme, photos, apps, custom) = (Theme::default(), String::new(), Vec::new(), Vec::new());
        Layout { version: VERSION, scene: Scene::Gaming, scenes, apps, theme, auto: true, photos, custom }
    }
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    theme: serde_json::Value,
    #[serde(default)]
    auto: Option<bool>,
    #[serde(default)]
    photos: String,
    #[serde(default)]
    scene: serde_json::Value,
    scenes: BTreeMap<String, Vec<serde_json::Value>>,
    #[serde(default)]
    apps: Vec<App>,
    #[serde(default)]
    custom: Vec<serde_json::Value>,
}

impl Layout {
    /// `None` for a damaged file. A widget or scene this version does not know is skipped.
    /// A layout from before the grid keeps the user's settings and takes the new places.
    pub fn parse(text: &str) -> Option<Layout> {
        let raw: Raw = serde_json::from_str(text).ok()?;
        let custom = raw.custom.into_iter().filter_map(|v| serde_json::from_value::<Custom>(v).ok());
        let mut layout = Layout {
            scene: serde_json::from_value(raw.scene).unwrap_or_default(),
            apps: raw.apps.into_iter().filter(|a| !a.path.is_empty()).take(MAX_APPS).collect(),
            theme: serde_json::from_value(raw.theme).unwrap_or_default(),
            auto: raw.auto.unwrap_or(true),
            photos: raw.photos,
            custom: custom.filter(|c| c.id > 0).take(MAX_CUSTOM).collect(),
            ..Layout::default()
        };
        if raw.version < VERSION {
            return Some(layout);
        }
        for (name, items) in raw.scenes {
            let Ok(scene) = serde_json::from_value::<Scene>(name.into()) else { continue };
            let mut kept: Vec<Item> = Vec::new();
            for value in items {
                let Ok(item) = serde_json::from_value::<Item>(value) else { continue };
                let mut item = item.checked();
                if item.widget == Widget::Custom && layout.definition(item.custom).is_none() {
                    continue;
                }
                let taken: Vec<Cells> = kept.iter().map(Item::cells).collect();
                if !item.cells().free_in(&taken) {
                    let Some(cells) = arrange::free(item.cols, item.rows, &taken) else { continue };
                    item.put(cells);
                }
                kept.push(item);
            }
            layout.scenes.insert(scene, kept);
        }
        Some(layout)
    }

    /// A damaged file is kept next to the new one, and so is a layout from before the grid,
    /// so nothing the user arranged is lost silently.
    pub fn load(folder: &Path) -> Layout {
        let path = folder.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else { return Layout::default() };
        let Some(layout) = Layout::parse(&text) else {
            let _ = std::fs::rename(&path, folder.join("canvas.damaged.json"));
            return Layout::default();
        };
        let old = serde_json::from_str::<Raw>(&text).is_ok_and(|raw| raw.version < VERSION);
        let kept = folder.join(BEFORE_GRID);
        if old && !kept.exists() {
            let _ = std::fs::write(kept, &text);
        }
        layout
    }

    pub fn save(&self, folder: &Path) -> std::io::Result<()> {
        files::write(&folder.join(FILE), self)
    }

    pub fn items(&self) -> &[Item] {
        self.scenes.get(&self.scene).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn items_mut(&mut self) -> &mut Vec<Item> {
        self.scenes.entry(self.scene).or_default()
    }

    pub fn definition(&self, id: u32) -> Option<&Custom> {
        self.custom.iter().find(|c| c.id == id)
    }

    /// The current scene still has a free spot for this widget.
    pub fn room(&self, widget: Widget) -> bool {
        let taken: Vec<Cells> = self.items().iter().map(Item::cells).collect();
        widget.sizes().iter().any(|&(cols, rows)| arrange::free(cols, rows, &taken).is_some())
    }

    /// The current scene shows one of these.
    pub fn shows(&self, widgets: &[Widget]) -> bool {
        self.items().iter().any(|i| widgets.contains(&i.widget))
    }
}

/// The primary display is the one at the origin. Canvas never goes there, nor on a display that mirrors it.
pub fn secondary(monitor: &Monitor) -> bool {
    (monitor.x, monitor.y) != (0, 0)
}

/// The display the user chose, otherwise the first one that is not primary.
pub fn choose<'a>(monitors: &'a [Monitor], saved: &str) -> Option<&'a Monitor> {
    let mut others = monitors.iter().filter(|m| secondary(m));
    others.clone().find(|m| m.key == saved).or_else(|| others.next())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// What matters about a top-level window to decide whether Canvas hides.
#[derive(Clone, Copy, Debug, Default)]
pub struct Window<'a> {
    pub visible: bool,
    pub minimized: bool,
    /// On another virtual desktop, or a suspended store app.
    pub cloaked: bool,
    pub maximized: bool,
    pub area: Area,
    pub class: &'a str,
    /// An overlay the mouse goes through.
    pub click_through: bool,
    pub tool: bool,
    /// A window of this process.
    pub ours: bool,
}

const SHELL: [&str; 5] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "WinRustFence"];

/// A maximized or full-screen window on `monitor`.
pub fn covers(w: &Window, monitor: Area) -> bool {
    if !w.visible || w.minimized || w.cloaked || w.click_through || w.ours || SHELL.contains(&w.class) {
        return false;
    }
    let a = w.area;
    if w.maximized {
        // Its borders hang over the neighbouring display, so only the centre tells where it is.
        let (x, y) = ((a.left + a.right) / 2, (a.top + a.bottom) / 2);
        return x >= monitor.left && x < monitor.right && y >= monitor.top && y < monitor.bottom;
    }
    !w.tool && a.left <= monitor.left && a.top <= monitor.top && a.right >= monitor.right && a.bottom >= monitor.bottom
}

/// How the 1280x720 design sits in a work area of `width` by `height` pixels: scaled to fit and centred.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stage {
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub left: f32,
    pub top: f32,
}

impl Stage {
    pub fn new(width: i32, height: i32) -> Stage {
        let (width, height) = (width.max(1), height.max(1));
        let scale = (width as f32 / STAGE.0).min(height as f32 / STAGE.1);
        let left = (width as f32 - STAGE.0 * scale) / 2.0;
        let top = (height as f32 - STAGE.1 * scale) / 2.0;
        Stage { width, height, scale, left, top }
    }

    /// A window pixel in design units.
    pub fn design(&self, x: i32, y: i32) -> (f32, f32) {
        ((x as f32 - self.left) / self.scale, (y as f32 - self.top) / self.scale)
    }

}

/// A 25 minute timer. `now` is any clock in seconds that only moves forward.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pomodoro {
    left: u32,
    since: Option<u64>,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Pomodoro { left: Self::LENGTH, since: None }
    }
}

impl Pomodoro {
    pub const LENGTH: u32 = 25 * 60;

    pub fn left(&self, now: u64) -> u32 {
        self.since.map_or(self.left, |since| self.left.saturating_sub(now.saturating_sub(since) as u32))
    }

    pub fn running(&self, now: u64) -> bool {
        self.since.is_some() && self.left(now) > 0
    }

    pub fn toggle(&mut self, now: u64) {
        let left = self.left(now);
        *self = match (self.running(now), left) {
            (true, _) => Pomodoro { left, since: None },
            (false, 0) => Pomodoro { left: Self::LENGTH, since: Some(now) },
            (false, _) => Pomodoro { left, since: Some(now) },
        };
    }

    pub fn reset(&mut self) {
        *self = Pomodoro::default();
    }
}

/// Lines of the to-do file: `[x] done`, `[ ] open`, or plain text, which is open.
pub fn todos(text: &str) -> Vec<(bool, String)> {
    text.trim_start_matches('\u{feff}').lines().filter_map(todo_line).collect()
}

fn todo_line(line: &str) -> Option<(bool, String)> {
    let line = line.trim();
    let (done, rest) = if let Some(rest) = line.strip_prefix("[x]").or_else(|| line.strip_prefix("[X]")) {
        (true, rest)
    } else {
        (false, line.strip_prefix("[ ]").unwrap_or(line))
    };
    let rest = rest.trim();
    (!rest.is_empty()).then(|| (done, rest.to_string()))
}

/// Ticks or unticks the item `index` of `todos` and keeps every other line as it was.
pub fn toggle_todo(text: &str, index: usize) -> String {
    let mut seen = 0;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let item = todo_line(body.trim_start_matches('\u{feff}'));
        match item {
            Some((done, rest)) if seen == index => {
                out += if done { "[ ] " } else { "[x] " };
                out += &rest;
                out += &line[body.len()..];
            }
            _ => out += line,
        }
        seen += usize::from(todo_line(body.trim_start_matches('\u{feff}')).is_some());
    }
    out
}

/// A part of the widget library.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelf {
    Group(Group),
    /// What the user made.
    Own,
}

impl Default for Shelf {
    fn default() -> Self {
        Shelf::Group(Group::Time)
    }
}

/// What the user can make.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Make {
    App,
    Site,
    Text,
    Image,
    Number,
}

/// What the Canvas page of the control panel asks for. A slider sends its value next to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// A position in the list of displays that are not primary.
    Monitor(u8),
    Scene(Scene),
    Undo,
    Redo,
    Reset,
    Export,
    /// Moves the tiles up so the free cells are together.
    Tidy,
    Theme(Theme),
    /// The scene follows the program in front, or not.
    Auto,
    Shelf(Shelf),
    Add(Widget),
    /// A position in the widget's sizes.
    Size(u8),
    Background,
    Color(u8),
    Delete,
    /// A tile of the definition with this id.
    AddCustom(u32),
    DeleteCustom(u32),
    Create(Make),
    /// Asks for a new name of the selected tile's definition.
    Rename,
    AddApp,
    RemoveApp(u8),
    OpenNotes,
    OpenTodo,
    /// Arrow keys: one cell.
    Nudge(i8, i8),
    /// Asks Windows for the right to measure frame rates.
    AllowFps,
}

/// What the Canvas page of the control panel shows.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status {
    /// The displays that are not primary, ready to show.
    pub displays: Vec<String>,
    /// The one of them Canvas uses.
    pub chosen: usize,
    /// The board is on a display: its layout can be edited.
    pub running: bool,
    /// A maximized or full-screen window covers it.
    pub hidden: bool,
    pub layout: Layout,
    pub selected: Option<usize>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub shelf: Shelf,
    /// What the frame rate meter says.
    pub fps: view::FpsState,
}
