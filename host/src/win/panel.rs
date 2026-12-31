//! The two WinApril windows, the control panel and the tray popup: mouse, keyboard, and the video previews.
//! What they show comes from `ui`; what a click does is `super::command`.

use super::{paint, sys, video::Player};
use winapril::{
    hotkey,
    settings::Background,
    theme::Colors,
    ui::{self, Cmd, Item, Kind, Page, Rect, Target, View},
};
use std::{cell::RefCell, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilPanel";
const FADE: usize = 2;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// What the host tells the windows to show.
#[derive(Clone)]
pub struct State {
    pub view: View,
    pub colors: Colors,
    /// The picture of the current Windows wallpaper.
    pub wallpaper: String,
    pub mpv: PathBuf,
}

struct Window {
    hwnd: HWND,
    tray: bool,
    page: Page,
    items: Vec<Item>,
    height: i32,
    scale: f32,
    hover: Option<usize>,
    focus: Option<usize>,
    editing: Option<(usize, hotkey::Recorder)>,
    /// A slider being dragged, and its value so far.
    drag: Option<(Cmd, Rect, u8, u8)>,
    opacity: u8,
    drawn: String,
    videos: [Option<Player>; 2],
    state: State,
}

thread_local! {
    static PANEL: RefCell<Option<Window>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<Window>> = const { RefCell::new(None) };
}

type Slot = std::thread::LocalKey<RefCell<Option<Window>>>;

/// Runs `f` on the window behind `hwnd`, unless it is busy further up the stack.
fn on<T>(hwnd: HWND, f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    for slot in [&PANEL, &TRAY] {
        let found = slot.with(|s| s.try_borrow().ok().is_some_and(|w| w.as_ref().is_some_and(|w| w.hwnd == hwnd)));
        if found {
            return slot.with(|s| s.try_borrow_mut().ok().and_then(|mut w| w.as_mut().map(f)));
        }
    }
    None
}

fn handle(slot: &'static Slot) -> HWND {
    slot.with(|s| s.try_borrow().ok().and_then(|w| w.as_ref().map(|w| w.hwnd))).unwrap_or(null_mut())
}

/// The panel's window, null while closed: the owner for file dialogs.
pub fn owner() -> HWND {
    handle(&PANEL)
}

/// A new shortcut is being pressed.
pub fn recording() -> bool {
    PANEL.with(|s| s.try_borrow().ok().is_some_and(|w| w.as_ref().is_some_and(|w| w.editing.is_some())))
}

/// A new shortcut is being pressed or a slider held: the host leaves colours and keys alone.
pub fn busy() -> bool {
    PANEL.with(|s| s.try_borrow().ok().is_some_and(|w| w.as_ref().is_some_and(|w| w.editing.is_some() || w.drag.is_some())))
}

pub fn any_open() -> bool {
    !handle(&PANEL).is_null() || !handle(&TRAY).is_null()
}

pub fn register_class(instance: windows_sys::Win32::Foundation::HINSTANCE) {
    let class = sys::wide(CLASS);
    paint::start();
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, hIcon: sys::app_icon(SM_CXICON), lpszClassName: class.as_ptr(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..std::mem::zeroed() });
    }
}

/// Opens (or brings forward) the control panel on `page`.
pub fn open(state: State, page: Option<Page>) {
    let existing = handle(&PANEL);
    if existing.is_null() {
        create(&PANEL, state, false, page.unwrap_or_default());
    } else {
        unsafe {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
        }
        if let Some(page) = page {
            on(existing, |w| {if w.page==Page::Library && page!=Page::Library{super::library::leave()} w.page = page});
        }
        update(&state);
    }
}

pub fn open_tray(state: State) {
    close_tray();
    create(&TRAY, state, true, Page::Overview);
}

pub fn close_tray() {
    let tray = handle(&TRAY);
    if !tray.is_null() {
        unsafe { DestroyWindow(tray) };
    }
}

