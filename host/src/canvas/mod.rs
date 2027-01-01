//! Canvas: widgets on a display other than the primary one. The rules here are platform independent:
//! which display, when it hides, where widgets are, and how the editor changes them.

pub mod editor;
pub mod view;
#[cfg(test)]
mod tests;

pub use editor::Editor;

use crate::{displays::Monitor, files, text::Lang};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const FILE: &str = "canvas.json";
pub const NOTES: &str = "canvas-notes.txt";
pub const TODO: &str = "canvas-todo.txt";
/// The design size every layout is written in.
pub const STAGE: (f32, f32) = (1280.0, 720.0);
pub const COLORS: [u32; 6] = [0xff5d7a, 0xffb257, 0x4ade80, 0x5ee7ff, 0x8ea2ff, 0xd58bff];
/// Apps the user can add to the launcher.
pub const MAX_APPS: usize = 6;
/// Rows of the layer list on the Canvas page.
pub const LAYERS: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Clock,
    BigClock,
    System,
    Battery,
    Mixer,
    Music,
    Album,
    Todo,
    Pomodoro,
    Notes,
    Downloads,
    Launcher,
}

impl Widget {
    pub const ALL: [Widget; 12] = [
        Widget::Clock,
        Widget::BigClock,
        Widget::System,
        Widget::Battery,
        Widget::Mixer,
        Widget::Music,
        Widget::Album,
        Widget::Todo,
        Widget::Pomodoro,
        Widget::Notes,
        Widget::Downloads,
        Widget::Launcher,
    ];

    pub fn size(self) -> (f32, f32) {
        match self {
            Widget::Clock => (360.0, 170.0),
            Widget::BigClock => (560.0, 240.0),
            Widget::System => (360.0, 220.0),
            Widget::Battery => (280.0, 170.0),
            Widget::Mixer => (300.0, 220.0),
            Widget::Music => (460.0, 200.0),
            Widget::Album => (400.0, 540.0),
            Widget::Todo => (300.0, 240.0),
            Widget::Pomodoro => (240.0, 220.0),
            Widget::Notes => (280.0, 200.0),
            Widget::Downloads => (340.0, 150.0),
            Widget::Launcher => (560.0, 110.0),
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        let (vi, en) = match self {
            Widget::Clock => ("Đồng hồ", "Clock"),
            Widget::BigClock => ("Đồng hồ lớn", "Big clock"),
            Widget::System => ("Máy tính", "Computer"),
            Widget::Battery => ("Pin thiết bị", "Device batteries"),
            Widget::Mixer => ("Âm lượng", "Volume"),
            Widget::Music => ("Đang phát", "Now playing"),
            Widget::Album => ("Album lớn", "Large album"),
            Widget::Todo => ("Việc hôm nay", "Today"),
            Widget::Pomodoro => ("Pomodoro", "Pomodoro"),
            Widget::Notes => ("Ghi chú", "Notes"),
            Widget::Downloads => ("Tải xuống", "Downloads"),
            Widget::Launcher => ("Mở nhanh", "Launcher"),
        };
        lang.pick(vi, en)
    }
}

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

    /// Index in `COLORS`.
    pub fn accent(self) -> u8 {
        match self {
            Scene::Gaming => 0,
            Scene::Developer => 3,
            Scene::Music => 1,
            Scene::Ambient => 4,
        }
    }

    /// The layout of the design, without the widgets that have no real data here.
    pub fn default_items(self) -> Vec<Item> {
        use Widget::*;
        let places: &[(Widget, f32, f32)] = match self {
            Scene::Gaming => &[
                (Clock, 32.0, 32.0),
                (System, 880.0, 32.0),
                (Mixer, 32.0, 224.0),
                (Battery, 960.0, 256.0),
                (Music, 32.0, 480.0),
                (Downloads, 912.0, 432.0),
                (Launcher, 560.0, 592.0),
            ],
            Scene::Developer => &[
                (Clock, 520.0, 32.0),
                (System, 888.0, 32.0),
                (Pomodoro, 408.0, 256.0),
                (Notes, 656.0, 256.0),
                (Todo, 948.0, 256.0),
                (Launcher, 680.0, 592.0),
            ],
            Scene::Music => &[(Album, 56.0, 80.0), (Clock, 888.0, 40.0), (Mixer, 888.0, 232.0)],
            Scene::Ambient => &[(BigClock, 360.0, 96.0), (Music, 788.0, 496.0)],
        };
        places.iter().map(|&(widget, x, y)| Item::new(self, widget, x, y)).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub widget: Widget,
    pub x: f32,
    pub y: f32,
    /// Scale, 0.5 to 1.8.
    #[serde(default = "one")]
    pub size: f32,
    /// Opacity of the card in percent.
    #[serde(default = "background")]
    pub background: u8,
    #[serde(default = "corner")]
    pub corner: u8,
    /// Index in `COLORS`.
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub hidden: bool,
}

fn one() -> f32 {
    1.0
}
fn background() -> u8 {
    55
}
fn corner() -> u8 {
    20
}

impl Item {
    pub fn new(scene: Scene, widget: Widget, x: f32, y: f32) -> Item {
        let background = match scene {
            Scene::Ambient if widget == Widget::BigClock => 0,
            Scene::Ambient => 35,
            _ => background(),
        };
        Item { widget, x, y, size: 1.0, background, corner: corner(), color: scene.accent(), hidden: false }
    }

