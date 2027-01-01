//! The Canvas window: a layered window over the desktop of a display that is not primary. It is never
//! topmost and never takes the focus, and it stays just above the desktop, under every other window.
//! While a window is maximized or full screen on that display it is hidden and does nothing but look.

mod app;
mod draw;
mod feed;
mod fps;
mod permission;
pub use permission::{SWITCH, grant};
mod photos;
mod system;

pub(super) use draw::{Pictures, paint};

use windows_sys::core::BOOL;
use super::{Cmd, command, sys::wide};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{SystemTime, UNIX_EPOCH},
};
use winapril::{
    canvas::{
        self, Action, App, Area, CustomKind, Editor, Layout, MAX_APPS, Make, Pomodoro, Stage, Widget,
        clock::Stopwatch,
        detect,
        view::{self, Act, Data, Picture},
    },
    displays::{Monitor, Target},
    text::Lang,
    ui::Rect,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilCanvas";
const TICK: u32 = 500;
/// Between two readings of the sound wave, while it is on the screen.
const WAVE: u32 = 200;
/// The timers of the window.
const BEAT: usize = 1;
const WAVES: usize = 2;
const FED: u32 = WM_APP + 1;
/// The classes a desktop window has: Explorer's, and the one of rust-explorer.
const SHELL: [&str; 2] = ["Progman", "WorkerW"];

/// What the host knows and Canvas needs.
pub struct Config {
    pub enabled: bool,
    pub chosen: String,
    pub monitors: Vec<Monitor>,
    pub lang: Lang,
    pub folder: PathBuf,
    /// Name, percent, charging.
    pub batteries: Vec<(String, Option<u8>, bool)>,
    pub wallpaper_paused: bool,
}

/// Before a new work area is taken over: Windows gives the whole screen back for a moment while it
/// makes a taskbar again, and the board would grow and shrink with it.
const SETTLE: u64 = 3000;

struct Board {
    hwnd: HWND,
    editor: Editor,
    monitor: Monitor,
    /// The work area of the display, which the window covers.
    work: RECT,
    /// A work area seen lately that differs, and since when.
    pending: Option<(RECT, u64)>,
    /// The board as the Canvas page last showed it, and its scale: what the mouse there points at.
    shown: Option<(Picture, Stage)>,
    lang: Lang,
    folder: PathBuf,
    surface: Option<draw::Surface>,
    drawn: Picture,
    data: Data,
    feed: feed::Feed,
    pomodoro: Pomodoro,
    stopwatch: Stopwatch,
    system: system::System,
    fps: fps::Counter,
    auto: detect::Auto,
    photos: photos::Photos,
    /// The numbers of the clipboard entries shown.
    clips: Vec<u64>,
    hidden: bool,
    ticks: u32,
    /// A mixer bar being dragged: its row and track.
    slide: Option<(usize, Rect)>,
    /// The timer of the sound wave runs.
    waving: bool,
}

thread_local! {
    static BOARD: RefCell<Option<Board>> = const { RefCell::new(None) };
    /// The area of the display, for placing the window; reading it must not need the board.
    static DISPLAY: Cell<Area> = const { Cell::new(Area { left: 0, top: 0, right: 0, bottom: 0 }) };
    /// The Canvas page of the control panel is open: the board is kept up to date and left as it is.
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    /// The folder dialog of the photo frame is open.
    static PICKING: Cell<bool> = const { Cell::new(false) };
}

/// `None` while the window is busy with an outer call, or does not exist.
fn with<T>(f: impl FnOnce(&mut Board) -> T) -> Option<T> {
    BOARD.with(|b| b.try_borrow_mut().ok()?.as_mut().map(f))
}

fn window() -> Option<HWND> {
    with(|b| b.hwnd)
}

/// Creates, moves, updates or removes the window to match `config`. Called on every tick of the host.
pub fn sync(config: Config) {
    // busy with an outer call, and a dialog or another program let the timer run in between
    if BOARD.with(|b| b.try_borrow_mut().is_err()) {
        return;
    }
    let target = canvas::choose(&config.monitors, &config.chosen).filter(|_| config.enabled).cloned();
    let Some(monitor) = target else {
        close();
        return;
    };
    let work = work_area(&monitor);
    let Some((work, area)) = work else {
        close();
        return;
    };
    DISPLAY.set(area);
    // the media thread and the names it makes are in one language
    if with(|b| b.lang != config.lang) == Some(true) {
        close();
    }
    if window().is_none() {
        open(&config, &monitor, work);
    }
    let changed = with(|b| {
        let other = b.monitor != monitor;
        let now = unsafe { GetTickCount64() };
        let work = match b.pending {
            _ if other || same(b.work, work) => {
                b.pending = None;
                work
            }
            Some((seen, since)) if same(seen, work) && now.saturating_sub(since) >= SETTLE => {
                b.pending = None;
                work
            }
            Some((seen, _)) if same(seen, work) => b.work,
            _ => {
                b.pending = Some((work, now));
                b.work
            }
        };
        let moved = other || !same(b.work, work);
        (b.monitor, b.work) = (monitor, work);
        if moved {
            b.surface = None; // painting again also moves the window
        }
        let news = b.data.batteries != config.batteries || b.data.wallpaper_paused != config.wallpaper_paused;
        (b.data.batteries, b.data.wallpaper_paused) = (config.batteries, config.wallpaper_paused);
        moved || news
    });
    if changed == Some(true) {
        redraw();
    }
}

pub fn close() {
    let held = BOARD.with(|b| b.try_borrow_mut().ok().and_then(|mut b| b.take()));
    if let Some(board) = held {
        let _ = board.editor.layout.save(&board.folder);
        // outside of the borrow: destroying sends messages to the window itself
        unsafe { DestroyWindow(board.hwnd) };
    }
}

fn same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// The work area and the whole area of a display, as Windows has them now.
fn work_area(monitor: &Monitor) -> Option<(RECT, Area)> {
    unsafe {
        let middle = POINT { x: monitor.x + monitor.width as i32 / 2, y: monitor.y + monitor.height as i32 / 2 };
        let handle = MonitorFromPoint(middle, MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if handle.is_null() || GetMonitorInfoW(handle, &mut info) == 0 || info.dwFlags & 1 != 0 {
            return None; // 1 = MONITORINFOF_PRIMARY
        }
        let r = info.rcMonitor;
        Some((info.rcWork, Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }))
    }
}

fn open(config: &Config, monitor: &Monitor, work: RECT) {
    let hwnd = unsafe {
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = GetModuleHandleW(std::ptr::null());
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc); // fails harmlessly once registered
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        CreateWindowExW(style, class.as_ptr(), wide("WinApril Canvas").as_ptr(), WS_POPUP, work.left, work.top, 1, 1, null_mut(), null_mut(), wc.hInstance, std::ptr::null())
    };
    if hwnd.is_null() {
        return;
    }
    let target = hwnd as isize;
    let feed = feed::Feed::start(&config.folder, config.lang, move || unsafe {
        PostMessageW(target as HWND, FED, 0, 0);
    });
    let board = Board {
        hwnd,
        editor: Editor::new(Layout::load(&config.folder)),
        monitor: monitor.clone(),
        work,
        pending: None,
        shown: None,
        lang: config.lang,
        folder: config.folder.clone(),
        surface: None,
        drawn: Picture::default(),
        data: Data { batteries: config.batteries.clone(), wallpaper_paused: config.wallpaper_paused, ..Data::default() },
        feed,
        pomodoro: Pomodoro::default(),
        stopwatch: Stopwatch::default(),
        system: system::System::default(),
        fps: fps::Counter::default(),
        auto: detect::Auto::default(),
        photos: photos::Photos::default(),
        clips: Vec::new(),
        // shown by the first look at the other windows
        hidden: true,
        ticks: 0,
        slide: None,
        waving: false,
    };
    board.feed.tell(feed::Tell::Read);
    BOARD.with(|b| *b.borrow_mut() = Some(board));
    unsafe { SetTimer(hwnd, BEAT, TICK, None) };
    tick();
}

