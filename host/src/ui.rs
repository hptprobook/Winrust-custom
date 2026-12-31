//! What the settings window and the tray popup show: a list of items in logical pixels. Painting and input
//! are in `win/panel.rs`; this half is plain data, so it is tested on any OS.

use crate::{
    capture::{MAX_THICKNESS, PEN_COLORS, TOOLS},
    settings::{Background, Settings, Taskbar},
    text::Lang,
    theme::{ACCENTS, Accent, MAX_TRANSPARENCY, Mode},
};

pub const WIDTH: i32 = 980;
pub const HEIGHT: i32 = 660;
pub const HEADER: i32 = 56;
pub const SIDE: i32 = 224;
pub const TRAY_WIDTH: i32 = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Overview,
    Wallpaper,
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

pub const PAGES: [(Page, &str, &str); 11] = [
    (Page::Overview, "Tổng quan", "Overview"),
    (Page::Wallpaper, "Hình nền", "Wallpaper"),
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
pub enum Target {
    WinApril,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    WinAprilShell,
    DesktopIcons,
    Autostart,
    Floating,
    AlignLeft,
    PauseFullscreen,
    PauseBattery,
    PauseSaver,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Go(Page),
    Accent(Accent),
    Mode,
    Language,
    Transparency,
    Volume,
    Image(Target),
    Live(Target),
    Clear(Target),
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
    SignIn,
    /// Open GitHub's code page again.
    VerifyPage,
    CancelSignIn,
    SignOut,
    Exit,
    Minimize,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Nav { on: bool },
    Button { primary: bool },
    /// A large two-line button.
    Card,
    /// A row with a switch at its right end.
    Toggle { on: bool },
    Slider { value: u8, max: u8 },
    Swatch { accent: Accent, on: bool },
    /// A pen colour, 0xRRGGBB.
    Dot { color: u32, on: bool },
    /// The picture or video of a background.
    Preview { target: Target },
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
    Downloading,
    SigningIn,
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
    pub signed_in: bool,
    pub has_client_id: bool,
    /// The code to type on GitHub while signing in.
    pub code: String,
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
    pub settings: Settings,
    /// WinRust's own files.
    pub floating: bool,
    pub align_left: bool,
    /// Component name and state, ready to show.
    pub status: Vec<String>,
    pub problems: Vec<String>,
    pub editing_key: Option<usize>,
    pub update: UpdateView,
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
        self.push(x, y, w, if kind == Kind::Title { 34 } else { 22 }, kind, text, String::new(), None);
    }
    fn button(&mut self, x: i32, y: i32, w: i32, text: String, primary: bool, cmd: Cmd) {
        self.push(x, y, w, 36, Kind::Button { primary }, text, String::new(), Some(cmd));
    }
    fn toggle(&mut self, y: i32, text: String, sub: String, on: bool, cmd: Switch) {
        self.push(LEFT, y, BODY, 58, Kind::Toggle { on }, text, sub, Some(Cmd::Flip(cmd)));
    }
    /// One row: what it does, the key (press to change), and "off".
    fn key_row(&mut self, view: &View, i: usize, y: i32, vi: &str, en: &str) {
        let s = &view.settings;
        let key = [&s.capture_key, &s.screen_key, &s.pause_key, &s.panel_key][i];
        self.label(LEFT, y + 8, 260, Kind::Text, self.t(vi, en));
        let text = match key.as_str() {
            _ if view.editing_key == Some(i) => self.t("Nhấn phím… (Esc: huỷ)", "Press keys… (Esc: cancel)"),
            "none" | "" => self.t("Tắt", "Off"),
            k => k.to_string(),
        };
        self.button(LEFT + 270, y, 240, text, view.editing_key == Some(i), Cmd::EditKey(i));
        self.button(LEFT + 520, y, 80, self.t("Tắt", "Off"), false, Cmd::ClearKey(i));
    }
    fn card(&mut self, column: i32, row: i32, top: i32, text: String, sub: String, cmd: Cmd) {
        let w = (BODY - 24) / 3;
        self.push(LEFT + column * (w + 12), top + row * 82, w, 70, Kind::Card, text, sub, Some(cmd));
    }
}

const LEFT: i32 = SIDE + 28;
const BODY: i32 = WIDTH - LEFT - 28;
const TOP: i32 = HEADER + 20;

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

