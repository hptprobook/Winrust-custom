//! The host window: tray icon, shortcuts, timer, and what the WinApril windows ask for.
mod desktop;
mod display;
mod identify;
mod library;

mod frames;
mod http;
mod paint;
mod panel;
mod suite;
mod switch;
mod sys;
mod theme;
mod update;
mod video;

use winapril::{
    hotkey::Press,
    settings::{Background, Settings, Taskbar},
    text::Lang,
    ui::{Cmd, Page, Switch, Target, View, Wall},
};
use std::{cell::Cell, cell::RefCell, process::Command, ptr::null_mut};
use suite::{Paths, State, Suite};
use sys::wide;
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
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
const BALLOON_CLICK: u32 = WM_USER + 5;

thread_local! {
    static SUITE: RefCell<Option<Suite>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static HOST: Cell<isize> = const { Cell::new(0) };
    /// The last balloon was about an update: clicking it opens that page.
    static UPDATE_BALLOON: Cell<bool> = const { Cell::new(false) };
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
    if args.first().is_some_and(|x| x == "--display-guard") {
        return display::guard(&args);
    }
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
            let _ = display::restore();
            suite::restore_shell(&paths);
            suite::restore_wallpaper(&paths);
            return;
        }
        _ => {}
    }
    unsafe {
        let mutex = wide(r"Local\WinApril");
        CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // an autostart must stay quiet; a start by hand has no other window to show
            let host = sys::find_window(CLASS, None);
            if !host.is_null() {
                AllowSetForegroundWindow(sys::window_pid(host));
                PostMessageW(host, SHOW, 0, 0);
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // left over from a host and guard that both died
        let _ = display::restore();
        display::init();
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
        with(|s|library::init(&s.settings));
        tray(hwnd, NIM_ADD, None);
        let problems = with(|s| s.apply(hwnd)).unwrap_or_default();
        report(hwnd, &problems);
        if first {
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
        fill(&mut data.szTip, "WinApril");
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

fn report(hwnd: HWND, problems: &[String]) {
    if !problems.is_empty() {
        UPDATE_BALLOON.set(false);
        unsafe { tray(hwnd, NIM_MODIFY, Some(&problems.join("\n"))) };
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_HOTKEY => match wp {
                1 | 2 => capture(hwnd, wp == 2),
                5=>command(Cmd::Display(winapril::profiles::Action::Apply),None),
                6=>command(Cmd::Display(winapril::profiles::Action::Undo),None),
                3 => command(Cmd::Pause(Target::Windows), None),
                _ => open_panel(None),
            },
            SHOW => open_panel(None),
            CAPTURE => capture(hwnd, wp == 1),
            TRAY => match lp as u32 {
                WM_LBUTTONUP => capture(hwnd, false),
                BALLOON_CLICK if UPDATE_BALLOON.get() => open_panel(Some(Page::Update)),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(state) = state() {
                        panel::open_tray(state);
                    }
                }
                _ => {}
            },
            UPDATE => update_news(hwnd),
            WM_DISPLAYCHANGE => {
                display::rescan();
                with(|s| s.refresh_monitors());
                refresh();
            }
            WM_TIMER => {
                if let Some(l)=with(|s|s.settings.language){display::tick(l)}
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
                refresh();
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
            }
            WM_ENDSESSION if wp != 0 => {
                with(Suite::shutdown);
            }
            WM_DESTROY => {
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
                display:display::view(),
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
            },
            colors: theme::current(&s.settings),
            see_through: s.monitors.iter().map(|m| (m.device.clone(), theme::alpha(&s.settings, s.displays.transparency(&s.settings, &m.key)))).collect(),
            wallpaper: s.own_wallpaper(),
            mpv: s.paths.engine.with_file_name("libmpv-2.dll"),
        }
    })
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

/// The colours follow the slider before it is let go; the change is saved then.
pub(crate) fn preview_transparency(value: u8) {
    with(|s| {
        let (mut settings, mut displays) = (s.settings.clone(), s.displays.clone());
        displays.set_transparency(&mut settings, &s.monitors, &s.selected, value);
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
        Cmd::Display(a) => {
            display::action(a, lang);
            refresh();
        }
        Cmd::Accent(accent) => change(|s| s.accent = accent),
        Cmd::Mode => change(|s| s.mode = s.mode.next()),
        Cmd::Language => change(|s| s.language = if s.language == Lang::Vi { Lang::En } else { Lang::Vi }),
        Cmd::Transparency => {
            if let Some(value) = value {
                change_displays(|s| s.displays.set_transparency(&mut s.settings, &s.monitors, &s.selected, value));
            }
        }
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
            s.gaming_key = d.gaming_key;
            s.restore_key = d.restore_key;
            (s.capture_key, s.screen_key, s.pause_key, s.panel_key) = (d.capture_key, d.screen_key, d.pause_key, d.panel_key);
        }),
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
        Cmd::Restore(autostart_off) => change_displays(|s| {
            s.settings.taskbar = Taskbar::Windows;
            s.displays.clear_windows(&mut s.settings);
            s.settings.autostart &= !autostart_off;
        }),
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
        Cmd::Exit => unsafe {
            DestroyWindow(host());
        },
        // handled by the window itself
        Cmd::Go(_) | Cmd::Minimize | Cmd::Close | Cmd::EditKey(_) | Cmd::Search | Cmd::Appearance => {}
        Cmd::Wallpaper(_) | Cmd::LayerMenu | Cmd::LayoutMenu | Cmd::ProfileMenu | Cmd::Pick(_) | Cmd::ApplyPick | Cmd::CancelPick => {}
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
