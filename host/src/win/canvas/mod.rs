//! The Canvas window: a layered window over the desktop of a display that is not primary. It is never
//! topmost and never takes the focus, and it stays just above the desktop, under every other window.
//! While a window is maximized or full screen on that display it is hidden and does nothing but look.

mod draw;
mod feed;

use windows_sys::core::BOOL;
use super::{Cmd, command, open_panel, sys::wide};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use winapril::{
    canvas::{
        self, Action, App, Area, Editor, Layout, MAX_APPS, Pomodoro, Stage,
        view::{self, Act, Data, Picture},
    },
    displays::Monitor,
    text::Lang,
    ui::{Page, Rect},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilCanvas";
const TICK: u32 = 500;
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
}

struct Board {
    hwnd: HWND,
    editor: Editor,
    monitor: Monitor,
    /// The work area of the display, which the window covers.
    work: RECT,
    lang: Lang,
    folder: PathBuf,
    surface: Option<draw::Surface>,
    drawn: Picture,
    data: Data,
    feed: feed::Feed,
    pomodoro: Pomodoro,
    hidden: bool,
    ticks: u32,
    /// Idle, kernel and user time at the last reading.
    cpu: (u64, u64, u64),
    /// A mixer row being dragged, and its track.
    volume: Option<(usize, Rect)>,
}

thread_local! {
    static BOARD: RefCell<Option<Board>> = const { RefCell::new(None) };
    /// The area of the display, for placing the window; reading it must not need the board.
    static DISPLAY: Cell<Area> = const { Cell::new(Area { left: 0, top: 0, right: 0, bottom: 0 }) };
    /// Which part of the layer list the control panel shows.
    static LAYER_PAGE: Cell<usize> = const { Cell::new(0) };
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
        let moved = b.monitor != monitor || !same(b.work, work);
        (b.monitor, b.work) = (monitor, work);
        if moved {
            b.surface = None; // painting again also moves the window
        }
        let news = b.data.batteries != config.batteries;
        b.data.batteries = config.batteries;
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
        lang: config.lang,
        folder: config.folder.clone(),
        surface: None,
        drawn: Picture::default(),
        data: Data { batteries: config.batteries.clone(), ..Data::default() },
        feed,
        pomodoro: Pomodoro::default(),
        // shown by the first look at the other windows
        hidden: true,
        ticks: 0,
        cpu: (0, 0, 0),
        volume: None,
    };
    board.feed.tell(feed::Tell::Read);
    BOARD.with(|b| *b.borrow_mut() = Some(board));
    unsafe { SetTimer(hwnd, 1, TICK, None) };
    tick();
}

impl Board {
    fn stage(&self) -> Stage {
        Stage::new(self.work.right - self.work.left, self.work.bottom - self.work.top)
    }