/// Redraws whatever changed.
pub fn update(state: &State) {
    for slot in [&PANEL, &TRAY] {
        let hwnd = handle(slot);
        if !hwnd.is_null() {
            on(hwnd, |w| {
                let previous=std::mem::take(&mut w.state.view.library);
                w.state = state.clone();
                if w.page==Page::Library {w.state.view.library=previous;}
                w.refresh();
            });
        }
    }
}

fn create(slot: &'static Slot, state: State, tray: bool, page: Page) {
    let class = sys::wide(CLASS);
    let title = sys::wide("WinApril");
    unsafe {
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut monitor);
        let work = monitor.rcWork;
        let extra = WS_EX_LAYERED | if tray { WS_EX_TOOLWINDOW | WS_EX_TOPMOST } else { WS_EX_APPWINDOW };
        // created on the pointer's monitor first, so the DPI is that monitor's
        let hwnd = CreateWindowExW(extra, class.as_ptr(), title.as_ptr(), WS_POPUP | WS_MINIMIZEBOX, work.left, work.top, 1, 1, null_mut(), null_mut(), null_mut(), std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        let (width, height) = if tray { (ui::TRAY_WIDTH, ui::tray_items(&state.view).1) } else { (ui::WIDTH, ui::HEIGHT) };
        let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let fit = ((work.right - work.left) as f32 / width as f32).min((work.bottom - work.top) as f32 / height as f32);
        let scale = dpi.min(fit);
        let (w, h) = ((width as f32 * scale) as i32, (height as f32 * scale) as i32);
        let (x, y) = if tray {
            ((cursor.x - w / 2).clamp(work.left, work.right - w), (cursor.y - h).clamp(work.top, work.bottom - h))
        } else {
            ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2)
        };
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let mut animate = 0i32;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0);
        let opacity = if animate != 0 && state.colors.effects { 40 } else { 255 };
        slot.set(Some(Window { hwnd, tray, page, items: Vec::new(), height, scale, hover: None, focus: None, editing: None, drag: None, opacity, drawn: String::new(), videos: [None, None], state }));
        on(hwnd, Window::refresh);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        on(hwnd, Window::place_videos);
        if opacity < 255 {
            SetTimer(hwnd, FADE, 15, None);
        }
    }
}

impl Window {
    fn width(&self) -> i32 {
        if self.tray { ui::TRAY_WIDTH } else { ui::WIDTH }
    }

    fn refresh(&mut self) {
        let mut view = self.state.view.clone();
        view.editing_key = self.editing.map(|(index, _)| index);
        if let Some((cmd, _, value, _)) = self.drag {
            match cmd {
                Cmd::Volume => view.settings.volume = value,
                Cmd::Thickness => view.settings.pen_thickness = value.max(1),
                _ => view.settings.transparency = value,
            }
        }
        if self.page==Page::Library {
            view.library=super::library::view(&view.settings);
            if self.state.view.library.preview!=view.library.preview {paint::clear_previews();}
            self.state.view.library=view.library.clone();
        }
        self.items = if self.tray { ui::tray_items(&view).0 } else { ui::page_items(&view, self.page) };
        let s = &view.settings;
        let picture = |b: &Background| match b {
            Background::Image(p) => Some(p.clone()),
            _ => None,
        };
        let windows = if self.page==Page::Library {picture(&view.library.preview)} else {match &s.windows_background {
            Background::Keep => Some(self.state.wallpaper.clone()).filter(|p| !p.is_empty()),
            b => picture(b),
        }};
        let previews = [picture(&s.winapril_background), windows];
        let drawn = format!("{:?}{:?}{:?}{:?}{:?}", self.items, self.state.colors, self.hover, self.focus, previews);
        if drawn != self.drawn {
            self.drawn = drawn;
            let scene = paint::Scene {
                items: &self.items,
                colors: self.state.colors,
                size: (self.width(), self.height),
                popup: self.tray,
                hover: self.hover,
                focus: self.focus,
                backdrop: picture(&s.winapril_background),
                previews,
            };
            self.present(&scene);
        }
        self.sync_videos();
    }

