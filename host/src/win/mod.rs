//! The host window: tray icon, shortcuts, timer, and what the WinApril windows ask for.
mod access;
mod battery;
mod canvas;
pub(crate) mod apps;
mod clipboard;
mod tools;
mod desktop;
mod downloads;
mod identify;
mod library;
mod manage;

mod frames;
mod http;
mod paint;
mod panel;
mod placement;
mod screens;
mod suite;
mod sys;
mod theme;
mod update;
mod video;

pub use canvas::{SWITCH as ALLOW_FPS, grant as allow_fps};

use winapril::{
    hotkey::Press,
    settings::{Background, Settings, Taskbar},
    text::Lang,
    theme::Surface,
    ui::{Cmd, Page, Switch, Target, View, Wall},
};
use std::{cell::Cell, cell::RefCell, process::Command, ptr::null_mut};
use suite::{Paths, State, Suite};
use sys::wide;
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint},
    System::{DataExchange::GetClipboardSequenceNumber, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const CLASS: &str = "WinAprilHost";
const TRAY: u32 = WM_APP + 1;
/// Posted by the WinRust bar's screenshot buttons; `wp` 1 = whole screen.
const CAPTURE: u32 = WM_APP + 40;
/// A second start of the program asks the running one to show its panel.
const SHOW: u32 = WM_APP + 41;
/// An update job has news.
const UPDATE: u32 = WM_APP + 42;
/// The taskbar's transparency (`wp`, percent) was chosen on the bar itself.
const BAR_TRANSPARENCY: u32 = WM_APP + 43;
/// The battery reader has a new look.
const BATTERY: u32 = WM_APP + 44;
/// The battery levels already announced, in the data folder.
const NOTICES: &str = "battery-notices.txt";
/// From the WinRust taskbar: wp 0 opens Downloads, wp 1 pauses or resumes the job in lp.
const BAR_DOWNLOAD: u32 = WM_APP + 46;
const BALLOON_CLICK: u32 = WM_USER + 5;

thread_local! {
    static SUITE: RefCell<Option<Suite>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static HOST: Cell<isize> = const { Cell::new(0) };
    /// The last balloon was about an update: clicking it opens that page.
    static UPDATE_BALLOON: Cell<bool> = const { Cell::new(false) };
    /// A finished download was announced: clicking it opens the list.
    static DONE_BALLOON: Cell<bool> = const { Cell::new(false) };
    /// The clipboard's sequence number last looked at for a link; 0 while the switch is off.
    static LINK_SEEN: Cell<u32> = const { Cell::new(0) };
    /// The link the notice on screen offers.
    static LINK: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The tray icon's tooltip: the name and the battery of each shown device.
    static TIP: RefCell<String> = RefCell::new("WinApril".into());
}

/// Runs `f` unless the suite is busy further up the stack (a modal loop re-entered us).
fn with<T>(f: impl FnOnce(&mut Suite) -> T) -> Option<T> {
    SUITE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

/// A copy still running under the old name would fight over the taskbar and keys: it quits first.
fn quit_old_name() {
    let old = sys::find_window("DragonDesktopHost", None);
    if !old.is_null() {
        let pid = sys::window_pid(old);
        unsafe { PostMessageW(old, WM_CLOSE, 0, 0) };
        sys::wait_for_process(pid);
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("--guard") {
        quit_old_name();
    }
    let paths = Paths::new();
    match args.first().map(String::as_str) {
        Some("--guard") => {
            if let Some(pid) = args.get(1).and_then(|p| p.parse().ok()) {
                sys::wait_for_process(pid);
                if paths.shell_marker().exists() {
                    suite::restore_shell(&paths);
                    suite::restore_wallpaper(&paths);
                }
            }
            return;
        }
        Some("--quit") => {
            let host = sys::find_window(CLASS, None);
            if !host.is_null() {
                unsafe { PostMessageW(host, WM_CLOSE, 0, 0) };
            }
            return;
        }
        // the way out when something is stuck: end the host, then give Windows back
        Some("--restore") => {
            sys::kill_window_owner(sys::find_window(CLASS, None));
            screens::recover_old_switch();
            suite::restore_shell(&paths);
            suite::restore_wallpaper(&paths);
            return;
        }
        _ => {}
    }
    // started by the browser bridge for a download: never show a window
    let background = args.first().map(String::as_str) == Some("--background");
    unsafe {
        let mutex = wide(r"Local\WinApril");
        CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if background {
                return;
            }
            // an autostart must stay quiet; a start by hand has no other window to show
            let host = sys::find_window(CLASS, None);
            if !host.is_null() {
                AllowSetForegroundWindow(sys::window_pid(host));
                PostMessageW(host, SHOW, 0, 0);
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // a temporary resolution an older version did not put back
        screens::recover_old_switch();
        if paths.shell_marker().exists() {
            suite::restore_shell(&paths);
        }
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, hIcon: sys::app_icon(SM_CXICON), lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        // a hidden top-level window (not message-only): the bar finds it, and it hears TaskbarCreated
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        HOST.set(hwnd as isize);
        panel::register_class(instance);
        let first = !paths.settings().exists();
        update::start(&paths.data, hwnd, UPDATE);
        SUITE.set(Some(Suite::new(paths)));
        battery::start(hwnd, BATTERY);
        winapril::downloads::start();
        with(|s|library::init(&s.settings));
        tray(hwnd, NIM_ADD, None);
        let problems = with(|s| s.apply(hwnd)).unwrap_or_default();
        report(hwnd, &problems);
        // once, and not on top of a problem's message
        if problems.is_empty() && !background && with(|s| !s.settings.tray_hint_shown) == Some(true) {
            change(|s| s.tray_hint_shown = true);
            let lang = with(|s| s.settings.language).unwrap_or_default();
            tray(hwnd, NIM_MODIFY, Some(lang.pick("Biểu tượng ở khay: bấm chuột trái để chụp màn hình, chuột phải để mở menu.", "Tray icon: left click to capture, right click for the menu.")));
        }
        if first && !background {
            open_panel(None);
        }
        check_updates();
        SetTimer(hwnd, 1, 1000, None);
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE, balloon: Option<&str>) {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = sys::app_icon(SM_CXSMICON);
        let downloads = winapril::downloads::view();
        use winapril::downloads::Status::{Failed, Running};
        if downloads.queue.jobs.iter().any(|j| matches!(j.status, Running | Failed)) {
            fill(&mut data.szTip, &format!("WinApril  {}", winapril::ui::download_summary(&downloads, Lang::En)));
        } else {
            TIP.with_borrow(|tip| fill(&mut data.szTip, tip));
        }
        if let Some(text) = balloon {
            data.uFlags |= NIF_INFO;
            fill(&mut data.szInfoTitle, "WinApril");
            fill(&mut data.szInfo, text);
        }
        Shell_NotifyIconW(action, &data);
    }
}

fn fill(target: &mut [u16], text: &str) {
    let room = target.len() - 1;
    for (slot, c) in target.iter_mut().zip(text.encode_utf16().take(room).chain([0])) {
        *slot = c;
    }
}

/// Says what "back to Windows" resets before it does.
fn confirm_restore(lang: Lang, autostart_off: bool) -> bool {
    let mut text = lang
        .pick(
            "Khôi phục giao diện Windows? Những mục sau sẽ được đặt lại:\n\n• Dùng thanh tác vụ và menu Start của Windows\n• Bỏ hình nền Windows đã chọn trong WinApril, trên mọi màn hình",
            "Restore the Windows desktop? This resets:\n\n• The Windows taskbar and Start menu are used\n• The Windows wallpaper chosen in WinApril is removed, on every display",
        )
        .to_string();
    if autostart_off {
        text += lang.pick("\n• Tắt khởi động cùng Windows", "\n• Start with Windows is turned off");
    }
    text += lang.pick("\n\nTệp ảnh, video và các cài đặt khác được giữ nguyên.", "\n\nYour picture and video files and other settings are kept.");
    unsafe { MessageBoxW(panel::owner(), wide(text).as_ptr(), wide("WinApril").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND) == IDYES }
}

/// The skipped version the update jobs need, and the language.
fn update_settings() -> Option<(String, Lang)> {
    with(|s| (s.settings.skipped_version.clone(), s.settings.language))
}

fn check_updates() {
    if let Some((skipped, _)) = update_settings() {
        update::check(&skipped);
        refresh();
    }
}

fn update_news(hwnd: HWND) {
    let Some((_, lang)) = update_settings() else { return };
    for news in update::receive(lang) {
        match news {
            update::News::Nothing => {}
            update::News::Found(version) => {
                let text = format!("{} {version}. {}", lang.pick("Đã có WinApril", "WinApril"), lang.pick("Nhấn để xem và cập nhật.", "is available. Click to see it."));
                LINK.set(None);
                UPDATE_BALLOON.set(true);
                unsafe { tray(hwnd, NIM_MODIFY, Some(&text)) };
            }
            update::News::Install(path, hash) => {
                // its own steps close this host
                update::install(&path, &hash, lang);
            }
        }
    }
    refresh();
}

/// When switched on: offers a copied file link. Nothing is queued unless the notice is clicked.
fn watch_links(hwnd: HWND) {
    let Some((on, excluded, lang)) = with(|s| (s.settings.download_clipboard, s.settings.clipboard_excluded.clone(), s.settings.language)) else {
        return;
    };
    if !on {
        LINK_SEEN.set(0);
        LINK.set(None);
        return;
    }
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let seen = LINK_SEEN.replace(sequence);
    // what was copied before the switch was turned on stays unread
    if seen == 0 || seen == sequence {
        return;
    }
    let Some(link) = clipboard::copied_text(hwnd, &excluded).and_then(|text| winapril::downloads::names::offered_link(&text)) else {
        return;
    };
    let name = url_name(&link);
    let text = format!("{}: {name}", lang.pick("Nhấn để tải liên kết vừa sao chép", "Click to download the copied link"));
    LINK.set(Some(link));
    UPDATE_BALLOON.set(false);
    unsafe { tray(hwnd, NIM_MODIFY, Some(&text)) };
}

/// Only the file's name: a link can carry private parameters.
fn url_name(link: &str) -> String {
    let path = link.split(['?', '#']).next().unwrap_or_default();
    winapril::downloads::names::sanitize(path.rsplit('/').next().unwrap_or_default())
}

/// Announces the downloads that have just finished.
fn download_news(hwnd: HWND) {
    let done = winapril::downloads::finished();
    if done.is_empty() {
        return;
    }
    let Some(lang) = with(|s| s.settings.language) else { return };
    let text = match done.as_slice() {
        [name] => format!("{}: {name}", lang.pick("Đã tải xong", "Download finished")),
        many => format!("{} {}", lang.pick("Đã tải xong số tệp:", "Downloads finished:"), many.len()),
    };
    LINK.set(None);
    UPDATE_BALLOON.set(false);
    DONE_BALLOON.set(true);
    unsafe { tray(hwnd, NIM_MODIFY, Some(&text)) };
}

fn report(hwnd: HWND, problems: &[String]) {
    if !problems.is_empty() {
        LINK.set(None);
        UPDATE_BALLOON.set(false);
        unsafe { tray(hwnd, NIM_MODIFY, Some(&problems.join("\n"))) };
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_HOTKEY => match wp {
                1 | 2 => capture(hwnd, wp == 2),
                3 => command(Cmd::Pause(Target::Windows), None),
                5 => command(Cmd::ClipboardOpen, None),
                6 => tools::microphone(hwnd),
                _ => open_panel(None),
            },
            SHOW => open_panel(None),
            CAPTURE => capture(hwnd, wp == 1),
            BAR_TRANSPARENCY => bar_transparency(wp.min(100) as u8),
            BATTERY => battery_news(hwnd),
            clipboard::CHANGED => {
                clipboard::popup::refresh();
                if let Some(problem) = clipboard::news() {
                    report(hwnd, &[problem]);
                }
            }
            WM_DEVICECHANGE => {
                battery::wake();
                return DefWindowProcW(hwnd, message, wp, lp);
            }
            TRAY => match lp as u32 {
                WM_LBUTTONUP => capture(hwnd, false),
                BALLOON_CLICK if UPDATE_BALLOON.get() => open_panel(Some(Page::Update)),
                BALLOON_CLICK => {
                    if let Some(link) = LINK.take() {
                        winapril::downloads::action(winapril::downloads::Action::Paste, Some(link));
                        open_panel(Some(Page::Downloads));
                        refresh();
                    } else if DONE_BALLOON.take() {
                        open_panel(Some(Page::Downloads));
                    }
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(state) = state() {
                        panel::open_tray(state);
                    }
                }
                _ => {}
            },
            UPDATE => update_news(hwnd),
            WM_DISPLAYCHANGE => {
                with(|s| s.refresh_monitors());
                sync_canvas();
                refresh();
            }
            BAR_DOWNLOAD => match wp {
                0 => command(Cmd::OpenDownloads, None),
                1 => command(Cmd::Downloads(winapril::downloads::Action::Toggle(lp as u64)), None),
                _ => {}
            },
            WM_TIMER => {
                if winapril::downloads::tick() {
                    tray(hwnd, NIM_MODIFY, None);
                    refresh();
                }
                download_news(hwnd);
                clipboard::tick();
                watch_links(hwnd);
                if update::owed() {
                    check_updates();
                }
                if update_settings().is_some_and(|(_, lang)| update::installer_gave_up(lang)) {
                    refresh();
                }
                let problems = with(|s| {
                    if s.reload_if_changed() {
                        let problems = s.apply(hwnd);
                        // a shortcut is being recorded: its keys must reach the panel
                        if panel::recording() {
                            Suite::unregister_hotkeys(hwnd);
                        }
                        return problems;
                    }
                    // Windows may have switched light/dark or battery saver
                    if !panel::busy() {
                        s.publish();
                    }
                    s.supervise()
                });
                report(hwnd, &problems.unwrap_or_default());
                sync_canvas();
                refresh();
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
            }
            WM_ENDSESSION if wp != 0 => {
                canvas::close();
                with(Suite::shutdown);
            }
            WM_DESTROY => {
                manage::quit();
                canvas::close();
                with(Suite::shutdown);
                tray(hwnd, NIM_DELETE, None);
                PostQuitMessage(0);
            }
            m if m != 0 && m == TASKBAR_CREATED.get() => {
                tray(hwnd, NIM_ADD, None);
                with(Suite::explorer_restarted);
            }
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
        0
    }
}

/// Applies to the display under the pointer, where the bar's menu or settings were used.
fn bar_transparency(value: u8) {
    let device = unsafe {
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), (&raw mut info).cast()) == 0 {
            return;
        }
        let length = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        String::from_utf16_lossy(&info.szDevice[..length])
    };
    change_displays(|s| {
        let key = s.monitors.iter().find(|m| m.device == device).map_or_else(|| s.selected.clone(), |m| m.key.clone());
        s.displays.set_transparency(&mut s.settings, &s.monitors, &key, Surface::Taskbar, value);
    });
}

fn battery_news(hwnd: HWND) {
    let Some(readings) = battery::take() else { return };
    let (now, at) = battery::now();
    let Some((notices, lang)) = with(|s| {
        let notices = s.battery.update(readings, &s.settings.battery_hidden, now, &at);
        if !notices.is_empty() {
            let _ = std::fs::write(s.paths.data.join(NOTICES), s.battery.said_text());
        }
        (notices, s.settings.language)
    }) else {
        return;
    };
    battery_show(hwnd);
    if !notices.is_empty() {
        let text: Vec<String> = notices.iter().map(|n| winapril::battery::notice_text(n, lang)).collect();
        LINK.set(None);
        UPDATE_BALLOON.set(false);
        unsafe { tray(hwnd, NIM_MODIFY, Some(&text.join("\n"))) };
    }
}

/// Gives the bar, the tray icon and an open panel what is known now.
fn battery_show(hwnd: HWND) {
    let Some((file, tip)) = with(|s| (s.battery.publish(&s.settings.battery_hidden), s.battery.tooltip(&s.settings.battery_hidden))) else { return };
    if let Some(root) = std::env::var_os("ProgramData") {
        let dir = std::path::PathBuf::from(root).join("WinRust");
        let path = dir.join("winapril-battery.txt");
        if std::fs::read_to_string(&path).ok().as_ref() != Some(&file) {
            let temp = dir.join("winapril-battery.tmp");
            let _ = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&temp, &file)).and_then(|()| std::fs::rename(&temp, &path));
        }
    }
    if TIP.with_borrow(|old| *old != tip) {
        TIP.set(tip);
        unsafe { tray(hwnd, NIM_MODIFY, None) };
    }
    refresh();
}