    /// Fresh data. `slow` also reads what changes seldom.
    fn read(&mut self, slow: bool) {
        unsafe {
            let mut now: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut now);
            let d = &mut self.data;
            (d.hour, d.minute, d.weekday) = (now.wHour as u8, now.wMinute as u8, now.wDayOfWeek as u8);
            (d.day, d.month, d.year) = (now.wDay as u8, now.wMonth as u8, now.wYear);
            d.apps = App::launcher(&self.editor.layout.apps, self.lang);
            d.timer(&self.pomodoro, seconds());
        }
        let sound = self.feed.sound();
        (self.data.media, self.data.mic_muted) = (sound.media, sound.mic_muted);
        // a bar being dragged is ahead of the last reading
        if self.volume.is_none() {
            self.data.levels = sound.levels;
        }
        let downloads = winapril::downloads::view();
        let percent = (downloads.bytes.saturating_mul(100) / downloads.total.max(1)).min(100) as u8;
        use winapril::downloads::Status;
        let mut jobs: Vec<_> = downloads.queue.jobs.iter().filter(|j| matches!(j.status, Status::Running | Status::Queued)).collect();
        jobs.sort_by_key(|j| j.status != Status::Running);
        self.data.downloads =
            jobs.iter().map(|j| (j.name.clone(), if j.status == Status::Running { percent } else { 0 })).collect();
        self.data.speed = downloads.speed;
        if slow {
            self.system();
            self.files();
        }
    }

    fn system(&mut self) {
        unsafe {
            let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let value = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
                let now = (value(idle), value(kernel), value(user));
                // kernel time includes idle time
                let all = (now.1 + now.2).saturating_sub(self.cpu.1 + self.cpu.2);
                let idle = now.0.saturating_sub(self.cpu.0);
                if self.cpu != (0, 0, 0) && all > 0 {
                    self.data.cpu = Some((all.saturating_sub(idle) * 100 / all) as u8);
                }
                self.cpu = now;
            }
            let mut memory: MEMORYSTATUSEX = std::mem::zeroed();
            memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            self.data.ram = (GlobalMemoryStatusEx(&mut memory) != 0)
                .then(|| (memory.ullTotalPhys - memory.ullAvailPhys, memory.ullTotalPhys));
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            let (mut free, mut all) = (0u64, 0u64);
            let read = GetDiskFreeSpaceExW(wide(format!("{drive}\\")).as_ptr(), &mut free, &mut all, null_mut());
            self.data.disk = (read != 0).then(|| (all.saturating_sub(free), all));
        }
    }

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
    }

    /// Paints if anything on the window differs from what is there.
    fn paint(&mut self) {
        if self.hidden {
            return;
        }
        let stage = self.stage();
        let picture = view::picture(&self.editor, &self.data, &stage, self.lang);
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

fn seconds() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

fn redraw() {
    with(|b| {
        if !b.hidden {
            b.read(false);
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
            b.volume = None;
            if covered {
                // nothing is kept for drawing while hidden
                if b.editor.end() {
                    b.save();
                }
                (b.surface, b.drawn) = (None, Picture::default());
            } else {
                b.cpu = (0, 0, 0);
                b.ticks = 0;
                b.read(true);
                b.paint();
            }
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
        return;
    }
    if misplaced(hwnd) {
        unsafe { raise(hwnd, 0) };
    }
    with(|b| {
        b.ticks += 1;
        if b.ticks % 2 == 0 {
            b.feed.tell(feed::Tell::Read);
        }
        b.read(b.ticks % 4 == 0);
        b.paint();
    });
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
    /// The Canvas page of the control panel.
    Panel,
    Start(String),
}

fn open_path(path: &str) {
    let (verb, path) = (wide("open"), wide(path));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// Opens one of the two text files in Notepad, creating it empty the first time.
fn edit_file(folder: &Path, name: &str) {
    let path = folder.join(name);
    let _ = std::fs::OpenOptions::new().append(true).create(true).open(&path);
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

fn run(after: After) {
    match after {
        After::Nothing => {}
        After::Host(cmd) => command(cmd, None),
        After::Panel => open_panel(Some(Page::Canvas)),
        After::Start(path) => open_path(&path),
    }
}

impl Board {
    fn level(&self, row: usize) -> Option<Option<String>> {
        let level = self.data.levels.get(row)?;
        Some((row > 0).then(|| level.name.clone()))
    }

    fn slide(&mut self, x: i32) {
        let Some((row, track)) = self.volume else { return };
        let percent = ((x - track.x) * 100 / track.w.max(1)).clamp(0, 100) as u8;
        let Some(name) = self.level(row) else { return };
        let Some(level) = self.data.levels.get_mut(row) else { return };
        if level.volume != percent || level.muted {
            (level.volume, level.muted) = (percent, false);
            self.feed.tell(feed::Tell::Volume(name, percent));
            self.paint();
        }
    }

    fn press(&mut self, x: i32, y: i32) -> After {
        let stage = self.stage();
        let hit = self.drawn.act(x, y);
        if !self.editor.layout.locked {
            // while editing only the row of buttons acts, everything else is moved
            match hit.map(|h| h.1) {
                Some(Act::Scene(scene)) => self.editor.scene(scene),
                Some(Act::Lock) => self.editor.lock(true),
                Some(Act::Undo) => self.editor.undo(),
                Some(Act::Redo) => self.editor.redo(),
                Some(Act::Panel) => return After::Panel,
                _ => {
                    match self.drawn.grab(x, y, self.editor.selected) {
                        Some((index, resize)) => {
                            self.editor.begin(index, resize, stage.design(x, y), &stage);
                            unsafe { SetCapture(self.hwnd) };
                        }
                        None => self.editor.select(None),
                    }
                    self.paint();
                    return After::Nothing;
                }
            }
            self.save();
            self.paint();
            return After::Nothing;
        }
        let Some((rect, act)) = hit else { return After::Nothing };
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
                self.volume = Some((row, rect));
                unsafe { SetCapture(self.hwnd) };
                self.slide(x);
            }
            Act::Todo(index) => {
                let path = self.folder.join(canvas::TODO);
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let _ = std::fs::write(&path, canvas::toggle_todo(&text, index));
                }
                self.files();
            }
            Act::OpenTodo => edit_file(&self.folder, canvas::TODO),
            Act::OpenNotes => edit_file(&self.folder, canvas::NOTES),
            Act::Pomodoro => self.pomodoro.toggle(seconds()),
            Act::PomodoroReset => self.pomodoro.reset(),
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
            Act::Scene(scene) => {
                self.editor.scene(scene);
                self.save();
            }
            Act::Lock => {
                self.editor.lock(false);
                self.save();
            }
            Act::Undo | Act::Redo | Act::Panel => {}
        }
        // Music and volume are shown when the media thread has done it; reading now would show the old state.
        if matches!(act, Act::Todo(_) | Act::Pomodoro | Act::PomodoroReset | Act::Scene(_) | Act::Lock) {
            self.read(false);
            self.paint();
        }
        After::Nothing
    }

    fn release(&mut self) {
        self.volume = None;
        if self.editor.dragging() {
            if self.editor.end() {
                self.save();
            }
            self.paint();
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let point = || (i32::from(lp as i16), i32::from((lp >> 16) as i16));
    unsafe {
        match message {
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
                let (x, y) = point();
                with(|b| {
                    if b.volume.is_some() {
                        b.slide(x);
                    } else if b.editor.dragging() {
                        let stage = b.stage();
                        b.editor.drag(stage.design(x, y), &stage);
                        b.paint();
                    }
                });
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
                let cursor = with(|b| {
                    if b.editor.layout.locked {
                        return if b.drawn.act(at.x, at.y).is_some() { IDC_HAND } else { IDC_ARROW };
                    }
                    match b.drawn.grab(at.x, at.y, b.editor.selected) {
                        Some((_, true)) => IDC_SIZENWSE,
                        Some(_) => IDC_SIZEALL,
                        None if b.drawn.act(at.x, at.y).is_some() => IDC_HAND,
                        None => IDC_ARROW,
                    }
                });
                SetCursor(LoadCursorW(null_mut(), cursor.unwrap_or(IDC_ARROW)));
                return 1;
            }
            // Alt+F4 never reaches a window without focus; another program asking to close it is refused.
            WM_CLOSE => {}
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
        0
    }
}

/// The board as the Canvas page shows it. The displays are filled in by the caller.
pub fn status() -> canvas::Status {
    let page = LAYER_PAGE.get();
    with(|b| canvas::Status {
        running: true,
        hidden: b.hidden,
        layout: b.editor.layout.clone(),
        selected: b.editor.selected,
        can_undo: b.editor.can_undo(),
        can_redo: b.editor.can_redo(),
        page: page.min(b.editor.layout.items().len().saturating_sub(1) / canvas::LAYERS),
        ..Default::default()
    })
    .unwrap_or_default()
}

/// A press on the Canvas page. `owner` is the window dialogs belong to.
pub fn action(owner: HWND, action: Action, value: u8, lang: Lang) {
    // dialogs run outside of the borrow: the window keeps working while one is open
    if action == Action::AddApp {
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
    // another program may run the message loop while it opens a file: outside of the borrow as well
    if let Action::OpenNotes | Action::OpenTodo = action {
        let name = if action == Action::OpenNotes { canvas::NOTES } else { canvas::TODO };
        if let Some(folder) = with(|b| b.folder.clone()) {
            edit_file(&folder, name);
        }
        return;
    }
    let export = with(|b| {
        let items = b.editor.layout.items().len();
        match action {
            Action::Monitor(_) | Action::AddApp | Action::OpenNotes | Action::OpenTodo => {}
            Action::Scene(scene) => b.editor.scene(scene),
            Action::Lock => b.editor.lock(!b.editor.layout.locked),
            Action::Undo => b.editor.undo(),
            Action::Redo => b.editor.redo(),
            Action::Reset => b.editor.reset(),
            Action::Export => return serde_json::to_string_pretty(&b.editor.layout).ok(),
            Action::Add(widget) => b.editor.add(widget),
            Action::Select(index) => b.editor.select(Some(usize::from(index))),
            Action::ShowHide(index) => b.editor.show_hide(usize::from(index)),
            Action::Size => b.editor.size(value.saturating_add(50)),
            Action::Background => b.editor.background(value),
            Action::Corner => b.editor.corner(value),
            Action::Color(color) => b.editor.color(color),
            Action::Front => b.editor.order(true),
            Action::Back => b.editor.order(false),
            Action::Delete => b.editor.delete(),
            Action::Layers(step) => {
                let page = LAYER_PAGE.get() as isize + isize::from(step);
                LAYER_PAGE.set(page.clamp(0, (items.saturating_sub(1) / canvas::LAYERS) as isize) as usize);
            }
            Action::RemoveApp(index) => {
                if usize::from(index) < b.editor.layout.apps.len() {
                    b.editor.layout.apps.remove(usize::from(index));
                }
            }
            Action::Nudge(dx, dy) => {
                let stage = b.stage();
                b.editor.nudge(f32::from(dx) * 8.0, f32::from(dy) * 8.0, &stage);
            }
        }
        b.save();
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
