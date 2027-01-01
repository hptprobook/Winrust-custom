//! Batteries of wireless devices: what one reading means, what is kept between readings, when to tell the user, and the
//! bytes of the protocols. The host reads once for everyone; the bar only shows what `publish` wrote.
//! The Windows calls are in `win/battery.rs`.

pub mod rawm;
pub mod reports;

use crate::text::Lang;

/// One notice per level in a discharge.
pub const LEVELS: [u8; 3] = [20, 10, 5];
/// A charged device reads above this before its levels are announced again.
const REARM: u8 = 25;
/// How long a device that went away stays listed with its last reading.
const KEEP_SECONDS: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    Mouse,
    Keyboard,
    Pad,
    Audio,
    #[default]
    Other,
}

impl Kind {
    /// Segoe Fluent Icons, as the bar draws it.
    pub fn glyph(self) -> u32 {
        match self {
            Kind::Mouse => 0xE962,
            Kind::Keyboard => 0xE765,
            Kind::Pad => 0xE7FC,
            Kind::Audio => 0xE7F6,
            Kind::Other => 0xE702,
        }
    }
}

/// What a device said this time; `pct` is None when it is there but gave no level.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reading {
    pub name: String,
    pub kind: Kind,
    pub pct: Option<u8>,
    pub charging: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Device {
    /// Also what tells devices apart: a mouse on its cable and behind its receiver is one entry.
    pub name: String,
    pub kind: Kind,
    /// The last level read, or None when there never was one.
    pub pct: Option<u8>,
    pub charging: bool,
    /// `pct` comes from the latest look at the hardware.
    pub fresh: bool,
    /// When `pct` was read: seconds since 1970, and the local time of day.
    pub seen: u64,
    pub at: String,
}