impl Board {
    fn stage(&self) -> Stage {
        Stage::new(self.work.right - self.work.left, self.work.bottom - self.work.top)
    }

    /// Fresh data of what costs nothing to read.
    fn read(&mut self) {
        unsafe {
            let mut now: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut now);
            let d = &mut self.data;
            (d.hour, d.minute, d.second) = (now.wHour as u8, now.wMinute as u8, now.wSecond as u8);
            (d.weekday, d.day, d.month, d.year) = (now.wDayOfWeek as u8, now.wDay as u8, now.wMonth as u8, now.wYear);
        }
        let d = &mut self.data;
        d.utc = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        d.screen = (self.monitor.width, self.monitor.height, self.monitor.hz);
        d.apps = App::launcher(&self.editor.layout.apps, self.lang);
        d.timer(&self.pomodoro, &self.stopwatch, seconds());
        d.photos = !self.editor.layout.photos.is_empty();
        d.photo = if self.editor.layout.shows(&[Widget::Photo]) {
            self.photos.step(&self.editor.layout.photos, seconds())
        } else {
            None
        };
        d.wave = self.feed.wave();
        let sound = self.feed.sound();
        (d.media, d.mic_muted) = (sound.media, sound.mic_muted);
        // a bar being dragged is ahead of the last reading
        if self.slide.is_none() {
            d.levels = sound.levels;
        }
        let downloads = winapril::downloads::view();
        let percent = (downloads.bytes.saturating_mul(100) / downloads.total.max(1)).min(100) as u8;
        use winapril::downloads::Status;
        let mut jobs: Vec<_> = downloads.queue.jobs.iter().filter(|j| matches!(j.status, Status::Running | Status::Queued)).collect();
        jobs.sort_by_key(|j| j.status != Status::Running);
        d.downloads = jobs.iter().map(|j| (j.name.clone(), if j.status == Status::Running { percent } else { 0 })).collect();
        d.speed = downloads.speed;
    }

    /// The text files and the clipboard history.
    fn files(&mut self) {
        let read = |name: &str| {
            let path = self.folder.join(name);
            let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= 64 * 1024);
            small.then(|| std::fs::read_to_string(path).ok()).flatten().unwrap_or_default()
        };
        let todos = canvas::todos(&read(canvas::TODO));
        let notes = read(canvas::NOTES);
        let notes = notes.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty());
        (self.data.todos, self.data.notes) = (todos, notes.take(6).map(str::to_string).collect());
        let numbers = self.editor.layout.custom.iter().filter(|c| c.kind == CustomKind::Number);
        self.data.numbers = numbers.map(|c| (c.id, number(Path::new(&c.value)))).collect();
        self.data.countdown = read(canvas::COUNTDOWN);
        let clips = self.editor.layout.shows(&[Widget::Clipboard]).then(|| super::clipboard::recent(5)).flatten();
        self.clips = clips.iter().flatten().map(|c| c.0).collect();
        self.data.clips = clips.map(|c| c.into_iter().map(|c| c.1).collect());
    }

    /// Once a second: the machine, the game in front and the scene that fits what is done.
    fn second(&mut self) {
        let shows = |widgets: &[Widget]| self.editor.layout.shows(widgets);
        let need = system::Need {
            gpu: shows(&[Widget::System]),
            network: shows(&[Widget::Network]),
            processes: shows(&[Widget::Processes]),
            disks: shows(&[Widget::Disks]),
            recycle: shows(&[Widget::Recycle]),
            about: shows(&[Widget::PcInfo]),
        };
        let measured = shows(&[Widget::Fps]);
        self.system.read(&mut self.data, need);
        let front = app::front();
        let look = detect::Front {
            exe: &front.exe,
            fullscreen: front.fullscreen,
            playing: self.data.media.as_ref().is_some_and(|m| m.playing),
            idle: app::idle(),
        };
        let game = detect::game(&look).then(|| (front.pid, front.exe.clone()));
        self.data.fps = self.fps.step(measured, game);
        if !WATCHED.get()
            && self.editor.layout.auto
            && let Some(scene) = self.auto.step(detect::classify(&look), self.editor.layout.scene, unsafe { GetTickCount64() })
        {
            self.editor.scene(scene);
        }
    }

    /// The sound wave is read more often than the rest, and only while it is on the screen.
    fn waves(&mut self) {
        let wanted = (!self.hidden || WATCHED.get()) && self.editor.layout.shows(&[Widget::Wave]);
        if wanted == self.waving {
            return;
        }
        self.waving = wanted;
        unsafe {
            if wanted {
                SetTimer(self.hwnd, WAVES, WAVE, None);
            } else {
                KillTimer(self.hwnd, WAVES);
            }
        }
    }

    /// One beat of the timer: reads what is due and paints.
    fn follow(&mut self) {
        self.ticks += 1;
        if self.ticks % 2 == 0 {
            self.feed.tell(feed::Tell::Read);
            self.second();
        }
        if self.ticks % 4 == 0 {
            self.files();
        }
        self.read();
        self.paint();
        self.waves();
    }

    /// Paints if anything on the window differs from what is there.
    fn paint(&mut self) {
        if self.hidden {
            return;
        }
        let stage = self.stage();
        let picture = view::picture(&self.editor, &self.data, &stage, self.lang, false);
        let size = (stage.width, stage.height);
        let resized = self.surface.as_ref().is_none_or(|s| s.size() != size);
        if resized {
            self.surface = draw::Surface::new(size.0, size.1);
        } else if picture == self.drawn {
            return;
        }
        if let Some(surface) = &mut self.surface {
            surface.present(self.hwnd, (self.work.left, self.work.top), &picture);
            self.drawn = picture;
        }
    }

    fn save(&self) {
        let _ = self.editor.layout.save(&self.folder);
    }
}