    fn present(&self, scene: &paint::Scene) {
        let (w, h) = ((self.width() as f32 * self.scale) as i32, (self.height as f32 * self.scale) as i32);
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bitmap.is_null() {
                let old = SelectObject(dc, bitmap);
                paint::draw(scene, bits.cast(), (w, h), self.scale);
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: self.opacity, AlphaFormat: AC_SRC_ALPHA as u8 };
                let (size, origin) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                UpdateLayeredWindow(self.hwnd, screen, std::ptr::null(), &size, dc, &origin, 0, &blend, ULW_ALPHA);
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
    }

    /// One player per shown preview of a live background; effects off or paused stops its motion.
    fn sync_videos(&mut self) {
        let s = &self.state.view.settings;
        let mut changed = false;
        // minimised: nothing is decoded
        let minimised = unsafe { IsIconic(self.hwnd) } != 0;
        for (slot, target) in [Target::WinApril, Target::Windows].into_iter().enumerate() {
            let shown = !minimised && self.items.iter().any(|i| i.kind == Kind::Preview { target });
            let (background, paused) = match target {
                Target::WinApril => (&s.winapril_background, s.winapril_paused),
                Target::Windows if self.page==Page::Library => {
                    let power=super::theme::power();
                    (&self.state.view.library.preview,(s.pause_battery&&power.on_battery)||(s.pause_saver&&power.saver)||self.state.view.library.missing)
                }
                Target::Windows => (&s.windows_background, s.paused),
            };
            let want = match background {
                Background::Live(path) if shown && !(self.page==Page::Library && (paused || !self.state.colors.effects)) => Some(path),
                _ => None,
            };
            if self.videos[slot].as_ref().map(|p| &p.path) != want {
                self.videos[slot] = want.and_then(|path| Player::new(&self.state.mpv, self.hwnd, path));
                changed = true;
            }
            if let Some(player) = &mut self.videos[slot] {
                player.pause(paused || !self.state.colors.effects);
            }
        }
        if changed {
            self.place_videos();
        }
    }

    fn place_videos(&mut self) {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 || IsIconic(self.hwnd) != 0 {
                return;
            }
            let mut at = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut at);
            let px = |v: i32| (v as f32 * self.scale) as i32;
            for (slot, target) in [Target::WinApril, Target::Windows].into_iter().enumerate() {
                let item = self.items.iter().find(|i| i.kind == Kind::Preview { target });
                if let (Some(player), Some(item)) = (&self.videos[slot], item) {
                    let r = item.rect;
                    player.place(at.left + px(r.x), at.top + px(r.y), px(r.w), px(r.h), px(17));
                }
            }
        }
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().position(|i| i.cmd.is_some() && i.rect.contains(x, y))
    }

    fn slide(&mut self, x: i32) {
        if let Some((_, r, value, max)) = &mut self.drag {
            *value = (((x - r.x - 16) as f32 / (r.w - 32) as f32).clamp(0.0, 1.0) * *max as f32).round() as u8;
        }
    }

    /// Keys that only move within the window. Returns a command to run.
    fn key(&mut self, vk: u16) -> Option<(Cmd, Option<u8>)> {
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let targets: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].cmd.is_some()).collect();
        let now = self.focus.and_then(|f| targets.iter().position(|&i| i == f));
        match vk {
            VK_ESCAPE => return Some((Cmd::Close, None)),
            VK_TAB | VK_UP | VK_DOWN if !targets.is_empty() => {
                let back = vk == VK_UP || (vk == VK_TAB && shift);
                let next = match (now, back) {
                    (None, false) => 0,
                    (None, true) => targets.len() - 1,
                    (Some(i), false) => (i + 1) % targets.len(),
                    (Some(i), true) => (i + targets.len() - 1) % targets.len(),
                };
                self.focus = Some(targets[next]);
                self.refresh();
            }
            VK_LEFT | VK_RIGHT | VK_RETURN | VK_SPACE => {
                let item = self.items.get(self.focus?)?;
                let cmd = item.cmd?;
                if let Kind::Slider { value, max } = item.kind {
                    let step: i32 = match vk {
                        VK_LEFT if max <= 50 => -1,
                        VK_RIGHT if max <= 50 => 1,
                        VK_LEFT => -5,
                        VK_RIGHT => 5,
                        _ => return None,
                    };
                    return Some((cmd, Some((value as i32 + step).clamp(0, max as i32) as u8)));
                }
                if vk == VK_RETURN || vk == VK_SPACE {
                    return Some((cmd, None));
                }
            }
            _ => {}
        }
        None
    }
}

