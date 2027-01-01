//! Frames a second, from the number of frames a game presented in each stretch of time.

/// Frames of the first seconds are not counted: a game that just started is not representative.
const WARM: u32 = 3000;
const HISTORY: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stats {
    pub current: u32,
    pub average: u32,
    pub highest: u32,
    pub lowest: u32,
}

#[derive(Clone, Default)]
pub struct Meter {
    frames: u32,
    ms: u32,
    warm: u32,
    total_frames: u64,
    total_ms: u64,
    stats: Stats,
    history: Vec<u32>,
}

impl Meter {
    /// `frames` were presented in the last `ms` milliseconds. A second is one sample.
    pub fn add(&mut self, frames: u32, ms: u32) {
        // the computer slept or the reading stalled: that stretch says nothing
        if ms > 3000 {
            (self.frames, self.ms) = (0, 0);
            return;
        }
        (self.frames, self.ms) = (self.frames.saturating_add(frames), self.ms + ms);
        if self.ms < 1000 {
            return;
        }
        let (frames, ms) = (std::mem::take(&mut self.frames), std::mem::take(&mut self.ms));
        let rate = ((u64::from(frames) * 1000 + u64::from(ms) / 2) / u64::from(ms)) as u32;
        self.stats.current = rate;
        // nothing drawn: a loading screen or a minimized game
        if rate == 0 {
            return;
        }
        if self.warm < WARM {
            self.warm += ms;
            return;
        }
        self.total_frames += u64::from(frames);
        self.total_ms += u64::from(ms);
        self.stats.average = ((self.total_frames * 1000 + self.total_ms / 2) / self.total_ms) as u32;
        self.stats.highest = self.stats.highest.max(rate);
        self.stats.lowest = if self.stats.lowest == 0 { rate } else { self.stats.lowest.min(rate) };
        self.history.push(rate);
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
    }

    /// `average`, `highest` and `lowest` are 0 while warming up.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn history(&self) -> &[u32] {
        &self.history
    }

    pub fn reset(&mut self) {
        *self = Meter::default();
    }
}
