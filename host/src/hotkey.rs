//! One owner for the suite's global shortcuts: parsing and conflict detection.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;
const PRINT_SCREEN: u32 = 0x2C;
pub const ESCAPE: u32 = 0x1B;

/// Every key that can be part of a shortcut, apart from letters, digits and F1-F24.
/// The first name is the one written to the settings; none may contain `+`.
/// The names of punctuation keys follow the US layout.
const NAMED: &[(u32, &[&str])] = &[
    (PRINT_SCREEN, &["PrintScreen", "PrtSc", "PrtScn"]),
    (0x2D, &["Insert", "Ins"]),
    (0x2E, &["Delete", "Del"]),
    (0x24, &["Home"]),
    (0x23, &["End"]),
    (0x21, &["PageUp", "PgUp"]),
    (0x22, &["PageDown", "PgDn"]),
    (0x13, &["Pause"]),
    // what Windows sends for Ctrl+Pause
    (0x03, &["Break"]),
    (0x91, &["ScrollLock"]),
    (0x25, &["Left"]),
    (0x26, &["Up"]),
    (0x27, &["Right"]),
    (0x28, &["Down"]),
    (0x20, &["Space"]),
    (0x0D, &["Enter"]),
    (0x09, &["Tab"]),
    (0x08, &["Backspace"]),
    (0x14, &["CapsLock"]),
    (0x90, &["NumLock"]),
    (0x5D, &["Menu", "Apps"]),
    (0x0C, &["Clear"]),
    (0x60, &["Num0"]),
    (0x61, &["Num1"]),
    (0x62, &["Num2"]),
    (0x63, &["Num3"]),
    (0x64, &["Num4"]),
    (0x65, &["Num5"]),
    (0x66, &["Num6"]),
    (0x67, &["Num7"]),
    (0x68, &["Num8"]),
    (0x69, &["Num9"]),
    (0x6A, &["NumMultiply"]),
    (0x6B, &["NumAdd"]),
    (0x6C, &["NumSeparator"]),
    (0x6D, &["NumSubtract"]),
    (0x6E, &["NumDecimal"]),
    (0x6F, &["NumDivide"]),
    (0xBA, &[";"]),
    (0xBB, &["="]),
    (0xBC, &[","]),
    (0xBD, &["-"]),
    (0xBE, &["."]),
    (0xBF, &["/"]),
    (0xC0, &["`"]),
    (0xDB, &["["]),
    (0xDC, &["\\"]),
    (0xDD, &["]"]),
    (0xDE, &["'"]),
    (0xE2, &["Oem102"]),
];

/// Keys that work alone. Anything else would be taken away from typing and editing.
fn bare_ok(vk: u32) -> bool {
    matches!(vk, PRINT_SCREEN | 0x2D | 0x24 | 0x23 | 0x21 | 0x22 | 0x13 | 0x91 | 0x70..=0x87)
}

/// Shift, Ctrl, Alt and Win: the user is still building the chord.
pub fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub mods: u32,
    pub vk: u32,
}

/// `None`: switched off (`none` or empty). `Err`: not a usable global shortcut.
pub fn parse(text: &str) -> Result<Option<Key>, ()> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let (mut mods, mut vk) = (0, None);
    for part in text.split('+').map(str::trim) {
        let p = part.to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" => mods |= CTRL,
            "alt" => mods |= ALT,
            "shift" => mods |= SHIFT,
            "win" => mods |= WIN,
            _ if vk.is_none() => vk = Some(virtual_key(&p).ok_or(())?),
            _ => return Err(()),
        }
    }
    let vk = vk.ok_or(())?;
    if mods == 0 && !bare_ok(vk) {
        return Err(());
    }
    Ok(Some(Key { mods, vk }))
}

fn virtual_key(p: &str) -> Option<u32> {
    if let Some(&(vk, _)) = NAMED.iter().find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(p))) {
        return Some(vk);
    }
    if let Some(n) = p.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    let mut chars = p.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase() as u32),
        _ => None,
    }
}

fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x30..=0x39 | 0x41..=0x5A => Some(char::from(vk as u8).to_string()),
        _ => NAMED.iter().find(|k| k.0 == vk).map(|k| k.1[0].into()),
    }
}

/// A key press while a new shortcut is recorded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Press {
    /// Only modifiers so far.
    Wait,
    Cancel,
    /// The shortcut, as `parse` reads it.
    Shortcut(String),
    /// A key that needs Ctrl, Alt, Shift or Win.
    NeedsModifier(String),
    /// A key that cannot be part of a shortcut.
    Unsupported,
    /// Print Screen came after a modifier was let go: which chord was meant is unknown.
    ReleasedEarly,
}

