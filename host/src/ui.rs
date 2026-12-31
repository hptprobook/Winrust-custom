//! What the settings window and the tray popup show: a list of items in logical pixels. Painting and input
//! are in `win/panel.rs`; this half is plain data, so it is tested on any OS.

pub mod gaming;
mod library;
mod overview;
mod pages;
mod shell;
pub mod wallpaper;
#[cfg(test)]
mod tests;
pub use shell::name as page_name;
pub use crate::displays::Target;
pub use wallpaper::{Tile, Wall};

use crate::{
    displays::Layout,
    capture::{MAX_THICKNESS, PEN_COLORS, TOOLS},
    settings::{Background, Settings, Taskbar},
    text::Lang,
    theme::{ACCENTS, Accent, MAX_TRANSPARENCY, Mode},
};

pub const WIDTH: i32 = 1024;
pub const HEIGHT: i32 = 720;
/// The strip at the top that drags the window.
pub const HEADER: i32 = 68;
pub const SIDE: i32 = 232;
pub const TRAY_WIDTH: i32 = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Overview,
    Wallpaper,
    Gaming,
    Library,
    Capture,
    Shortcuts,
    Performance,
    Taskbar,
    Components,
    Explorer,
    Recovery,
    Toolbar,
    Update,
}

pub const PAGES: [(Page, &str, &str); 13] = [
    (Page::Overview, "Tổng quan", "Overview"),
    (Page::Gaming,"Màn hình game","Gaming Display"),
    (Page::Wallpaper, "Hình nền", "Wallpaper"),
    (Page::Library,"Thư viện hình nền","Wallpaper library"),
    (Page::Capture, "Chụp màn hình", "Screenshots"),
    (Page::Shortcuts, "Phím tắt", "Shortcuts"),
    (Page::Performance, "Hiệu năng", "Performance"),
    (Page::Taskbar, "Thanh tác vụ", "Taskbar"),
    (Page::Components, "Thành phần", "Components"),
    (Page::Explorer, "Explorer", "Explorer"),
    (Page::Recovery, "Khôi phục", "Recovery"),
    (Page::Toolbar, "Thanh công cụ chụp", "Capture toolbar"),
    (Page::Update, "Cập nhật", "Updates"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    WinAprilShell,
    DesktopIcons,
    Autostart,
    Floating,
    AlignLeft,
    PauseFullscreen,
    /// The same for the display the Wallpaper page has selected.
    PauseDisplay,
    PauseBattery,
    PauseSaver,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Go(Page),
    Display(crate::profiles::Action),
    Library(crate::library::Action),
    Accent(Accent),
    Mode,
    Language,
    Transparency,
    Volume,
    Layout(Layout),
    /// Edit the display at this place in the list.
    Screen(usize),
    /// Show each display its number.
    Identify,
    /// The picture / video / remove menu of one background.
    Menu(Target),
    Pause(Target),
    Flip(Switch),
    Capture(bool),
    /// Wait for the next key press for shortcut 0..4.
    EditKey(usize),
    ClearKey(usize),
    ResetKeys,
    OpenExplorer,
    ShowDesktop,
    RestartParts,
    SettingsFile,
    /// Back to Windows; true also turns autostart off.
    Restore(bool),
    OpenPanel,
    PenColor(u32),
    /// Windows' own colour dialog.
    PenCustom,
    Thickness,
    Folder,
    FolderDefault,
    /// Show or hide the tool at this toolbar position.
    ToolShow(usize),
    /// Move it one place; true = later.
    ToolShift(usize, bool),
    ToolReset,
    OpenUpdate,
    CheckUpdate,
    UpdateNow,
    UpdateLater,
    UpdateSkip,
    ReleasePage,
    Exit,
    Minimize,
    Close,
    /// Open the wallpaper page on this display.
    Wallpaper(usize),
    LayoutMenu,
    LayerMenu,
    /// Mark a library file on the wallpaper page; `ApplyPick` puts it on the display.
    Pick(usize),
    ApplyPick,
    CancelPick,
    ProfileMenu,
    Search,
    Appearance,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A line of the tray popup or of the search results.
    Nav { on: bool },
    /// A sidebar row with its icon.
    Side { on: bool, page: Page },
    /// A sidebar group heading.
    Group,
    Brand,
    Logo,
    Icon { page: Page },
    Search { active: bool },
    Appearance,
    /// Plain text that can be clicked; `sub` "left" aligns it left.
    Quiet,
    /// The label above a list.
    Field,
    /// A shortcut as it is now.
    Key,
    Divider,
    /// A soft surface behind other items.
    Panel,
    /// The box of a popup.
    Popup,
    /// A warning that may take two lines.
    Notice,
    Button { primary: bool },
    /// A row with a switch at its right end.
    Toggle { on: bool },
    Slider { value: u8, max: u8 },
    Swatch { accent: Accent, on: bool },
    /// A pen colour, 0xRRGGBB.
    Dot { color: u32, on: bool },
    /// The picture or video of a background.
    Thumbnail {selected:bool,ready:bool},
    Preview,
    /// A closed list: its value and an arrow.
    Dropdown,
    /// Accent text that can be clicked.
    Link,
    /// A switch with its state beside it, without a row around it.
    Switch { on: bool },
    /// Small state text; `good` = in use now.
    Badge { good: bool },
    /// One display's wallpaper: `sub` is its picture or video file.
    Screen { number: u32, on: bool },
    Title,
    Heading,
    Text,
    Warning,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub rect: Rect,
    pub kind: Kind,
    pub text: String,
    pub sub: String,
    pub cmd: Option<Cmd>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Percent of the installer received.
    Downloading(u8),
    /// The installer has been started: it closes WinApril and opens it again.
    Installing,
    /// Ready to show, in the panel's language.
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Offer {
    pub version: String,
    pub prerelease: bool,
    pub notes: Vec<String>,
}

#[derive(Clone, Default)]
pub struct UpdateView {
    pub current: String,
    pub status: UpdateStatus,
    pub offer: Option<Offer>,
    /// "Later": quiet until the next check.
    pub postponed: bool,
}

impl UpdateView {
    /// The version to tell the user about, outside the Updates page too.
    pub fn news(&self) -> Option<&str> {
        self.offer.as_ref().filter(|_| !self.postponed).map(|o| o.version.as_str())
    }
}

/// What the pages show besides the settings.
#[derive(Clone, Default)]
pub struct View {
    pub display:crate::profiles::DisplayView,
    pub library:crate::library::View,
    pub wall: Wall,
    pub settings: Settings,
    /// WinRust's own files.
    pub floating: bool,
    pub align_left: bool,
    /// Component name and state, ready to show.
    pub status: Vec<String>,
    pub problems: Vec<String>,
    /// Why the last key pressed for a shortcut was not taken.
    pub key_notice: String,
    pub editing_key: Option<usize>,
    pub update: UpdateView,
    pub popup: Popup,
    /// Which background the wallpaper page edits; Windows' when unset.
    pub layer: Option<Target>,
    /// The library file marked there, not yet applied.
    pub pick: Option<(usize, String)>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Popup {
    #[default]
    None,
    Appearance,
    /// With what has been typed.
    Search(String),
}

struct Builder {
    lang: Lang,
    items: Vec<Item>,
}

impl Builder {
    fn t(&self, vi: &str, en: &str) -> String {
        self.lang.pick(vi, en).to_string()
    }
    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, x: i32, y: i32, w: i32, h: i32, kind: Kind, text: String, sub: String, cmd: Option<Cmd>) {
        self.items.push(Item { rect: Rect { x, y, w, h }, kind, text, sub, cmd });
    }
    fn label(&mut self, x: i32, y: i32, w: i32, kind: Kind, text: String) {
        self.push(x, y, w, 22, kind, text, String::new(), None);
    }
    fn button(&mut self, x: i32, y: i32, w: i32, text: String, primary: bool, cmd: Cmd) {
        self.push(x, y, w, 41, Kind::Button { primary }, text, String::new(), Some(cmd));
    }
}

const LEFT: i32 = SIDE + 36;
const BODY: i32 = WIDTH - LEFT - 36;

fn file_name(background: &Background, lang: Lang) -> String {
    match background {
        Background::Keep => lang.pick("Không dùng ảnh riêng", "No own picture").into(),
        Background::Image(p) | Background::Live(p) => p.rsplit(['\\', '/']).next().unwrap_or(p).into(),
    }
}

fn mode_name(mode: Mode, lang: Lang) -> &'static str {
    match mode {
        Mode::Light => lang.pick("Sáng", "Light"),
        Mode::Dark => lang.pick("Tối", "Dark"),
        Mode::System => lang.pick("Theo Windows", "System"),
    }
}

/// How far a slider's track is from its sides; shared with the mouse.
pub fn slider_pad(r: Rect) -> i32 {
    if r.h >= 70 { 18 } else { 9 }
}

pub fn page_items(view: &View, page: Page) -> Vec<Item> {
    let mut b = Builder { lang: view.settings.language, items: Vec::new() };
    shell::frame(&mut b, view, page);
    match page {
        Page::Overview => overview::page(&mut b, view),
        Page::Gaming => gaming::page(&mut b, view),
        Page::Wallpaper => wallpaper::page(&mut b, view),
        Page::Library => library::page(&mut b, view),
        _ => pages::page(&mut b, view, page),
    }
    shell::popups(&mut b, view);
    b.items
}

/// Under the key rows: what was wrong with the last press, then what is wrong with the saved keys.
fn key_lines(view: &View) -> Vec<(Kind, String)> {
    let mut lines = Vec::new();
    if !view.key_notice.is_empty() {
        lines.push((Kind::Warning, view.key_notice.clone()));
    } else if view.editing_key.is_some() {
        lines.push((Kind::Text, view.settings.language.pick("Không thấy đổi? Windows hoặc ứng dụng khác đang giữ phím đó. Esc: huỷ.", "Nothing happens? Windows or another app holds that key. Esc: cancel.").into()));
    }
    lines.extend(view.problems.iter().map(|p| (Kind::Warning, p.clone())));
    lines
}

/// The tray popup and its height.
pub fn tray_items(view: &View) -> (Vec<Item>, i32) {
    let s = &view.settings;
    let mut b = Builder { lang: s.language, items: Vec::new() };
    b.push(16, 12, TRAY_WIDTH - 32, 26, Kind::Heading, b.t("Khay hệ thống", "System tray"), String::new(), None);
    let paused = if s.paused { b.t("Tiếp tục hình nền", "Resume wallpaper") } else { b.t("Tạm dừng hình nền", "Pause wallpaper") };
    let taskbar = if s.taskbar == Taskbar::WinApril { b.t("Dùng thanh tác vụ Windows", "Use the Windows taskbar") } else { b.t("Dùng thanh tác vụ WinApril", "Use the WinApril taskbar") };
    let mut rows = vec![
        (b.t("Bảng điều khiển", "Control panel"), Cmd::OpenPanel),
        (b.t("Chụp một vùng", "Capture region"), Cmd::Capture(false)),
        (b.t("Chụp toàn màn hình", "Capture full screen"), Cmd::Capture(true)),
        ("Explorer".to_string(), Cmd::OpenExplorer),
        (format!("{} #{}",b.t("Màn hình game","Apply display"),view.display.slot+1),Cmd::Display(crate::profiles::Action::Apply)),
        (b.t("Khôi phục màn hình","Restore display"),Cmd::Display(crate::profiles::Action::Undo)),
        (taskbar, Cmd::Flip(Switch::WinAprilShell)),
        (paused, Cmd::Pause(Target::Windows)),
        (format!("{}: {}", b.t("Sáng / tối", "Light / dark"), mode_name(s.mode, s.language)), Cmd::Mode),
        (b.t("Khôi phục giao diện Windows", "Restore the Windows desktop"), Cmd::Restore(false)),
        (b.t("Thoát", "Exit"), Cmd::Exit),
    ];
    if let Some(version) = view.update.news() {
        rows.insert(0, (format!("● {} {version}", b.t("Cập nhật", "Update to")), Cmd::OpenUpdate));
    }
    let mut y = 46;
    for (text, cmd) in rows {
        b.push(8, y, TRAY_WIDTH - 16, 36, Kind::Nav { on: false }, text, String::new(), Some(cmd));
        y += 38;
    }
    (b.items, y + 8)
}
