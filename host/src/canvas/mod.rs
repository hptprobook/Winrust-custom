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
/// Rows of the layer list on the Canvas page.
pub const LAYERS: usize = 7;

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

    /// Each widget with its place and accent. The top 32 units belong to the row of buttons.
    pub fn default_items(self) -> Vec<Item> {
        use Widget::*;
        let places: &[(Widget, f32, f32, u8)] = match self {
            Scene::Gaming => &[
                (Clock, 24.0, 32.0, 5),
                (History, 360.0, 32.0, 1),
                (System, 896.0, 32.0, 0),
                (Mixer, 24.0, 198.0, 2),
                (Processes, 360.0, 248.0, 3),
                (Fps, 632.0, 248.0, 4),
                (Network, 896.0, 248.0, 1),
                (Battery, 24.0, 414.0, 3),
                (PcInfo, 956.0, 424.0, 1),
                (Music, 344.0, 508.0, 4),
                (Switches, 936.0, 612.0, 5),
            ],
            Scene::Developer => &[
                (Clock, 24.0, 32.0, 0),
                (System, 360.0, 32.0, 0),
                (History, 736.0, 32.0, 1),
                (Calendar, 24.0, 198.0, 2),
                (Network, 360.0, 248.0, 1),
                (Processes, 736.0, 248.0, 4),
                (Disks, 1016.0, 248.0, 3),
                (Todo, 24.0, 464.0, 3),
                (Music, 360.0, 424.0, 2),
                (Wave, 752.0, 464.0, 0),
                (Switches, 24.0, 628.0, 5),
                (Launcher, 360.0, 628.0, 0),
                (Progress, 936.0, 628.0, 1),
            ],
            Scene::Music => &[
                (Album, 40.0, 68.0, 2),
                (Music, 440.0, 68.0, 5),
                (Wave, 440.0, 298.0, 0),
                (Clock, 920.0, 48.0, 0),
                (Mixer, 940.0, 508.0, 1),
            ],
            Scene::Ambient => &[
                (BigClock, 340.0, 128.0, 0),
                (Photo, 40.0, 458.0, 1),
                (World, 920.0, 48.0, 2),
                (Countdown, 960.0, 528.0, 4),
            ],
        };
        places
            .iter()
            .map(|&(widget, x, y, color)| {
                // the wave of the music scene is drawn a fifth larger
                let size = if self == Scene::Music && widget == Wave { 1.2 } else { 1.0 };
                Item { color, size, ..Item::new(self, widget, x, y) }
            })
            .collect()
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
    /// One of the theme's accents.
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub hidden: bool,
}

fn one() -> f32 {
    1.0
}
fn background() -> u8 {
    80
}
fn corner() -> u8 {
    8
}

impl Item {
    pub fn new(scene: Scene, widget: Widget, x: f32, y: f32) -> Item {
        let background = if scene == Scene::Ambient && widget == Widget::BigClock { 0 } else { background() };
        Item { widget, x, y, size: 1.0, background, corner: corner(), color: 0, hidden: false }
    }

    /// Values a hand-edited file may hold are brought into range.
    fn checked(mut self) -> Item {
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        self.x = finite(self.x, 0.0).clamp(-4000.0, 8000.0);
        self.y = finite(self.y, 0.0).clamp(-4000.0, 8000.0);
        self.size = finite(self.size, 1.0).clamp(0.5, 1.8);
        self.background = self.background.min(100);
        self.corner = self.corner.min(48);
        self.color = self.color.min(ACCENTS - 1);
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
    pub theme: Theme,
    /// The scene follows the program in front.
    pub auto: bool,
    /// Folder of the photo frame, empty until one is chosen.
    pub photos: String,
}

const VERSION: u32 = 2;

impl Default for Layout {
    fn default() -> Self {
        let scenes = Scene::ALL.into_iter().map(|s| (s, s.default_items())).collect();
        let (theme, photos) = (Theme::default(), String::new());
        Layout { version: VERSION, scene: Scene::Gaming, locked: true, scenes, apps: Vec::new(), theme, auto: true, photos }
    }
}

impl Layout {
    /// `None` for a damaged file. A widget or scene this version does not know is skipped.
    pub fn parse(text: &str) -> Option<Layout> {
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
            theme: serde_json::from_value(raw.theme).unwrap_or_default(),
            auto: raw.auto.unwrap_or(true),
            photos: raw.photos,
            ..Layout::default()
        };
        for (name, items) in raw.scenes {
            let Ok(scene) = serde_json::from_value::<Scene>(name.into()) else { continue };
            let items = items.into_iter().filter_map(|v| serde_json::from_value::<Item>(v).ok().map(Item::checked));
            // the first version wrote its own defaults into every widget: they move to the new look
            let restyle = |mut item: Item| {
                if raw.version < VERSION {
                    item.corner = if item.corner == 20 { corner() } else { item.corner };
                    item.background = if item.background == 55 { background() } else { item.background };
                }
                item
            };
            layout.scenes.insert(scene, items.map(restyle).collect());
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

    /// The current scene shows one of these.
    pub fn shows(&self, widgets: &[Widget]) -> bool {
        self.items().iter().any(|i| !i.hidden && widgets.contains(&i.widget))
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
    /// The gallery of widgets on the board.
    Gallery,
    /// Lines the widgets up so none lies over another.
    Tidy,
    Theme(Theme),
    /// The scene follows the program in front, or not.
    Auto,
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
