//! What the settings window and the tray popup show: a list of items in logical pixels. Painting and input
//! are in `win/panel.rs`; this half is plain data, so it is tested on any OS.

mod canvas;
pub mod flow;
mod downloads;
pub use downloads::summary as download_summary;
pub mod clipboard;
mod library;
mod overview;
mod pages;
pub mod responsive;
mod select;
mod shell;
mod tools;
pub mod wallpaper;
#[cfg(test)]
mod tests;
pub use library::{DENSITIES, density_name, filter_name};
pub use canvas::BOARD;
pub use select::List;
pub use tools::{Tool, ToolsView};
pub use shell::{hit, layer_start, leaves, name as page_name};
pub use crate::displays::Target;
pub use wallpaper::{Tile, Wall};

use crate::{
    displays::Layout,
    capture::{MAX_THICKNESS, PEN_COLORS, TOOLS},
    settings::{Background, Settings, Taskbar},
    text::Lang,
    theme::{ACCENTS, Accent, Glass, MAX_TRANSPARENCY, Mode, SURFACES, Surface},
};

pub const WIDTH: i32 = 1024;
pub const HEIGHT: i32 = 720;
/// The strip at the top that drags the window.
pub const HEADER: i32 = 68;
pub const SIDE: i32 = 232;
pub const TRAY_WIDTH: i32 = 300;

