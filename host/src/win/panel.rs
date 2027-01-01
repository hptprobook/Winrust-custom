//! The two WinApril windows, the control panel and the tray popup: mouse, keyboard, and the video previews.
//! What they show comes from `ui`; what a click does is `super::command`.

use super::{paint, sys, video::Player};
use winapril::canvas::Action as CanvasAction;
use winapril::{
    hotkey,
    library::{self, Action},
    settings::Background,
    displays::Layout,
    theme::{Colors, Surface},
    ui::{self, wallpaper::{layer_name, layout_name}, Cmd, Item, Kind, Page, Popup, Rect, Target, View},
};
use std::{cell::RefCell, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
    Graphics::Gdi::*,
    UI::{Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP}, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilPanel";
const FADE: usize = 2;
/// A dragged transparency slider reaches the parts about 30 times a second.
const PREVIEW: usize = 3;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// What the host tells the windows to show.
#[derive(Clone)]
pub struct State {
    pub view: View,
    pub colors: Colors,
    /// Opacity of each display, by device name: the panel takes that of the one it is on.
    pub see_through: Vec<(String, u8)>,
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
    library_origin: Option<usize>,
    wheel: i32,
    scroll_track: Option<Rect>,
    editing: Option<(usize, hotkey::Recorder)>,
    /// A slider being dragged, and its value so far.
    drag: Option<(Cmd, Rect, u8, u8)>,
    preview_pending: bool,
    /// The wallpaper page shows its transparency part.
    glass: bool,
    /// A preview or library card pressed, and where: it may be dragged onto a display.
    carry: Option<(Cmd, i32, i32)>,
    opacity: u8,
    drawn: String,
    video: Option<Player>,
    popup: Popup,
    /// The wallpaper page: which background it edits and the library file marked.
    layer: Target,
    pick: Option<(usize, String)>,
    /// The click that only closed a popup.
    swallow: bool,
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

fn shows_library(page: Page) -> bool {
    matches!(page, Page::Library | Page::Wallpaper)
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
            on(existing, |w| w.go(page));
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
                if shows_library(w.page) {w.state.view.library=previous;}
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
        slot.set(Some(Window { hwnd, tray, page, items: Vec::new(), height, scale, hover: None, focus: None, library_origin: None, wheel: 0, scroll_track: None, editing: None, drag: None, preview_pending: false, glass: false, carry: None, opacity, drawn: String::new(), video: None, popup: Popup::None, layer: Target::Windows, pick: None, swallow: false, state }));
        on(hwnd, Window::refresh);
        if !tray {
            DragAcceptFiles(hwnd, 1);
        }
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

    fn go(&mut self, page: Page) {
        if self.page == Page::Library && page != Page::Library {
            super::library::close();
        }
        if shows_library(self.page) && !shows_library(page) {
            super::library::leave();
        }
        if page != self.page {
            (self.focus, self.hover, self.pick) = (None, None, None);
            self.glass = false;
        }
        self.page = page;
        self.popup = Popup::None;
    }

    fn refresh(&mut self) {
        let mut view = self.state.view.clone();
        view.editing_key = self.editing.map(|(index, _)| index);
        view.popup = self.popup.clone();
        view.layer = Some(self.layer);
        view.glass = self.glass;
        if let Some((cmd, _, value, _)) = self.drag {
            match cmd {
                Cmd::Volume => {
                    if let Some(tile) = view.wall.monitors.get_mut(view.wall.selected) {
                        tile.volume = value;
                    }
                    view.settings.volume = value;
                }
                Cmd::Thickness => view.settings.pen_thickness = value.max(1),
                Cmd::Canvas(action) => {
                    let selected = view.canvas.selected;
                    if let Some(item) = selected.and_then(|i| view.canvas.layout.items_mut().get_mut(i)) {
                        match action {
                            CanvasAction::Size => item.size = (f32::from(value) + 50.0) / 100.0,
                            CanvasAction::Background => item.background = value,
                            CanvasAction::Corner => item.corner = value,
                            _ => {}
                        }
                    }
                }
                Cmd::Transparency(surface) => {
                    if let Some(tile) = view.wall.monitors.get_mut(view.wall.selected) {
                        tile.transparency.set(surface, value);
                    }
                    view.settings.transparency.set(surface, value);
                }
                _ => {}
            }
        }
        if shows_library(self.page) {
            view.library=super::library::view(&view.settings,self.page==Page::Library);
            if self.state.view.library.preview!=view.library.preview {paint::clear_previews();}
            self.state.view.library=view.library.clone();
        }
        if !self.tray {
            unsafe {
                if !view.library.cards.is_empty() && super::library::pending() {
                    SetTimer(self.hwnd,4,80,None);
                } else { KillTimer(self.hwnd,4); }
            }
        }
        // a mark on a file that is gone is dropped
        if let Some((index, path)) = &self.pick
            && view.library.cards.iter().any(|c| c.0 == *index && c.1 != *path)
        {
            self.pick = None;
        }
        view.pick = self.pick.clone();
        self.items = if self.tray { ui::tray_items(&view).0 } else { ui::page_items(&view, self.page) };
        // a display with no picture of its own shows the one Windows has
        for item in &mut self.items {
            if matches!(item.kind, Kind::Screen { .. }) && item.sub.is_empty() {
                item.sub.clone_from(&self.state.wallpaper);
            }
        }
        let preview = match &view.library.preview {
            Background::Image(p) if self.page == Page::Library => Some(p.clone()),
            _ => None,
        };
        let mut colors = self.state.colors;
        let display = sys::window_display(self.hwnd);
        if let Some((_, alpha)) = self.state.see_through.iter().find(|(device, _)| *device == display) {
            colors.alpha = *alpha;
        }
        // the panel's own slider shows here at once, when it is this display's
        if let Some((Cmd::Transparency(Surface::Panel), _, value, _)) = self.drag
            && colors.effects
            && (view.wall.layout != Layout::Each || self.state.see_through.get(view.wall.selected).is_none_or(|(device, _)| *device == display))
        {
            colors.alpha = 100 - value.min(100);
        }
        let drawn = format!("{:?}{:?}{:?}{:?}{:?}", self.items, colors, self.hover, self.focus, preview);
        if drawn != self.drawn {
            self.drawn = drawn;
            let scene = paint::Scene {
                items: &self.items,
                colors,
                size: (self.width(), self.height),
                popup: self.tray,
                hover: self.hover,
                focus: self.focus,
                backdrop: match &view.settings.winapril_background {
                    Background::Image(p) => Some(p.clone()),
                    _ => None,
                },
                preview,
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

    /// The player of the library preview; effects off or a missing file stops it.
    fn sync_videos(&mut self) {
        let s = &self.state.view.settings;
        // minimised or under a popup: a video window would cover it
        let hidden = unsafe { IsIconic(self.hwnd) } != 0 || self.popup != Popup::None;
        let shown = !hidden && self.items.iter().any(|i| i.kind == Kind::Preview);
        let power = super::theme::power();
        let paused = (s.pause_battery && power.on_battery) || (s.pause_saver && power.saver) || self.state.view.library.missing;
        let want = match &self.state.view.library.preview {
            Background::Live(path) if shown && !paused && self.state.colors.effects => Some(path),
            _ => None,
        };
        if self.video.as_ref().map(|p| &p.path) != want {
            self.video = want.and_then(|path| Player::new(&self.state.mpv, self.hwnd, path));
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
            let item = self.items.iter().find(|i| i.kind == Kind::Preview);
            if let (Some(player), Some(item)) = (&self.video, item) {
                let r = item.rect;
                player.place(at.left + px(r.x), at.top + px(r.y), px(r.w), px(r.h), px(17));
            }
        }
    }

    /// Where the topmost popup's items start; 0 without one.
    fn layer_start(&self) -> usize {
        self.items.iter().rposition(|i| i.kind == Kind::Popup).unwrap_or(0)
    }

    /// A press that leaves the popup: closes it and does nothing else.
    fn dismiss(&mut self, x: i32, y: i32) -> bool {
        let start = self.layer_start();
        let inside = |i: &Item| i.rect.contains(x, y);
        let opener = |i: &Item| matches!(i.kind, Kind::Search { .. } | Kind::Appearance) && inside(i);
        if self.popup == Popup::None || self.items.get(start).is_some_and(inside) || self.items.iter().any(opener) {
            return false;
        }
        self.popup = Popup::None;
        self.focus = None;
        self.refresh();
        true
    }

    fn open_search(&mut self) {
        if !self.tray {
            (self.popup, self.focus) = (Popup::Search(String::new()), None);
            self.refresh();
        }
    }

    /// Scrolls to the place of the pointer while the library's scrollbar is held.
    fn seek(&mut self, y:i32) {
        if let Some(r)=self.scroll_track {
            let ratio=((y-r.y-19) as f64/(r.h-38) as f64).clamp(0.,1.);
            super::library::change(Action::Seek((ratio*self.state.view.library.grid.last as f64).round() as usize));
        }
    }

    /// A character typed into a search box.
    fn typed(&mut self, c: char) {
        if self.page==Page::Library && self.popup==Popup::None && self.state.view.library.grid.editing {
            if !c.is_control() || c=='\u{8}' {
                super::library::change(Action::Type(c));
                self.refresh();
            }
            return;
        }
        let Popup::Search(query) = &mut self.popup else { return };
        match c {
            '\u{8}' => {
                query.pop();
            }
            c if !c.is_control() && query.chars().count() < 40 => query.push(c),
            _ => return,
        }
        self.focus = None;
        self.refresh();
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let start = self.layer_start();
        let found = self.items.iter().skip(start).position(|i| i.cmd.is_some() && i.rect.contains(x, y));
        // the box that opened a popup stays usable beside it
        found.map(|i| i + start).or_else(|| self.items.iter().position(|i| matches!(i.kind, Kind::Search { .. } | Kind::Appearance) && i.rect.contains(x, y)))
    }

    /// Which background a file dropped on a display becomes.
    fn drop_target(&self) -> Target {
        if self.page == Page::Wallpaper { self.layer } else { Target::Windows }
    }

    /// The display card or library chip under a point.
    fn screen_at(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().find(|i| i.rect.contains(x, y)).and_then(|i| match i.cmd {
            Some(Cmd::Screen(index)) => Some(index),
            _ => None,
        })
    }

    fn slide(&mut self, x: i32) {
        if let Some((_, r, value, max)) = &mut self.drag {
            let pad = ui::slider_pad(*r);
            *value = (((x - r.x - pad) as f32 / (r.w - 2 * pad) as f32).clamp(0.0, 1.0) * *max as f32).round() as u8;
        }
    }

    /// Arrows, paging, Home and End on a focused library card move the focus among all matches.
    fn move_card(&mut self, vk: u16) -> bool {
        let Some(focus) = self.focus else { return false };
        if !matches!(self.items.get(focus).map(|i| i.kind), Some(Kind::Card { .. })) {
            return false;
        }
        let Some(first) = self.items.iter().position(|i| matches!(i.kind, Kind::Card { .. })) else { return false };
        let lib = &self.state.view.library;
        let (cols, rows) = (lib.grid.columns() as isize, lib.grid.rows() as isize);
        let from = (lib.grid.row * lib.grid.columns() + focus - first) as isize;
        let delta = match vk {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -cols,
            VK_DOWN => cols,
            VK_PRIOR => -cols * rows,
            VK_NEXT => cols * rows,
            VK_HOME => -from,
            VK_END => lib.count as isize - 1 - from,
            _ => return false,
        };
        let card = super::library::step(focus - first, delta);
        // the cards keep their places in the list of items after a scroll
        self.focus = Some(first + card);
        self.refresh();
        true
    }

    /// Keys that only move within the window. Returns a command to run.
    fn key(&mut self, vk: u16) -> Option<(Cmd, Option<u8>)> {
        if self.page == Page::Canvas && self.popup == Popup::None {
            let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k as i32) } < 0;
            let control = down(VK_CONTROL);
            let action = match vk {
                VK_LEFT if control => Some(CanvasAction::Nudge(-1, 0)),
                VK_RIGHT if control => Some(CanvasAction::Nudge(1, 0)),
                VK_UP if control => Some(CanvasAction::Nudge(0, -1)),
                VK_DOWN if control => Some(CanvasAction::Nudge(0, 1)),
                VK_DELETE => Some(CanvasAction::Delete),
                _ if control && vk == u16::from(b'Z') && down(VK_SHIFT) => Some(CanvasAction::Redo),
                _ if control && vk == u16::from(b'Z') => Some(CanvasAction::Undo),
                _ if control && vk == u16::from(b'Y') => Some(CanvasAction::Redo),
                _ => None,
            };
            if let Some(action) = action {
                return Some((Cmd::Canvas(action), None));
            }
        }
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let targets: Vec<usize> = (self.layer_start()..self.items.len()).filter(|&i| self.items[i].cmd.is_some()).collect();
        let now = self.focus.and_then(|f| targets.iter().position(|&i| i == f));
        if let Popup::Search(_) = self.popup {
            match vk {
                // the chosen result, or the first
                VK_RETURN => {
                    let at = self.focus.or_else(|| targets.first().copied())?;
                    return self.items.get(at)?.cmd.map(|c| (c, None));
                }
                VK_SPACE | VK_LEFT | VK_RIGHT => return None,
                _ => {}
            }
        }
        if self.page==Page::Library && self.popup==Popup::None {
            use Action::*;
            let lib=&self.state.view.library;
            let detail=lib.selected.is_some() || lib.draft;
            if !detail && self.move_card(vk) {
                return None;
            }
            let lib=&self.state.view.library;
            // Up and Down scroll unless a button or a sidebar row has the focus
            let scrolls=self.focus.and_then(|f|self.items.get(f)).is_none_or(|i|matches!(i.kind,Kind::LibraryScroll{..}));
            let a=match vk {
                VK_ESCAPE if detail=>Back,
                VK_LEFT|VK_RIGHT if detail && !lib.draft=>Browse(if vk==VK_LEFT{-1}else{1}),
                VK_ESCAPE|VK_RETURN if lib.grid.editing=>Scroll(0),
                VK_SPACE if lib.grid.editing=>return None,
                VK_HOME if !detail && !lib.grid.editing=>Seek(0),
                VK_END if !detail && !lib.grid.editing=>Seek(lib.grid.last),
                VK_UP if !detail && scrolls=>Scroll(-1),
                VK_DOWN if !detail && scrolls=>Scroll(1),
                VK_PRIOR if !detail=>Scroll(-(lib.grid.rows() as i32)),
                VK_NEXT if !detail=>Scroll(lib.grid.rows() as i32),
                _=> { return self.standard_key(vk,shift,targets,now); }
            };
            return Some((Cmd::Library(a),None));
        }
        self.standard_key(vk,shift,targets,now)
    }
    fn standard_key(&mut self,vk:u16,shift:bool,targets:Vec<usize>,now:Option<usize>)->Option<(Cmd,Option<u8>)>{
        match vk {
            VK_ESCAPE if self.popup != Popup::None => {
                (self.popup, self.focus) = (Popup::None, None);
                self.refresh();
            }
            VK_ESCAPE => return Some((Cmd::Close, None)),
            VK_TAB | VK_UP | VK_DOWN if !targets.is_empty() => {
                if self.page==Page::Library && self.state.view.library.grid.editing {super::library::change(Action::Scroll(0));}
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
    // the appearance box stays while a colour or mode is tried
    if !matches!(cmd, Cmd::Search | Cmd::Appearance | Cmd::Accent(_) | Cmd::Mode) {
        on(hwnd, |w| {
            if w.popup != Popup::None {
                w.popup = Popup::None;
                w.focus = None;
                w.refresh();
            }
        });
    }
    match cmd {
        Cmd::Library(Action::Select(i)) => {
            on(hwnd,|w| {w.library_origin=Some(i);w.focus=None;});
            super::command(cmd,None);
        }
        Cmd::Library(Action::Add) => {
            // the new file has no card to go back to
            on(hwnd,|w| {w.library_origin=None;w.focus=None;});
            super::command(cmd,None);
        }
        Cmd::Library(list @ (Action::Filters|Action::Densities)) => {
            if let Some(lang) = on(hwnd, |w| w.state.view.settings.language) {
                let filters = list == Action::Filters;
                let labels = if filters { [0, 1, 2].map(|f| ui::filter_name(f, lang)) } else { ui::DENSITIES.map(|d| ui::density_name(d, lang)) };
                if let Some(choice) = sys::menu(hwnd, &labels) {
                    let action = if filters { Action::Filter(choice) } else { Action::Density(ui::DENSITIES[choice]) };
                    super::command(Cmd::Library(action), None);
                }
            }
        }
        Cmd::Library(Action::Back|Action::Remove|Action::Cancel) => {
            super::command(cmd,None);
            on(hwnd,|w| {
                if w.state.view.library.selected.is_none() && !w.state.view.library.draft {
                    let origin=w.library_origin.take();
                    w.focus=w.items.iter().position(|it|it.cmd==Some(Cmd::Library(origin.map_or(Action::Add,Action::Select))))
                        .or_else(||w.items.iter().position(|it|matches!(it.cmd,Some(Cmd::Library(Action::Select(_)|Action::Add)))));
                    w.refresh();
                }
            });
        }
        Cmd::Go(page) => {
            on(hwnd, |w| {
                w.go(page);
                w.refresh();
            });
        }
        Cmd::Search => {
            on(hwnd, Window::open_search);
        }
        Cmd::GlassView(glass) => {
            on(hwnd, |w| {
                w.glass = glass;
                w.focus = None;
                w.refresh();
            });
        }
        Cmd::Appearance => {
            on(hwnd, |w| {
                w.popup = if w.popup == Popup::Appearance { Popup::None } else { Popup::Appearance };
                w.focus = None;
                w.refresh();
            });
        }
        Cmd::Wallpaper(index) => {
            on(hwnd, |w| w.go(Page::Wallpaper));
            super::command(Cmd::Screen(index), None);
        }
        Cmd::Pick(index) => {
            on(hwnd, |w| {
                w.pick = w.state.view.library.cards.iter().find(|c| c.0 == index).map(|c| (index, c.1.clone()));
                w.refresh();
            });
        }
        Cmd::CancelPick => {
            on(hwnd, |w| {
                w.pick = None;
                w.refresh();
            });
        }
        Cmd::ApplyPick => {
            let chosen = on(hwnd, |w| w.pick.take().map(|p| (w.state.view.wall.selected, w.layer, p.1))).flatten();
            if let Some((screen, layer, path)) = chosen
                && library::plausible(&path)
                && let Some(background) = library::media(&path)
            {
                super::assign_screen(screen, layer, background);
            }
            super::refresh();
        }
        // menus run with the window released: their message loop redraws it
        Cmd::LayerMenu => {
            if let Some(lang) = on(hwnd, |w| w.state.view.settings.language) {
                let labels = [Target::Windows, Target::WinApril].map(|t| layer_name(t, lang));
                if let Some(choice) = sys::menu(hwnd, &labels) {
                    on(hwnd, |w| {
                        w.layer = [Target::Windows, Target::WinApril][choice];
                        w.refresh();
                    });
                }
            }
        }
        Cmd::LayoutMenu => {
            if let Some(lang) = on(hwnd, |w| w.state.view.settings.language) {
                let layouts = [Layout::Each, Layout::Sync, Layout::Span];
                if let Some(choice) = sys::menu(hwnd, &layouts.map(|l| layout_name(l, lang))) {
                    super::command(Cmd::Layout(layouts[choice]), None);
                }
            }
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
    on(hwnd, |w| w.video = None);
    unsafe { DestroyWindow(hwnd) };
}

/// A file from Explorer let go over a display card or one of the two previews.
unsafe fn dropped_file(hwnd: HWND, drop: HDROP) {
    let (path, at) = unsafe {
        let mut at = POINT { x: 0, y: 0 };
        DragQueryPoint(drop, &mut at);
        let mut name = vec![0u16; DragQueryFileW(drop, 0, null_mut(), 0) as usize + 1];
        let length = DragQueryFileW(drop, 0, name.as_mut_ptr(), name.len() as u32) as usize;
        DragFinish(drop);
        (String::from_utf16_lossy(&name[..length]), at)
    };
    let Some(background) = library::media(&path).filter(|_| library::plausible(&path)) else { return };
    let found = on(hwnd, |w| {
        let (x, y) = ((at.x as f32 / w.scale) as i32, (at.y as f32 / w.scale) as i32);
        if let Some(index) = w.screen_at(x, y) {
            return Some((index, w.drop_target()));
        }
        w.items.iter().find(|i| i.rect.contains(x, y)).and_then(|i| match i.cmd {
            Some(Cmd::Menu(target)) => Some((w.state.view.wall.selected, target)),
            _ => None,
        })
    })
    .flatten();
    if let Some((index, target)) = found {
        super::assign_screen(index, target, background);
    }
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
            WM_TIMER if wp==4 => {on(hwnd,Window::refresh);}
            WM_MOUSEWHEEL => {
                on(hwnd,|w| {
                    let l=&w.state.view.library;
                    if w.page==Page::Library && w.popup==Popup::None && !l.draft && l.selected.is_none() {
                        w.wheel-=(wp>>16) as i16 as i32;
                        let steps=w.wheel/120;
                        w.wheel%=120;
                        if steps!=0 {super::library::change(Action::Scroll(steps));w.refresh();}
                    }
                });
            }
            WM_MOUSEMOVE => {
                on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut leave);
                    w.seek(y);
                    w.slide(x);
                    w.hover = w.at(x, y);
                    w.refresh();
                });
                // the see-through amount shows while the slider moves; a timer already set is left to fire
                if on(hwnd, |w| matches!(w.drag, Some((Cmd::Transparency(_), ..))) && !std::mem::replace(&mut w.preview_pending, true)) == Some(true) {
                    SetTimer(hwnd, PREVIEW, 33, None);
                }
            }
            WM_TIMER if wp == PREVIEW => {
                KillTimer(hwnd, PREVIEW);
                let drag = on(hwnd, |w| {
                    w.preview_pending = false;
                    w.drag
                });
                if let Some(Some((Cmd::Transparency(surface), _, value, _))) = drag {
                    super::preview_transparency(surface, value);
                }
            }
            // the drag was taken away (Alt+Tab, a system dialog): back to what is saved
            WM_CAPTURECHANGED => {
                let dropped = on(hwnd, |w| {
                    w.scroll_track=None;
                    let dragged = w.drag.take().is_some();
                    if dragged {
                        w.refresh();
                    }
                    dragged
                });
                if dropped == Some(true) {
                    super::republish();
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
                    w.swallow = w.dismiss(x, y);
                    if w.swallow {
                        return;
                    }
                    w.focus = None;
                    if let Some(item)=w.at(x,y).map(|i|&w.items[i]) && matches!(item.kind,Kind::LibraryScroll{..}) {
                        w.scroll_track=Some(item.rect);
                        SetCapture(hwnd);
                        w.seek(y);
                        w.refresh();
                        return;
                    }
                    w.carry = w.at(x, y).and_then(|i| w.items[i].cmd).filter(|c| matches!(c, Cmd::Pick(_) | Cmd::Library(Action::Select(_)))).map(|c| (c, x, y));
                    if w.carry.is_some() {
                        SetCapture(hwnd);
                    }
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
                let dropped = on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    let (cmd, from_x, from_y) = w.carry.take()?;
                    if (x - from_x).abs() + (y - from_y).abs() < 8 {
                        return None;
                    }
                    let index = w.screen_at(x, y)?;
                    let target = w.drop_target();
                    match cmd {
                        Cmd::Pick(card) | Cmd::Library(Action::Select(card)) => super::library::media_at(card).map(|b| (index, target, b)),
                        _ => None,
                    }
                })
                .flatten();
                if let Some((index, target, background)) = dropped {
                    ReleaseCapture();
                    super::assign_screen(index, target, background);
                    return 0;
                }
                if on(hwnd, |w| std::mem::take(&mut w.swallow)) == Some(true) {
                    return 0;
                }
                let done = on(hwnd, |w| {
                    let (x, y) = point(lp, w.scale);
                    if w.scroll_track.take().is_some(){return None;}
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
            WM_DROPFILES => dropped_file(hwnd, wp as HDROP),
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
                    Some(None) if down && vk == u16::from(b'K') && GetKeyState(VK_CONTROL as i32) < 0 => {
                        on(hwnd, Window::open_search);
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
            WM_CHAR => {
                if let Some(c) = char::from_u32(wp as u32) {
                    on(hwnd, |w| w.typed(c));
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
            // dropped on another display: its own see-through
            WM_EXITSIZEMOVE => {
                on(hwnd, Window::refresh);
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
                        if closed.as_ref().is_some_and(|w| shows_library(w.page)) {super::library::leave()}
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