pub fn page_items(view: &View, page: Page) -> Vec<Item> {
    let s = &view.settings;
    let mut b = Builder { lang: s.language, items: Vec::new() };

    // header
    b.push(20, 16, 200, 26, Kind::Heading, "WinApril".into(), String::new(), None);
    for (i, accent) in ACCENTS.into_iter().enumerate() {
        let name = accent.name();
        let text = b.t(name.0, name.1);
        b.push(LEFT + i as i32 * 34, 14, 28, 28, Kind::Swatch { accent, on: accent == s.accent }, text, String::new(), Some(Cmd::Accent(accent)));
    }
    b.button(636, 10, 130, mode_name(s.mode, s.language).into(), false, Cmd::Mode);
    if let Some(version) = view.update.news() {
        let text = format!("{} {version}", b.t("Bản mới", "Update"));
        b.button(428, 10, 200, text, true, Cmd::Go(Page::Update));
    }
    b.button(774, 10, 100, b.t("Tiếng Việt", "English"), false, Cmd::Language);
    b.button(882, 10, 40, "–".into(), false, Cmd::Minimize);
    b.button(930, 10, 40, "×".into(), false, Cmd::Close);

    for (i, (p, vi, en)) in PAGES.into_iter().enumerate() {
        let text = b.t(vi, en);
        b.push(12, TOP + i as i32 * 44, SIDE - 24, 38, Kind::Nav { on: p == page }, text, String::new(), Some(Cmd::Go(p)));
    }

    let title = PAGES.iter().find(|p| p.0 == page).map_or(String::new(), |p| b.t(p.1, p.2));
    b.label(LEFT, TOP, BODY, Kind::Title, title);
    let y = TOP + 46;
    match page {
        Page::Overview => {
            b.push(LEFT, y, BODY, 190, Kind::Preview { target: Target::WinApril }, file_name(&s.winapril_background, s.language), String::new(), None);
            b.button(LEFT, y + 202, 150, b.t("Hình nền", "Wallpaper"), true, Cmd::Go(Page::Wallpaper));
            b.button(LEFT + 160, y + 202, 150, b.t("Xem desktop", "Show desktop"), false, Cmd::ShowDesktop);
            b.label(LEFT, y + 254, BODY, Kind::Heading, b.t("Truy cập nhanh", "Quick access"));
            let cards = [
                ("Explorer", "Explorer", "Mở trình quản lý tệp", "Open the file manager", Cmd::OpenExplorer),
                ("Chụp màn hình", "Screenshot", "Chọn một vùng", "Select a region", Cmd::Capture(false)),
                ("Thành phần", "Components", "Bật hoặc tắt từng phần", "Turn parts on or off", Cmd::Go(Page::Components)),
                ("Phím tắt", "Shortcuts", "Đổi và kiểm tra phím", "Change and check keys", Cmd::Go(Page::Shortcuts)),
                ("Hiệu năng", "Performance", "Quy tắc tạm dừng", "Pause rules", Cmd::Go(Page::Performance)),
                ("Khôi phục", "Recovery", "Trở về Windows", "Back to Windows", Cmd::Go(Page::Recovery)),
            ];
            for (i, (vi, en, svi, sen, cmd)) in cards.into_iter().enumerate() {
                let (text, sub) = (b.t(vi, en), b.t(svi, sen));
                b.card(i as i32 % 3, i as i32 / 3, y + 282, text, sub, cmd);
            }
        }
        Page::Wallpaper => {
            let w = (BODY - 16) / 2;
            let targets = [
                (Target::WinApril, "Nền WinRust", "WinRust background", &s.winapril_background, s.winapril_paused),
                (Target::Windows, "Nền Windows", "Windows background", &s.windows_background, s.paused),
            ];
            for (i, (target, vi, en, value, paused)) in targets.into_iter().enumerate() {
                let x = LEFT + i as i32 * (w + 16);
                b.label(x, y, w, Kind::Heading, b.t(vi, en));
                b.push(x, y + 28, w, 170, Kind::Preview { target }, file_name(value, s.language), String::new(), None);
                let third = (w - 16) / 3;
                b.button(x, y + 208, third, b.t("Ảnh…", "Picture…"), false, Cmd::Image(target));
                b.button(x + third + 8, y + 208, third, b.t("Video…", "Video…"), false, Cmd::Live(target));
                b.button(x + 2 * (third + 8), y + 208, third, b.t("Bỏ chọn", "Remove"), false, Cmd::Clear(target));
                if matches!(value, Background::Live(_)) {
                    let text = if paused { b.t("Tiếp tục chuyển động", "Resume motion") } else { b.t("Tạm dừng chuyển động", "Pause motion") };
                    b.button(x, y + 252, w, text, false, Cmd::Pause(target));
                }
            }
            b.label(LEFT, y + 304, BODY, Kind::Text, b.t("Màu chủ đề chỉ phủ giao diện WinRust. Ảnh nền Windows giữ nguyên màu gốc.", "Theme colors only recolor WinRust. The Windows wallpaper keeps its own colors."));
            let text = format!("{}: {}%", b.t("Độ trong suốt", "Transparency"), s.transparency);
            b.push(LEFT, y + 340, BODY, 56, Kind::Slider { value: s.transparency, max: MAX_TRANSPARENCY }, text, String::new(), Some(Cmd::Transparency));
            let text = format!("{}: {}%", b.t("Âm lượng video nền Windows", "Windows video volume"), s.volume);
            b.push(LEFT, y + 408, BODY, 56, Kind::Slider { value: s.volume, max: 100 }, text, String::new(), Some(Cmd::Volume));
        }
        Page::Capture => {
            b.button(LEFT, y, 200, b.t("Chụp vùng chọn", "Capture region"), true, Cmd::Capture(false));
            b.button(LEFT + 212, y, 200, b.t("Chụp toàn màn hình", "Capture full screen"), false, Cmd::Capture(true));
            b.button(LEFT + 424, y, 230, b.t("Nút trên thanh công cụ…", "Toolbar buttons…"), false, Cmd::Go(Page::Toolbar));
            b.label(LEFT, y + 50, BODY, Kind::Heading, b.t("Phím chụp", "Capture keys"));
            b.key_row(view, 0, y + 76, "Chụp vùng chọn", "Capture region");
            b.key_row(view, 1, y + 118, "Chụp toàn màn hình", "Capture full screen");
            for (i, problem) in view.problems.iter().take(2).enumerate() {
                b.label(LEFT, y + 160 + i as i32 * 22, BODY, Kind::Warning, problem.clone());
            }
            b.label(LEFT, y + 212, BODY, Kind::Heading, b.t("Bút vẽ", "Pen"));
            for (i, (color, vi, en)) in PEN_COLORS.into_iter().enumerate() {
                let text = b.t(vi, en);
                b.push(LEFT + i as i32 * 40, y + 240, 32, 32, Kind::Dot { color, on: color == s.pen_color }, text, String::new(), Some(Cmd::PenColor(color)));
            }
            let custom = !PEN_COLORS.iter().any(|c| c.0 == s.pen_color);
            if custom {
                b.push(LEFT + 320, y + 240, 32, 32, Kind::Dot { color: s.pen_color, on: true }, b.t("Màu riêng", "Custom"), String::new(), Some(Cmd::PenCustom));
            }
            b.button(LEFT + 364, y + 238, 140, b.t("Màu khác…", "Other color…"), false, Cmd::PenCustom);
            let text = format!("{}: {} px", b.t("Độ dày nét", "Line thickness"), s.pen_thickness);
            b.push(LEFT, y + 282, BODY, 56, Kind::Slider { value: s.pen_thickness, max: MAX_THICKNESS }, text, String::new(), Some(Cmd::Thickness));
            b.label(LEFT, y + 350, BODY, Kind::Heading, b.t("Thư mục lưu ảnh", "Save folder"));
            let folder = if s.save_folder.is_empty() { b.t("Theo lần lưu gần nhất", "Wherever you saved last") } else { s.save_folder.clone() };
            b.label(LEFT, y + 376, BODY, Kind::Text, folder);
            b.button(LEFT, y + 404, 180, b.t("Chọn thư mục…", "Choose folder…"), false, Cmd::Folder);
            if !s.save_folder.is_empty() {
                b.button(LEFT + 192, y + 404, 180, b.t("Bỏ cố định", "Don't fix a folder"), false, Cmd::FolderDefault);
            }
        }
        Page::Toolbar => {
            b.label(LEFT, y, BODY, Kind::Text, b.t("Bật/tắt từng nút; mũi tên để đổi thứ tự. Phím tắt của nút ẩn vẫn dùng được.", "Show or hide buttons; arrows reorder them. Hidden tools keep their shortcuts."));
            let rows = TOOLS.len().div_ceil(2);
            let w = (BODY - 16) / 2;
            for (position, &(tool, shown)) in s.toolbar.0.iter().enumerate() {
                let x = LEFT + (position / rows) as i32 * (w + 16);
                let row = y + 28 + (position % rows) as i32 * 38;
                let text = format!("{}. {}", position + 1, b.t(TOOLS[tool].vi, TOOLS[tool].en));
                b.push(x, row, w - 88, 34, Kind::Toggle { on: shown }, text, String::new(), Some(Cmd::ToolShow(position)));
                b.push(x + w - 82, row, 38, 34, Kind::Button { primary: false }, "↑".into(), String::new(), Some(Cmd::ToolShift(position, false)));
                b.push(x + w - 40, row, 38, 34, Kind::Button { primary: false }, "↓".into(), String::new(), Some(Cmd::ToolShift(position, true)));
            }
            b.button(LEFT, y + 452, 260, b.t("Khôi phục mặc định", "Restore the defaults"), false, Cmd::ToolReset);
            b.button(LEFT + 272, y + 452, 200, b.t("Thử chụp", "Try a capture"), true, Cmd::Capture(false));
        }
        Page::Update => update_page(&mut b, &view.update, y),
        Page::Shortcuts => {
            let rows = [
                ("Chụp vùng chọn", "Capture region"),
                ("Chụp toàn màn hình", "Capture full screen"),
                ("Tạm dừng hình nền", "Pause wallpaper"),
                ("Mở bảng điều khiển", "Open the control panel"),
            ];
            for (i, (vi, en)) in rows.into_iter().enumerate() {
                b.key_row(view, i, y + i as i32 * 46, vi, en);
            }
            b.button(LEFT, y + 196, 260, b.t("Khôi phục cấu hình mẫu", "Restore the default keys"), false, Cmd::ResetKeys);
            for (i, problem) in view.problems.iter().take(5).enumerate() {
                b.label(LEFT, y + 248 + i as i32 * 26, BODY, Kind::Warning, problem.clone());
            }
        }
        Page::Performance => {
            b.toggle(y, b.t("Ứng dụng toàn màn hình", "Full-screen apps"), b.t("Tạm dừng hình nền Windows khi có ứng dụng toàn màn hình", "Pause the Windows wallpaper behind a full-screen app"), s.pause_fullscreen, Switch::PauseFullscreen);
            b.toggle(y + 66, b.t("Dùng pin", "On battery"), b.t("Tạm dừng hình nền động khi rút sạc", "Pause live wallpapers when unplugged"), s.pause_battery, Switch::PauseBattery);
            b.toggle(y + 132, b.t("Chế độ tiết kiệm pin", "Battery saver"), b.t("Tạm dừng hình nền động; hiệu ứng luôn tự giảm", "Pause live wallpapers; effects are always reduced"), s.pause_saver, Switch::PauseSaver);
        }
        Page::Taskbar => {
            let winapril = s.taskbar == Taskbar::WinApril;
            b.toggle(y, b.t("Thanh tác vụ WinApril", "WinApril taskbar"), b.t("Thay thanh tác vụ và menu Start bằng WinRust", "Replace the taskbar and Start with WinRust"), winapril, Switch::WinAprilShell);
            b.toggle(y + 66, b.t("Thanh tác vụ nổi", "Floating taskbar"), b.t("Tách khỏi mép màn hình, bo góc", "Detached from the screen edge, rounded"), view.floating, Switch::Floating);
            b.toggle(y + 132, b.t("Căn trái menu Start", "Start aligned left"), b.t("Tắt: nút Start và ứng dụng nằm giữa", "Off: Start and apps sit in the middle"), view.align_left, Switch::AlignLeft);
        }
        Page::Components => {
            let winapril = s.taskbar == Taskbar::WinApril;
            b.toggle(y, b.t("Thanh tác vụ và Start WinApril", "WinApril taskbar and Start"), "WinRust".into(), winapril, Switch::WinAprilShell);
            b.toggle(y + 66, b.t("Biểu tượng desktop WinApril", "WinApril icons"), b.t("Cần thanh tác vụ WinApril", "Needs the WinApril taskbar"), s.desktop_icons, Switch::DesktopIcons);
            b.toggle(y + 132, b.t("Khởi động cùng Windows", "Start with Windows"), String::new(), s.autostart, Switch::Autostart);
            for (i, status) in view.status.iter().take(4).enumerate() {
                b.label(LEFT, y + 210 + i as i32 * 26, BODY, Kind::Text, status.clone());
            }
            b.button(LEFT, y + 326, 220, b.t("Khởi động lại thành phần", "Restart the parts"), false, Cmd::RestartParts);
            b.button(LEFT + 232, y + 326, 180, b.t("Mở tệp cài đặt", "Open settings file"), false, Cmd::SettingsFile);
        }
        Page::Explorer => {
            b.label(LEFT, y, BODY, Kind::Text, b.t("Trình quản lý tệp rust-explorer, dùng chung màu chủ đề.", "The rust-explorer file manager, in the shared theme."));
            b.button(LEFT, y + 34, 220, b.t("Mở Explorer nâng cấp", "Open the upgraded Explorer"), true, Cmd::OpenExplorer);
        }
        Page::Recovery => {
            b.label(LEFT, y, BODY, Kind::Text, b.t("Trả lại thanh tác vụ, hình nền Windows và tắt tự khởi động.", "Give back the taskbar and Windows wallpaper, and turn off autostart."));
            b.button(LEFT, y + 34, 320, b.t("Trở về Windows và tắt tự khởi động", "Back to Windows, no autostart"), true, Cmd::Restore(true));
        }
    }
    b.items
}