/// Modifiers down as of the message being handled.
fn held() -> u32 {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k as i32) } < 0;
    let mut mods = 0;
    for (on, bit) in [(down(VK_CONTROL), MOD_CONTROL), (down(VK_MENU), MOD_ALT), (down(VK_SHIFT), MOD_SHIFT), (down(VK_LWIN) || down(VK_RWIN), MOD_WIN)] {
        if on {
            mods |= bit;
        }
    }
    mods
}

/// The key just pressed, with the modifiers held.
fn pressed(vk: u16, lp: LPARAM) -> hotkey::Key {
    let mods = held();
    // an input method can hide the key: the scan code still names it
    let vk = match vk {
        VK_PROCESSKEY => unsafe { MapVirtualKeyW((lp >> 16) as u32 & 0xFF, MAPVK_VSC_TO_VK) },
        vk => vk as u32,
    };
    hotkey::Key { mods, vk }
}

/// Ends a recording without a new key and gives the global shortcuts back.
fn stop_recording(hwnd: HWND) {
    if on(hwnd, |w| w.editing.take()).flatten().is_some() {
        super::hotkeys(true);
        super::refresh();
    }
}

/// Handles what stays inside the window; other commands go to the host with the window released.
fn run(hwnd: HWND, cmd: Cmd, value: Option<u8>) {
    let tray = on(hwnd, |w| w.tray).unwrap_or(false);
    // any other action is a way out of a recording
    if !matches!(cmd, Cmd::EditKey(_)) {
        stop_recording(hwnd);
    }
    match cmd {
        Cmd::Go(page) => {
            on(hwnd, |w| {
                if w.page==Page::Library && page!=Page::Library{super::library::leave()}
                w.page = page;
                w.focus = None;
                w.hover = None;
                w.refresh();
            });
        }
        Cmd::Minimize => unsafe {
            ShowWindow(hwnd, SW_MINIMIZE);
        },
        Cmd::Close => close(hwnd),
        Cmd::EditKey(i) => {
            super::hotkeys(false);
            on(hwnd, |w| w.editing = Some((i, hotkey::Recorder::new(held()))));
            super::refresh();
        }
        other => {
            if tray {
                unsafe { DestroyWindow(hwnd) };
            }
            super::command(other, value);
        }
    }
}

/// The players stop while their windows still exist.
fn close(hwnd: HWND) {
    on(hwnd, |w| w.videos = [None, None]);
    unsafe { DestroyWindow(hwnd) };
}