/// The first line with something in it, near the top of a file.
fn number(path: &Path) -> String {
    use std::io::Read;
    let mut head = [0u8; 4096];
    let Ok(read) = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)) else { return String::new() };
    let text = String::from_utf8_lossy(&head[..read]);
    let line = text.trim_start_matches('\u{feff}').lines().map(str::trim).find(|l| !l.is_empty());
    line.unwrap_or_default().chars().take(16).collect()
}

fn seconds() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

fn redraw() {
    with(|b| {
        if !b.hidden || WATCHED.get() {
            b.read();
            b.paint();
        }
    });
}

/// Hides or shows the window for what is on its display, and refreshes it when shown.
fn tick() {
    let covered = covered(DISPLAY.get());
    let Some((hwnd, was_hidden)) = with(|b| (b.hwnd, b.hidden)) else { return };
    if covered != was_hidden {
        with(|b| {
            b.hidden = covered;
            b.slide = None;
            if covered {
                // nothing is kept for drawing or measuring while hidden
                if b.editor.end() {
                    b.save();
                }
                (b.surface, b.drawn) = (None, Picture::default());
                b.data.fps = b.fps.step(false, None);
            } else {
                b.system.restart();
                b.ticks = 0;
                b.read();
                b.files();
                b.second();
                b.paint();
            }
            b.waves();
        });
        unsafe {
            if covered {
                ShowWindow(hwnd, SW_HIDE);
            } else {
                raise(hwnd, SWP_SHOWWINDOW);
            }
        }
        return;
    }
    if covered {
        if WATCHED.get() {
            with(Board::follow);
        }
        return;
    }
    if misplaced(hwnd) {
        unsafe { raise(hwnd, 0) };
    }
    with(Board::follow);
}

