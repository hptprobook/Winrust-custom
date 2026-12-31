//! Temporary display changes. Only the host and its independent guard touch the journal.
use super::{panel, sys, wide};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use winapril::{profiles::*, text::Lang};
use windows::Win32::{
    Devices::Display::*,
    Graphics::Dxgi::{Common::*, *},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};
const LOG: &str = "display-session.json";
fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|x| *x == 0).next().unwrap_or_default())
}
struct Snapshot {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    screens: Vec<Screen>,
}
fn snapshot() -> Option<Snapshot> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m)
            .ok()
            .ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        paths.truncate(n as usize);
        modes.truncate(m as usize);
        let mut screens = vec![];
        for p in &paths {
            let t = p.targetInfo;
            let s = p.sourceInfo;
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of_val(&target) as _,
                adapterId: t.adapterId,
                id: t.id,
            };
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&source) as _,
                adapterId: s.adapterId,
                id: s.id,
            };
            if DisplayConfigGetDeviceInfo(&mut target.header) != 0
                || DisplayConfigGetDeviceInfo(&mut source.header) != 0
            {
                return None;
            }
            let path = string(&target.monitorDevicePath);
            if path.is_empty() {
                return None;
            }
            let a = t.adapterId;
            let id = format!("{path}|{}:{}:{}", a.HighPart, a.LowPart, t.id);
            let name = string(&source.viewGdiDeviceName);
            let sm = modes
                .get(s.Anonymous.modeInfoIdx as usize)?
                .Anonymous
                .sourceMode;
            let r = modes
                .get(t.Anonymous.modeInfoIdx as usize)?
                .Anonymous
                .targetMode
                .targetVideoSignalInfo
                .vSyncFreq;
            screens.push(Screen {
                id,
                name,
                x: sm.position.x,
                y: sm.position.y,
                rotation: t.rotation.0,
                scaling: t.scaling.0,
                mode: Mode {
                    w: sm.width,
                    h: sm.height,
                    n: r.Numerator,
                    d: r.Denominator,
                }
                .normalized(),
            });
        }
        Some(Snapshot {
            paths,
            modes,
            screens,
        })
    }
}
fn supported(name: &str) -> Option<Vec<Mode>> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0..64 {
            let a = f.EnumAdapters1(i).ok()?;
            for j in 0..64 {
                let Ok(o) = a.EnumOutputs(j) else { break };
                if string(&o.GetDesc().ok()?.DeviceName) != name {
                    continue;
                }
                let mut n = 0;
                let fmt = DXGI_FORMAT_R8G8B8A8_UNORM;
                o.GetDisplayModeList(fmt, DXGI_ENUM_MODES_SCALING, &mut n, None)
                    .ok()?;
                let mut v = vec![DXGI_MODE_DESC::default(); n as usize];
                o.GetDisplayModeList(fmt, DXGI_ENUM_MODES_SCALING, &mut n, Some(v.as_mut_ptr()))
                    .ok()?;
                let mut list: Vec<_> = v
                    .into_iter()
                    .take(n as usize)
                    .filter(|x| x.ScanlineOrdering.0 <= 1)
                    .map(|x| {
                        Mode {
                            w: x.Width,
                            h: x.Height,
                            n: x.RefreshRate.Numerator,
                            d: x.RefreshRate.Denominator,
                        }
                        .normalized()
                    })
                    .filter(Mode::valid)
                    .collect();
                list.sort_by(|a, b| {
                    (a.w, a.h)
                        .cmp(&(b.w, b.h))
                        .then_with(|| (a.n as u64 * b.d as u64).cmp(&(b.n as u64 * a.d as u64)))
                });
                list.dedup();
                return Some(list);
            }
        }
        None
    }
}
fn set(mut snap: Snapshot, i: usize, m: &Mode, apply: bool) -> bool {
    unsafe {
        let Some(p) = snap.paths.get_mut(i) else {
            return false;
        };
        let Some(src) = snap
            .modes
            .get_mut(p.sourceInfo.Anonymous.modeInfoIdx as usize)
        else {
            return false;
        };
        src.Anonymous.sourceMode.width = m.w;
        src.Anonymous.sourceMode.height = m.h;
        // Let Windows find a supported target timing. Never synthesize a custom timing.
        p.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
        p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL {
            Numerator: m.n,
            Denominator: m.d,
        };
        let flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG | if apply { SDC_APPLY } else { SDC_VALIDATE };
        SetDisplayConfig(Some(&snap.paths), Some(&snap.modes), flags) == 0
    }
}
fn journal() -> Option<Journal> {
    serde_json::from_slice(&fs::read(file(LOG)).ok()?).ok()
}
fn clear(token: &str) {
    if journal().is_some_and(|j| j.token == token) {
        let _ = fs::remove_file(file(LOG));
    }
}
pub fn restore() -> bool {
    let Some(j) = journal() else {
        return !file(LOG).exists();
    };
    let Some(s) = snapshot() else { return false };
    let Some(m) = j.restore(&s.screens) else {
        clear(&j.token);
        return s.screens == j.before;
    };
    if !m.valid() || !set(s, j.index, m, false) {
        return false;
    }
    let Some(s) = snapshot().filter(|s| s.screens == j.after) else {
        return false;
    };
    if !set(s, j.index, m, true) || !snapshot().is_some_and(|s| s.screens == j.before) {
        return false;
    }
    clear(&j.token);
    true
}
pub fn guard(args: &[String]) {
    unsafe {
        let Some(pid) = args.get(1).and_then(|x| x.parse().ok()) else {
            return;
        };
        let Some(token) = args.get(2) else { return };
        if !journal().is_some_and(|j| j.token == *token) {
            return;
        }
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return;
        }
        let start = Instant::now();
        let _ = fs::write(file("display-ready"), token);
        loop {
            let Some(j) = journal().filter(|j| j.token == *token) else {
                break;
            };
            let alive = WaitForSingleObject(h, if j.kept { 1000 } else { 100 }) == WAIT_TIMEOUT;
            if must_restore(j.kept, alive, start.elapsed())
                && journal().is_some_and(|x| {
                    x.token == *token && must_restore(x.kept, alive, start.elapsed())
                })
            {
                restore();
                break;
            }
        }
        let _ = CloseHandle(h);
    }
}
fn ask(text: &str) -> bool {
    unsafe {
        MessageBoxW(
            panel::owner(),
            wide(text).as_ptr(),
            wide("WinApril • Gaming Display").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_TOPMOST | MB_ICONQUESTION,
        ) == IDYES
    }
}
use std::cell::RefCell;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
const STORE: &str = "gaming.json";
#[derive(Default)]
struct State {
    profiles: Presets,
    screens: Vec<Screen>,
    list: Vec<Mode>,
    i: usize,
    mode: Mode,
    notice: String,
    deadline: Option<Instant>,
    edges: [Lifetime; 3],
    owner: Option<usize>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
pub fn init() {
    STATE.with_borrow_mut(|s| {
        s.profiles = fs::read(file(STORE))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        s.profiles.selected %= 3;
        s.scan();
    });
}
impl State {
    fn scan(&mut self) {
        self.screens = snapshot().map(|s| s.screens).unwrap_or_default();
        if self.screens.iter().enumerate().any(|(i, x)| {
            self.screens[..i]
                .iter()
                .any(|p| p.name == x.name || p.id == x.id)
        }) {
            self.screens.clear()
        }
        self.i = self
            .screens
            .iter()
            .position(|x| x.x == 0 && x.y == 0)
            .unwrap_or(0);
        self.select()
    }
    fn select(&mut self) {
        self.list.clear();
        self.mode = Mode::default();
        if let Some(x) = self.screens.get(self.i) {
            self.list = supported(&x.name).unwrap_or_default();
            self.mode = x.mode.clone();
        }
    }
}
pub fn view() -> DisplayView {
    STATE.with_borrow(|s| DisplayView {
        monitor: s
            .screens
            .get(s.i)
            .map(|x| format!("{}   {} × {}   {}", x.name, x.mode.w, x.mode.h, x.mode.hz()))
            .unwrap_or_default(),
        mode: s.mode.clone(),
        slot: s.profiles.selected,
        preset: s.profiles.slots[s.profiles.selected].clone(),
        notice: s.notice.clone(),
        seconds: s
            .deadline
            .map(|x| x.saturating_duration_since(Instant::now()).as_secs() + 1),
    })
}
fn choose(labels: &[String], selected: usize) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, label) in labels.iter().enumerate() {
            let style = if i == selected { MF_CHECKED } else { MF_STRING };
            AppendMenuW(menu, style, i + 1, wide(label).as_ptr());
        }
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            panel::owner(),
            std::ptr::null(),
        );
        DestroyMenu(menu);
        (choice as usize)
            .checked_sub(1)
            .filter(|i| *i < labels.len())
    }
}
fn pick(a: Action) {
    let (screens, list, current, index, profiles) = STATE.with_borrow(|s| {
        (
            s.screens.clone(),
            s.list.clone(),
            s.mode.clone(),
            s.i,
            s.profiles.clone(),
        )
    });
    let mut sizes: Vec<_> = list.iter().map(|m| (m.w, m.h)).collect();
    sizes.dedup();
    let rates: Vec<_> = list
        .iter()
        .filter(|m| (m.w, m.h) == (current.w, current.h))
        .collect();
    let (labels, pos): (Vec<String>, usize) = match a {
        Action::Monitor => (
            screens
                .iter()
                .map(|s| format!("{}   {} × {}   {}", s.name, s.mode.w, s.mode.h, s.mode.hz()))
                .collect(),
            index,
        ),
        Action::Resolution => (
            sizes.iter().map(|(w, h)| format!("{w} × {h}")).collect(),
            sizes
                .iter()
                .position(|size| *size == (current.w, current.h))
                .unwrap_or(usize::MAX),
        ),
        Action::Rate => (
            rates
                .iter()
                .map(|m| format!("{}   ({}/{})", m.hz(), m.n, m.d))
                .collect(),
            rates
                .iter()
                .position(|m| **m == current)
                .unwrap_or(usize::MAX),
        ),
        _ => (
            profiles
                .slots
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if p.mode.valid() {
                        format!("#{}   {} × {}   {}", i + 1, p.mode.w, p.mode.h, p.mode.hz())
                    } else {
                        format!("#{}   —", i + 1)
                    }
                })
                .collect(),
            profiles.selected,
        ),
    };
    let Some(i) = choose(&labels, pos) else {
        return;
    };
    STATE.with_borrow_mut(|s| {
        if s.screens != screens || s.i != index {
            return;
        }
        s.notice.clear();
        match a {
            Action::Monitor => {
                s.i = i;
                s.select()
            }
            Action::Resolution => {
                let same = |m: &&Mode| (m.w, m.h) == sizes[i];
                if let Some(m) = list
                    .iter()
                    .filter(same)
                    .find(|m| m.n == current.n && m.d == current.d)
                    .or_else(|| list.iter().rfind(same))
                {
                    s.mode = m.clone()
                }
            }
            Action::Rate => s.mode = rates[i].clone(),
            _ => {
                s.profiles.selected = i;
                if write(&file(STORE), &s.profiles).is_err() {
                    s.profiles.selected = profiles.selected;
                }
            }
        }
    })
}
fn start(p: Preset, lang: Lang) -> Option<Instant> {
    if file(LOG).exists() {
        return None;
    }
    let snap = snapshot()?;
    let i = snap.screens.iter().position(|x| x.id == p.id).or_else(|| {
        // Adapter LUIDs can change after reboot. Require exactly one device path match.
        let (path, _) = p.id.rsplit_once('|')?;
        let mut matches = snap
            .screens
            .iter()
            .enumerate()
            .filter(|(_, x)| x.id.rsplit_once('|').is_some_and(|(v, _)| v == path));
        let (i, _) = matches.next()?;
        matches.next().is_none().then_some(i)
    })?;
    let screen = &snap.screens[i];
    let list = supported(&screen.name)?;
    if p.mode.lower(&screen.mode)
        && !ask(&format!(
            "{} {} → {}?",
            lang.pick("Giảm tần số", "Lower refresh rate"),
            screen.mode.hz(),
            p.mode.hz()
        ))
    {
        return None;
    }
    let token = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos()
    );
    let j = Journal::prepare(
        snap.screens.clone(),
        i,
        p.mode.clone(),
        &list,
        token.clone(),
    )?;
    if !set(snap, i, &p.mode, false) || file(LOG).exists() {
        return None;
    }
    write(&file(LOG), &j).ok()?;
    let ready = file("display-ready");
    let armed = || -> Option<Instant> {
        let mut child = Command::new(std::env::current_exe().ok()?)
            .args(["--display-guard", &std::process::id().to_string(), &token])
            .spawn()
            .ok()?;
        for _ in 0..100 {
            if fs::read_to_string(&ready).ok().as_ref() == Some(&token) {
                let _ = fs::remove_file(&ready);
                let fresh = snapshot()?;
                if fresh.screens != j.before || child.try_wait().ok()?.is_some() {
                    return None;
                }
                let deadline = Instant::now() + Duration::from_secs(15);
                if !set(fresh, i, &p.mode, true) {
                    return None;
                }
                let actual = snapshot()?;
                if actual.screens != j.after {
                    // Roll back a driver substitution only within this synchronous transaction.
                    if actual.screens.len() == j.before.len()
                        && actual
                            .screens
                            .iter()
                            .zip(&j.before)
                            .all(|(a, b)| a.id == b.id)
                        && set(snapshot()?, i, &j.before[i].mode, false)
                    {
                        set(actual, i, &j.before[i].mode, true);
                    }
                    return None;
                }
                return Some(deadline);
            }
            thread::sleep(Duration::from_millis(20))
        }
        None
    };
    let result = armed();
    if result.is_none() {
        restore();
    }
    result
}
fn notice(text: &str) {
    STATE.with_borrow_mut(|s| s.notice = text.into())
}
fn apply(slot: usize, game: bool, l: Lang) {
    let p = STATE.with_borrow(|s| s.profiles.slots[slot].clone());
    if let Some(end) = start(p, l) {
        STATE.with_borrow_mut(|s| {
            s.deadline = Some(end);
            s.owner = game.then_some(slot);
            s.notice.clear();
            s.scan()
        });
        super::open_panel(Some(winapril::ui::Page::Gaming));
    } else {
        let msg = l.pick(
            "Không đổi được. Kiểm tra cấu hình hoặc khôi phục trước.",
            "Cannot switch. Check the preset or restore first.",
        );
        notice(msg);
        super::report(super::host(), &[msg.into()]);
    }
}
pub fn action(a: Action, l: Lang) {
    use Action::*;
    let slot = STATE.with_borrow(|s| s.profiles.selected);
    if a == Apply {
        return apply(slot, false, l);
    }
    if a == Undo {
        let ok = restore();
        STATE.with_borrow_mut(|s| {
            s.deadline = None;
            s.owner = None;
            s.scan()
        });
        return notice(if ok {
            l.pick("Đã khôi phục", "Restored")
        } else {
            l.pick("Không thể khôi phục an toàn", "Could not safely restore")
        });
    }
    if a == Keep {
        if let Some(mut j) = journal().filter(|j| {
            !j.kept
                && STATE.with_borrow(|s| s.deadline.is_some_and(|t| Instant::now() < t))
                && snapshot().is_some_and(|s| s.screens == j.after)
        }) {
            j.kept = true;
            if write(&file(LOG), &j).is_ok() {
                STATE.with_borrow_mut(|s| s.deadline = None);
                notice(l.pick("Đã giữ chế độ", "Mode kept"))
            }
        }
        return;
    }
    if STATE.with_borrow(|s| s.owner == Some(slot)) && matches!(a, Game | Valorant | Save | Auto) {
        return notice(l.pick(
            "Khôi phục màn hình trước khi sửa cấu hình đang chạy",
            "Restore before editing the active game profile",
        ));
    }
    if matches!(a, Monitor | Resolution | Rate | Slot) {
        return pick(a);
    }
    let mut game = String::new();
    if a == Game {
        let Some(path) = sys::pick_file(
            panel::owner(),
            l.pick("Chọn tệp chạy trò chơi", "Select game executable"),
            "Game|*.exe",
        ) else {
            return;
        };
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        if !name.ends_with(".exe")
            || name.starts_with("riotclient")
            || name == "valorant.exe"
            || name.contains("launcher")
        {
            return notice(l.pick(
                "Chọn tệp trò chơi, không chọn trình khởi chạy",
                "Choose the game executable instead of its launcher",
            ));
        }
        game = path;
    }
    STATE.with_borrow_mut(|s| {
        s.notice.clear();
        let old = s.profiles.clone();
        let p = &mut s.profiles.slots[slot];
        match a {
            Scan => s.scan(),
            Save if s.list.contains(&s.mode) => {
                p.id = s.screens[s.i].id.clone();
                p.mode = s.mode.clone()
            }
            Game | Valorant => {
                p.game = if a == Valorant {
                    "VALORANT-Win64-Shipping.exe".into()
                } else {
                    game
                };
                p.auto = false;
                s.edges[slot] = Lifetime::default()
            }
            Auto if !p.game.is_empty() && p.mode.valid() => {
                p.auto = !p.auto;
                s.edges[slot] = Lifetime::default()
            }
            _ => {
                s.notice = l
                    .pick(
                        "Kiểm tra màn hình, cấu hình và trò chơi",
                        "Check monitor, preset and game",
                    )
                    .into();
                return;
            }
        }
        if matches!(a, Save | Slot | Game | Valorant | Auto) {
            if write(&file(STORE), &s.profiles).is_err() {
                s.profiles = old;
                s.notice = l.pick("Không lưu được", "Save failed").into()
            } else {
                s.notice = l.pick("Đã lưu", "Saved").into()
            }
        }
    })
}
fn processes() -> Option<Vec<String>> {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        let mut out = vec![];
        let mut ok = Process32FirstW(h, &mut e);
        while ok != 0 {
            out.push(string(&e.szExeFile));
            ok = Process32NextW(h, &mut e)
        }
        let done = GetLastError() == ERROR_NO_MORE_FILES;
        let _ = CloseHandle(h);
        (done && !out.is_empty()).then_some(out)
    }
}
pub fn tick(l: Lang) {
    if STATE.with_borrow(|s| {
        s.deadline
            .is_some_and(|d| d <= Instant::now() || !file(LOG).exists())
    }) {
        action(Action::Undo, l)
    }
    if !STATE.with_borrow(|s| s.owner.is_some() || s.profiles.slots.iter().any(|p| p.auto)) {
        return;
    }
    let Some(names) = processes() else { return };
    let mut event = None;
    STATE.with_borrow_mut(|s| {
        for (i, p) in s.profiles.slots.iter().enumerate() {
            let exe = p.game.rsplit(['\\', '/']).next().unwrap_or_default();
            let running = names.iter().any(|n| n.eq_ignore_ascii_case(exe));
            let edge = s.edges[i].edge(running);
            if s.owner == Some(i) && !running {
                event = Some(None);
                break;
            }
            if p.auto && edge == Some(true) && s.owner.is_none() && !file(LOG).exists() {
                event = Some(Some(i))
            }
        }
    });
    match event {
        Some(Some(i)) => apply(i, true, l),
        Some(None) => action(Action::Undo, l),
        None => {}
    }
}
pub fn rescan() {
    STATE.with_borrow_mut(State::scan)
}