fn point(lp: LPARAM, scale: f32) -> (i32, i32) {
    let (x, y) = (lp as u16 as i16, (lp >> 16) as u16 as i16);
    ((x as f32 / scale) as i32, (y as f32 / scale) as i32)
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_NCHITTEST => {
                let caption = on(hwnd, |w| {
                    let mut at = std::mem::zeroed();
                    GetWindowRect(hwnd, &mut at);
                    let (x, y) = point(lp, 1.0);
                    let (x, y) = (((x - at.left) as f32 / w.scale) as i32, ((y - at.top) as f32 / w.scale) as i32);
                    !w.tray && y < ui::HEADER && w.at(x, y).is_none()
                });
                return if caption == Some(true) { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT };
            }
            WM_MOUSEMOVE => {
                on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut leave);
                    w.slide(x);
                    w.hover = w.at(x, y);
                    w.refresh();
                });
                // the see-through amount shows while the slider moves
                if let Some(Some((Cmd::Transparency, _, value, _))) = on(hwnd, |w| w.drag) {
                    super::preview_transparency(value);
                }
            }
            WM_MOUSELEAVE => {
                on(hwnd, |w| {
                    w.hover = None;
                    w.refresh();
                });
            }
            WM_LBUTTONDOWN => {
                on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    w.focus = None;
                    if let Some(item) = w.at(x, y).map(|i| &w.items[i])
                        && let (Some(cmd), Kind::Slider { value, max }) = (item.cmd, item.kind)
                    {
                        w.drag = Some((cmd, item.rect, value, max));
                        SetCapture(hwnd);
                        w.slide(x);
                        w.refresh();
                    }
                });
            }
            WM_LBUTTONUP => {
                let done = on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    match w.drag.take() {
                        Some((cmd, _, value, _)) => Some((cmd, Some(value))),
                        None => w.at(x, y).and_then(|i| w.items[i].cmd).map(|c| (c, None)),
                    }
                });
                ReleaseCapture();
                if let Some(Some((cmd, value))) = done {
                    run(hwnd, cmd, value);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let vk = wp as u16;
                let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
                // Alt+F4 closes the window, also while recording
                let closing = message == WM_SYSKEYDOWN && vk == VK_F4;
                match on(hwnd, |w| w.editing) {
                    // Windows reports Print Screen only as a release; a press some setups also send is
                    // ignored, so one stroke is never read twice
                    Some(Some((index, mut recorder))) if !closing && down != (vk == VK_SNAPSHOT) => {
                        let press = recorder.press(pressed(vk, lp));
                        on(hwnd, |w| w.editing = Some((index, recorder)));
                        if press != hotkey::Press::Wait {
                            if super::record(index, press) {
                                on(hwnd, |w| w.editing = None);
                            }
                            super::refresh();
                        }
                    }
                    Some(None) if down => {
                        if let Some(Some((cmd, value))) = on(hwnd, |w| w.key(vk)) {
                            run(hwnd, cmd, value);
                        }
                    }
                    _ => {}
                }
                if message == WM_SYSKEYDOWN && vk == VK_F4 {
                    close(hwnd);
                }
            }
            // Alt+letter would beep or open the system menu during a recording
            WM_SYSCHAR if on(hwnd, |w| w.editing.is_some()) == Some(true) => {}
            WM_CLOSE => close(hwnd),
            WM_ACTIVATE if wp & 0xFFFF == 0 => {
                stop_recording(hwnd);
                if on(hwnd, |w| w.tray) == Some(true) {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                let mut monitor=MONITORINFO {cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
                if GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&mut monitor)!=0 {
                    let work=monitor.rcWork;
                    let width=work.right-work.left;
                    let height=work.bottom-work.top;
                    if let Some(Some((w,h)))=on(hwnd,|window|{
                        if window.tray || width<=0 || height<=0 {return None}
                        window.scale=(GetDpiForWindow(hwnd).max(96) as f32/96.0)
                            .min(width as f32/ui::WIDTH as f32).min(height as f32/ui::HEIGHT as f32);
                        window.drawn.clear();
                        Some(((ui::WIDTH as f32*window.scale) as i32,(ui::HEIGHT as f32*window.scale) as i32))
                    }){
                        SetWindowPos(hwnd,null_mut(),work.left+(width-w)/2,work.top+(height-h)/2,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
                        on(hwnd,Window::refresh);
                        on(hwnd,Window::place_videos);
                    }
                }
            }
            WM_MOVE | WM_SIZE => {
                on(hwnd, Window::place_videos);
                if message==WM_SIZE {on(hwnd,Window::sync_videos);}
            }
            WM_TIMER if wp == FADE => {
                on(hwnd, |w| {
                    w.opacity = w.opacity.saturating_add(36);
                    w.drawn.clear();
                    w.refresh();
                    if w.opacity == 255 {
                        KillTimer(hwnd, FADE);
                    }
                });
            }
            WM_DESTROY => {
                for slot in [&PANEL, &TRAY] {
                    if handle(slot) == hwnd {
                        let closed = slot.with(|s| s.try_borrow_mut().ok().and_then(|mut w| w.take()));
                        if closed.as_ref().is_some_and(|w|w.page==Page::Library){super::library::leave()}
                        if closed.is_some_and(|w| w.editing.is_some()) {
                            super::hotkeys(true);
                        }
                    }
                }
            }
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
        0
    }
}