fn update_page(b: &mut Builder, u: &UpdateView, y: i32) {
    b.label(LEFT, y, BODY, Kind::Text, format!("{} {}", b.t("Phiên bản đang dùng:", "Installed version:"), u.current));
    let status = match &u.status {
        UpdateStatus::Idle if u.signed_in => b.t("Kiểm tra khi khởi động và mỗi 24 giờ.", "Checked at startup and every 24 hours."),
        UpdateStatus::Idle => b.t("Đăng nhập GitHub để kiểm tra bản mới.", "Sign in to GitHub to check for updates."),
        UpdateStatus::Checking => b.t("Đang kiểm tra…", "Checking…"),
        UpdateStatus::UpToDate => b.t("Không có bản mới.", "You are up to date."),
        UpdateStatus::Downloading => b.t("Đang tải và kiểm tra SHA-256…", "Downloading and checking SHA-256…"),
        UpdateStatus::SigningIn => b.t("Đang chờ bạn xác nhận trên GitHub…", "Waiting for you to confirm on GitHub…"),
        UpdateStatus::Failed(message) => message.clone(),
    };
    let kind = if matches!(u.status, UpdateStatus::Failed(_)) { Kind::Warning } else { Kind::Text };
    b.label(LEFT, y + 24, BODY, kind, status);
    if let Some(offer) = &u.offer {
        let pre = if offer.prerelease { b.t(" (bản thử nghiệm)", " (pre-release)") } else { String::new() };
        b.label(LEFT, y + 56, BODY, Kind::Heading, format!("WinApril {}{pre}", offer.version));
        for (i, line) in offer.notes.iter().take(9).enumerate() {
            b.label(LEFT, y + 82 + i as i32 * 22, BODY, Kind::Text, line.clone());
        }
        if u.status != UpdateStatus::Downloading {
            b.button(LEFT, y + 290, 160, b.t("Cập nhật ngay", "Update now"), true, Cmd::UpdateNow);
            b.button(LEFT + 170, y + 290, 110, b.t("Để sau", "Later"), false, Cmd::UpdateLater);
            b.button(LEFT + 290, y + 290, 170, b.t("Bỏ qua phiên bản", "Skip this version"), false, Cmd::UpdateSkip);
            b.button(LEFT + 470, y + 290, 190, b.t("Ghi chú đầy đủ", "Full release notes"), false, Cmd::ReleasePage);
        }
    }
    b.label(LEFT, y + 350, BODY, Kind::Heading, b.t("Kho GitHub riêng tư", "Private GitHub repository"));
    if !u.code.is_empty() {
        b.label(LEFT, y + 378, BODY, Kind::Title, format!("{}  {}", b.t("Mã:", "Code:"), u.code));
        b.label(LEFT, y + 414, BODY, Kind::Text, b.t("Mã đã được sao chép. Dán vào trang GitHub vừa mở.", "The code is copied. Paste it on the GitHub page that opened."));
        b.button(LEFT, y + 442, 200, b.t("Mở trang GitHub", "Open GitHub"), true, Cmd::VerifyPage);
        b.button(LEFT + 212, y + 442, 120, b.t("Huỷ", "Cancel"), false, Cmd::CancelSignIn);
    } else if u.signed_in {
        b.label(LEFT, y + 378, BODY, Kind::Text, b.t("Đã đăng nhập. Token chỉ lưu trên máy này, được Windows mã hoá.", "Signed in. The token stays on this PC, encrypted by Windows."));
        b.button(LEFT, y + 410, 200, b.t("Kiểm tra ngay", "Check now"), false, Cmd::CheckUpdate);
        b.button(LEFT + 212, y + 410, 160, b.t("Đăng xuất", "Sign out"), false, Cmd::SignOut);
    } else if u.has_client_id {
        b.label(LEFT, y + 378, BODY, Kind::Text, b.t("Đăng nhập bằng trình duyệt; WinApril chỉ được đọc bản phát hành.", "Sign in with the browser; WinApril may only read releases."));
        b.button(LEFT, y + 410, 220, b.t("Đăng nhập GitHub", "Sign in to GitHub"), true, Cmd::SignIn);
    } else {
        b.label(LEFT, y + 378, BODY, Kind::Warning, b.t("Chưa có client ID của GitHub App (github_client_id trong tệp cài đặt).", "No GitHub App client ID yet (github_client_id in the settings file)."));
        b.button(LEFT, y + 410, 220, b.t("Mở tệp cài đặt", "Open settings file"), false, Cmd::SettingsFile);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn check(items: &[Item], width: i32, height: i32, what: &str) {
        for (i, a) in items.iter().enumerate() {
            let r = a.rect;
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= width && r.y + r.h <= height, "{what}: {} leaves the window", a.text);
            for o in items.iter().skip(i + 1).filter(|o| a.cmd.is_some() && o.cmd.is_some()) {
                let s = o.rect;
                let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                assert!(apart, "{what}: {} overlaps {}", a.text, o.text);
            }
        }
    }

    #[test]
    fn every_page_fits_in_both_languages() {
        for language in [Lang::Vi, Lang::En] {
            let mut view = View::default();
            view.settings.language = language;
            view.settings.winapril_background = Background::Live("a.mp4".into());
            view.settings.windows_background = Background::Live("b.mp4".into());
            view.problems = vec!["x".into(); 9];
            view.status = vec!["x".into(); 9];
            view.settings.pen_color = 0x123456;
            view.settings.save_folder = r"C:\a".into();
            view.update = UpdateView { signed_in: true, offer: Some(Offer { version: "9.9.9".into(), prerelease: true, notes: vec!["x".into(); 20] }), ..Default::default() };
            for (page, ..) in PAGES {
                check(&page_items(&view, page), WIDTH, HEIGHT, &format!("{page:?}"));
            }
            let (items, height) = tray_items(&view);
            check(&items, TRAY_WIDTH, height, "tray");
        }
    }

    #[test]
    fn a_new_version_shows_in_the_panel_and_tray_until_put_off() {
        let mut view = View::default();
        view.update.offer = Some(Offer { version: "0.3.0".into(), ..Default::default() });
        let has = |v: &View| page_items(v, Page::Overview).iter().any(|i| i.text.contains("0.3.0"));
        assert!(has(&view) && tray_items(&view).0.iter().any(|i| i.cmd == Some(Cmd::OpenUpdate)));
        view.update.postponed = true;
        assert!(!has(&view) && !tray_items(&view).0.iter().any(|i| i.cmd == Some(Cmd::OpenUpdate)));
        // the Updates page still offers it
        for cmd in [Cmd::UpdateNow, Cmd::UpdateLater, Cmd::UpdateSkip] {
            assert!(page_items(&view, Page::Update).iter().any(|i| i.cmd == Some(cmd)));
        }
    }

    #[test]
    fn sign_in_states_offer_the_right_step() {
        let cmds = |u: UpdateView| page_items(&View { update: u, ..Default::default() }, Page::Update).iter().filter_map(|i| i.cmd).collect::<Vec<_>>();
        assert!(cmds(Default::default()).contains(&Cmd::SettingsFile));
        assert!(cmds(UpdateView { has_client_id: true, ..Default::default() }).contains(&Cmd::SignIn));
        assert!(cmds(UpdateView { code: "AB".into(), ..Default::default() }).contains(&Cmd::CancelSignIn));
        assert!(!cmds(UpdateView { has_client_id: true, ..Default::default() }).contains(&Cmd::UpdateNow));
    }

    #[test]
    fn five_accents_are_offered_and_the_chosen_one_is_marked() {
        let items = page_items(&View::default(), Page::Overview);
        let swatches: Vec<bool> = items.iter().filter_map(|i| match i.kind { Kind::Swatch { on, .. } => Some(on), _ => None }).collect();
        assert_eq!(swatches, [true, false, false, false, false]);
    }
}
