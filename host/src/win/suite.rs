//! The running state: what is on, what crashed, and how Windows gets back to normal.

use super::{
    clipboard,
    desktop,
    frames::Stream,
    screens,
    sys::{self, Job},
    theme,
};
use winapril::{
    capture::{self, Pen},
    displays::{self, Desktop, Displays, Monitor},
    original::Original,
    files,
    hotkey::{self, Conflict},
    plan::{EngineGate, Gate, Plan, Restarts, plan},
    settings::{Settings, Taskbar},
};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOG_LIMIT: u64 = 1 << 20;
/// A runaway wallpaper is ended (and restarted within the limit) before it takes the machine.
const ENGINE_MEMORY: usize = 2 << 30;

/// Where the parts are (next to the host) and where the user's files are.
pub struct Paths {
    pub exe: PathBuf,
    pub bar: PathBuf,
    pub explorer: PathBuf,
    pub engine: PathBuf,
    pub capture: PathBuf,
    pub data: PathBuf,
}

impl Paths {
    pub fn new() -> Paths {
        let exe = std::env::current_exe().unwrap_or_default();
        let root = exe.parent().map(PathBuf::from).unwrap_or_default();
        let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
        let data = appdata.join("WinApril");
        // settings and recovery files saved while the app was called Dragon Desktop
        if !data.exists() {
            let _ = std::fs::rename(appdata.join("DragonDesktop"), &data);
        }
        Paths {
            bar: root.join(r"shell\topbar.exe"),
            explorer: root.join(r"shell\rust-explorer.exe"),
            engine: root.join(r"engine\frame-tools.exe"),
            capture: root.join(r"capture\flameshot.exe"),
            exe,
            data,
        }
    }

    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.ini")
    }
    /// Present while the WinRust shell is up: Windows' taskbar has to be given back.
    pub fn shell_marker(&self) -> PathBuf {
        self.data.join("shell.lock")
    }
    /// The Windows background from before our picture.
    fn wallpaper_backup(&self) -> PathBuf {
        self.data.join("wallpaper.bak")
    }
}

/// Stops the shell parts and gives the taskbar back. Safe to call when nothing runs.
pub fn restore_shell(paths: &Paths) {
    let bar = sys::find_window("topbar", None);
    if !bar.is_null() {
        unsafe { PostMessageW(bar, WM_CLOSE, 0, 0) };
        let until = Instant::now() + Duration::from_secs(3);
        while !sys::find_window("topbar", None).is_null() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        sys::kill_window_owner(sys::find_window("topbar", None));
    }
    sys::kill_window_owner(sys::find_window("Progman", Some("rs-desktop")));
    if paths.bar.exists() {
        let _ = Command::new(&paths.bar).arg("--restore").status();
    }
    let _ = std::fs::remove_file(paths.shell_marker());
}

pub fn restore_wallpaper(paths: &Paths) {
    if let Ok(old) = std::fs::read_to_string(paths.wallpaper_backup()) {
        if !desktop::restore(&Original::parse(&old)) {
            log_line(&paths.data.join("engine.log"), "the previous wallpaper was not fully restored");
        }
        let _ = std::fs::remove_file(paths.wallpaper_backup());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Off,
    Running,
    /// Missing, or it stopped too often.
    Failed,
}

#[derive(Default)]
pub struct Part {
    child: Option<Child>,
    args: Vec<String>,
    restarts: Restarts,
    failed: bool,
    /// Where the part's messages and its ends are written, when it keeps a log.
    log: Option<PathBuf>,
}

/// One line of the local log, which starts over once it is large.
pub fn log_line(path: &Path, line: &str) {
    if let Some(mut file) = open_log(path) {
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs());
        let _ = writeln!(file, "[{time}] {line}");
    }
}

fn open_log(path: &Path) -> Option<File> {
    let large = std::fs::metadata(path).is_ok_and(|m| m.len() > LOG_LIMIT);
    OpenOptions::new().create(true).write(true).truncate(large).append(!large).open(path).ok()
}

impl Part {
    pub fn state(&self) -> State {
        match (&self.child, self.failed) {
            (_, true) => State::Failed,
            (Some(_), _) => State::Running,
            _ => State::Off,
        }
    }

