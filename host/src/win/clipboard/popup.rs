//! The popup: a rounded window drawn like the panel, with a native search box so that input methods
//! work. What it lists comes from `winapril::clipboard::popup`.

use super::{
    actions::{act, activate, key, menu},
    now,
    paste::{self, Use},
    service,
};
use super::super::{paint, sys::{self, wide}, theme};
use std::{cell::Cell, cell::RefCell, collections::HashMap, ptr::null_mut};
use winapril::{
    clipboard::{
        Kind, Meta, Thumb,
        popup::{self, Action, FILTERS, HEIGHT, Model, ROW, ROWS, SEARCH, SLOT, WIDTH},
    },
    settings::Settings,
    text::Lang,
    theme::Colors,
    ui::{Cmd, Item, Rect},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilClipboard";
const EM_LIMITTEXT: u32 = 0x00C5;

pub(super) struct Look {
    pub(super) lang: Lang,
    colors: Colors,
    paused: bool,
}

impl Look {
    fn of(s: &Settings) -> Look {
        let mut colors = theme::current(s);
        // a window with a native box cannot be see-through
        colors.alpha = 100;
        Look { lang: s.language, colors, paused: s.clipboard_paused || !s.clipboard }
    }
}

pub(super) struct Window {
    pub(super) hwnd: HWND,
    edit: HWND,
    pub(super) look: Look,
    scale: f32,
    pub(super) model: Model,
    pub(super) entries: Vec<Meta>,
    pub(super) shown: Vec<u64>,
    items: Vec<Item>,
    /// Pictures of the rows seen so far.
    thumbs: HashMap<u64, Option<Thumb>>,
    hover: Option<usize>,
    pub(super) notice: String,
    /// Where to paste.
    pub(super) target: Option<isize>,
    font: HFONT,
    brush: HBRUSH,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
    /// A menu or question of ours is open: losing the focus to it does not close the popup.
    pub(super) static MODAL: Cell<bool> = const { Cell::new(false) };
    static EDIT_PROC: Cell<isize> = const { Cell::new(0) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn on<T>(f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    WINDOW.with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.as_mut().map(f)))
}

fn handle() -> HWND {
    WINDOW.with(|w| w.try_borrow().ok().and_then(|w| w.as_ref().map(|w| w.hwnd))).unwrap_or(null_mut())
}

/// 0xRRGGBB as GDI wants it.
fn color(c: u32) -> u32 {
    (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF)
}

fn scaled(r: Rect, k: f32) -> RECT {
    let at = |v: i32| (v as f32 * k) as i32;
    RECT { left: at(r.x), top: at(r.y), right: at(r.x + r.w), bottom: at(r.y + r.h) }
}

pub fn close() {
    let hwnd = handle();
    if !hwnd.is_null() {
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Closes the popup and gives the keyboard back to the window it came from.
pub(super) fn dismiss() {
    let back = on(|w| w.target).flatten();
    close();
    if let Some(target) = back {
        unsafe { SetForegroundWindow(target as HWND) };
    }
}

/// Opens the popup, or closes it when it is already in front.
pub fn toggle(s: &Settings) {
    let existing = handle();
    if !existing.is_null() {
        if unsafe { GetForegroundWindow() } == existing {
            return dismiss();
        }
        close();
    }
    let target = paste::target();
    service().expired = None;
    super::tick();
    unsafe { create(Look::of(s), target) };
}

unsafe fn create(look: Look, target: Option<isize>) {
    unsafe {
        let class = wide(CLASS);
        let instance = GetModuleHandleW(std::ptr::null());
        if !REGISTERED.replace(true) {
            paint::start();
            RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(window_proc), hInstance: instance, hIcon: sys::app_icon(SM_CXICON), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        }
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut monitor);
        let work = monitor.rcWork;
        // on the pointer's monitor first, so the DPI is that monitor's
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), wide("WinApril Clipboard").as_ptr(), WS_POPUP | WS_CLIPCHILDREN, work.left, work.top, 1, 1, null_mut(), null_mut(), instance, std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let fit = ((work.right - work.left) as f32 / WIDTH as f32).min((work.bottom - work.top) as f32 / HEIGHT as f32);
        let scale = dpi.min(fit);
        let (w, h) = ((WIDTH as f32 * scale) as i32, (HEIGHT as f32 * scale) as i32);
        SetWindowPos(hwnd, null_mut(), (work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        // the system frees the region with the window
        SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, w + 1, h + 1, (38.0 * scale) as i32, (38.0 * scale) as i32), 0);
        let r = scaled(SEARCH, scale);
        let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, r.left, r.top, r.right - r.left, r.bottom - r.top, hwnd, null_mut(), instance, std::ptr::null());
        let font = CreateFontW(-((15.0 * scale) as i32), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
        SendMessageW(edit, WM_SETFONT, font as WPARAM, 1);
        SendMessageW(edit, EM_LIMITTEXT, 200, 0);
        EDIT_PROC.set(SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize));
        let brush = CreateSolidBrush(color(look.colors.card));
        WINDOW.set(Some(Window { hwnd, edit, look, scale, model: Model::default(), entries: Vec::new(), shown: Vec::new(), items: Vec::new(), thumbs: HashMap::new(), hover: None, notice: String::new(), target, font, brush }));
        reload();
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(edit);
    }
}