impl Device {
    /// "80%", "80% (14:05)" for an old reading, or "—".
    pub fn level(&self) -> String {
        match self.pct {
            Some(p) if self.fresh => format!("{p}%"),
            Some(p) => format!("{p}% ({})", self.at),
            None => "—".into(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Notice {
    pub name: String,
    pub level: u8,
    pub pct: u8,
}

#[derive(Default)]
pub struct Store {
    pub devices: Vec<Device>,
    /// The lowest level announced in this discharge, by device name.
    said: Vec<(String, u8)>,
}

/// The level to announce at `pct` when `said` is the lowest already announced: each once, and one notice when several
/// were passed at once.
fn due(said: Option<u8>, pct: u8) -> Option<u8> {
    LEVELS.into_iter().filter(|&l| pct <= l).min().filter(|&l| said.is_none_or(|s| l < s))
}

/// One entry per name: the one with a level wins, and charging from either counts.
fn merge(readings: Vec<Reading>) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    for r in readings {
        match out.iter_mut().find(|o| o.name == r.name) {
            Some(o) => {
                let charging = o.charging || r.charging;
                // the reading from a cable (charging) is the live one
                if o.pct.is_none() || (r.charging && r.pct.is_some()) {
                    o.pct = r.pct;
                }
                o.charging = charging;
            }
            None => out.push(r),
        }
    }
    out
}

impl Store {
    /// Takes one look at the hardware and returns the notices to show for the devices not in `hidden`.
    pub fn update(&mut self, readings: Vec<Reading>, hidden: &[String], now: u64, at: &str) -> Vec<Notice> {
        let readings = merge(readings);
        for d in &mut self.devices {
            d.fresh = false;
            d.charging = false;
        }
        let mut notices = Vec::new();
        for r in readings {
            let index = match self.devices.iter().position(|d| d.name == r.name) {
                Some(i) => i,
                None => {
                    self.devices.push(Device { name: r.name.clone(), kind: r.kind, pct: None, charging: false, fresh: false, seen: now, at: String::new() });
                    self.devices.len() - 1
                }
            };
            let d = &mut self.devices[index];
            d.kind = r.kind;
            let Some(pct) = r.pct else {
                if d.pct.is_none() {
                    d.seen = now;
                }
                continue;
            };
            (d.pct, d.charging, d.fresh, d.seen, d.at) = (Some(pct), r.charging, true, now, at.into());
            if r.charging || pct > REARM {
                self.said.retain(|(n, _)| n != &r.name);
            } else if !hidden.contains(&r.name)
                && let Some(level) = due(self.said.iter().find(|(n, _)| n == &r.name).map(|s| s.1), pct)
            {
                self.said.retain(|(n, _)| n != &r.name);
                self.said.push((r.name.clone(), level));
                notices.push(Notice { name: r.name, level, pct });
            }
        }
        self.devices.retain(|d| now.saturating_sub(d.seen) < KEEP_SECONDS);
        notices
    }

    /// What was announced, kept over a restart so that it is not said twice.
    pub fn said_text(&self) -> String {
        self.said.iter().map(|(n, l)| format!("{l}\t{n}\n")).collect()
    }

    pub fn load_said(&mut self, text: &str) {
        self.said = text.lines().filter_map(|line| line.split_once('\t')).filter_map(|(l, n)| Some((n.to_string(), l.parse().ok()?))).collect();
    }

    /// The file the bar reads: glyph, level or -, charging, fresh, time of the level, name. Hidden devices are left out.
    pub fn publish(&self, hidden: &[String]) -> String {
        self.devices
            .iter()
            .filter(|d| !hidden.contains(&d.name))
            .map(|d| {
                let pct = d.pct.map_or("-".into(), |p| p.to_string());
                format!("{:x}\t{pct}\t{}\t{}\t{}\t{}\n", d.kind.glyph(), u8::from(d.charging), u8::from(d.fresh), d.at, d.name)
            })
            .collect()
    }

    /// The tray icon's tooltip: Windows takes 127 UTF-16 units, so only whole lines are kept.
    pub fn tooltip(&self, hidden: &[String]) -> String {
        let mut tip = String::from("WinApril");
        for d in self.devices.iter().filter(|d| !hidden.contains(&d.name)) {
            let line = format!("\n{}: {}{}", d.name, d.level(), if d.charging { " ⚡" } else { "" });
            if tip.encode_utf16().count() + line.encode_utf16().count() > 127 {
                break;
            }
            tip.push_str(&line);
        }
        tip
    }
}

pub fn notice_text(n: &Notice, lang: Lang) -> String {
    match lang {
        Lang::Vi => format!("{}: còn {}% pin, hãy cắm sạc.", n.name, n.pct),
        Lang::En => format!("{}: {}% left, plug in the charger.", n.name, n.pct),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str, pct: Option<u8>, charging: bool) -> Reading {
        Reading { name: name.into(), kind: Kind::Mouse, pct, charging }
    }

    fn levels(day: &[(u8, bool)]) -> Vec<u8> {
        let mut store = Store::default();
        day.iter().flat_map(|&(pct, charging)| store.update(vec![read("m", Some(pct), charging)], &[], 0, "")).map(|n| n.level).collect()
    }

    #[test]
    fn each_level_once_in_a_discharge() {
        let down: Vec<_> = (1..=40).rev().map(|p| (p, false)).collect();
        assert_eq!(levels(&down), [20, 10, 5]);
        assert_eq!(levels(&[(20, false), (21, false), (19, false)]), [20]);
        assert_eq!(levels(&[(4, false), (3, false)]), [5]);
        assert_eq!(levels(&[(18, false), (18, true), (18, false)]), [20, 20]);
        assert_eq!(levels(&[(9, false), (90, false), (20, false)]), [10, 20]);
    }

    #[test]
    fn what_was_said_survives_a_restart() {
        let mut first = Store::default();
        first.update(vec![read("m", Some(9), false)], &[], 0, "");
        let mut second = Store::default();
        second.load_said(&first.said_text());
        assert!(second.update(vec![read("m", Some(8), false)], &[], 0, "").is_empty());
    }

    #[test]
    fn a_silent_or_gone_device_keeps_its_last_level_as_old_and_says_nothing() {
        let mut s = Store::default();
        s.update(vec![read("m", Some(50), false)], &[], 100, "14:05");
        assert!(s.update(vec![read("m", None, false)], &[], 160, "14:06").is_empty());
        assert_eq!(s.devices[0].level(), "50% (14:05)");
        assert!(s.update(vec![], &[], 220, "14:07").is_empty());
        assert!(!s.devices[0].fresh);
        s.update(vec![], &[], 100 + KEEP_SECONDS, "14:05");
        assert!(s.devices.is_empty());
        s.update(vec![read("k", None, false)], &[], 0, "");
        assert_eq!(s.devices[0].level(), "—");
    }

    #[test]
    fn cable_and_receiver_are_one_device() {
        let mut s = Store::default();
        s.update(vec![read("m", None, false), read("m", Some(70), true)], &[], 0, "");
        assert_eq!(s.devices.len(), 1);
        assert_eq!((s.devices[0].pct, s.devices[0].charging), (Some(70), true));
        s.update(vec![read("m", Some(60), false), read("m", Some(72), true)], &[], 0, "");
        assert_eq!((s.devices[0].pct, s.devices[0].charging), (Some(72), true));
    }

    #[test]
    fn hidden_devices_are_not_shown_or_announced() {
        let mut s = Store::default();
        let hidden = vec!["m".to_string()];
        assert!(s.update(vec![read("m", Some(3), false), read("k", Some(90), false)], &hidden, 0, "9:00").is_empty());
        assert_eq!(s.publish(&hidden), "e962\t90\t0\t1\t9:00\tk\n");
        assert_eq!(s.tooltip(&hidden), "WinApril\nk: 90%");
    }

    #[test]
    fn the_tooltip_fits_windows() {
        let mut s = Store::default();
        s.update((0..9).map(|i| read(&format!("a rather long device name {i}"), Some(50), false)).collect(), &[], 0, "");
        assert!(s.tooltip(&[]).encode_utf16().count() <= 127);
    }
}