fn capture(hwnd: HWND, whole_screen: bool) {
    if let Some(Err(e)) = with(|s| s.capture(whole_screen)) {
        report(hwnd, &[e]);
    }
}

fn host() -> HWND {
    HOST.get() as HWND
}

/// What the panel and the tray popup show now.
fn state() -> Option<panel::State> {
    with(|s| {
        let lang = s.settings.language;
        let status = [("WinRust", s.bar.state()), ("frame-rust", s.engine_state()), ("rust-explorer", s.desktop.state())]
            .map(|(name, state)| {
                let state = match state {
                    State::Off => lang.pick("tắt", "off"),
                    State::Running => lang.pick("đang chạy", "running"),
                    State::Failed => lang.pick("lỗi", "failed"),
                };
                format!("{name}: {state}")
            })
            .to_vec();
        let shared = |name: &str| {
            let root = std::path::PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default());
            std::fs::read_to_string(root.join("WinRust").join(name)).is_ok_and(|t| t.trim() == "1")
        };
        panel::State {
            view: View {
                downloads:winapril::downloads::view(),
                library:Default::default(),
                wall: Wall::new(&s.displays, &s.settings, &s.monitors, &s.selected),
                update: update::view(lang),
                settings: s.settings.clone(),
                floating: shared("floating.txt"),
                align_left: shared("align-left.txt"),
                status,
                problems: s.conflicts.clone(),
                key_notice: s.key_notice.clone(),
                editing_key: None,
                popup: Default::default(),
                layer: None,
                pick: None,
                clipboard_problem: clipboard::problem(),
                glass: false,
                saver: theme::power().saver,
                devices: s.battery.devices.clone(),
                solid_when_maximized: shared("topbar-opaque-maximized.txt"),
                canvas: canvas_page(s),
                tools: winapril::ui::ToolsView { zones_on: tools::zones_on(), ..Default::default() },
            },
            colors: theme::current(&s.settings),
            see_through: s.monitors.iter().map(|m| (m.device.clone(), winapril::theme::opacity(s.displays.transparency(&s.settings, &m.key).panel, theme::power().saver))).collect(),
            wallpaper: s.own_wallpaper(),
            mpv: s.paths.engine.with_file_name("libmpv-2.dll"),
        }
    })
}

