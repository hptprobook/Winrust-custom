//! What Windows reports about the connected displays, and the one thing left of the removed
//! gaming mode: telling whether a temporary resolution from version 0.2 is still on screen.

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, Default, PartialEq, Eq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub n: u32,
    pub d: u32,
}

impl Mode {
    /// The same size at a refresh rate less than 0.01 Hz away: Windows may write one rate as
    /// different fractions. 59.94 and 60 Hz stay different.
    fn same_timing(&self, other: &Self) -> bool {
        let diff = (self.n as u128 * other.d as u128).abs_diff(other.n as u128 * self.d as u128);
        (self.w, self.h) == (other.w, other.h) && diff * 100 < self.d as u128 * other.d as u128
    }
}

#[derive(Clone, Debug, Deserialize, Default, PartialEq, Eq)]
pub struct Screen {
    /// Device path, then '|' and the adapter and target numbers, which a restart may change.
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub rotation: i32,
    pub mode: Mode,
}

/// The recovery file version 0.2 wrote before it switched a display.
#[derive(Deserialize)]
pub struct Journal {
    pub after: Vec<Screen>,
}

impl Journal {
    /// The switch is still in place only while every display shows what it made: after any
    /// later change, by the user or another program, the configuration is not ours to touch.
    pub fn still_shown(&self, current: &[Screen]) -> bool {
        let device = |s: &Screen| s.id.split('|').next().unwrap_or_default().to_owned();
        !current.is_empty()
            && self.after.len() == current.len()
            && self.after.iter().zip(current).all(|(a, b)| device(a) == device(b) && a.rotation == b.rotation && a.mode.same_timing(&b.mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal() -> Journal {
        let screen = r#"{"id":"monitor|0:1:2","name":"d","x":0,"y":0,"rotation":1,"scaling":1,"mode":{"w":1280,"h":960,"n":240,"d":1}}"#;
        serde_json::from_str(&format!(r#"{{"before":[],"after":[{screen}],"index":0,"token":"t","kept":true}}"#)).unwrap()
    }

    #[test]
    fn the_old_switch_is_ours_only_while_it_shows() {
        let j = journal();
        let mut now = j.after.clone();
        assert!(j.still_shown(&now));
        now[0].id = "monitor|9:9:9".into();
        now[0].mode.n = 239_999;
        now[0].mode.d = 1000;
        assert!(j.still_shown(&now), "a restart renumbers adapters and rates round differently");
        now[0].mode.w = 1920;
        assert!(!j.still_shown(&now));
        let mut other = j.after.clone();
        other[0].rotation = 2;
        assert!(!j.still_shown(&other));
        let mut other = j.after.clone();
        other[0].id = "other|0:1:2".into();
        assert!(!j.still_shown(&other));
        assert!(!j.still_shown(&[]));
    }
}
