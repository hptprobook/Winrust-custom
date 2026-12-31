use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
pub fn file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"))
        .join("WinApril")
        .join(name)
}
pub fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec(value)?;
    fs::write(&tmp, bytes)?;
    fs::File::options().write(true).open(&tmp)?.sync_all()?;
    fs::rename(tmp, path)
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub n: u32,
    pub d: u32,
}
impl Mode {
    pub fn lower(&self, other: &Self) -> bool {
        self.n as u64 * (other.d as u64) < other.n as u64 * self.d as u64
    }
    pub fn valid(&self) -> bool {
        self.w > 0 && self.h > 0 && self.n > 0 && self.d > 0
    }
    pub fn hz(&self) -> String {
        format!("{:.3} Hz", self.n as f64 / self.d as f64)
    }
    pub fn normalized(mut self) -> Self {
        let (mut a, mut b) = (self.n, self.d);
        while b != 0 {
            (a, b) = (b, a % b)
        }
        if a > 0 {
            self.n /= a;
            self.d /= a
        }
        self
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub rotation: i32,
    pub scaling: i32,
    pub mode: Mode,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journal {
    pub before: Vec<Screen>,
    pub after: Vec<Screen>,
    pub index: usize,
    pub token: String,
    pub kept: bool,
}
pub fn must_restore(kept: bool, host_alive: bool, elapsed: std::time::Duration) -> bool {
    !host_alive || (!kept && elapsed >= std::time::Duration::from_secs(15))
}
impl Journal {
    pub fn prepare(
        before: Vec<Screen>,
        index: usize,
        mode: Mode,
        supported: &[Mode],
        token: String,
    ) -> Option<Self> {
        if !mode.valid()
            || !supported.contains(&mode)
            || before.iter().enumerate().any(|(i, s)| {
                s.id.is_empty()
                    || !s.mode.valid()
                    || before[..i].iter().any(|p| p.id == s.id || p.name == s.name)
            })
        {
            return None;
        }
        let mut after = before.clone();
        let s = after.get_mut(index)?;
        if s.mode == mode {
            return None;
        }
        s.mode = mode;
        Some(Self {
            before,
            after,
            index,
            token,
            kept: false,
        })
    }
    pub fn restore(&self, current: &[Screen]) -> Option<&Mode> {
        if current != self.after || self.before.len() != current.len() {
            return None;
        }
        let mut expected = self.before.clone();
        expected.get_mut(self.index)?.mode = current.get(self.index)?.mode.clone();
        (expected == current).then(|| &self.before[self.index].mode)
    }
}
#[derive(Default)]
pub struct Lifetime {
    running: bool,
}
impl Lifetime {
    pub fn edge(&mut self, now: bool) -> Option<bool> {
        if now == self.running {
            return None;
        }
        self.running = now;
        Some(now)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watchdog() {
        use std::time::Duration;
        for kept in [true, false] {
            assert!(must_restore(kept, false, Duration::ZERO));
            assert!(!must_restore(kept, true, Duration::from_millis(14999)));
            assert_eq!(must_restore(kept, true, Duration::from_secs(15)), !kept);
        }
    }
    #[test]
    fn recovery() {
        let a = Mode {
            w: 1920,
            h: 1080,
            n: 60,
            d: 1,
        };
        let b = Mode {
            n: 60000,
            d: 1001,
            ..a.clone()
        };
        assert!(b.lower(&a));
        assert_eq!(
            b.clone(),
            Mode {
                n: 120000,
                d: 2002,
                ..a.clone()
            }
            .normalized()
        );
        let s = Screen {
            id: "monitor".into(),
            name: "display".into(),
            mode: a.clone(),
            ..Default::default()
        };
        let prep = |v| Journal::prepare(v, 0, b.clone(), std::slice::from_ref(&b), "test".into());
        assert!(prep(vec![s.clone(), s.clone()]).is_none());
        assert!(Journal::prepare(vec![s.clone()], 0, b.clone(), &[], String::new()).is_none());
        let j = prep(vec![s]).unwrap();
        assert_eq!(j.restore(&j.after), Some(&a));
        assert!(j.restore(&j.before).is_none());
        let mut changed = j.after.clone();
        changed[0].id.push('2');
        assert!(j.restore(&changed).is_none());
        assert!(j.restore(&[]).is_none());
        let mut other = j.after.clone();
        other[0].mode.w = 800;
        assert!(j.restore(&other).is_none());
        let mut other = j.after.clone();
        other[0].rotation = 3;
        assert!(j.restore(&other).is_none());
        let mut bad = j.clone();
        bad.index = usize::MAX;
        assert!(bad.restore(&j.after).is_none());
        let bytes = serde_json::to_vec(&j).unwrap();
        let recovered: Journal = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(recovered.restore(&j.after), Some(&a));
    }
    #[test]
    fn process_edges() {
        let mut l = Lifetime::default();
        assert_eq!(
            [false, true, true, false, false].map(|v| l.edge(v)),
            [None, Some(true), None, Some(false), None]
        );
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub mode: Mode,
    pub game: String,
    pub auto: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Presets {
    pub slots: [Preset; 3],
    pub selected: usize,
}
#[derive(Default, Clone)]
pub struct DisplayView {
    pub monitor: String,
    pub mode: Mode,
    pub preset: Preset,
    pub slot: usize,
    pub notice: String,
    pub seconds: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Monitor,
    Resolution,
    Rate,
    Save,
    Slot,
    Apply,
    Undo,
    Keep,
    Game,
    Auto,
    Scan,
    Valorant,
}
