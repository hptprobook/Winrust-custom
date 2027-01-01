//! When the bar leaves a window alone, with no Windows call (host-tested: `rustc --test`).
//!
//! A game that owns the screen is never covered or resized, and for a moment after it lets go (it switches modes). A
//! maximized window that reaches into the bar's strip is shrunk once: one that grows back is not fought, the bar hides
//! over it instead. Fighting it made the bar flicker and threw FC Online out of full screen.

/// How long after a game lets go of the screen it still counts as owning it, ms.
pub(crate) const HOLD_MS: u64 = 3000;

/// How long a resize gets to arrive before a window still in the strip counts as one that grew back, ms.
pub(crate) const SETTLE_MS: u64 = 1500;

/// The game that owns the screen: its window, its monitor ([left, top, right, bottom]) and until when it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hold {
    pub(crate) win: isize,
    pub(crate) monitor: [i32; 4],
    pub(crate) until: u64,
}

/// `owned`: Windows says a screen is owned. `front`: the app window in front and its monitor. `prev_shown`: the window
/// of `prev` is still shown. Windows does not say which screen is owned, so the game found first keeps it while its
/// window is shown: working on another screen meanwhile must not move the hold there and raise the bar over the game.
pub(crate) fn next_hold(prev: Option<Hold>, owned: bool, front: Option<(isize, [i32; 4])>, prev_shown: bool, now: u64) -> Option<Hold> {
    if !owned {
        return prev.filter(|h| now < h.until);
    }
    let until = now + HOLD_MS;
    let kept = prev.filter(|h| prev_shown && front.is_none_or(|(_, m)| m != h.monitor));
    kept.map(|h| Hold { until, ..h })
        .or_else(|| front.map(|(win, monitor)| Hold { win, monitor, until }))
        .or_else(|| prev.map(|h| Hold { until, ..h }))
}

/// A window and its process: a closed window's handle is used again.
pub(crate) type Win = (isize, u32);

/// What to do with a maximized window that reaches into the bar's strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Shrink it, for the first time under this work area.
    Shrink,
    /// Shrunk a moment ago: the window has not moved yet.
    Wait,
    /// It was shrunk and grew back (now, for the first time): leave it, the bar hides over it.
    GaveUp,
    /// Known to grow back: leave it.
    Leave,
}

/// The windows already shrunk, and those that grew back.
#[derive(Default)]
pub(crate) struct Shrunk {
    once: Vec<(Win, [i32; 4], u64)>,
    stubborn: Vec<Win>,
}

impl Shrunk {
    /// `w` was resized out of the strip of `work` at `now`. `alive` drops the windows that are gone.
    pub(crate) fn note(&mut self, w: Win, work: [i32; 4], now: u64, alive: impl Fn(Win) -> bool) {
        self.once.retain(|&(win, _, _)| alive(win));
        self.stubborn.retain(|&win| alive(win));
        if !self.once.iter().any(|&(win, at, _)| win == w && at == work) {
            self.once.push((w, work, now));
        }
    }

    pub(crate) fn reach(&mut self, w: Win, work: [i32; 4], now: u64, alive: impl Fn(Win) -> bool) -> Reach {
        if self.stubborn.contains(&w) {
            return Reach::Leave;
        }
        match self.once.iter().find(|&&(win, at, _)| win == w && at == work) {
            None => {
                self.note(w, work, now, alive);
                Reach::Shrink
            }
            Some(&(_, _, at)) if now.saturating_sub(at) < SETTLE_MS => Reach::Wait,
            Some(_) => {
                self.stubborn.push(w);
                Reach::GaveUp
            }
        }
    }

    pub(crate) fn stubborn(&self, w: Win) -> bool {
        self.stubborn.contains(&w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: [i32; 4] = [0, 0, 1920, 1080];
    const RIGHT: [i32; 4] = [1920, 0, 3840, 1080];

    #[test]
    fn a_game_keeps_the_screen_for_a_moment_after_letting_go() {
        let held = next_hold(None, true, Some((7, LEFT)), false, 1000);
        assert_eq!(held, Some(Hold { win: 7, monitor: LEFT, until: 1000 + HOLD_MS }));
        assert_eq!(next_hold(held, false, None, false, 1000 + HOLD_MS - 1), held);
        assert_eq!(next_hold(held, false, None, false, 1000 + HOLD_MS), None);
        assert_eq!(next_hold(None, false, Some((7, LEFT)), false, 1000), None);
    }

    #[test]
    fn work_on_another_screen_does_not_take_the_hold_from_a_shown_game() {
        let held = next_hold(None, true, Some((7, LEFT)), false, 0);
        assert_eq!(next_hold(held, true, Some((9, RIGHT)), true, 500).map(|h| (h.win, h.monitor)), Some((7, LEFT)));
        // the game is gone: the window in front is the owner
        assert_eq!(next_hold(held, true, Some((9, RIGHT)), false, 500).map(|h| (h.win, h.monitor)), Some((9, RIGHT)));
        // a new window on the same screen (the launcher handing over to the game)
        assert_eq!(next_hold(held, true, Some((8, LEFT)), true, 500).map(|h| h.win), Some(8));
        // no app window in front (mode switch, Start): the game stays
        assert_eq!(next_hold(held, true, None, false, 500).map(|h| h.win), Some(7));
    }

    #[test]
    fn a_window_is_shrunk_once_and_left_when_it_grows_back() {
        let (mut s, w, work) = (Shrunk::default(), (1, 10), [0, 0, 1920, 1040]);
        assert_eq!(s.reach(w, work, 0, |_| true), Reach::Shrink);
        assert_eq!(s.reach(w, work, SETTLE_MS - 1, |_| true), Reach::Wait);
        assert!(!s.stubborn(w));
        assert_eq!(s.reach(w, work, SETTLE_MS, |_| true), Reach::GaveUp);
        assert_eq!(s.reach(w, work, 4000, |_| true), Reach::Leave);
        assert_eq!(s.reach(w, [0, 40, 1920, 1080], 3000, |_| true), Reach::Leave);
        assert!(s.stubborn(w));
    }

    #[test]
    fn another_work_area_or_process_gets_its_own_shrink_and_closed_windows_are_forgotten() {
        let (mut s, work) = (Shrunk::default(), [0, 0, 1920, 1040]);
        assert_eq!(s.reach((1, 10), work, 0, |_| true), Reach::Shrink);
        assert_eq!(s.reach((1, 10), [0, 0, 1280, 680], 100, |_| true), Reach::Shrink);
        assert_eq!(s.reach((1, 11), work, 2000, |w| w.1 == 11), Reach::Shrink); // the handle is used again
        assert_eq!(s.once.len(), 1);
    }
}