    /// Brings the part to `want`. Returns true when it has just been given up.
    fn keep(&mut self, exe: &PathBuf, want: Option<&[String]>, env: &[(&str, &str)], job: Option<&Job>) -> bool {
        let ended = self.child.as_mut().and_then(|c| c.try_wait().map_or(Some(None), |s| s.map(Some)));
        if let Some(status) = ended {
            if let Some(log) = &self.log {
                log_line(log, &format!("ended: {}", status.map_or("?".into(), |s| s.to_string())));
            }
            self.child = None;
        }
        let Some(args) = want else {
            self.stop();
            self.args.clear();
            self.restarts.reset();
            self.failed = false;
            return false;
        };
        if self.args != args {
            self.stop();
            self.args = args.to_vec();
            self.restarts.reset();
            self.failed = false;
        }
        if self.child.is_some() || self.failed {
            return false;
        }
        // the first start counts too: a part that dies at once is tried three times
        let child = self.restarts.allow(Instant::now()).then(|| {
            let mut command = Command::new(exe);
            command.args(args).envs(env.iter().copied()).creation_flags(CREATE_NO_WINDOW | if job.is_some() { BELOW_NORMAL_PRIORITY_CLASS } else { 0 });
            if let Some(dir) = exe.parent() {
                command.current_dir(dir);
            }
            if let Some(file) = self.log.as_deref().and_then(open_log)
                && let Ok(errors) = file.try_clone()
            {
                command.stdin(Stdio::null()).stdout(file).stderr(errors);
            }
            if let Some(log) = &self.log {
                log_line(log, &format!("start: {}", args.join(" ")));
            }
            command.spawn().inspect_err(|e| if let Some(log) = &self.log { log_line(log, &format!("start failed: {e}")) }).ok()
        });
        match child.flatten() {
            Some(child) => {
                if let Some(job) = job {
                    job.adopt(&child);
                }
                self.child = Some(child);
                false
            }
            None => {
                self.failed = true;
                true
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A wallpaper process and the display it draws on (empty: all of them).
struct Wallpaper {
    key: String,
    part: Part,
    job: Job,
}

pub struct Suite {
    pub paths: Paths,
    pub settings: Settings,
    saved: Option<SystemTime>,
    pub bar: Part,
    pub desktop: Part,
    engines: Vec<Wallpaper>,
    pub displays: Displays,
    /// The connected displays.
    pub monitors: Vec<Monitor>,
    /// The display the panel is editing.
    pub selected: String,
    capture_job: Job,
    /// Running captures and the pen each was started with.
    captures: Vec<(Child, Pen)>,
    gate: EngineGate,
    /// The Windows wallpaper we put up.
    wallpaper: Desktop,
    /// The videos behind the WinRust panels.
    frames: Vec<Stream>,
    pub conflicts: Vec<String>,
    /// Why the key just pressed was not taken.
    pub key_notice: String,
    pub battery: winapril::battery::Store,
}

impl Suite {
    pub fn new(paths: Paths) -> Suite {
        let _ = std::fs::create_dir_all(&paths.data);
        let text = std::fs::read_to_string(paths.settings()).ok();
        let mut settings = Settings::parse(text.as_deref().unwrap_or(""));
        // a pen chosen inside Flameshot before the panel had one stays
        if !text.as_deref().is_some_and(|t| t.contains("pen_color=")) {
            let (color, thickness) = capture::read_pen(&std::fs::read_to_string(paths.data.join("capture.ini")).unwrap_or_default());
            settings.pen_color = color.unwrap_or(settings.pen_color);
            settings.pen_thickness = thickness.unwrap_or(settings.pen_thickness);
        }
        let said = std::fs::read_to_string(paths.data.join(super::NOTICES)).unwrap_or_default();
        let mut suite = Suite {
            paths,
            settings,
            saved: None,
            bar: Part::default(),
            desktop: Part::default(),
            engines: Vec::new(),
            displays: Displays::default(),
            monitors: Vec::new(),
            selected: String::new(),
            capture_job: Job::new(0, true),
            captures: Vec::new(),
            gate: EngineGate::default(),
            wallpaper: Desktop::Keep,
            frames: Vec::new(),
            conflicts: Vec::new(),
            key_notice: String::new(),
            battery: Default::default(),
        };
        suite.battery.load_said(&said);
        // 0.2.0 kept a sign-in client ID: writing the file again drops it and keeps every choice
        if text.as_deref().is_none_or(|t| t.contains("github_client_id=")) {
            suite.save();
        } else {
            suite.saved = suite.modified();
        }
        suite.load_displays();
        suite.refresh_monitors();
        suite
    }

    fn load_displays(&mut self) {
        let file = self.paths.data.join(displays::FILE);
        match Displays::parse(std::fs::read_to_string(&file).ok().as_deref()) {
            Some(d) => self.displays = d,
            // set aside, so that saving cannot destroy what a person may still repair
            None => {
                let _ = std::fs::rename(&file, file.with_extension("bad"));
                log_line(&self.paths.data.join("engine.log"), "the per-display wallpaper file was damaged");
            }
        }
    }

    pub fn save_displays(&self) {
        if let Err(e) = files::write(&self.paths.data.join(displays::FILE), &self.displays) {
            log_line(&self.paths.data.join("engine.log"), &format!("per-display choices not saved: {e}"));
        }
    }

    /// An empty answer (a mode change in progress) keeps the displays already known.
    pub fn refresh_monitors(&mut self) {
        let found = displays::monitors(&screens::list());
        if !found.is_empty() {
            self.monitors = found;
        }
        if !self.monitors.iter().any(|m| m.key == self.selected) {
            self.selected = self.monitors.first().map(|m| m.key.clone()).unwrap_or_default();
        }
    }

    fn modified(&self) -> Option<SystemTime> {
        std::fs::metadata(self.paths.settings()).and_then(|m| m.modified()).ok()
    }

    pub fn save(&mut self) {
        let _ = std::fs::write(self.paths.settings(), self.settings.text());
        self.saved = self.modified();
    }

    /// True when the file was edited outside (by hand, or by another part of the suite).
    pub fn reload_if_changed(&mut self) -> bool {
        let now = self.modified();
        if now == self.saved {
            return false;
        }
        let Ok(text) = std::fs::read_to_string(self.paths.settings()) else { return false };
        self.saved = now;
        self.settings = Settings::parse(&text);
        true
    }

    fn suspended(&self) -> bool {
        let power = theme::power();
        (self.settings.pause_battery && power.on_battery) || (self.settings.pause_saver && power.saver)
    }

    fn plan(&self) -> Plan {
        plan(&self.settings, &self.displays, &self.monitors, &self.paths.data.join("engine.json").to_string_lossy(), self.suspended())
    }

    pub fn engine_state(&self) -> State {
        let states: Vec<State> = self.engines.iter().map(|e| e.part.state()).collect();
        if states.contains(&State::Failed) {
            State::Failed
        } else if states.contains(&State::Running) {
            State::Running
        } else {
            State::Off
        }
    }

    /// Writes the colours and pictures the WinRust panels use.
    pub fn publish(&self) -> bool {
        self.publish_as(&self.settings, &self.displays)
    }

    pub fn publish_as(&self, settings: &Settings, displays: &Displays) -> bool {
        let see_through = displays.see_through(settings, &self.monitors);
        // "Manage apps" is its own process and follows along
        super::manage::theme(settings.accent, theme::current(settings).light);
        theme::publish(settings, &displays.panels(settings, &self.monitors, false, None).own, &see_through)
    }

    /// The Windows wallpaper the user had, also while ours is up.
    pub fn own_wallpaper(&self) -> String {
        std::fs::read_to_string(self.paths.wallpaper_backup()).map_or_else(|_| sys::wallpaper(), |text| Original::parse(&text).path)
    }

    /// Applies everything a settings change may touch. Returns new problems to tell the user.
    pub fn apply(&mut self, hwnd: HWND) -> Vec<String> {
        sys::set_autostart(self.settings.autostart.then_some(self.paths.exe.as_path()));
        self.write_bar_language();
        let published = self.publish();
        let told = self.register_hotkeys(hwnd);
        let mut problems = self.supervise();
        problems.extend(told);
        if clipboard::apply(&self.settings, hwnd) {
            self.settings.clipboard_imported = true;
            self.save();
        }
        problems.extend(clipboard::news());
        if !published {
            problems.push(self.settings.language.pick("Không ghi được tệp màu chủ đề", "Cannot write the theme file").into());
        }
        problems
    }

    /// WinRust keeps its language in its own file, shared by all its programs.
    fn write_bar_language(&self) {
        if let Some(root) = std::env::var_os("ProgramData") {
            let dir = PathBuf::from(root).join("WinRust");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("lang.txt"), self.settings.language.code());
        }
    }

    fn keys(&self) -> [&str; 6] {
        let s = &self.settings;
        [&s.capture_key, &s.screen_key, &s.pause_key, &s.panel_key, &s.clipboard_key, &s.mic_key]
    }

    /// The keys to take from Windows: the clipboard's only while its history is on.
    fn wanted_keys(&self) -> [&str; 6] {
        let mut keys = self.keys();
        if !self.settings.clipboard {
            keys[4] = "none";
        }
        keys
    }

    pub fn unregister_hotkeys(hwnd: HWND) {
        for id in 1..=6 {
            unsafe { UnregisterHotKey(hwnd, id) };
        }
    }

    /// WinRust's shortcut file, while its taskbar is wanted.
    fn winrust_shortcuts(&self) -> Option<String> {
        (self.settings.taskbar == Taskbar::WinApril).then(|| {
            let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
            std::fs::read_to_string(appdata.join(r"WinRust\shortcuts.txt")).unwrap_or_default()
        })
    }

    fn explain(&self, conflict: Conflict) -> String {
        let lang = self.settings.language;
        match conflict {
            Conflict::Invalid(k) => format!("{}: {k}", lang.pick("Phím tắt không hợp lệ", "Invalid shortcut")),
            Conflict::Duplicate(k) => format!("{}: {k}", lang.pick("Hai lệnh dùng chung phím", "Two commands use the same key")),
            Conflict::WinRust(k, id) => format!("{k} {} {id}", lang.pick("đã được WinRust dùng cho", "is used by WinRust for")),
        }
    }

    fn held(&self, key: &str) -> String {
        format!("{key}: {}", self.settings.language.pick("Windows hoặc chương trình khác đang giữ phím này", "Windows or another program holds this key"))
    }

    /// Makes `text` shortcut `index` when no other command and no other program has it.
    /// On failure the old keys stay in the settings. Leaves the global keys unregistered.
    pub fn assign(&mut self, hwnd: HWND, index: usize, text: &str) -> Result<(), String> {
        hotkey::check(index, text, &self.keys(), self.winrust_shortcuts().as_deref()).map_err(|c| self.explain(c))?;
        Self::unregister_hotkeys(hwnd);
        if let Ok(Some(key)) = hotkey::parse(text) {
            let id = index as i32 + 1;
            if unsafe { RegisterHotKey(hwnd, id, key.mods | MOD_NOREPEAT, key.vk) } == 0 {
                return Err(self.held(text));
            }
            unsafe { UnregisterHotKey(hwnd, id) };
        }
        let s = &mut self.settings;
        if let Some(slot) = [&mut s.capture_key, &mut s.screen_key, &mut s.pause_key, &mut s.panel_key, &mut s.clipboard_key, &mut s.mic_key].into_iter().nth(index) {
            *slot = text.into();
        }
        Ok(())
    }

    pub fn register_hotkeys(&mut self, hwnd: HWND) -> Vec<String> {
        let (keys, conflicts) = hotkey::resolve(self.wanted_keys(), self.winrust_shortcuts().as_deref());
        let mut told: Vec<String> = conflicts.into_iter().map(|c| self.explain(c)).collect();
        Self::unregister_hotkeys(hwnd);
        for (i, key) in keys.iter().enumerate() {
            if let Some(k) = key
                && unsafe { RegisterHotKey(hwnd, i as i32 + 1, k.mods | MOD_NOREPEAT, k.vk) } == 0
            {
                told.push(self.held(self.keys()[i]));
            }
        }
        self.conflicts = told.clone();
        told
    }

    /// Called on every tick: starts, stops and restarts the parts.
    pub fn supervise(&mut self) -> Vec<String> {
        let want = self.plan();
        let lang = self.settings.language;
        let env = [("WINAPRIL_MANAGED", "1"), ("WINAPRIL_LANG", lang.code())];
        let mut problems = Vec::new();
        let gave_up = |name: &str| format!("{name}: {}", lang.pick("không chạy được (thiếu tệp hoặc dừng liên tục)", "cannot run (missing file or keeps stopping)"));

        let shell_was_up = self.paths.shell_marker().exists();
        if want.bar && !shell_was_up && self.paths.bar.exists() {
            let _ = std::fs::write(self.paths.shell_marker(), "1");
            // gives Windows' taskbar back if the host itself dies
            let _ = Command::new(&self.paths.exe).args(["--guard", &std::process::id().to_string()]).spawn();
        }
        let none: [String; 0] = [];
        if self.bar.keep(&self.paths.bar, want.bar.then_some(&none[..]), &env, None) {
            problems.push(gave_up("WinRust"));
        }
        self.stream();
        let desktop_args = ["--desktop".to_string()];
        let icons = want.desktop_icons && self.bar.state() == State::Running;
        if self.desktop.keep(&self.paths.explorer, icons.then_some(&desktop_args[..]), &env, None) {
            problems.push(gave_up("rust-explorer"));
        }
        // no bar (off, or given up): Windows gets its taskbar back
        if self.bar.state() != State::Running && self.paths.shell_marker().exists() {
            self.desktop.stop();
            restore_shell(&self.paths);
        }

        if want.desktop == Desktop::Keep {
            // also what a crash left up
            restore_wallpaper(&self.paths);
        } else if self.wallpaper != want.desktop {
            self.show(&want.desktop);
        }
        self.wallpaper = want.desktop;

        // the icon desktop lies over Explorer's: the engine draws in it, so it starts after it
        let starting = self.desktop.state() == State::Running;
        let window = if starting { sys::find_window("Progman", Some("rs-desktop")) as isize } else { 0 };
        let engines = match self.gate.step(starting && !want.engines.is_empty(), window, Instant::now()) {
            Gate::Wait => &[][..],
            gate => {
                if gate == Gate::Restart && !want.engines.is_empty() {
                    self.reset_engine();
                }
                &want.engines[..]
            }
        };
        self.engines.retain_mut(|e| {
            let wanted = engines.iter().any(|w| w.key == e.key);
            if !wanted {
                e.part.stop();
            }
            wanted
        });
        let mut failed = false;
        for wanted in engines {
            let found = self.engines.iter().position(|e| e.key == wanted.key).unwrap_or_else(|| {
                let part = Part { log: Some(self.paths.data.join("engine.log")), ..Part::default() };
                self.engines.push(Wallpaper { key: wanted.key.clone(), part, job: Job::new(ENGINE_MEMORY, false) });
                self.engines.len() - 1
            });
            let e = &mut self.engines[found];
            failed |= e.part.keep(&self.paths.engine, Some(&wanted.args), &env, Some(&e.job));
        }
        if failed {
            problems.push(gave_up("frame-rust"));
        }
        self.reap_captures();
        problems
    }

    fn show(&self, want: &Desktop) {
        let backup = self.paths.wallpaper_backup();
        let original = match std::fs::read_to_string(&backup) {
            Ok(text) => Original::parse(&text),
            Err(_) => {
                let original = desktop::capture();
                // without the way back, nothing is changed
                if files::write(&backup, &original).is_err() {
                    return log_line(&self.paths.data.join("engine.log"), "wallpaper not changed: the previous one cannot be saved");
                }
                original
            }
        };
        if !desktop::apply(want, &original) {
            log_line(&self.paths.data.join("engine.log"), &format!("Windows refused the wallpaper: {want:?}"));
        }
    }

    /// Forgets the captures that ended and keeps a pen picked inside them.
    fn reap_captures(&mut self) {
        let mut pen = self.settings.pen();
        let data = &self.paths.data;
        self.captures.retain_mut(|(child, sent)| {
            let running = matches!(child.try_wait(), Ok(None));
            if !running {
                pen = capture::adopt(pen, *sent, &std::fs::read_to_string(data.join("capture.ini")).unwrap_or_default());
            }
            running
        });
        if pen != self.settings.pen() {
            (self.settings.pen_color, self.settings.pen_thickness) = (pen.color, pen.thickness);
            self.save();
        }
    }

    /// Starts, holds or ends the videos behind the WinRust panels, following the running bar.
    fn stream(&mut self) {
        let busy = theme::busy().then(|| {
            let covered = sys::foreground_display();
            self.monitors.iter().find(|m| m.device == covered).map_or("", |m| m.key.as_str())
        });
        let mut wanted = self.displays.panels(&self.settings, &self.monitors, self.suspended(), busy).streams;
        if self.bar.state() != State::Running {
            wanted.clear();
        }
        let bg = theme::current(&self.settings).bg;
        // the ended ones first: a successor writes the same memory
        self.frames.retain(|f| wanted.iter().any(|w| w.index == f.index && w.path == f.path));
        for w in wanted {
            match self.frames.iter().find(|f| f.index == w.index) {
                Some(running) => running.set(w.paused, bg),
                None => match Stream::start(&self.paths.engine.with_file_name("libmpv-2.dll"), w.index, &w.path, w.paused, bg) {
                    Some(stream) => self.frames.push(stream),
                    None => log_line(&self.paths.data.join("engine.log"), &format!("panel video cannot start: {}", w.path)),
                },
            }
        }
    }

    /// The user asked: try the failed parts again and replace the running wallpaper.
    pub fn restart(&mut self) {
        self.frames.clear();
        self.reset_engine();
        self.desktop.stop();
        self.desktop = Part::default();
        self.bar.stop();
        self.bar = Part::default();
        restore_shell(&self.paths);
    }

    /// Stops the engine and forgets its failures: the next tick starts it afresh.
    fn reset_engine(&mut self) {
        for e in &mut self.engines {
            e.part.stop();
            e.part.args.clear();
        }
    }

    /// Explorer came back: its windows, where the wallpaper lived, are new.
    pub fn explorer_restarted(&mut self) {
        self.reset_engine();
    }

    pub fn capture(&mut self, whole_screen: bool) -> Result<(), String> {
        // an overlay in front already: a second one would capture the first
        unsafe {
            let front = GetForegroundWindow();
            let pid = sys::window_pid(front);
            let mut r = std::mem::zeroed();
            if self.captures.iter().any(|c| c.0.id() == pid) && GetWindowRect(front, &mut r) != 0 && r.right - r.left >= GetSystemMetrics(SM_CXSCREEN) {
                return Ok(());
            }
        }
        let args: &[&str] = if whole_screen { &["full", "-c"] } else { &["gui"] };
        let pen = self.settings.pen();
        let child = Command::new(&self.paths.capture)
            .args(args)
            .env("WINAPRIL_LANG", self.settings.language.code())
            .env("WINAPRIL_TOOLBAR", self.settings.toolbar.numbers())
            .env("WINAPRIL_PEN_COLOR", format!("#{:06X}", pen.color))
            .env("WINAPRIL_PEN_SIZE", pen.thickness.to_string())
            .env("WINAPRIL_SAVE_DIR", &self.settings.save_folder)
            // never a console window, whatever subsystem the editor was built for
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Flameshot: {e}"))?;
        self.capture_job.adopt(&child);
        unsafe { AllowSetForegroundWindow(child.id()) };
        self.captures.push((child, pen));
        Ok(())
    }

    pub fn shutdown(&mut self) {
        clipboard::shutdown();
        self.frames.clear();
        self.engines.iter_mut().for_each(|e| e.part.stop());
        self.desktop.stop();
        if self.paths.shell_marker().exists() {
            restore_shell(&self.paths);
        }
        self.bar.stop();
        restore_wallpaper(&self.paths);
    }
}