/// The Canvas page: the board and the displays it can be on.
fn canvas_page(s: &Suite) -> winapril::canvas::Status {
    let mut page = canvas::status();
    let chosen = winapril::canvas::choose(&s.monitors, &s.settings.canvas_display);
    for (i, m) in s.monitors.iter().filter(|m| winapril::canvas::secondary(m)).enumerate() {
        if chosen.is_some_and(|c| c.key == m.key) {
            page.chosen = i;
        }
        let number = m.device.trim_start_matches(|c: char| !c.is_ascii_digit());
        let name = s.settings.language.pick("Màn", "Display");
        page.displays.push(format!("{name} {number} · {}×{}", m.width, m.height));
    }
    page
}

/// Shows, moves or closes the Canvas board as the settings and the displays now say.
fn sync_canvas() {
    let Some(config) = with(|s| {
        let mut batteries: Vec<_> = theme::power().battery.map(|(pct, charging)| (s.settings.language.pick("Máy tính", "This computer").to_string(), Some(pct), charging)).into_iter().collect();
        batteries.extend(s.battery.devices.iter().filter(|d| !s.settings.battery_hidden.contains(&d.name)).map(|d| (d.name.clone(), d.pct, d.charging)));
        canvas::Config {
            enabled: s.settings.canvas,
            chosen: s.settings.canvas_display.clone(),
            monitors: s.monitors.clone(),
            lang: s.settings.language,
            folder: s.paths.data.clone(),
            batteries,
            wallpaper_paused: s.settings.paused,
        }
    }) else {
        return;
    };
    canvas::sync(config);
}