unsafe fn class_name(hwnd: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

unsafe fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0u32;
    let read = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut value).cast(), 4) };
    read == 0 && value != 0
}

/// Whether a maximized or full-screen window is on the display `area`.
fn covered(area: Area) -> bool {
    struct Look {
        area: Area,
        found: bool,
    }
    unsafe extern "system" fn one(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return 1;
            }
            let look = &mut *(data as *mut Look);
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let class = class_name(hwnd);
            let window = canvas::Window {
                visible: true,
                minimized: false,
                cloaked: cloaked(hwnd),
                maximized: IsZoomed(hwnd) != 0,
                area: Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
                class: &class,
                click_through: style & (WS_EX_TRANSPARENT | WS_EX_LAYERED) == (WS_EX_TRANSPARENT | WS_EX_LAYERED),
                tool: style & WS_EX_TOOLWINDOW != 0,
                ours: pid == GetCurrentProcessId(),
            };
            look.found = canvas::covers(&window, look.area);
            i32::from(!look.found)
        }
    }
    let mut look = Look { area, found: false };
    unsafe { EnumWindows(Some(one), &raw mut look as LPARAM) };
    look.found
}

/// The topmost desktop window on the display: Explorer's, or the one of rust-explorer.
fn desktop() -> HWND {
    struct Look {
        area: Area,
        found: HWND,
    }
    unsafe extern "system" fn one(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let look = &mut *(data as *mut Look);
            let mut r: RECT = std::mem::zeroed();
            if IsWindowVisible(hwnd) == 0 || GetWindowRect(hwnd, &mut r) == 0 {
                return 1;
            }
            let a = look.area;
            let on = r.left < a.right && r.right > a.left && r.top < a.bottom && r.bottom > a.top;
            if on && SHELL.contains(&class_name(hwnd).as_str()) {
                look.found = hwnd;
                return 0;
            }
            1
        }
    }
    let mut look = Look { area: DISPLAY.get(), found: null_mut() };
    unsafe { EnumWindows(Some(one), &raw mut look as LPARAM) };
    look.found
}

