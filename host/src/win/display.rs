//! Temporary display changes. Only the host and its independent guard touch the journal.
use super::{panel, sys, wide};
use std::{
    fs,
    time::Instant,
};
use winapril::{profiles::*, switch, text::Lang};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};
pub(super) const LOG: &str = "display-session.json";
pub use super::switch::{restore, screens};
use super::switch::{start, supported};
pub(super) fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|x| *x == 0).next().unwrap_or_default())
}
pub(super) fn journal() -> Option<Journal> {
    serde_json::from_slice(&fs::read(file(LOG)).ok()?).ok()
}
pub(super) fn clear(token: &str) {
    if journal().is_some_and(|j| j.token == token) {
        let _ = fs::remove_file(file(LOG));
    }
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
                let _ = restore();
                break;
            }
        }
        let _ = CloseHandle(h);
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
        self.screens = screens();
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
            self.mode = listed(&self.list, &x.mode).unwrap_or_else(|| x.mode.clone());
        }
    }
}
/// The mode list's own entry for a mode, which Windows may write as another fraction.
fn listed(list: &[Mode], mode: &Mode) -> Option<Mode> {
    let exact = list.iter().find(|m| *m == mode);
    exact.or_else(|| list.iter().find(|m| m.same_timing(mode))).cloned()
}
pub fn view() -> DisplayView {
    STATE.with_borrow(|s| {
        let screen = s.screens.get(s.i);
        let current = screen.map(|x| x.mode.clone()).unwrap_or_default();
        let shows = |p: &Preset| {
            screen.is_some_and(|x| p.mode.valid() && p.mode.same_timing(&x.mode) && switch::device(&p.id) == switch::device(&x.id))
        };
        DisplayView {
            number: screen.map_or(0, |x| x.name.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)),
            current,
            mode: s.mode.clone(),
            slot: s.profiles.selected,
            presets: s.profiles.slots.clone(),
            active: std::array::from_fn(|i| shows(&s.profiles.slots[i])),
            notice: s.notice.clone(),
            seconds: s.deadline.map(|x| x.saturating_duration_since(Instant::now()).as_secs() + 1),
        }
    })
}
/// Chooses a profile card and shows its saved mode in the lists, when its display is connected.
fn card(slot: usize, l: Lang) {
    STATE.with_borrow_mut(|s| {
        s.notice.clear();
        let old = s.profiles.selected;
        s.profiles.selected = slot.min(2);
        if write(&file(STORE), &s.profiles).is_err() {
            s.profiles.selected = old;
            s.notice = l.pick("Không lưu được", "Save failed").into();
            return;
        }
        let p = s.profiles.slots[s.profiles.selected].clone();
        if let Some(i) = s.screens.iter().position(|x| p.mode.valid() && switch::device(&x.id) == switch::device(&p.id)) {
            s.i = i;
            s.select();
            if let Some(m) = listed(&s.list, &p.mode) {
                s.mode = m;
            }
        }
    })
}
/// The list beside the game row: VALORANT or another program.
fn game_menu(l: Lang) {
    let labels = ["VALORANT".to_string(), l.pick("Chọn trò chơi khác…", "Choose another game…").to_string()];
    match choose(&labels, usize::MAX) {
        Some(0) => bound_action(Action::Valorant, l),
        Some(_) => bound_action(Action::Game, l),
        None => {}
    }
}
/// Runs a game-row action on the profile the row shows.
fn bound_action(a: Action, l: Lang) {
    let (slot, selected) = STATE.with_borrow(|s| (s.profiles.bound(), s.profiles.selected));
    STATE.with_borrow_mut(|s| {
        s.profiles.selected = slot;
        // switching on with no game yet means the one named on the row
        if a == Action::Auto && s.profiles.slots[slot].game.is_empty() {
            s.profiles.slots[slot].game = winapril::profiles::VALORANT.into();
        }
    });
    action(a, l);
    STATE.with_borrow_mut(|s| {
        s.profiles.selected = selected;
        if write(&file(STORE), &s.profiles).is_err() {
            s.notice = l.pick("Không lưu được", "Save failed").into();
        }
    });
}
fn auto_slot(l: Lang) {
    let labels = [l.pick("Mặc định", "Default"), l.pick("Thi đấu", "Competitive"), l.pick("Tiết kiệm", "Saving")].map(String::from);
    let bound = STATE.with_borrow(|s| s.profiles.bound());
    let Some(to) = choose(&labels, bound) else { return };
    STATE.with_borrow_mut(|s| {
        if s.owner.is_some() {
            s.notice = l.pick("Khôi phục màn hình trước khi sửa cấu hình đang chạy", "Restore before editing the active game profile").into();
            return;
        }
        let old = s.profiles.clone();
        s.profiles.rebind(to);
        s.edges = Default::default();
        if write(&file(STORE), &s.profiles).is_err() {
            s.profiles = old;
            s.notice = l.pick("Không lưu được", "Save failed").into();
        }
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
                .map(|s| format!("{}   {} × {}   {}", s.name.trim_start_matches(r"\\.\"), s.mode.w, s.mode.h, s.mode.hz()))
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
fn notice(text: &str) {
    STATE.with_borrow_mut(|s| s.notice = text.into())
}
fn apply(slot: usize, game: bool, l: Lang) {
    let p = STATE.with_borrow(|s| s.profiles.slots[slot].clone());
    match start(&p, l) {
        Ok(end) => {
            STATE.with_borrow_mut(|s| {
                s.deadline = Some(end);
                s.owner = game.then_some(slot);
                s.notice.clear();
                s.scan()
            });
            super::open_panel(Some(winapril::ui::Page::Gaming));
        }
        Err(stage) => {
            let msg = stage.message(l);
            STATE.with_borrow_mut(State::scan);
            notice(&msg);
            if stage.is_error() {
                super::report(super::host(), &[msg]);
            }
        }
    }
}
pub fn action(a: Action, l: Lang) {
    use Action::*;
    match a {
        Card(i) => return card(i, l),
        GameMenu => return game_menu(l),
        AutoSlot => return auto_slot(l),
        // the switch on the game row, not the chosen card
        Auto if STATE.with_borrow(|s| s.profiles.selected != s.profiles.bound()) => return bound_action(Auto, l),
        _ => {}
    }
    let slot = STATE.with_borrow(|s| s.profiles.selected);
    if a == Apply {
        return apply(slot, false, l);
    }
    if a == Undo {
        let done = restore();
        STATE.with_borrow_mut(|s| {
            s.deadline = None;
            s.owner = None;
            s.scan()
        });
        return notice(&match done {
            Ok(()) => l.pick("Đã khôi phục", "Restored").into(),
            Err(stage) => stage.message(l),
        });
    }
    if a == Keep {
        if let Some(mut j) = journal().filter(|j| {
            !j.kept
                && STATE.with_borrow(|s| s.deadline.is_some_and(|t| Instant::now() < t))
                && switch::same_screens(&j.after, &screens())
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
            Save if s.i < s.screens.len() && listed(&s.list, &s.mode).is_some() => {
                p.id = s.screens[s.i].id.clone();
                p.mode = listed(&s.list, &s.mode).unwrap_or_default()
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