fn refresh() {
    if panel::any_open()
        && let Some(state) = state() {
        panel::update(&state);
    }
}

fn open_panel(page: Option<Page>) {
    if let Some(state) = state() {
        panel::open(state, page);
    }
}

fn change(f: impl FnOnce(&mut Settings)) {
    let problems = with(|s| {
        f(&mut s.settings);
        s.save();
        s.apply(host())
    });
    report(host(), &problems.unwrap_or_default());
    sync_canvas();
    refresh();
}

/// Writes a WinRust bar option to the file WinRust reads.
fn bar_option(name: &str, on: bool) {
    if let Some(root) = std::env::var_os("ProgramData") {
        let dir = std::path::PathBuf::from(root).join("WinRust");
        let temp = dir.join("winapril-option.tmp");
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&temp, if on { "1" } else { "0" }))
            .and_then(|()| std::fs::rename(&temp, dir.join(name)));
        match written {
            Ok(()) => unsafe {
                PostMessageW(HWND_BROADCAST, RegisterWindowMessageW(wide("WinRustStyleChanged").as_ptr()), 0, 0);
            },
            Err(e) => report(host(), &[format!("{name}: {e}")]),
        }
    }
}

/// Registers the global shortcuts, or lets go of them while the user presses a new one.
pub(crate) fn hotkeys(on: bool) {
    with(|s| {
        s.key_notice.clear();
        if on {
            s.register_hotkeys(host());
        } else {
            Suite::unregister_hotkeys(host());
        }
    });
}