    /// Values a hand-edited file may hold are brought into range.
    fn checked(mut self) -> Item {
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        self.x = finite(self.x, 0.0).clamp(-4000.0, 8000.0);
        self.y = finite(self.y, 0.0).clamp(-4000.0, 8000.0);
        self.size = finite(self.size, 1.0).clamp(0.5, 1.8);
        self.background = self.background.min(100);
        self.corner = self.corner.min(48);
        self.color = self.color.min(COLORS.len() as u8 - 1);
        self
    }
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
    pub locked: bool,
    pub scenes: BTreeMap<Scene, Vec<Item>>,
    pub apps: Vec<App>,
}

impl Default for Layout {
    fn default() -> Self {
        let scenes = Scene::ALL.into_iter().map(|s| (s, s.default_items())).collect();
        Layout { version: 1, scene: Scene::Gaming, locked: true, scenes, apps: Vec::new() }
    }
}

impl Layout {
    /// `None` for a damaged file. A widget or scene this version does not know is skipped.
    pub fn parse(text: &str) -> Option<Layout> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            scene: serde_json::Value,
            #[serde(default)]
            locked: Option<bool>,
            scenes: BTreeMap<String, Vec<serde_json::Value>>,
            #[serde(default)]
            apps: Vec<App>,
        }
        let raw: Raw = serde_json::from_str(text).ok()?;
        let mut layout = Layout {
            scene: serde_json::from_value(raw.scene).unwrap_or_default(),
            locked: raw.locked.unwrap_or(true),
            apps: raw.apps.into_iter().filter(|a| !a.path.is_empty()).take(MAX_APPS).collect(),
            ..Layout::default()
        };
        for (name, items) in raw.scenes {
            let Ok(scene) = serde_json::from_value::<Scene>(name.into()) else { continue };
            let items = items.into_iter().filter_map(|v| serde_json::from_value::<Item>(v).ok().map(Item::checked));
            layout.scenes.insert(scene, items.collect());
        }
        Some(layout)
    }

    /// A damaged file is kept next to the new one, so nothing the user arranged is lost silently.
    pub fn load(folder: &Path) -> Layout {
        let path = folder.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else { return Layout::default() };
        Layout::parse(&text).unwrap_or_else(|| {
            let _ = std::fs::rename(&path, folder.join("canvas.damaged.json"));
            Layout::default()
        })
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

    /// The whole work area in design units: wider or taller than 1280x720 on other shapes.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let (x, y) = (self.left / self.scale, self.top / self.scale);
        (-x, -y, STAGE.0 + x, STAGE.1 + y)
    }

    /// Keeps a widget of `width` by `height` inside the work area.
    pub fn clamp(&self, x: f32, y: f32, width: f32, height: f32) -> (f32, f32) {
        let (left, top, right, bottom) = self.bounds();
        (x.min(right - width).max(left), y.min(bottom - height).max(top))
    }

    /// Where an item is drawn. The saved position is not rewritten, so a smaller display loses nothing.
    pub fn place(&self, item: &Item) -> (f32, f32) {
        let (w, h) = item.widget.size();
        self.clamp(item.x, item.y, w * item.size, h * item.size)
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

/// What the Canvas page of the control panel asks for. A slider sends its value next to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// A position in the list of displays that are not primary.
    Monitor(u8),
    Scene(Scene),
    Lock,
    Undo,
    Redo,
    Reset,
    Export,
    Add(Widget),
    Select(u8),
    ShowHide(u8),
    /// Percent above 50.
    Size,
    Background,
    Corner,
    Color(u8),
    Front,
    Back,
    Delete,
    /// The next or previous part of the layer list.
    Layers(i8),
    AddApp,
    RemoveApp(u8),
    OpenNotes,
    OpenTodo,
    /// Arrow keys: one step of 8 design units.
    Nudge(i8, i8),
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
    /// The part of the layer list shown.
    pub page: usize,
}