/// One recording. Windows tells a window about Print Screen only when it is released,
/// so Ctrl+PrtSc with Ctrl let go first looks exactly like PrtSc alone. The modifiers
/// seen going down tell the two apart.
#[derive(Clone, Copy, Default)]
pub struct Recorder {
    held: u32,
}

impl Recorder {
    /// `held`: modifiers already down when the recording starts.
    pub fn new(held: u32) -> Self {
        Self { held }
    }

    /// A key-down (Print Screen: its release) with the modifiers down right now.
    pub fn press(&mut self, key: Key) -> Press {
        if is_modifier(key.vk) {
            self.held |= key.mods;
            return Press::Wait;
        }
        let let_go = self.held & !key.mods;
        self.held = key.mods;
        if key.vk == PRINT_SCREEN && let_go != 0 {
            return Press::ReleasedEarly;
        }
        press(key)
    }
}

pub fn press(key: Key) -> Press {
    if is_modifier(key.vk) {
        return Press::Wait;
    }
    // Esc alone or with anything else: the way out
    if key.vk == ESCAPE {
        return Press::Cancel;
    }
    match (format(key), key_name(key.vk)) {
        (Some(text), _) => Press::Shortcut(text),
        (None, Some(name)) => Press::NeedsModifier(name),
        (None, None) => Press::Unsupported,
    }
}

/// Global shortcuts of the WinRust taskbar. Its keyboard hook swallows them before Windows'
/// hotkeys, so a capture key equal to one of them would never arrive. The two screenshot
/// actions are left out: the managed taskbar passes those keys on.
const WINRUST: &[(&str, &str)] = &[
    ("shell.open_files", "Win+E"),
    ("shell.show_desktop", "Win+D"),
    ("shell.open_settings", "Win+I"),
    ("shell.open_terminal", "Win+T"),
    ("topbar.record", "Win+Shift+R"),
    ("topbar.clipboard", "Win+V"),
    ("topbar.emoji", "Win+."),
    ("topbar.power_menu", "Win+X"),
    ("topbar.tile", "Win+Alt+T"),
    ("topbar.always_on_top", "Win+Ctrl+T"),
    ("topbar.pinclip", "none"),
    ("topbar.pinsvisible", "none"),
    ("topbar.pinspass", "none"),
    ("topbar.toggle", "none"),
    ("search.open", "Alt+Space"),
    ("search.win_s", "Win+S"),
    ("search.run", "Win+R"),
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Conflict {
    Invalid(String),
    /// Region and full screen capture use the same keys.
    Duplicate(String),
    /// Taken by this WinRust action (`shortcuts.txt` id).
    WinRust(String, String),
}

/// The text `parse` reads back, for a key the user just pressed.
pub fn format(key: Key) -> Option<String> {
    let name = key_name(key.vk)?;
    let mut text = String::new();
    for (bit, label) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (WIN, "Win+")] {
        if key.mods & bit != 0 {
            text.push_str(label);
        }
    }
    text.push_str(&name);
    parse(&text).is_ok().then_some(text)
}

/// WinRust's shortcuts as set in its own file, with its defaults for the rest.
fn winrust_keys(file: &str) -> Vec<(String, Key)> {
    WINRUST
        .iter()
        .filter_map(|&(id, default)| {
            let own = file.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == id).map(|(_, v)| v.trim());
            let key = parse(own.unwrap_or(default)).ok().flatten()?;
            Some((id.to_string(), key))
        })
        .collect()
}

/// Why `text` cannot become shortcut `index` of `texts`, before Windows is asked.
pub fn check(index: usize, text: &str, texts: &[&str], winrust_file: Option<&str>) -> Result<(), Conflict> {
    let Some(key) = parse(text).map_err(|()| Conflict::Invalid(text.into()))? else { return Ok(()) };
    if windows_history(key) {
        return Err(Conflict::Invalid(text.into()));
    }
    if texts.iter().enumerate().any(|(i, other)| i != index && parse(other) == Ok(Some(key))) {
        return Err(Conflict::Duplicate(text.into()));
    }
    match winrust_file.map(winrust_keys).unwrap_or_default().into_iter().find(|(_, k)| *k == key) {
        Some((id, _)) => Err(Conflict::WinRust(text.into(), id)),
        None => Ok(()),
    }
}