/// A key pressed while shortcut `index` is recorded. True when the recording is over;
/// otherwise the panel says why and waits for another key.
pub(crate) fn record(index: usize, press: Press) -> bool {
    let answer = with(|s| {
        let lang = s.settings.language;
        let refused = match press {
            Press::Wait => return None,
            Press::Cancel => Ok(false),
            Press::Shortcut(text) => s.assign(host(), index, &text).map(|()| true),
            Press::NeedsModifier(key) => Err(format!("{} {key}", lang.pick("Cần giữ Ctrl, Alt, Shift hoặc Win cùng phím", "Hold Ctrl, Alt, Shift or Win with"))),
            Press::ReleasedEarly => Err(lang.pick("Chưa đổi phím: nhả PrtSc trước Ctrl/Alt/Shift/Win. Muốn PrtSc đơn, nhấn lại.", "Not changed: release PrtSc before Ctrl/Alt/Shift/Win. For PrtSc alone, press it again.").into()),
            Press::Unsupported => Err(lang.pick("Phím này không dùng làm phím tắt được", "This key cannot be a shortcut").into()),
        };
        Some(match refused {
            Ok(changed) => {
                s.key_notice.clear();
                Ok(changed)
            }
            Err(why) => {
                s.key_notice = why;
                Err(())
            }
        })
    })
    .flatten();
    match answer {
        Some(Ok(true)) => change(|_| {}),
        Some(Ok(false)) => hotkeys(true),
        _ => return false,
    }
    true
}