/// How large the settings window is on a page. The Canvas page needs room for its board.
pub fn size(page: Page) -> (i32, i32) {
    match page {
        Page::Canvas => (1280, 800),
        _ => (WIDTH, HEIGHT),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Overview,
    Wallpaper,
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
    Devices,
    Downloads,
    Clipboard,
    Canvas,
    /// Window zones and icon themes.
    Tools,
}

/// How many excluded programs the clipboard page can list.
pub const EXCLUDED_SHOWN: usize = 12;

pub const PAGES: [(Page, &str, &str); 17] = [
    (Page::Overview, "Tổng quan", "Overview"),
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
    (Page::Devices, "Pin thiết bị", "Device battery"),
    (Page::Downloads, "Tải xuống", "Downloads"),
    (Page::Clipboard, "Bộ nhớ tạm", "Clipboard"),
    (Page::Canvas, "Canvas màn hình phụ", "Second-screen Canvas"),
    (Page::Tools, "Window Manager & Icons", "Window Manager & Icons"),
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
    Clipboard,
    ClipboardSecrets,
    DownloadClipboard,
    Canvas,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Downloads(crate::downloads::Action),
    OpenDownloads,
    /// Something on the Window Manager & Icons page.
    Tool(Tool),
    Go(Page),
    /// The buttons of the box with a line to type.
    EntryDone,
    EntryCancel,
    EntryPaste,
    Library(crate::library::Action),
    Accent(Accent),
    Mode,
    Language,
    Transparency(Surface),
    /// Give every display the chosen one's transparency.
    TransparencyAll,
    /// The wallpaper page's transparency part, or back from it.
    GlassView(bool),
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
    /// Something pressed in the clipboard popup.
    Clip(crate::clipboard::popup::Action),
    ClipboardOpen,
    ClipboardPause,
    ClipboardClear,
    ClipboardAdd,
    /// Take the program at this place off the exclusion list.
    ClipboardRemove(usize),
    ClipboardDefaults,
    /// Wait for the next key press for shortcut 0..5.
    EditKey(usize),
    ClearKey(usize),
    ResetKeys,
    OpenExplorer,
    ManageApps,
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
    /// Show or hide the battery of the device at this place in the list.
    DeviceShow(usize),
    OpenUpdate,
    CheckUpdate,
    UpdateNow,
    UpdateLater,
    UpdateSkip,
    ReleasePage,
    Exit,
    Minimize,
    Maximize,
    Navigation,
    Close,
    /// Open the wallpaper page on this display.
    Wallpaper(usize),
    /// Open or close a list; its options carry the command of the choice.
    List(List),
    /// Which background the wallpaper page edits.
    Layer(Target),
    /// Mark a library file on the wallpaper page; `ApplyPick` puts it on the display.
    Pick(usize),
    ApplyPick,
    CancelPick,
    Search,
    Appearance,
    /// Something on the Canvas page.
    Canvas(crate::canvas::Action),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    LibraryScroll { row: usize, last: usize },
    /// The library's search box; `typed` shows the text as a value, not as a hint.
    Finder { typed: bool, editing: bool },
    /// Dims the window under the library's large view.
    Scrim,
    /// A clipboard entry: two lines beside a picture slot.
    Clip { on: bool, mark: &'static str },
    /// A line of the tray popup or of the search results.
    Nav { on: bool },
    /// A sidebar row with its icon.
    Side { on: bool, page: Page },
    /// A sidebar group heading.
    Group,
    Brand,
    Logo,
    /// One of the child pages of a sidebar group.
    Tab { on: bool },
    /// A drawing of the window zones in `sub`.
    Zones,
    /// A picture file in `sub`, shown as it is.
    Art,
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
    /// A wallpaper of the library grid: `sub` is its file, the text its tags.
    Card { ready: bool },
    /// The picture or video of a background.
    Thumbnail {selected:bool,ready:bool},
    Preview,
    /// The Canvas as the second display shows it, to edit with the mouse.
    Board,
    /// A line being typed.
    Input,
    /// A closed list: its value and an arrow.
    Dropdown { open: bool },
    /// A row of an open list; `on` = the value in use.
    Option { on: bool },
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
    pub downloads:crate::downloads::View,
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
    /// Wireless devices with a battery, as last read.
    pub devices: Vec<crate::battery::Device>,
    /// The wallpaper page shows its transparency part.
    pub glass: bool,
    /// Battery saver is on: every background is solid.
    pub saver: bool,
    /// The bar is solid under a maximized window.
    pub solid_when_maximized: bool,
    /// Which background the wallpaper page edits; Windows' when unset.
    pub layer: Option<Target>,
    /// The library file marked there, not yet applied.
    pub pick: Option<(usize, String)>,
    /// Why the clipboard history cannot be used.
    pub clipboard_problem: Option<String>,
    pub canvas: crate::canvas::Status,
    pub tools: ToolsView,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Popup {
    #[default]
    None,
    Appearance,
    /// With what has been typed.
    Search(String),
    Select(List),
    /// A line to type for a widget of the Canvas.
    Entry { entry: Entry, text: String },
}

/// What the typed line is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    /// A shortcut to a web address.
    Site,
    /// Words to show on a tile.
    Text,
    /// A new name for the widget of this id.
    Rename(u32),
    /// The name of the window layout being edited.
    LayoutName,
    /// Its zones.
    LayoutRule,
}

/// The longest address or text that can be typed.
pub const MAX_ENTRY: usize = 500;

struct Builder {
    /// How far the right edge of this page is from that of the others.
    wide: i32,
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
    let mut b = Builder { wide: 0, lang: view.settings.language, items: Vec::new() };
    shell::frame(&mut b, view, page);
    match page {
        Page::Downloads => downloads::page(&mut b, view),
        Page::Overview => overview::page(&mut b, view),
        Page::Wallpaper => wallpaper::page(&mut b, view),
        Page::Library => library::page(&mut b, view),
        Page::Clipboard => clipboard::page(&mut b, view),
        Page::Canvas => canvas::page(&mut b, view),
        Page::Tools => tools::page(&mut b, view),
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
    let mut b = Builder { wide: 0, lang: s.language, items: Vec::new() };
    b.push(16, 12, TRAY_WIDTH - 32, 26, Kind::Heading, b.t("Khay hệ thống", "System tray"), String::new(), None);
    let paused = if s.paused { b.t("Tiếp tục hình nền", "Resume wallpaper") } else { b.t("Tạm dừng hình nền", "Pause wallpaper") };
    let taskbar = if s.taskbar == Taskbar::WinApril { b.t("Dùng thanh tác vụ Windows", "Use the Windows taskbar") } else { b.t("Dùng thanh tác vụ WinApril", "Use the WinApril taskbar") };
    let mut rows = vec![
        (b.t("Bảng điều khiển", "Control panel"), Cmd::OpenPanel),
        (downloads::summary(&view.downloads, s.language), Cmd::OpenDownloads),
        (b.t("Chụp một vùng", "Capture region"), Cmd::Capture(false)),
        (b.t("Chụp toàn màn hình", "Capture full screen"), Cmd::Capture(true)),
        ("Explorer".to_string(), Cmd::OpenExplorer),
        (b.t("Quản lý ứng dụng", "Manage apps"), Cmd::ManageApps),
        (taskbar, Cmd::Flip(Switch::WinAprilShell)),
        (paused, Cmd::Pause(Target::Windows)),
        (format!("{}: {}", b.t("Sáng / tối", "Light / dark"), mode_name(s.mode, s.language)), Cmd::Mode),
        (b.t("Khôi phục giao diện Windows", "Restore the Windows desktop"), Cmd::Restore(false)),
        (b.t("Thoát", "Exit"), Cmd::Exit),
    ];
    if s.clipboard {
        let pause = if s.clipboard_paused { b.t("Tiếp tục lưu bộ nhớ tạm", "Resume clipboard history") } else { b.t("Tạm dừng lưu bộ nhớ tạm", "Pause clipboard history") };
        rows.insert(3, (b.t("Lịch sử bộ nhớ tạm", "Clipboard history"), Cmd::ClipboardOpen));
        rows.insert(4, (pause, Cmd::ClipboardPause));
    }
    if let Some(version) = view.update.news() {
        rows.insert(0, (format!("● {} {version}", b.t("Cập nhật", "Update to")), Cmd::OpenUpdate));
    }
    let mut y = 46;
    for d in view.devices.iter().filter(|d| !s.battery_hidden.contains(&d.name)) {
        let charging = if d.charging { " ⚡" } else { "" };
        b.push(16, y, TRAY_WIDTH - 32, 22, Kind::Text, format!("{}: {}{charging}", d.name, d.level()), String::new(), None);
        y += 24;
    }
    for (text, cmd) in rows {
        if matches!(cmd,Cmd::Capture(false)|Cmd::OpenExplorer|Cmd::Restore(_)) {
            b.push(16,y+3,TRAY_WIDTH-32,1,Kind::Divider,String::new(),String::new(),None);
            y+=8;
        }
        b.push(8, y, TRAY_WIDTH - 16, 36, Kind::Nav { on: false }, text, String::new(), Some(cmd));
        y += 38;
    }
    (b.items, y + 8)
}
