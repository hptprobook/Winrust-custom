//! One owner for the suite's global shortcuts: parsing and conflict detection.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;
const PRINT_SCREEN: u32 = 0x2C;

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
    // a bare letter would be taken away from every program
    let bare_ok = vk == PRINT_SCREEN || (0x70..=0x87).contains(&vk);
    if mods == 0 && !bare_ok {
        return Err(());
    }
    Ok(Some(Key { mods, vk }))
}

fn virtual_key(p: &str) -> Option<u32> {
    match p {
        "printscreen" | "prtsc" | "prtscn" => return Some(PRINT_SCREEN),
        "." => return Some(0xBE),
        "space" => return Some(0x20),
        _ => {}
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
    let name = match key.vk {
        PRINT_SCREEN => "PrintScreen".into(),
        0xBE => ".".into(),
        0x20 => "Space".into(),
        0x70..=0x87 => format!("F{}", key.vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => char::from(key.vk as u8).to_string(),
        _ => return None,
    };
    let mut text = String::new();
    for (bit, label) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (WIN, "Win+")] {
        if key.mods & bit != 0 {
            text.push_str(label);
        }
    }
    text.push_str(&name);
    parse(&text).is_ok().then_some(text)
}

/// The keys to register (in the order given) and why some are left out.
/// `winrust_file`: content of `%APPDATA%\WinRust\shortcuts.txt`; `None` while WinRust is off.
pub fn resolve<const N: usize>(texts: [&str; N], winrust_file: Option<&str>) -> ([Option<Key>; N], Vec<Conflict>) {
    let mut keys = [None; N];
    let mut conflicts = Vec::new();
    let taken: Vec<(String, Key)> = winrust_file.map_or_else(Vec::new, |file| {
        WINRUST
            .iter()
            .filter_map(|&(id, default)| {
                let own = file
                    .lines()
                    .filter_map(|l| l.split_once('='))
                    .find(|(k, _)| k.trim() == id)
                    .map(|(_, v)| v.trim());
                let key = parse(own.unwrap_or(default)).ok().flatten()?;
                Some((id.to_string(), key))
            })
            .collect()
    });
    for (i, text) in texts.into_iter().enumerate() {
        match parse(text) {
            Err(()) => conflicts.push(Conflict::Invalid(text.into())),
            Ok(None) => {}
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