/// Puts the parts back to what is saved, after a preview that was not kept.
pub(crate) fn republish() {
    with(|s| s.publish());
}

/// The colours follow the slider before it is let go; the change is saved then.
pub(crate) fn preview_transparency(surface: Surface, value: u8) {
    with(|s| {
        let (mut settings, mut displays) = (s.settings.clone(), s.displays.clone());
        displays.set_transparency(&mut settings, &s.monitors, &s.selected, surface, value);
        s.publish_as(&settings, &displays)
    });
}

pub(crate) fn command(cmd: Cmd, value: Option<u8>) {
    let Some(state) = state() else { return };
    let lang = state.view.settings.language;
    // file dialogs run outside of `with`: their message loop keeps ticking the suite
    let pick = |target: Target, live: bool| {
        let (title, filter) = if live {
            (lang.pick("Chọn video hoặc trang web", "Choose a video or web page"), "Video, web|*.mp4;*.webm;*.mkv;*.mov;*.avi;*.gif;*.html;project.json")
        } else {
            (lang.pick("Chọn ảnh nền", "Choose a background picture"), "*.jpg;*.png;*.bmp|*.jpg;*.jpeg;*.png;*.bmp")
        };
        if let Some(path) = sys::pick_file(panel::owner(), title, filter) {
            let background = if live { Background::Live(path) } else { Background::Image(path) };
            set_background(target, background);
        }
    };
    match cmd {
        Cmd::Library(a)=>library::action(a,&state.view.settings),
        Cmd::Canvas(winapril::canvas::Action::Monitor(index)) => {
            let key = with(|s| s.monitors.iter().filter(|m| winapril::canvas::secondary(m)).nth(usize::from(index)).map(|m| m.key.clone()));
            if let Some(Some(key)) = key {
                change(|s| s.canvas_display = key);
            }
        }
        // handled by the panel, which has the line being typed
        Cmd::EntryDone | Cmd::EntryCancel | Cmd::EntryPaste => {}
        Cmd::Canvas(action) => {
            canvas::action(panel::owner(), action, value.unwrap_or(0), lang);
            refresh();
        }
        Cmd::Accent(accent) => change(|s| s.accent = accent),
        Cmd::Mode => change(|s| s.mode = s.mode.next()),
        Cmd::Language => change(|s| s.language = if s.language == Lang::Vi { Lang::En } else { Lang::Vi }),
        Cmd::Transparency(surface) => {
            if let Some(value) = value {
                change_displays(|s| s.displays.set_transparency(&mut s.settings, &s.monitors, &s.selected, surface, value));
            }
        }
        Cmd::TransparencyAll => change_displays(|s| s.displays.transparency_to_all(&mut s.settings, &s.selected)),
        Cmd::Volume => {
            if let Some(volume) = value {
                change_displays(|s| s.displays.set_volume(&mut s.settings, &s.monitors, &s.selected, volume));
            }
        }
        Cmd::Layout(layout) => change_displays(|s| s.displays.set_layout(&mut s.settings, layout, &s.selected)),
        Cmd::Screen(index) => {
            with(|s| {
                if let Some(m) = s.monitors.get(index) {
                    s.selected = m.key.clone();
                }
            });
            refresh();
        }
        Cmd::Identify => {
            if let Some(monitors) = with(|s| s.monitors.clone()) {
                identify::show(&monitors);
            }
        }
        Cmd::Menu(target) => {
            let background = state.view.wall.chosen(&state.view.settings);
            let background = if target == Target::Windows { background.windows } else { background.winapril };
            let paused = if target == Target::Windows { state.view.settings.paused } else { state.view.settings.winapril_paused };
            let mut labels = vec![lang.pick("Chọn ảnh…", "Choose picture…"), lang.pick("Chọn video…", "Choose video…"), lang.pick("Bỏ chọn", "Remove")];
            if matches!(background, Background::Live(_)) {
                labels.push(if paused { lang.pick("Tiếp tục chuyển động", "Resume motion") } else { lang.pick("Tạm dừng chuyển động", "Pause motion") });
            }
            match sys::menu(panel::owner(), &labels) {
                Some(0) => pick(target, false),
                Some(1) => pick(target, true),
                Some(2) => set_background(target, Background::Keep),
                Some(_) => command(Cmd::Pause(target), None),
                None => {}
            }
        }
        Cmd::Pause(Target::Windows) => change(|s| s.paused = !s.paused),
        Cmd::Pause(Target::WinApril) => change(|s| s.winapril_paused = !s.winapril_paused),
        Cmd::Flip(switch) => match switch {
            Switch::WinAprilShell => change(|s| s.taskbar = if s.taskbar == Taskbar::WinApril { Taskbar::Windows } else { Taskbar::WinApril }),
            Switch::DesktopIcons => change(|s| s.desktop_icons = !s.desktop_icons),
            Switch::Autostart => change(|s| s.autostart = !s.autostart),
            Switch::PauseFullscreen => change_displays(|s| {
                let all = if s.monitors.is_empty() { s.settings.pause_fullscreen } else { s.monitors.iter().all(|m| s.displays.pauses(&s.settings, &m.key)) };
                s.displays.set_pause_all(&mut s.settings, !all);
            }),
            Switch::PauseDisplay => change_displays(|s| {
                let on = !s.displays.pauses(&s.settings, &s.selected);
                s.displays.set_pause(&mut s.settings, &s.monitors, &s.selected, on);
            }),
            Switch::PauseBattery => change(|s| s.pause_battery = !s.pause_battery),
            Switch::PauseSaver => change(|s| s.pause_saver = !s.pause_saver),
            Switch::Canvas => change(|s| s.canvas = !s.canvas),
            Switch::Clipboard => change(|s| s.clipboard = !s.clipboard),
            Switch::ClipboardSecrets => change(|s| s.clipboard_skip_secrets = !s.clipboard_skip_secrets),
            Switch::DownloadClipboard => change(|s| s.download_clipboard = !s.download_clipboard),
            Switch::Floating => {
                bar_option("floating.txt", !state.view.floating);
                refresh();
            }
            Switch::AlignLeft => {
                bar_option("align-left.txt", !state.view.align_left);
                refresh();
            }
        },
        Cmd::Capture(whole) => capture(host(), whole),
        Cmd::ClearKey(index) => {
            with(|s| {
                let done = s.assign(host(), index, "none");
                s.key_notice = done.err().unwrap_or_default();
            });
            change(|_| {});
        }
        Cmd::ResetKeys => change(|s| {
            let d = Settings::default();
            (s.capture_key, s.screen_key, s.pause_key, s.panel_key, s.clipboard_key) = (d.capture_key, d.screen_key, d.pause_key, d.panel_key, d.clipboard_key);
            s.mic_key = d.mic_key;
        }),
        Cmd::ManageApps => manage::apps(&state.view.settings, state.colors.light),
        Cmd::OpenExplorer => {
            let opened = with(|s| Command::new(&s.paths.explorer).env("WINAPRIL_MANAGED", "1").spawn().is_ok());
            if opened == Some(false) {
                report(host(), &["rust-explorer.exe".into()]);
            }
        }
        // Win+D
        Cmd::ShowDesktop => unsafe {
            for (vk, flags) in [(VK_LWIN, 0), (b'D' as u16, 0), (b'D' as u16, KEYEVENTF_KEYUP), (VK_LWIN, KEYEVENTF_KEYUP)] {
                keybd_event(vk as u8, 0, flags, 0);
            }
        },
        Cmd::RestartParts => {
            with(Suite::restart);
            change(|_| {});
        }
        Cmd::SettingsFile => {
            with(|s| Command::new("notepad.exe").arg(s.paths.settings()).spawn().is_ok());
        }
        Cmd::Restore(autostart_off) => {
            if confirm_restore(lang, autostart_off) {
                change_displays(|s| {
                    s.settings.taskbar = Taskbar::Windows;
                    s.displays.clear_windows(&mut s.settings);
                    s.settings.autostart &= !autostart_off;
                })
            }
        }
        Cmd::OpenPanel => open_panel(None),
        Cmd::PenColor(color) => change(|s| s.pen_color = color),
        // dialogs, like the file one, run outside of `with`
        Cmd::PenCustom => {
            if let Some(color) = sys::pick_color(panel::owner(), state.view.settings.pen_color) {
                change(|s| s.pen_color = color);
            }
        }
        Cmd::Thickness => change(|s| s.pen_thickness = value.unwrap_or(s.pen_thickness).max(1)),
        Cmd::Folder => {
            if let Some(folder) = sys::pick_folder(panel::owner(), lang.pick("Chọn thư mục lưu ảnh chụp", "Choose where screenshots are saved")) {
                change(|s| s.save_folder = folder);
            }
        }
        Cmd::FolderDefault => change(|s| s.save_folder.clear()),
        Cmd::ToolShow(position) => change(|s| s.toolbar.flip(position)),
        Cmd::ToolShift(position, later) => change(|s| s.toolbar.shift(position, later)),
        Cmd::ToolReset => change(|s| s.toolbar = Default::default()),
        Cmd::OpenUpdate => open_panel(Some(Page::Update)),
        Cmd::DeviceShow(index) => {
            let Some(name) = with(|s| s.battery.devices.get(index).map(|d| d.name.clone())).flatten() else { return };
            change(|s| {
                match s.battery_hidden.iter().position(|n| *n == name) {
                    Some(i) => {
                        s.battery_hidden.remove(i);
                    }
                    None => s.battery_hidden.push(name),
                }
            });
            battery_show(host());
        }
        Cmd::OpenDownloads => open_panel(Some(Page::Downloads)),
        Cmd::Downloads(a) => {downloads::apply(a, lang);refresh();},
        Cmd::CheckUpdate => {
            // asked for: a skipped version counts again
            change(|s| s.skipped_version.clear());
            check_updates();
        }
        Cmd::UpdateNow => {
            update::download();
            refresh();
        }
        Cmd::UpdateLater => {
            update::later();
            refresh();
        }
        Cmd::UpdateSkip => {
            if let Some(version) = update::skip() {
                change(|s| s.skipped_version = version);
            }
        }
        Cmd::ReleasePage => {
            if let Some(url) = update::release_page() {
                sys::open_github(&url);
            }
        }
        Cmd::ClipboardOpen => {
            // never switched on and nothing kept: the page that switches it on
            if clipboard::available() {
                clipboard::popup::toggle(&state.view.settings);
            } else {
                open_panel(Some(Page::Clipboard));
            }
        }
        Cmd::ClipboardPause => change(|s| s.clipboard_paused = !s.clipboard_paused),
        Cmd::ClipboardClear => {
            if let Some(all) = clipboard::ask_clear(panel::owner(), lang) {
                clipboard::clear(all);
                refresh();
            }
        }
        Cmd::ClipboardAdd => {
            if let Some(path) = sys::pick_file(panel::owner(), lang.pick("Chọn ứng dụng không lưu bản sao", "Choose a program to leave out"), "*.exe|*.exe") {
                let name = winapril::clipboard::rules::program_name(&path);
                change(|s| {
                    if !s.clipboard_excluded.contains(&name) && s.clipboard_excluded.len() < winapril::ui::EXCLUDED_SHOWN {
                        s.clipboard_excluded.push(name);
                    }
                });
            }
        }
        Cmd::ClipboardRemove(index) => change(|s| {
            if index < s.clipboard_excluded.len() {
                s.clipboard_excluded.remove(index);
            }
        }),
        Cmd::ClipboardDefaults => change(|s| s.clipboard_excluded = Settings::default().clipboard_excluded),
        // handled by the popup itself
        Cmd::Clip(_) => {}
        Cmd::Exit => unsafe {
            DestroyWindow(host());
        },
        // handled by the window itself
        Cmd::Navigation | Cmd::Maximize | Cmd::Go(_) | Cmd::Minimize | Cmd::Close | Cmd::EditKey(_) | Cmd::Search | Cmd::Appearance | Cmd::GlassView(_) => {}
        Cmd::Wallpaper(_) | Cmd::List(_) | Cmd::Layer(_) | Cmd::Pick(_) | Cmd::ApplyPick | Cmd::CancelPick | Cmd::Tool(_) => {}
    }
}

/// A change to the per-display choices, which live beside the settings.
fn change_displays(f: impl FnOnce(&mut Suite)) {
    let problems = with(|s| {
        f(s);
        s.save_displays();
        s.save();
        s.apply(host())
    });
    report(host(), &problems.unwrap_or_default());
    refresh();
}

/// Sets a background on the chosen display, or on all of them when the layout shares one.
fn set_background(target: Target, value: Background) {
    change_displays(|s| s.displays.assign(&mut s.settings, &s.monitors, &s.selected, target, value));
}

/// The same for the display at `index` of the list the panel shows.
pub(crate) fn assign_screen(index: usize, target: Target, value: Background) {
    let chosen = with(|s| s.monitors.get(index).map(|m| s.selected = m.key.clone()).is_some());
    if chosen == Some(true) {
        set_background(target, value);
    }
}
