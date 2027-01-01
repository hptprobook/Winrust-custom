//! topbar: counts what can make a bar blink, for one line a second at most in `%APPDATA%\topbar-fullscreen.log`.
//! No Windows call here (host-tested: `rustc --test`).

use std::sync::Mutex;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Blink {
    MainHidden,
    MainShown,
    OtherHidden,
    OtherShown,
    BarsPlaced,
    BarsRemade,
    ExplorerShown,
    WorkAreaFixed,
    VideoStarted,
    VideoStopped,
}

const NAMES: [&str; 10] = [
    "main bar hidden",
    "main bar shown",
    "other bar hidden",
    "other bar shown",
    "bars placed again",
    "bars made again",
    "Explorer taskbar shown",
    "work area fixed",
    "video behind the bar started",
    "video behind the bar stopped",
];

/// Lines are at least this far apart, ms.
const EVERY_MS: u64 = 1000;

#[derive(Default)]
struct Tally {
    counts: [u32; NAMES.len()],
    written: u64,
}

impl Tally {
    fn add(&mut self, what: Blink) {
        let n = &mut self.counts[what as usize];
        *n = n.saturating_add(1);
    }

    fn take(&mut self, now: u64) -> Option<String> {
        if self.counts.iter().all(|&n| n == 0) || now.saturating_sub(self.written) < EVERY_MS {
            return None;
        }
        let parts: Vec<String> = NAMES.iter().zip(self.counts).filter(|&(_, n)| n > 0).map(|(name, n)| format!("{name} x{n}")).collect();
        *self = Tally { written: now, ..Tally::default() };
        Some(parts.join(", "))
    }
}

static TALLY: Mutex<Tally> = Mutex::new(Tally { counts: [0; NAMES.len()], written: 0 });

pub(crate) fn count(what: Blink) {
    TALLY.lock().unwrap_or_else(|e| e.into_inner()).add(what);
}

/// The counts since the last line, when a line is due.
pub(crate) fn take(now: u64) -> Option<String> {
    TALLY.lock().unwrap_or_else(|e| e.into_inner()).take(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_becomes_one_line_a_second_and_quiet_writes_nothing() {
        let mut t = Tally::default();
        assert_eq!(t.take(5000), None);
        for _ in 0..3 {
            t.add(Blink::OtherHidden);
            t.add(Blink::OtherShown);
        }
        t.add(Blink::BarsRemade);
        assert_eq!(t.take(5000).as_deref(), Some("other bar hidden x3, other bar shown x3, bars made again x1"));
        t.add(Blink::VideoStopped);
        assert_eq!(t.take(5999), None);
        assert_eq!(t.take(6000).as_deref(), Some("video behind the bar stopped x1"));
        assert_eq!(t.take(9000), None);
    }
}
