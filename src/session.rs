//! Test logic for one keyboard, independent of USB and drawing so it can be
//! unit tested. Fed with the keyboard's key events (matrix position, down/up,
//! the keyboard's own millisecond clock), it decides per key:
//!
//! * grey   untested
//! * yellow down right now
//! * green  pressed and released cleanly
//! * red    a problem:
//!   - already down when the test started (stuck switch or short)
//!   - stayed down for more than HELD_TOO_LONG (sticking)
//!   - fired twice from one press (chatter: re-pressed within CHATTER_MS of
//!     its release)
//!   - went down together with another key (within TOGETHER_MS on the
//!     keyboard's clock: a short between two switches, which would otherwise
//!     turn a key green without it being pressed)
//!
//! A matrix position that is not on the layout at all is also a failure.

use crate::layout::Layout;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const CHATTER_MS: u16 = 40;
pub const TOGETHER_MS: u16 = 2;
pub const HELD_TOO_LONG: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    DownAtStart,
    HeldTooLong,
    DoublePress,
    PressedTogether,
}

impl Problem {
    pub fn text(self) -> &'static str {
        match self {
            Problem::DownAtStart => "already down at start (stuck)",
            Problem::HeldTooLong => "stays down (sticking)",
            Problem::DoublePress => "fired twice from one press",
            Problem::PressedTogether => "fires together with another key (short)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Untested,
    Down,
    Pass,
    Fail(Problem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    InProgress { done: usize, total: usize },
    Pass,
    Fail,
}

pub struct Session {
    pub layout: Layout,
    pub state: Vec<KeyState>,
    index: HashMap<(u8, u8), usize>,
    last_up: Vec<Option<u16>>,
    down_at: Vec<Option<Instant>>,
    last_down: Option<(usize, u16)>,
    /// Matrix positions reported that are not on the layout.
    pub unexpected: Vec<(u8, u8)>,
    pub started: Instant,
    pub events: usize,
}

impl Session {
    pub fn new(layout: Layout) -> Self {
        let n = layout.keys.len();
        let index = layout.keys.iter().enumerate().map(|(i, k)| ((k.row, k.col), i)).collect();
        Session {
            layout,
            state: vec![KeyState::Untested; n],
            index,
            last_up: vec![None; n],
            down_at: vec![None; n],
            last_down: None,
            unexpected: Vec::new(),
            started: Instant::now(),
            events: 0,
        }
    }

    fn fail(&mut self, i: usize, p: Problem) {
        // Keep the first problem a key showed.
        if !matches!(self.state[i], KeyState::Fail(_)) {
            self.state[i] = KeyState::Fail(p);
        }
    }

    pub fn on_key(&mut self, row: u8, col: u8, down: bool, t: u16, held_at_start: bool, now: Instant) {
        self.events += 1;
        let Some(&i) = self.index.get(&(row, col)) else {
            if !self.unexpected.contains(&(row, col)) {
                self.unexpected.push((row, col));
            }
            return;
        };
        if held_at_start {
            self.fail(i, Problem::DownAtStart);
            self.down_at[i] = Some(now);
            return;
        }
        if down {
            if let Some(up) = self.last_up[i] {
                if t.wrapping_sub(up) < CHATTER_MS {
                    self.fail(i, Problem::DoublePress);
                }
            }
            if let Some((j, tj)) = self.last_down {
                if j != i && self.down_at[j].is_some() && t.wrapping_sub(tj) <= TOGETHER_MS {
                    self.fail(i, Problem::PressedTogether);
                    self.fail(j, Problem::PressedTogether);
                }
            }
            self.last_down = Some((i, t));
            self.down_at[i] = Some(now);
            if !matches!(self.state[i], KeyState::Fail(_)) {
                self.state[i] = KeyState::Down;
            }
        } else {
            self.down_at[i] = None;
            self.last_up[i] = Some(t);
            if self.state[i] == KeyState::Down {
                self.state[i] = KeyState::Pass;
            }
        }
    }

    /// Call regularly: flags keys that stay down.
    pub fn tick(&mut self, now: Instant) {
        for i in 0..self.state.len() {
            if let Some(since) = self.down_at[i] {
                if now.duration_since(since) > HELD_TOO_LONG {
                    self.fail(i, Problem::HeldTooLong);
                }
            }
        }
    }

    pub fn verdict(&self) -> Verdict {
        let failed = !self.unexpected.is_empty() || self.state.iter().any(|s| matches!(s, KeyState::Fail(_)));
        if failed {
            return Verdict::Fail;
        }
        let done = self.state.iter().filter(|s| **s == KeyState::Pass).count();
        if done == self.state.len() {
            Verdict::Pass
        } else {
            Verdict::InProgress { done, total: self.state.len() }
        }
    }

    /// One line per problem, for the screen and the log.
    pub fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .state
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                KeyState::Fail(p) => Some(format!("{}: {}", self.layout.keys[i].label, p.text())),
                _ => None,
            })
            .collect();
        for (r, c) in &self.unexpected {
            out.push(format!("unknown key at matrix {r},{c} (short?)"));
        }
        out
    }

    pub fn untested_labels(&self) -> Vec<String> {
        self.state
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, KeyState::Untested | KeyState::Down))
            .map(|(i, _)| self.layout.keys[i].label.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{for_product, PID_QWERTYMAX};

    fn session() -> Session {
        Session::new(for_product(PID_QWERTYMAX))
    }

    fn tap(s: &mut Session, row: u8, col: u8, t: u16) {
        let now = Instant::now();
        s.on_key(row, col, true, t, false, now);
        s.on_key(row, col, false, t + 60, false, now);
    }

    #[test]
    fn pressing_every_key_once_passes() {
        let mut s = session();
        let keys: Vec<_> = s.layout.keys.iter().map(|k| (k.row, k.col)).collect();
        let mut t: u16 = 65000; // crosses the u16 wrap on purpose
        for (r, c) in keys {
            assert_ne!(s.verdict(), Verdict::Pass);
            tap(&mut s, r, c, t);
            t = t.wrapping_add(150);
        }
        assert_eq!(s.verdict(), Verdict::Pass);
    }

    #[test]
    fn progress_counts_released_keys() {
        let mut s = session();
        let now = Instant::now();
        s.on_key(5, 4, true, 100, false, now);
        assert_eq!(s.verdict(), Verdict::InProgress { done: 0, total: 163 });
        s.on_key(5, 4, false, 160, false, now);
        assert_eq!(s.verdict(), Verdict::InProgress { done: 1, total: 163 });
    }

    #[test]
    fn pressing_a_key_twice_on_purpose_is_fine() {
        let mut s = session();
        tap(&mut s, 5, 4, 100);
        tap(&mut s, 5, 4, 400);
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Pass);
    }

    #[test]
    fn chatter_fails() {
        let mut s = session();
        let now = Instant::now();
        s.on_key(5, 4, true, 100, false, now);
        s.on_key(5, 4, false, 150, false, now);
        s.on_key(5, 4, true, 165, false, now); // 15 ms after release
        s.on_key(5, 4, false, 200, false, now);
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Fail(Problem::DoublePress));
        assert_eq!(s.verdict(), Verdict::Fail);
    }

    #[test]
    fn key_down_at_start_fails() {
        let mut s = session();
        s.on_key(5, 4, true, 0, true, Instant::now());
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Fail(Problem::DownAtStart));
    }

    #[test]
    fn two_keys_on_the_same_tick_fail_both() {
        let mut s = session();
        let now = Instant::now();
        s.on_key(5, 4, true, 100, false, now);
        s.on_key(5, 5, true, 101, false, now);
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Fail(Problem::PressedTogether));
        assert_eq!(s.state[s.index[&(5, 5)]], KeyState::Fail(Problem::PressedTogether));
    }

    #[test]
    fn fast_rolling_presses_are_fine() {
        let mut s = session();
        let now = Instant::now();
        s.on_key(5, 4, true, 100, false, now);
        s.on_key(5, 5, true, 130, false, now); // 30 ms later: a human
        s.on_key(5, 4, false, 150, false, now);
        s.on_key(5, 5, false, 180, false, now);
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Pass);
        assert_eq!(s.state[s.index[&(5, 5)]], KeyState::Pass);
    }

    #[test]
    fn key_held_too_long_fails() {
        let mut s = session();
        let t0 = Instant::now();
        s.on_key(5, 4, true, 100, false, t0);
        s.tick(t0 + Duration::from_secs(1));
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Down);
        s.tick(t0 + HELD_TOO_LONG + Duration::from_millis(1));
        assert_eq!(s.state[s.index[&(5, 4)]], KeyState::Fail(Problem::HeldTooLong));
    }

    #[test]
    fn unknown_matrix_position_fails() {
        let mut s = session();
        s.on_key(0, 23, true, 100, false, Instant::now());
        assert_eq!(s.unexpected, vec![(0, 23)]);
        assert_eq!(s.verdict(), Verdict::Fail);
    }
}
