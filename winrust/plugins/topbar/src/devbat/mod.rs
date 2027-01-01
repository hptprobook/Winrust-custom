//! The batteries of wireless devices beside the PC's own on the bar. The WinApril host reads the hardware, once for
//! everyone, and writes what it knows to %ProgramData%\WinRust\winapril-battery.txt; the bar only reads that file.

use std::{
    sync::{Condvar, Mutex, Once},
    time::Duration,
};

#[derive(Clone, Hash, PartialEq, Debug)]
pub(crate) struct Dev {
    pub name: String,
    /// The last level read; None when there never was one.
    pub pct: Option<u8>,
    pub charging: bool,
    /// False: `pct` is an old reading, taken at `at`.
    pub fresh: bool,
    pub at: String,
    pub glyph: &'static str, // Segoe Fluent Icons
}

impl Dev {
    pub(crate) fn level(&self) -> String {
        self.pct.map_or_else(|| "—".into(), |p| format!("{p}%"))
    }
    /// An old or missing reading is greyed.
    pub(crate) fn color(&self, ink: u32, dim: u32) -> u32 {
        match self.pct {
            Some(p) if self.fresh => crate::battery_color(p.into(), self.charging, false, ink),
            _ => dim,
        }
    }
}

static DEVS: Mutex<Vec<Dev>> = Mutex::new(Vec::new());
static WAKE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

const LOCAL_CONTAINER: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

/// One line per device: glyph, level or -, charging, fresh, time of the level, name.
fn parse(text: &str) -> Vec<Dev> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(6, '\t');
            let glyph = match f.next()? {
                "e962" => "\u{E962}", // mouse
                "e765" => "\u{E765}", // keyboard
                "e7fc" => "\u{E7FC}", // pad
                "e7f6" => "\u{E7F6}", // audio
                _ => "\u{E702}",     // Bluetooth
            };
            let pct = f.next()?.parse().ok().filter(|&p: &u8| p <= 100);
            let charging = f.next()? == "1";
            let fresh = f.next()? == "1";
            let at = f.next()?.to_string();
            let name = f.next()?.to_string();
            Some(Dev { name, pct, charging, fresh, at, glyph })
        })
        .collect()
}

/// The devices last seen with a battery level, in a stable order.
pub(crate) fn list() -> Vec<Dev> {
    if crate::opt(crate::Opt::NoDeviceBattery) != 0 {
        return Vec::new();
    }
    DEVS.lock().map(|d| d.clone()).unwrap_or_default()
}

/// Clears cached devices when hidden, or wakes the reading thread so re-enabling refreshes without waiting 5 s.
pub(crate) fn on_opt_change(hidden: bool) {
    if hidden {
        DEVS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    } else {
        let mut g = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
        *g = g.wrapping_add(1);
        WAKE.1.notify_all();
    }
}

/// Starts the reading thread (once).
pub(crate) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        crate::shared::spawn(|| {
            let file = std::path::PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default()).join("WinRust").join("winapril-battery.txt");
            loop {
                let tick = *WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
                {
                    let found = std::fs::read_to_string(&file).map(|t| parse(&t)).unwrap_or_default();
                    let mut d = DEVS.lock().unwrap_or_else(|e| e.into_inner());
                    if crate::opt(crate::Opt::NoDeviceBattery) == 0 {
                        *d = found;
                    } else {
                        d.clear();
                    }
                }
                let g = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
                if *g == tick {
                    let _ = WAKE.1.wait_timeout(g, Duration::from_secs(5));
                }
            }
        });
    });
}

pub(super) fn valid_container(b: Option<Vec<u8>>) -> Option<[u8; 16]> {
    let raw = b?;
    let arr: [u8; 16] = raw.get(..16)?.try_into().ok()?;
    (arr != [0; 16] && arr != LOCAL_CONTAINER).then_some(arr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_host_wrote() {
        let devs = parse("e962\t80\t1\t1\t14:05\tMX Master 3S\ne7f6\t-\t0\t0\t\tArctis Nova 7\nbroken line\n");
        assert_eq!(devs.len(), 2);
        assert_eq!((devs[0].level(), devs[0].charging, devs[0].glyph), ("80%".to_string(), true, "\u{E962}"));
        assert_eq!((devs[1].level(), devs[1].fresh, devs[1].name.as_str()), ("—".to_string(), false, "Arctis Nova 7"));
    }

    #[test]
    fn no_device_battery_hides_and_restores_list() {
        use std::sync::atomic::Ordering::Relaxed;
        struct Guard {
            prev_opt: u32,
            prev_devs: Vec<Dev>,
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                crate::opt_vals()[crate::Opt::NoDeviceBattery as usize].store(self.prev_opt, Relaxed);
                if let Ok(mut d) = DEVS.lock() {
                    *d = std::mem::take(&mut self.prev_devs);
                }
            }
        }
        let slot = &crate::opt_vals()[crate::Opt::NoDeviceBattery as usize];
        let prev_opt = slot.load(Relaxed);
        let prev_devs = DEVS.lock().unwrap().clone();
        let _guard = Guard { prev_opt, prev_devs };

        let sample = vec![Dev { name: "MX Master 3S".into(), pct: Some(80), charging: false, fresh: true, at: "9:00".into(), glyph: "\u{E962}" }];
        *DEVS.lock().unwrap() = sample.clone();

        slot.store(0, Relaxed);
        assert_eq!(list(), sample);
        slot.store(1, Relaxed);
        assert!(list().is_empty());
        on_opt_change(true);
        slot.store(0, Relaxed);
        assert!(list().is_empty());
    }
}