/// Win+V is Windows' own clipboard history: WinApril never takes it.
fn windows_history(key: Key) -> bool {
    key.mods == WIN && key.vk == u32::from(b'V')
}

/// The keys to register (in the order given) and why some are left out.
/// `winrust_file`: content of `%APPDATA%\WinRust\shortcuts.txt`; `None` while WinRust is off.
pub fn resolve<const N: usize>(texts: [&str; N], winrust_file: Option<&str>) -> ([Option<Key>; N], Vec<Conflict>) {
    let mut keys = [None; N];
    let mut conflicts = Vec::new();
    let taken = winrust_file.map(winrust_keys).unwrap_or_default();
    for (i, text) in texts.into_iter().enumerate() {
        match parse(text) {
            Err(()) => conflicts.push(Conflict::Invalid(text.into())),
            Ok(None) => {}
            Ok(Some(key)) if windows_history(key) => conflicts.push(Conflict::Invalid(text.into())),
            Ok(Some(key)) => {
                if keys.contains(&Some(key)) {
                    conflicts.push(Conflict::Duplicate(text.into()));
                } else if let Some((id, _)) = taken.iter().find(|(_, k)| *k == key) {
                    conflicts.push(Conflict::WinRust(text.into(), id.clone()));
                } else {
                    keys[i] = Some(key);
                }
            }
        }
    }
    (keys, conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRTSC: u32 = PRINT_SCREEN;
    const CTRL_KEY: Key = Key { mods: CTRL, vk: 0x11 };

    #[test]
    fn print_screen_released_before_ctrl_keeps_the_chord() {
        let mut r = Recorder::new(0);
        assert_eq!(r.press(CTRL_KEY), Press::Wait);
        assert_eq!(r.press(Key { mods: CTRL, vk: PRTSC }), Press::Shortcut("Ctrl+PrintScreen".into()));
        assert_eq!(check(0, "Ctrl+PrintScreen", &["F8", "Ctrl+PrintScreen"], None), Err(Conflict::Duplicate("Ctrl+PrintScreen".into())));
    }

    #[test]
    fn ctrl_released_first_never_becomes_plain_print_screen() {
        let mut r = Recorder::new(0);
        r.press(CTRL_KEY);
        assert_eq!(r.press(Key { mods: 0, vk: PRTSC }), Press::ReleasedEarly);
        // the next press starts clean: plain Print Screen can still be chosen
        assert_eq!(r.press(Key { mods: 0, vk: PRTSC }), Press::Shortcut("PrintScreen".into()));
        // Ctrl already down when the recording starts, and one of two modifiers let go
        assert_eq!(Recorder::new(CTRL).press(Key { mods: 0, vk: PRTSC }), Press::ReleasedEarly);
        assert_eq!(Recorder::new(CTRL | SHIFT).press(Key { mods: SHIFT, vk: PRTSC }), Press::ReleasedEarly);
    }

    #[test]
    fn plain_print_screen_and_cancel() {
        assert_eq!(Recorder::new(0).press(Key { mods: 0, vk: PRTSC }), Press::Shortcut("PrintScreen".into()));
        let mut r = Recorder::new(0);
        r.press(CTRL_KEY);
        assert_eq!(r.press(Key { mods: CTRL, vk: ESCAPE }), Press::Cancel);
        r.press(CTRL_KEY);
        assert_eq!(r.press(Key { mods: 0, vk: ESCAPE }), Press::Cancel);
        // another key in between forgets the released modifier
        r.press(CTRL_KEY);
        r.press(Key { mods: 0, vk: 0x41 });
        assert_eq!(r.press(Key { mods: 0, vk: PRTSC }), Press::Shortcut("PrintScreen".into()));
    }

    #[test]
    fn parses_keys() {
        assert_eq!(parse("PrintScreen"), Ok(Some(Key { mods: 0, vk: 0x2C })));
        assert_eq!(parse("ctrl + Shift+a"), Ok(Some(Key { mods: CTRL | SHIFT, vk: 0x41 })));
        assert_eq!(parse("F9"), Ok(Some(Key { mods: 0, vk: 0x78 })));
        assert_eq!(parse("none"), Ok(None));
        for bad in ["A", "Ctrl", "Ctrl+A+B", "F25", "Ctrl+??"] {
            assert_eq!(parse(bad), Err(()), "{bad}");
        }
    }

    #[test]
    fn a_pressed_key_is_written_as_it_is_read() {
        for text in ["PrintScreen", "Ctrl+Shift+P", "F9", "Ctrl+Alt+.", "Win+Space"] {
            let key = parse(text).unwrap().unwrap();
            assert_eq!(format(key).as_deref(), Some(text));
        }
        assert_eq!(format(Key { mods: 0, vk: 0x41 }), None);
    }

    /// Every key, alone and with every modifier set, is written the way it is read.
    #[test]
    fn every_supported_key_round_trips() {
        let keys: Vec<u32> = NAMED.iter().map(|k| k.0).chain(0x70..=0x87).chain(0x30..=0x39).chain(0x41..=0x5A).collect();
        for vk in keys {
            for mods in 0..16 {
                let key = Key { mods, vk };
                match format(key) {
                    Some(text) => assert_eq!(parse(&text), Ok(Some(key)), "{text}"),
                    None => assert!(mods == 0 && !bare_ok(vk), "{mods} {vk:#x}"),
                }
            }
        }
    }

    #[test]
    fn only_some_keys_work_alone() {
        for bare in ["PrintScreen", "Insert", "Ins", "Home", "End", "PageUp", "PageDown", "Pause", "ScrollLock", "F1", "F24"] {
            assert!(matches!(parse(bare), Ok(Some(Key { mods: 0, .. }))), "{bare}");
        }
        for needs in ["A", "7", "Delete", "Left", "Space", "Enter", "Tab", "Num5", "NumAdd", ".", "-", "Backspace", "CapsLock"] {
            assert_eq!(parse(needs), Err(()), "{needs}");
            assert!(parse(&format!("Ctrl+{needs}")).is_ok(), "{needs}");
        }
    }

    #[test]
    fn a_recorded_press_is_answered() {
        let at = |mods, vk| press(Key { mods, vk });
        assert_eq!(at(0, 0x2D), Press::Shortcut("Insert".into()));
        assert_eq!(at(CTRL, 0x2D), Press::Shortcut("Ctrl+Insert".into()));
        assert_eq!(at(CTRL | SHIFT, 0x26), Press::Shortcut("Ctrl+Shift+Up".into()));
        assert_eq!(at(ALT, 0x6B), Press::Shortcut("Alt+NumAdd".into()));
        assert_eq!(at(CTRL, 0xBB), Press::Shortcut("Ctrl+=".into()));
        assert_eq!(at(0, 0x41), Press::NeedsModifier("A".into()));
        assert_eq!(at(0, 0x2E), Press::NeedsModifier("Delete".into()));
        assert_eq!(at(CTRL, 0x11), Press::Wait);
        assert_eq!(at(0, 0x5B), Press::Wait);
        assert_eq!(at(0, ESCAPE), Press::Cancel);
        assert_eq!(at(CTRL, ESCAPE), Press::Cancel);
        assert_eq!(at(CTRL, 0xAD), Press::Unsupported);
    }

    #[test]
    fn a_new_key_is_checked_against_the_others_and_winrust() {
        let texts = ["PrintScreen", "Ctrl+PrintScreen", "Ctrl+Shift+P", "none"];
        assert_eq!(check(0, "PrintScreen", &texts, None), Ok(()), "its own key");
        assert_eq!(check(0, "Ctrl+Shift+P", &texts, None), Err(Conflict::Duplicate("Ctrl+Shift+P".into())));
        assert_eq!(check(3, "printscreen", &texts, None), Err(Conflict::Duplicate("printscreen".into())));
        assert_eq!(check(3, "Win+E", &texts, None), Ok(()));
        assert_eq!(check(3, "Win+E", &texts, Some("")), Err(Conflict::WinRust("Win+E".into(), "shell.open_files".into())));
        assert_eq!(check(3, "none", &texts, Some("")), Ok(()));
    }

    #[test]
    fn reports_the_same_key_twice() {
        let (keys, c) = resolve(["F9", "F9"], None);
        assert!(keys[0].is_some() && keys[1].is_none());
        assert_eq!(c, [Conflict::Duplicate("F9".into())]);
    }

    #[test]
    fn a_winrust_shortcut_wins_only_while_winrust_runs() {
        assert!(resolve(["Win+E", "none"], None).1.is_empty());
        let (keys, c) = resolve(["Win+E", "none"], Some(""));
        assert!(keys[0].is_none());
        assert_eq!(c, [Conflict::WinRust("Win+E".into(), "shell.open_files".into())]);
        // moved away by the user
        assert!(resolve(["Win+E", "none"], Some("shell.open_files = Win+F\n")).1.is_empty());
    }
}