/// The window to go behind so that Canvas is just above the desktop. `hwnd` itself = already there.
fn behind() -> HWND {
    let desktop = desktop();
    if desktop.is_null() {
        return HWND_BOTTOM;
    }
    let above = unsafe { GetWindow(desktop, GW_HWNDPREV) };
    // Going behind a topmost window would make Canvas topmost.
    if above.is_null() || unsafe { GetWindowLongPtrW(above, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0 {
        HWND_TOP
    } else {
        above
    }
}

unsafe fn raise(hwnd: HWND, flags: SET_WINDOW_POS_FLAGS) {
    // WM_WINDOWPOSCHANGING puts in the right place in the order
    unsafe { SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

/// True when the desktop hides Canvas, or an ordinary window ended up under it.
fn misplaced(hwnd: HWND) -> bool {
    let desktop = desktop();
    if desktop.is_null() {
        return false;
    }
    let area = DISPLAY.get();
    let mut next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    // bounded: the order can change while it is walked
    for _ in 0..4096 {
        if next == desktop {
            return false;
        }
        if next.is_null() {
            break;
        }
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            let style = GetWindowLongPtrW(next, GWL_EXSTYLE) as u32;
            if IsWindowVisible(next) != 0
                && IsIconic(next) == 0
                && style & WS_EX_TOOLWINDOW == 0
                && GetWindowRect(next, &mut r) != 0
                && r.left < area.right
                && r.right > area.left
                && r.top < area.bottom
                && r.bottom > area.top
                && !SHELL.contains(&class_name(next).as_str())
                && !cloaked(next)
            {
                return true;
            }
            next = GetWindow(next, GW_HWNDNEXT);
        }
    }
    true
}

/// What a click asks for that must run without the board borrowed: it may open windows or dialogs.
enum After {
    Nothing,
    Host(Cmd),
    Start(String),
    /// An entry of the clipboard history.
    Copy(u64),
    PickPhotos,
    AllowFps,
}

fn open_path(path: &str) {
    let (verb, path) = (wide("open"), wide(path));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// Opens one of the text files in Notepad, creating it empty the first time.
fn edit_file(folder: &Path, name: &str) {
    let path = folder.join(name);
    let _ = std::fs::OpenOptions::new().append(true).create(true).open(&path);
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

fn pick_photos(lang: Lang) {
    if PICKING.replace(true) {
        return;
    }
    let title = lang.pick("Chọn thư mục ảnh cho khung ảnh", "Choose a folder for the photo frame");
    // without an owner: Canvas is under every window, and a dialog of its own would be too
    let folder = super::sys::pick_folder(null_mut(), title);
    PICKING.set(false);
    if let Some(folder) = folder {
        with(|b| {
            b.editor.layout.photos = folder;
            b.save();
        });
        redraw();
    }
}

fn run(after: After) {
    match after {
        After::Nothing => {}
        After::Host(cmd) => command(cmd, None),
        After::Start(path) => open_path(&path),
        After::Copy(id) => {
            if let Some((hwnd, lang)) = with(|b| (b.hwnd, b.lang)) {
                super::clipboard::copy_entry(hwnd, id, lang);
            }
        }
        After::AllowFps => permission::ask(),
        After::PickPhotos => {
            if let Some(lang) = with(|b| b.lang) {
                pick_photos(lang);
            }
        }
    }
}

impl Board {
    fn level(&self, row: usize) -> Option<Option<String>> {
        let level = self.data.levels.get(row)?;
        Some((row > 0).then(|| level.name.clone()))
    }

    fn slide(&mut self, x: i32) {
        let Some((row, track)) = self.slide else { return };
        let percent = ((x - track.x) * 100 / track.w.max(1)).clamp(0, 100) as u8;
        let Some(name) = self.level(row) else { return };
        let Some(level) = self.data.levels.get_mut(row) else { return };
        if level.volume == percent && !level.muted {
            return;
        }
        (level.volume, level.muted) = (percent, false);
        self.feed.tell(feed::Tell::Volume(name, percent));
        self.paint();
    }

    fn press(&mut self, x: i32, y: i32) -> After {
        match self.drawn.act(x, y) {
            Some((rect, act)) => self.obey(rect, act, x),
            None => After::Nothing,
        }
    }

    /// A widget of the user's that opens something.
    fn custom(&self, id: u32) -> After {
        let Some(custom) = self.editor.layout.definition(id).filter(|c| c.kind == CustomKind::Shortcut) else { return After::Nothing };
        let value = custom.value.as_str();
        // a web address or a program chosen in the file dialog; nothing else is started
        let lower = value.to_ascii_lowercase();
        let allowed = lower.starts_with("http://") || lower.starts_with("https://") || [".exe", ".lnk", ".url"].iter().any(|end| lower.ends_with(end));
        if allowed { After::Start(value.to_string()) } else { After::Nothing }
    }

    fn obey(&mut self, rect: Rect, act: Act, x: i32) -> After {
        match act {
            Act::Previous => self.feed.tell(feed::Tell::Previous),
            Act::PlayPause => self.feed.tell(feed::Tell::PlayPause),
            Act::Next => self.feed.tell(feed::Tell::Next),
            Act::Mic => self.feed.tell(feed::Tell::Mic),
            Act::Mute(row) => {
                if let Some(name) = self.level(row) {
                    self.feed.tell(feed::Tell::Mute(name));
                }
            }
            Act::Volume(row) => {
                self.slide = Some((row, rect));
                unsafe { SetCapture(self.hwnd) };
                self.slide(x);
            }
            Act::Todo(index) => {
                let path = self.folder.join(canvas::TODO);
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let _ = std::fs::write(&path, canvas::toggle_todo(&text, index));
                }
            }
            Act::OpenTodo => edit_file(&self.folder, canvas::TODO),
            Act::OpenNotes => edit_file(&self.folder, canvas::NOTES),
            Act::OpenCountdown => edit_file(&self.folder, canvas::COUNTDOWN),
            Act::Pomodoro => self.pomodoro.toggle(seconds()),
            Act::PomodoroReset => self.pomodoro.reset(),
            Act::Stopwatch => self.stopwatch.toggle(seconds()),
            Act::StopwatchReset => self.stopwatch.reset(),
            Act::Launch(index) => {
                let Some(app) = self.data.apps.get(index) else { return After::Nothing };
                return match app.path.strip_prefix("winapril:") {
                    Some("explorer") => After::Host(Cmd::OpenExplorer),
                    Some("capture") => After::Host(Cmd::Capture(false)),
                    Some("downloads") => After::Host(Cmd::OpenDownloads),
                    Some(_) => After::Host(Cmd::OpenPanel),
                    None => After::Start(app.path.clone()),
                };
            }
            Act::Downloads => return After::Host(Cmd::OpenDownloads),
            Act::Clip(row) => return self.clips.get(row).map_or(After::Nothing, |&id| After::Copy(id)),
            Act::PickPhotos => return After::PickPhotos,
            Act::NextPhoto => self.photos.next(seconds()),
            Act::WallpaperPause => return After::Host(Cmd::Pause(Target::Windows)),
            Act::Screenshot => return After::Host(Cmd::Capture(false)),
            Act::OpenRecycle => return After::Start("shell:RecycleBinFolder".into()),
            Act::EmptyRecycle => system::empty_recycle(),
            Act::FpsReset => self.fps.reset(),
            Act::FpsAllow => return After::AllowFps,
            Act::Custom(id) => return self.custom(id),
        }
        // music and volume are shown once the media thread has done it: this still paints the old state
        self.files();
        self.read();
        self.paint();
        After::Nothing
    }

    fn release(&mut self) {
        self.slide = None;
    }
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let point = || (i32::from(lp as i16), i32::from((lp >> 16) as i16));
    unsafe {
        match message {
            WM_TIMER if wp == WAVES => {
                with(|b| {
                    b.feed.tell(feed::Tell::Peak);
                    b.data.wave = b.feed.wave();
                    b.paint();
                });
            }
            WM_TIMER => tick(),
            FED => redraw(),
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_WINDOWPOSCHANGING => {
                let place = &mut *(lp as *mut WINDOWPOS);
                if place.flags & SWP_NOZORDER == 0 {
                    let after = behind();
                    if after == hwnd {
                        place.flags |= SWP_NOZORDER;
                    } else {
                        place.hwndInsertAfter = after;
                    }
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                if let Some(after) = with(|b| b.press(x, y)) {
                    run(after);
                }
            }
            WM_MOUSEMOVE => {
                let (x, _) = point();
                with(|b| b.slide(x));
            }
            WM_LBUTTONUP => {
                with(Board::release);
                ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                with(Board::release);
            }
            WM_SETCURSOR => {
                let mut at: POINT = std::mem::zeroed();
                GetCursorPos(&mut at);
                ScreenToClient(hwnd, &mut at);
                let hand = with(|b| b.drawn.act(at.x, at.y).is_some()) == Some(true);
                SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
                return 1;
            }
            // Alt+F4 and another program asking to close it are refused.
            WM_CLOSE => {}
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
        0
    }
}

/// The board as the Canvas page shows it. The displays are filled in by the caller.
pub fn status() -> canvas::Status {
    with(|b| canvas::Status {
        running: true,
        hidden: b.hidden,
        layout: b.editor.layout.clone(),
        selected: b.editor.selected,
        can_undo: b.editor.can_undo(),
        can_redo: b.editor.can_redo(),
        shelf: b.editor.shelf,
        fps: b.data.fps.state,
        ..Default::default()
    })
    .unwrap_or_default()
}

/// The Canvas page opens or closes. Closing it drops what was being dragged there.
pub fn watch(open: bool) {
    if WATCHED.replace(open) == open {
        return;
    }
    with(|b| {
        if open {
            // nothing was read while the display was covered
            b.system.restart();
            b.read();
            b.files();
            b.second();
        } else {
            release_in(b);
            (b.shown, b.editor.selected) = (None, None);
        }
        b.waves();
    });
}

/// The board of the Canvas page, `width` by `height`: tiles to move, nothing in it acts.
pub fn preview(width: i32, height: i32) -> Option<Picture> {
    with(|b| {
        let stage = Stage::new(width, height);
        let picture = view::picture(&b.editor, &b.data, &stage, b.lang, true);
        b.shown = Some((picture.clone(), stage));
        picture
    })
}

/// What the mouse at this point of the preview would do: `Some(true)` resize, `Some(false)` move.
pub fn grab(x: i32, y: i32) -> Option<bool> {
    with(|b| b.shown.as_ref().and_then(|(picture, _)| picture.grab(x, y, b.editor.selected)).map(|g| g.1)).flatten()
}

/// The mouse button goes down on the preview: the tile there is selected and held.
pub fn hold(x: i32, y: i32) {
    with(|b| {
        let Some((picture, stage)) = &b.shown else { return };
        match picture.grab(x, y, b.editor.selected) {
            Some((index, resize)) => {
                let at = stage.design(x, y);
                b.editor.begin(index, resize, at);
            }
            None => b.editor.select(None),
        }
        b.paint();
    });
}

pub fn drag(x: i32, y: i32) {
    with(|b| {
        let Some((_, stage)) = &b.shown else { return };
        if b.editor.dragging() {
            let at = stage.design(x, y);
            b.editor.drag(at);
            b.paint();
        }
    });
}

fn release_in(b: &mut Board) {
    if b.editor.dragging() {
        if b.editor.end() {
            b.save();
        }
        b.paint();
    }
}

/// The mouse button is let go: what was dragged stays where it is.
pub fn drop_tile() {
    with(release_in);
}

/// A shortcut to a web address, or words to show, typed on the Canvas page.
pub fn create(make: Make, typed: &str) {
    let typed = typed.trim();
    let made = match make {
        Make::Site => {
            let address = if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") };
            let lower = address.to_ascii_lowercase();
            let host = address.split("://").nth(1).unwrap_or_default().split(['/', '?', '#']).next().unwrap_or_default();
            let web = lower.starts_with("https://") || lower.starts_with("http://");
            if !web || host.is_empty() || address.contains(char::is_whitespace) {
                return;
            }
            (CustomKind::Shortcut, host.trim_start_matches("www.").to_string(), address)
        }
        Make::Text if !typed.is_empty() => (CustomKind::Text, typed.split_whitespace().take(4).collect::<Vec<_>>().join(" "), typed.to_string()),
        _ => return,
    };
    add_custom(made.0, &made.1, &made.2);
}

fn add_custom(kind: CustomKind, name: &str, value: &str) {
    with(|b| {
        if b.editor.create(kind, name, value).is_some() {
            b.save();
            b.files();
        }
    });
    redraw();
}

/// The widget of the user's that is selected, and its name.
pub fn selected_custom() -> Option<(u32, String)> {
    with(|b| {
        let item = b.editor.item().filter(|i| i.widget == Widget::Custom)?;
        b.editor.layout.definition(item.custom).map(|c| (c.id, c.name.clone()))
    })
    .flatten()
}

pub fn rename(id: u32, name: &str) {
    with(|b| {
        b.editor.rename(id, name.trim());
        b.save();
    });
    redraw();
}

/// A file chosen for a widget of the user's.
fn choose_custom(owner: HWND, make: Make, lang: Lang) {
    let (kind, title, filter) = match make {
        Make::App => (CustomKind::Shortcut, lang.pick("Chọn ứng dụng để mở", "Choose an app to open"), "Apps|*.exe;*.lnk;*.url"),
        Make::Image => (CustomKind::Image, lang.pick("Chọn ảnh", "Choose a picture"), "Images|*.jpg;*.jpeg;*.png;*.bmp;*.gif"),
        Make::Number => (CustomKind::Number, lang.pick("Chọn tệp chứa số", "Choose the file with the number"), "Text|*.txt;*.json;*.csv;*.log"),
        // typed on the page
        Make::Site | Make::Text => return,
    };
    if let Some(path) = super::sys::pick_file(owner, title, filter) {
        let name = Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        add_custom(kind, &name, &path);
    }
}

/// A press on the Canvas page. `owner` is the window dialogs belong to.
pub fn action(owner: HWND, action: Action, value: u8, lang: Lang) {
    // dialogs run outside of the borrow: the window keeps working while one is open
    match action {
        Action::AddApp => {
            let title = lang.pick("Chọn ứng dụng cho Mở nhanh", "Choose an app for the launcher");
            if let Some(path) = super::sys::pick_file(owner, title, "Apps|*.exe;*.lnk;*.url;*.bat") {
                let name = Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                with(|b| {
                    if b.editor.layout.apps.len() < MAX_APPS {
                        b.editor.layout.apps.push(App { name, path });
                        b.save();
                    }
                });
                redraw();
            }
            return;
        }
        Action::Create(make) => return choose_custom(owner, make, lang),
        Action::AllowFps => return permission::ask(),
        // another program may run the message loop while it opens a file: outside of the borrow as well
        Action::OpenNotes | Action::OpenTodo => {
            let name = if action == Action::OpenNotes { canvas::NOTES } else { canvas::TODO };
            if let Some(folder) = with(|b| b.folder.clone()) {
                edit_file(&folder, name);
            }
            return;
        }
        _ => {}
    }
    let export = with(|b| {
        match action {
            // done above, by the host or by the panel
            Action::Monitor(_) | Action::AddApp | Action::Create(_) | Action::AllowFps | Action::Rename | Action::OpenNotes | Action::OpenTodo => {}
            Action::Scene(scene) => {
                b.editor.scene(scene);
                b.auto.manual(scene);
            }
            Action::Undo => {
                b.editor.undo();
            }
            Action::Redo => {
                b.editor.redo();
            }
            Action::Reset => {
                b.editor.reset();
            }
            Action::Export => return serde_json::to_string_pretty(&b.editor.layout).ok(),
            Action::Tidy => {
                b.editor.tidy();
            }
            Action::Theme(theme) => {
                b.editor.theme(theme);
            }
            Action::Auto => b.editor.layout.auto = !b.editor.layout.auto,
            Action::Shelf(shelf) => b.editor.shelf = shelf,
            Action::Add(widget) => {
                b.editor.add(widget);
            }
            Action::AddCustom(id) => {
                b.editor.add_custom(id);
            }
            Action::DeleteCustom(id) => {
                b.editor.delete_custom(id);
            }
            Action::Size(choice) => {
                b.editor.size(usize::from(choice));
            }
            Action::Background => {
                b.editor.background(value);
            }
            Action::Color(color) => {
                b.editor.color(color);
            }
            Action::Delete => {
                b.editor.delete();
            }
            Action::RemoveApp(index) => {
                if usize::from(index) < b.editor.layout.apps.len() {
                    b.editor.layout.apps.remove(usize::from(index));
                }
            }
            Action::Nudge(dx, dy) => {
                b.editor.nudge(dx, dy);
            }
        }
        b.save();
        b.files();
        None
    });
    if let Some(Some(text)) = export
        && let Some(folder) = winapril::downloads::default_destination()
        && std::fs::create_dir_all(&folder).is_ok()
        && std::fs::write(folder.join("canvas-layout.json"), text).is_ok()
    {
        let _ = std::process::Command::new("explorer.exe").arg(folder).spawn();
    }
    redraw();
}