impl Window {
    /// Filters again and repaints; the list itself is as last read from the store.
    pub(super) fn update(&mut self) {
        self.shown = popup::matching(&self.entries, self.model.filter, &self.model.query);
        self.model.settle(self.shown.len());
        self.items = popup::items(&popup::View { model: &self.model, entries: &self.entries, shown: &self.shown, lang: self.look.lang, now: now(), paused: self.look.paused, notice: &self.notice });
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    pub(super) fn chosen(&self) -> Option<u64> {
        self.shown.get(self.model.selected).copied()
    }

    fn at(&self, lp: LPARAM) -> Option<usize> {
        let (x, y) = (lp as u16 as i16, (lp >> 16) as u16 as i16);
        let (x, y) = ((x as f32 / self.scale) as i32, (y as f32 / self.scale) as i32);
        self.items.iter().rposition(|i| i.cmd.is_some() && i.rect.contains(x, y))
    }

    fn action(&self, lp: LPARAM) -> Option<Action> {
        match self.items[self.at(lp)?].cmd {
            Some(Cmd::Clip(action)) => Some(action),
            _ => None,
        }
    }

    pub(super) fn step(&mut self, by: isize) {
        self.model.step(by, self.shown.len());
        self.notice.clear();
        self.update();
    }

    pub(super) fn filter(&mut self, by: isize) {
        let at = FILTERS.iter().position(|f| f.0 == self.model.filter).unwrap_or(0) as isize;
        self.model.filter = FILTERS[(at + by).rem_euclid(FILTERS.len() as isize) as usize].0;
        self.model.restart();
        self.update();
    }

    unsafe fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let window = BeginPaint(self.hwnd, &mut ps);
            let k = self.scale;
            let (w, h) = ((WIDTH as f32 * k) as i32, (HEIGHT as f32 * k) as i32);
            let dc = CreateCompatibleDC(window);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bitmap.is_null() {
                let old = SelectObject(dc, bitmap);
                let scene = paint::Scene { viewport:None, items: &self.items, colors: self.look.colors, size: (WIDTH, HEIGHT), popup: true, hover: self.hover, focus: None, backdrop: None, preview: None, board: None };
                paint::draw(&scene, bits.cast(), (w, h), k);
                self.pictures(dc);
                BitBlt(window, 0, 0, w, h, dc, 0, 0, SRCCOPY);
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            EndPaint(self.hwnd, &ps);
        }
    }

