//! The popup over the download pill: name, progress, speed, pause or resume, and the way to the full list.
//! It lives on the bar's thread; it closes on Esc, on another click on the pill, or when another window comes up.
use super::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

const HOST_MESSAGE: u32 = WM_APP + 46; // the host's BAR_DOWNLOAD
const W: i32 = 340;
const H: i32 = 156;
const BUTTON_TOP: i32 = 108;

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static CLOSED_AT: Cell<u64> = const { Cell::new(0) };
    static FOCUS: Cell<usize> = const { Cell::new(0) }; // the button the keyboard is on
}

/// Opens it over `cx` (screen x), or closes it. A click on the pill first takes the popup's focus away, which
/// closes it: that same click must not open it again.
pub(crate) unsafe fn toggle(bar: HWND, cx: i32) {
    let open = WINDOW.get();
    if !open.is_null() {
        DestroyWindow(open);
        return;
    }
    if GetTickCount64().saturating_sub(CLOSED_AT.get()) < 250 || current().is_none() {
        return;
    }
    let class = wide("WinRustDownloads");
    let hi = GetModuleHandleW(null());
    let wc = WNDCLASSW { hInstance: hi, lpfnWndProc: Some(proc), lpszClassName: class.as_ptr(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..zeroed() };
    RegisterClassW(&wc); // fails harmlessly the second time
    let mut at: RECT = zeroed();
    GetWindowRect(bar, &mut at);
    let mut monitor: MONITORINFO = zeroed();
    monitor.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST), &mut monitor);
    let screen = monitor.rcMonitor;
    let (w, h, gap) = (sc(W), sc(H), sc(8));
    let x = (cx - w / 2).min(screen.right - w - gap).max(screen.left + gap);
    let y = if at.top + at.bottom > screen.top + screen.bottom { at.top - h - gap } else { at.bottom + gap };
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), wide(t!("Загрузки", "Downloads", vi: "Tải xuống")).as_ptr(), WS_POPUP, x, y, w, h, null_mut(), null_mut(), hi, null_mut());
    if hwnd.is_null() {
        return;
    }
    let round = 2i32; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33, (&raw const round).cast(), 4);
    WINDOW.set(hwnd);
    FOCUS.set(0);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetTimer(hwnd, 1, 500, None);
}

fn buttons() -> [RECT; 2] {
    let (top, bottom) = (sc(BUTTON_TOP), sc(H - 14));
    [RECT { left: sc(16), top, right: sc(130), bottom }, RECT { left: sc(138), top, right: sc(W - 16), bottom }]
}

fn labels(job: &Job) -> [&'static str; 2] {
    let toggle = if job.state == State::Paused { t!("Продолжить", "Resume", vi: "Tiếp tục") } else { t!("Пауза", "Pause", vi: "Tạm dừng") };
    [toggle, t!("Открыть загрузки", "Open Downloads", vi: "Mở Tải xuống")]
}

unsafe fn press(hwnd: HWND, button: usize) {
    let host = host();
    let Some(job) = current() else { return };
    if host.is_null() {
        return;
    }
    if button == 0 {
        PostMessageW(host, HOST_MESSAGE, 1, job.id as LPARAM);
    } else {
        AllowSetForegroundWindow(u32::MAX); // the control panel has to come to the front
        PostMessageW(host, HOST_MESSAGE, 0, 0);
        DestroyWindow(hwnd);
    }
}

unsafe fn paint(hwnd: HWND, dc: HDC, all: RECT) {
    fill(dc, all, pal().bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let [_, small, _, _] = bar_fonts();
    let old = SelectObject(dc, small);
    let line = |top: i32| RECT { left: sc(16), top: sc(top), right: sc(W - 16), bottom: sc(top + 20) };
    match current() {
        Some(job) => {
            text(dc, &job.name, line(12), pal().text, DT_LEFT);
            let track = RECT { left: sc(16), top: sc(40), right: sc(W - 16), bottom: sc(48) };
            fill(dc, track, mix(pal().bg, pal().text, 0.18), sc(8));
            if let Some(p) = state::percent(&job) {
                let right = track.left + ((track.right - track.left) as i64 * p as i64 / 100) as i32;
                fill(dc, RECT { right, ..track }, pal().accent, sc(8));
            }
            text(dc, &details(&job), line(56), pal().text, DT_LEFT);
            if job.waiting > 0 {
                let n = job.waiting;
                text(dc, &tf!("В очереди: {n}", "Waiting: {n}", vi: "Đang chờ: {n}"), line(78), pal().dim, DT_LEFT);
            }
            let on_accent = winrust_common::style::winapril::current().map_or(pal().bg, |w| w.on_accent);
            for (i, (r, label)) in buttons().into_iter().zip(labels(&job)).enumerate() {
                if FOCUS.get() == i && GetFocus() == hwnd {
                    fill(dc, r, pal().accent, sc(12));
                    text(dc, label, r, on_accent, DT_CENTER);
                } else {
                    fill(dc, r, pal().hover, sc(12));
                    text(dc, label, r, pal().text, DT_CENTER);
                }
            }
        }
        None => text(dc, t!("Активных загрузок нет", "No active downloads", vi: "Không còn lượt tải nào"), line(68), pal().text, DT_CENTER),
    }
    SelectObject(dc, old);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = || POINT { x: (lp & 0xffff) as i16 as i32, y: ((lp >> 16) & 0xffff) as i16 as i32 };
    let hit = |p: POINT| buttons().iter().position(|r| PtInRect(r, p) != 0);
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let wdc = BeginPaint(hwnd, &mut ps);
            winrust_common::style::on_window(hwnd);
            let mut r: RECT = zeroed();
            GetClientRect(hwnd, &mut r);
            let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, r.right, r.bottom));
            let old = SelectObject(dc, bmp);
            paint(hwnd, dc, r);
            BitBlt(wdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(hwnd, &ps);
        }
        WM_TIMER => _ = InvalidateRect(hwnd, null(), 0),
        WM_MOUSEMOVE => {
            if let Some(i) = hit(at()).filter(|&i| i != FOCUS.get()) {
                FOCUS.set(i);
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_LBUTTONUP => {
            if let Some(i) = hit(at()) {
                press(hwnd, i);
            }
        }
        WM_KEYDOWN => match wp as u16 {
            VK_ESCAPE => _ = DestroyWindow(hwnd),
            VK_TAB | VK_LEFT | VK_RIGHT => {
                FOCUS.set(1 - FOCUS.get());
                InvalidateRect(hwnd, null(), 0);
            }
            VK_RETURN | VK_SPACE => press(hwnd, FOCUS.get()),
            _ => {}
        },
        WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => _ = PostMessageW(hwnd, WM_CLOSE, 0, 0),
        WM_NCDESTROY => {
            WINDOW.set(null_mut());
            CLOSED_AT.set(GetTickCount64());
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