    /// The pictures of the rows in view, each read and decrypted when first shown.
    fn pictures(&mut self, dc: HDC) {
        unsafe { SetStretchBltMode(dc, HALFTONE) };
        for (row, id) in self.shown.iter().skip(self.model.top).take(ROWS).enumerate() {
            if !self.entries.iter().any(|e| e.id == *id && e.kind == Kind::Image) {
                continue;
            }
            let thumb = self.thumbs.entry(*id).or_insert_with(|| service().store.as_ref().and_then(|s| s.thumb(*id)));
            let Some(t) = thumb else { continue };
            // fitted into the slot, never enlarged past it
            let fit = (SLOT.w as f32 / t.width as f32).min(SLOT.h as f32 / t.height as f32);
            let (tw, th) = ((t.width as f32 * fit) as i32, (t.height as f32 * fit) as i32);
            let to = scaled(Rect { x: 12 + SLOT.x + (SLOT.w - tw) / 2, y: popup::LIST_TOP + row as i32 * ROW + SLOT.y + (SLOT.h - th) / 2, w: tw, h: th }, self.scale);
            unsafe {
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: t.width as i32, biHeight: -(t.height as i32), biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
                StretchDIBits(dc, to.left, to.top, to.right - to.left, to.bottom - to.top, 0, 0, t.width as i32, t.height as i32, t.pixels.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
            }
        }
    }
}

/// Reads the list again, keeping the chosen entry.
pub(super) fn reload() {
    let entries = service().store.as_ref().map(|s| s.entries().to_vec()).unwrap_or_default();
    on(|w| {
        let chosen = w.chosen();
        w.entries = entries;
        w.thumbs.retain(|id, _| w.entries.iter().any(|e| e.id == *id));
        let shown = popup::matching(&w.entries, w.model.filter, &w.model.query);
        if let Some(at) = chosen.and_then(|id| shown.iter().position(|s| *s == id))
            // the newest on top stays the choice when nothing was chosen by hand
            && w.model.selected > 0
        {
            w.model.selected = at;
        }
        w.update();
    });
}

pub fn refresh() {
    if !handle().is_null() {
        reload();
    }
}

/// The settings changed: language, colours, pause.
pub fn restyle(s: &Settings) {
    if handle().is_null() {
        return;
    }
    let look = Look::of(s);
    on(|w| {
        unsafe { DeleteObject(w.brush) };
        w.brush = unsafe { CreateSolidBrush(color(look.colors.card)) };
        w.look = look;
        unsafe { InvalidateRect(w.edit, std::ptr::null(), 1) };
    });
    reload();
}

pub(super) fn notice(text: String) {
    on(|w| {
        w.notice = text;
        w.update();
    });
}

unsafe extern "system" fn edit_proc(edit: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            // while an input method composes, the key arrives as VK_PROCESSKEY and stays its own
            WM_KEYDOWN | WM_SYSKEYDOWN if key(wp as u16) => return 0,
            // Enter, Tab and Esc would only beep
            WM_CHAR if matches!(wp, 9 | 10 | 13 | 27) => return 0,
            _ => {}
        }
        let done = CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(EDIT_PROC.get()), edit, message, wp, lp);
        if message == WM_PAINT && GetWindowTextLengthW(edit) == 0 {
            hint(edit);
        }
        done
    }
}

/// The grey words of the empty box. Windows' own cue banner needs a manifest the host does not have.
fn hint(edit: HWND) {
    let Some((lang, dim, font)) = on(|w| (w.look.lang, w.look.colors.dim, w.font)) else { return };
    let text = wide(lang.pick("Tìm trong lịch sử", "Search the history"));
    unsafe {
        let dc = GetDC(edit);
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color(dim));
        TextOutW(dc, 4, 0, text.as_ptr(), text.len() as i32 - 1);
        SelectObject(dc, old);
        ReleaseDC(edit, dc);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                if on(|w| w.paint()).is_none() {
                    ValidateRect(hwnd, std::ptr::null());
                }
            }
            WM_ERASEBKGND => return 1,
            WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
                on(|w| {
                    let mut text = [0u16; 256];
                    let len = GetWindowTextW(w.edit, text.as_mut_ptr(), text.len() as i32).max(0) as usize;
                    w.model.query = String::from_utf16_lossy(&text[..len]);
                    w.model.restart();
                    w.notice.clear();
                    w.update();
                    // the hint is drawn over the box and must not stay behind the typing
                    InvalidateRect(w.edit, std::ptr::null(), 1);
                });
            }
            WM_CTLCOLOREDIT => {
                if let Some(brush) = on(|w| {
                    SetTextColor(wp as HDC, color(w.look.colors.text));
                    SetBkColor(wp as HDC, color(w.look.colors.card));
                    w.brush
                }) {
                    return brush as LRESULT;
                }
            }
            WM_MOUSEMOVE => {
                on(|w| {
                    let hover = w.at(lp);
                    if hover != w.hover {
                        w.hover = hover;
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                });
            }
            WM_LBUTTONUP => {
                if let Some(action) = on(|w| w.action(lp)).flatten() {
                    act(action);
                }
            }
            // only a row: a double click on "delete" must not remove a third entry
            WM_LBUTTONDBLCLK => {
                if let Some(Action::Row(id)) = on(|w| w.action(lp)).flatten() {
                    activate(id, Use::Paste);
                }
            }
            WM_RBUTTONUP => {
                if let Some(Action::Row(id)) = on(|w| w.action(lp)).flatten() {
                    act(Action::Row(id));
                    menu(id);
                }
            }
            WM_MOUSEWHEEL => {
                on(|w| {
                    let rows = if ((wp >> 16) as u16 as i16) > 0 { -3 } else { 3 };
                    w.model.scroll(rows, w.shown.len());
                    w.update();
                });
            }
            // a click on the window itself leaves the typing where it was
            WM_SETFOCUS => {
                if let Some(edit) = on(|w| w.edit) {
                    SetFocus(edit);
                }
            }
            WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 && !MODAL.get() => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
            }
            WM_DESTROY => {
                if let Some(w) = WINDOW.with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.take_if(|w| w.hwnd == hwnd))) {
                    DeleteObject(w.font);
                    DeleteObject(w.brush);
                }
            }
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
        0
    }
}
