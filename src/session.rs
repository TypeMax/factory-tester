//! Test logic for one keyboard, independent of USB and drawing so it can be
//! unit tested. Fed with the keyboard's key events (matrix position, down/up,
//! the keyboard's own millisecond clock), it decides per key:
//!
//! * grey   untested
//! * yellow down right now
//! * orange pressed together with another key: press it again on its own
//! * green  pressed and released cleanly
//! * red    a defect
//!
//! The rules are built so that a good keyboard handled carelessly never goes
//! red (a false FAIL costs a good unit). Only these are red:
//!
//! * DoublePress: TWICE, the key went down again within CHATTER_MS of its
//!   reported release. The firmware already debounces (25 ms, release
//!   reported only after 25 ms open), so this means the contact re-closed
//!   after ~40 ms open: a chattering switch the customer would see as doubled
//!   letters. The first time only asks for a re-press (orange): a palm
//!   lifting off a key and a finger landing on it can, rarely, be that fast.
//! * PressedTogether: the same two keys went down within TOGETHER_MS of each
//!   other TWICE. The first time only asks for a re-press (orange): two
//!   fingers can land on one scan by chance, but a short between two switches
//!   does it on every press. After that, a key only turns green from a press
//!   made with no other key down.
//! * An unknown matrix position that held keys cannot explain as a ghost of
//!   the diodeless matrix (one held key on its row and one on its column).
//!   If they can, the held keys go orange and must be pressed again on their
//!   own, where a short shows unexplained.
//!
//! Things that are NOT red, because a good keyboard can show them:
//! * a key already down when the test starts (a finger resting on it): it
//!   shows yellow with a hint and must then be pressed normally. A truly stuck
//!   key never releases, so the keyboard can never reach PASS.
//! * a key held a long time: hint only, same reasoning.
//! * a key that never reports: stays grey, so no PASS (INCOMPLETE in the log).

use crate::text::Lang;
use crate::layout::Layout;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const CHATTER_MS: u16 = 15;
pub const TOGETHER_MS: u16 = 2;
pub const HOLD_HINT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    DoublePress,
    PressedTogether,
}

impl Problem {
    pub fn text(self, lang: Lang) -> &'static str {
        match self {
            Problem::DoublePress => lang.t("按一次触发了两次（按键开关抖动）", "fired twice from one press (bouncing switch)"),
            Problem::PressedTogether => lang.t("和另一个键同时触发（短路）", "fires together with another key (short)"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Untested,
    Down,
    /// Went down on the same tick as another key once: press again alone.
    Retry,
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
    /// Keyboard time and wall time of the current press, while down.
    down: Vec<Option<(u16, Instant)>>,
    /// Was down when the test started; its release does not count.
    start_held: Vec<bool>,
    /// The press that is down now began as part of a "together" pair.
    together_press: Vec<bool>,
    together_pairs: HashSet<(usize, usize)>,
    /// Keys that have shown one fast re-press already.
    chattered: Vec<bool>,
    /// Clean presses still needed before the key turns green again.
    clean_needed: Vec<u8>,
    /// Was in a together pair or bounced: from now on only presses made with
    /// no other key down count (a short cannot show while its partner is
    /// already held).
    needs_alone: Vec<bool>,
    /// No other key was down when the current press began.
    alone_press: Vec<bool>,
    /// Matrix positions reported that are not on the layout.
    pub unexpected: Vec<(u8, u8)>,
    /// Unknown positions excused as possible ghosts, and how often.
    ghosts: HashMap<(u8, u8), u32>,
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
            down: vec![None; n],
            start_held: vec![false; n],
            together_press: vec![false; n],
            together_pairs: HashSet::new(),
            chattered: vec![false; n],
            clean_needed: vec![0; n],
            needs_alone: vec![false; n],
            alone_press: vec![false; n],
            unexpected: Vec::new(),
            ghosts: HashMap::new(),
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

    fn is_failed(&self, i: usize) -> bool {
        matches!(self.state[i], KeyState::Fail(_))
    }

    /// A diodeless matrix can show a ghost at (r, c) only while one held key
    /// sits on row r and another on column c (the third corner of the
    /// rectangle). Anything else at an unused position is a real fault.
    fn possible_ghost(&self, r: u8, c: u8) -> bool {
        let held = |f: &dyn Fn(&crate::layout::Key) -> bool| {
            self.layout.keys.iter().zip(&self.down).any(|(k, d)| d.is_some() && f(k))
        };
        held(&|k| k.row == r && k.col != c) && held(&|k| k.col == c && k.row != r)
    }

    pub fn on_key(&mut self, row: u8, col: u8, down: bool, t: u16, held_at_start: bool, now: Instant) {
        self.events += 1;
        let Some(&i) = self.index.get(&(row, col)) else {
            if !down || self.unexpected.contains(&(row, col)) {
                return;
            }
            if !self.possible_ghost(row, col) {
                self.unexpected.push((row, col));
                return;
            }
            // Could be a ghost of the held keys (this matrix has no diodes
            // and no ghost veto), or a short on one of them. Every held key
            // must be pressed again on its own: a short then shows with only
            // its key down, which no ghost can explain.
            *self.ghosts.entry((row, col)).or_insert(0) += 1;
            for j in 0..self.down.len() {
                if self.down[j].is_some() {
                    self.together_press[j] = true;
                    self.needs_alone[j] = true;
                    if self.state[j] == KeyState::Down {
                        self.state[j] = KeyState::Retry;
                    }
                }
            }
            return;
        };
        if held_at_start {
            self.start_held[i] = true;
            self.down[i] = Some((t, now));
            if !self.is_failed(i) {
                self.state[i] = KeyState::Down;
            }
            return;
        }
        if down {
            if self.down[i].is_some() {
                return; // repeated down without an up: ignore
            }
            self.together_press[i] = false;
            self.alone_press[i] = self.down.iter().enumerate().all(|(j, d)| j == i || d.is_none());
            if let Some(up) = self.last_up[i] {
                if t.wrapping_sub(up) < CHATTER_MS {
                    // Once can be a palm lifting and a finger landing; a
                    // bouncing switch does it again.
                    if self.chattered[i] {
                        self.fail(i, Problem::DoublePress);
                    }
                    self.chattered[i] = true;
                    self.clean_needed[i] = 2; // an intermittent bounce must show again
                    self.needs_alone[i] = true;
                    self.together_press[i] = true; // -> orange, press again
                }
            }
            let partners: Vec<usize> = (0..self.down.len())
                .filter(|&j| j != i)
                .filter(|&j| matches!(self.down[j], Some((tj, _)) if t.wrapping_sub(tj) <= TOGETHER_MS))
                .collect();
            for j in partners {
                let pair = (i.min(j), i.max(j));
                if !self.together_pairs.insert(pair) {
                    self.fail(i, Problem::PressedTogether);
                    self.fail(j, Problem::PressedTogether);
                }
                self.together_press[i] = true;
                self.together_press[j] = true;
                self.needs_alone[i] = true;
                self.needs_alone[j] = true;
            }
            self.down[i] = Some((t, now));
            if !self.is_failed(i) {
                self.state[i] = if self.together_press[i] { KeyState::Retry } else { KeyState::Down };
            }
            // A partner that was already down is now part of a pair too.
            for j in 0..self.state.len() {
                if j != i && self.together_press[j] && self.down[j].is_some() && self.state[j] == KeyState::Down {
                    self.state[j] = KeyState::Retry;
                }
            }
        } else {
            if self.down[i].is_none() {
                return; // up without a down (e.g. before the test): ignore
            }
            self.down[i] = None;
            self.last_up[i] = Some(t);
            if self.is_failed(i) {
                return;
            }
            if self.start_held[i] {
                self.start_held[i] = false;
                self.state[i] = KeyState::Untested;
            } else if self.together_press[i] || (self.needs_alone[i] && !self.alone_press[i]) {
                self.state[i] = KeyState::Retry;
            } else if matches!(self.state[i], KeyState::Down | KeyState::Retry) {
                if self.clean_needed[i] > 0 {
                    self.clean_needed[i] -= 1;
                }
                if self.clean_needed[i] > 0 {
                    self.state[i] = KeyState::Retry;
                } else {
                    self.state[i] = KeyState::Pass;
                    self.needs_alone[i] = false;
                }
            }
            self.together_press[i] = false;
        }
    }

    /// Kept for the window's regular update; nothing fails on time alone.
    pub fn tick(&mut self, _now: Instant) {}

    /// Hints for the worker (not failures).
    #[allow(dead_code)] // English; the tests and the log use it
    pub fn notices(&self, now: Instant) -> Vec<String> {
        self.notices_in(now, Lang::En)
    }

    pub fn notices_in(&self, now: Instant, lang: Lang) -> Vec<String> {
        let mut out = Vec::new();
        for (i, k) in self.layout.keys.iter().enumerate() {
            if self.is_failed(i) {
                continue;
            }
            if self.start_held[i] {
                out.push(match lang {
                    Lang::Zh => format!("{} 在测试开始时已被按下：请松开，然后再按一次", k.label),
                    Lang::En => format!("{} was down when the test started: release it, then press it again", k.label),
                });
            } else if matches!(self.down[i], Some((_, since)) if now.duration_since(since) > HOLD_HINT) {
                out.push(match lang {
                    Lang::Zh => format!("{} 一直被按着：请松开", k.label),
                    Lang::En => format!("{} is held down: release it", k.label),
                });
            } else if self.state[i] == KeyState::Retry && self.down[i].is_none() {
                match self.clean_needed[i] {
                    n if n > 1 => out.push(match lang {
                        Lang::Zh => format!("{}：请单独再按 {n} 次", k.label),
                        Lang::En => format!("{}: press it {n} more times, on its own", k.label),
                    }),
                    _ => out.push(match lang {
                        Lang::Zh => format!("{}：请单独再按一次", k.label),
                        Lang::En => format!("{}: press it again on its own", k.label),
                    }),
                }
            }
        }
        out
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
    #[allow(dead_code)] // English; the tests and the log use it
    pub fn problems(&self) -> Vec<String> {
        self.problems_in(Lang::En)
    }

    pub fn problems_in(&self, lang: Lang) -> Vec<String> {
        let mut out: Vec<String> = self
            .state
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                KeyState::Fail(p) => Some(format!("{}{} {}", self.layout.keys[i].label, lang.t("：", ":"), p.text(lang))),
                _ => None,
            })
            .collect();
        for (r, c) in &self.unexpected {
            out.push(match lang {
                Lang::Zh => format!("矩阵 {r},{c} 出现了不存在的键（短路？）"),
                Lang::En => format!("unknown key at matrix {r},{c} (short?)"),
            });
        }
        out
    }

    pub fn untested_labels(&self) -> Vec<String> {
        self.state
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, KeyState::Untested | KeyState::Down | KeyState::Retry))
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
    fn st(s: &Session, r: u8, c: u8) -> KeyState {
        s.state[s.index[&(r, c)]]
    }
    fn ev(s: &mut Session, r: u8, c: u8, down: bool, t: u16) {
        s.on_key(r, c, down, t, false, Instant::now());
    }
    fn tap(s: &mut Session, r: u8, c: u8, t: u16) {
        ev(s, r, c, true, t);
        ev(s, r, c, false, t.wrapping_add(60));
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
        ev(&mut s, 5, 4, true, 100);
        assert_eq!(s.verdict(), Verdict::InProgress { done: 0, total: 163 });
        ev(&mut s, 5, 4, false, 160);
        assert_eq!(s.verdict(), Verdict::InProgress { done: 1, total: 163 });
    }

    #[test]
    fn fast_human_double_tap_is_fine() {
        // Re-pressed 20 ms after the REPORTED release (= ~45 ms open).
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 4, false, 160);
        ev(&mut s, 5, 4, true, 180);
        ev(&mut s, 5, 4, false, 240);
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
    }

    #[test]
    fn one_fast_repress_asks_for_a_retry_and_chatter_fails() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 4, false, 150);
        ev(&mut s, 5, 4, true, 158); // 8 ms after release
        ev(&mut s, 5, 4, false, 200);
        assert_eq!(st(&s, 5, 4), KeyState::Retry);
        assert_ne!(s.verdict(), Verdict::Fail);
        ev(&mut s, 5, 4, true, 500);
        ev(&mut s, 5, 4, false, 560);
        ev(&mut s, 5, 4, true, 570); // bounces again
        ev(&mut s, 5, 4, false, 600);
        assert_eq!(st(&s, 5, 4), KeyState::Fail(Problem::DoublePress));
        assert_eq!(s.verdict(), Verdict::Fail);
    }

    #[test]
    fn one_fast_repress_then_two_clean_presses_pass() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 4, false, 150);
        ev(&mut s, 5, 4, true, 158);
        ev(&mut s, 5, 4, false, 200);
        tap(&mut s, 5, 4, 600);
        assert_eq!(st(&s, 5, 4), KeyState::Retry);
        tap(&mut s, 5, 4, 900);
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
    }

    #[test]
    fn key_down_at_start_needs_a_real_press_but_is_not_red() {
        let mut s = session();
        s.on_key(5, 4, true, 0, true, Instant::now());
        assert_eq!(st(&s, 5, 4), KeyState::Down);
        assert_eq!(s.notices(Instant::now()).len(), 1);
        ev(&mut s, 5, 4, false, 500); // finger lifted
        assert_eq!(st(&s, 5, 4), KeyState::Untested);
        tap(&mut s, 5, 4, 900);
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
        assert_ne!(s.verdict(), Verdict::Fail);
    }

    #[test]
    fn stuck_key_never_passes() {
        let mut s = session();
        let keys: Vec<_> = s.layout.keys.iter().map(|k| (k.row, k.col)).collect();
        s.on_key(5, 4, true, 0, true, Instant::now()); // stuck: never released
        let mut t = 100u16;
        for (r, c) in keys {
            if (r, c) != (5, 4) {
                tap(&mut s, r, c, t);
            } else {
                ev(&mut s, r, c, true, t); // pressing a stuck key does nothing new
            }
            t += 150;
        }
        assert_eq!(s.verdict(), Verdict::InProgress { done: 162, total: 163 });
    }

    #[test]
    fn long_hold_is_a_hint_not_a_fail() {
        let mut s = session();
        let t0 = Instant::now();
        s.on_key(5, 4, true, 100, false, t0);
        assert!(s.notices(t0 + Duration::from_secs(1)).is_empty());
        assert_eq!(s.notices(t0 + Duration::from_secs(3)).len(), 1);
        s.on_key(5, 4, false, 5000, false, t0 + Duration::from_secs(5));
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
    }

    #[test]
    fn two_keys_on_one_tick_once_asks_for_a_retry() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 5, true, 101);
        assert_eq!(st(&s, 5, 4), KeyState::Retry);
        assert_eq!(st(&s, 5, 5), KeyState::Retry);
        ev(&mut s, 5, 4, false, 160);
        ev(&mut s, 5, 5, false, 161);
        assert_eq!(st(&s, 5, 4), KeyState::Retry);
        assert_ne!(s.verdict(), Verdict::Fail);
        tap(&mut s, 5, 4, 400);
        tap(&mut s, 5, 5, 700);
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
        assert_eq!(st(&s, 5, 5), KeyState::Pass);
    }

    #[test]
    fn retry_press_only_counts_on_its_own() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 5, true, 100); // together once -> orange
        ev(&mut s, 5, 4, false, 160);
        ev(&mut s, 5, 5, false, 160);
        ev(&mut s, 5, 6, true, 400); // another key held...
        tap(&mut s, 5, 4, 450); // ...while Q is retried: does not count
        ev(&mut s, 5, 6, false, 600);
        assert_eq!(st(&s, 5, 4), KeyState::Retry);
        tap(&mut s, 5, 4, 900); // on its own
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
    }

    #[test]
    fn shorted_pair_fails_on_the_second_press() {
        let mut s = session();
        // Every press of Q also brings W on the same tick.
        for t in [100u16, 400] {
            ev(&mut s, 5, 4, true, t);
            ev(&mut s, 5, 5, true, t);
            ev(&mut s, 5, 4, false, t + 60);
            ev(&mut s, 5, 5, false, t + 60);
        }
        assert_eq!(st(&s, 5, 4), KeyState::Fail(Problem::PressedTogether));
        assert_eq!(st(&s, 5, 5), KeyState::Fail(Problem::PressedTogether));
    }

    #[test]
    fn fast_rolling_presses_are_fine() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 5, true, 110); // 10 ms later: a human roll
        ev(&mut s, 5, 4, false, 150);
        ev(&mut s, 5, 5, false, 180);
        assert_eq!(st(&s, 5, 4), KeyState::Pass);
        assert_eq!(st(&s, 5, 5), KeyState::Pass);
    }

    #[test]
    fn unknown_position_alone_fails() {
        let mut s = session();
        ev(&mut s, 0, 23, true, 100);
        assert_eq!(s.unexpected, vec![(0, 23)]);
        assert_eq!(s.verdict(), Verdict::Fail);
    }

    #[test]
    fn unknown_position_explained_by_held_keys_is_ignored_as_a_ghost() {
        let mut s = session();
        // An unused position with a key on its row and a key on its column.
        let used: Vec<(u8, u8)> = s.layout.keys.iter().map(|k| (k.row, k.col)).collect();
        let (r, c) = (0..9u8)
            .flat_map(|r| (0..24u8).map(move |c| (r, c)))
            .find(|&(r, c)| !used.contains(&(r, c)) && used.iter().any(|p| p.0 == r) && used.iter().any(|p| p.1 == c))
            .unwrap();
        let on_row = *used.iter().find(|p| p.0 == r && p.1 != c).unwrap();
        let on_col = *used.iter().find(|p| p.1 == c && p.0 != r).unwrap();
        ev(&mut s, on_row.0, on_row.1, true, 100);
        ev(&mut s, on_col.0, on_col.1, true, 150);
        ev(&mut s, r, c, true, 200);
        assert!(s.unexpected.is_empty());
        assert_ne!(s.verdict(), Verdict::Fail);
        assert_eq!(st(&s, on_row.0, on_row.1), KeyState::Retry);
        assert_eq!(st(&s, on_col.0, on_col.1), KeyState::Retry);
        // The same unknown position with only one key down is a fault.
        ev(&mut s, on_row.0, on_row.1, false, 300);
        ev(&mut s, on_col.0, on_col.1, false, 300);
        ev(&mut s, r, c, false, 300);
        ev(&mut s, on_row.0, on_row.1, true, 600);
        ev(&mut s, r, c, true, 600);
        assert_eq!(s.unexpected, vec![(r, c)]);
    }

    #[test]
    fn unknown_position_during_a_roll_is_still_a_fault() {
        let mut s = session();
        ev(&mut s, 5, 4, true, 100);
        ev(&mut s, 5, 5, true, 150); // two keys down, but neither on row 0 / col 23
        ev(&mut s, 0, 23, true, 150);
        assert_eq!(s.unexpected, vec![(0, 23)]);
    }
}

/// Randomized: thousands of simulated keyboards and line workers.
///
/// The keyboard model follows the firmware: presses are timestamped on a 1 ms
/// clock that wraps at u16, releases are reported DEBOUNCE_MS after the
/// contact opens. The worker model is deliberately sloppy: random key order,
/// rolling overlaps, accidental double taps, two fingers on one tick,
/// resting a finger on a key at plug-in, long holds, palm-presses of three
/// keys producing ghost positions.
#[cfg(test)]
mod randomized {
    use super::*;
    use crate::layout::{for_product, PID_QWERTYMAX, PID_QWERTZMAX};

    const DEBOUNCE_MS: u32 = 25;

    /// Small deterministic PRNG (xorshift), so failures are reproducible.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn range(&mut self, lo: u32, hi: u32) -> u32 {
            lo + (self.next() % (hi - lo + 1) as u64) as u32
        }
        fn chance(&mut self, pct: u32) -> bool {
            self.range(1, 100) <= pct
        }
    }

    #[derive(Clone, Copy)]
    enum Defect {
        None,
        Chatter(usize),
        /// Bounces on about half its presses.
        ChatterSometimes(usize),
        Short(usize, usize),
        Dead(usize),
        Stuck(usize),
        /// Pressing this key also reports an unused matrix position.
        Phantom(usize),
    }

    struct Ev {
        t: u32,
        idx: Option<usize>,
        /// Matrix position for idx None (an unused position).
        pos: (u8, u8),
        down: bool,
        held: bool,
    }

    /// How sloppy the simulated worker is, in percent per press.
    #[derive(Clone, Copy)]
    struct Worker {
        two_fingers: u32, // second key on the same tick
        palm: u32,        // two extra keys held (can ghost)
        rolling: u32,     // next key before this one is released
        double_tap: u32,
        long_hold: u32,
        rest_at_start: u32, // per unit
    }
    /// Far sloppier than a real line worker: hunts for false reds.
    const SLOPPY: Worker = Worker { two_fingers: 3, palm: 1, rolling: 30, double_tap: 5, long_hold: 2, rest_at_start: 10 };
    /// Closer to a worker pressing keys one by one with one or two hands.
    const TYPICAL: Worker = Worker { two_fingers: 0, palm: 0, rolling: 15, double_tap: 2, long_hold: 1, rest_at_start: 5 };

    fn unit(rng: &mut Rng, pid: u16, defect: Defect) -> Session {
        unit_with(rng, pid, defect, SLOPPY)
    }

    /// Physical presses -> the event stream the firmware would report.
    fn unit_with(rng: &mut Rng, pid: u16, defect: Defect, w: Worker) -> Session {
        let layout = for_product(pid);
        let pos: Vec<(u8, u8)> = layout.keys.iter().map(|k| (k.row, k.col)).collect();
        let used = |p: (u8, u8)| pos.contains(&p);
        let unused: Vec<(u8, u8)> = (0..9u8)
            .flat_map(|r| (0..24u8).map(move |c| (r, c)))
            .filter(|p| !used(*p) && !(p.1 == 0 && p.0 != 0))
            .collect();
        let phantom_pos = unused[rng.range(0, unused.len() as u32 - 1) as usize];
        let n = layout.keys.len();
        let mut evs: Vec<Ev> = Vec::new();
        let mut t: u32 = rng.range(0, 65535); // keyboard clock at plug-in

        // A finger resting on a key when the test starts (10% of units).
        if rng.chance(w.rest_at_start) {
            let k = rng.range(0, n as u32 - 1) as usize;
            evs.push(Ev { t, pos: (0, 0), idx: Some(k), down: true, held: true });
            evs.push(Ev { t: t + rng.range(100, 1500), pos: (0, 0), idx: Some(k), down: false, held: false });
            t += 1600;
        }
        if let Defect::Stuck(k) = defect {
            evs.push(Ev { t, pos: (0, 0), idx: Some(k), down: true, held: true });
        }

        // The worker: every key at least once in random order, then
        // re-presses whatever the screen still shows as not green.
        let mut order: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = rng.range(0, i as u32) as usize;
            order.swap(i, j);
        }
        // A dead key never reports and a stuck one never changes, whoever presses it.
        let silent = move |k: usize| matches!(defect, Defect::Dead(d) | Defect::Stuck(d) if d == k);
        let press = |rng: &mut Rng, evs: &mut Vec<Ev>, t: &mut u32, k: usize, partner: Option<usize>, careful: bool| {
            let partner = partner.filter(|&p| !silent(p));
            if silent(k) {
                *t += rng.range(80, 250);
                return;
            }
            let hold = if rng.chance(w.long_hold) { rng.range(2500, 5000) } else { rng.range(30, 300) };
            evs.push(Ev { t: *t, pos: (0, 0), idx: Some(k), down: true, held: false });
            let mut shorted = None;
            if let Defect::Short(a, b) = defect {
                if k == a { shorted = Some(b) } else if k == b { shorted = Some(a) }
            }
            if let Some(o) = shorted {
                evs.push(Ev { t: *t, pos: (0, 0), idx: Some(o), down: true, held: false });
                evs.push(Ev { t: *t + hold + DEBOUNCE_MS, pos: (0, 0), idx: Some(o), down: false, held: false });
            }
            if let Some(p) = partner {
                // Second finger lands 0-2 ms later (same or next scan).
                evs.push(Ev { t: *t + rng.range(0, 2), pos: (0, 0), idx: Some(p), down: true, held: false });
                evs.push(Ev { t: *t + hold + DEBOUNCE_MS + rng.range(0, 40), pos: (0, 0), idx: Some(p), down: false, held: false });
            }
            if !careful && rng.chance(w.palm) {
                // Palm: two more keys held, plus a ghost at an unused position.
                let a = rng.range(0, n as u32 - 1) as usize;
                let b = rng.range(0, n as u32 - 1) as usize;
                // The palm lands on keys nobody is touching: already tested
                // and quiet for a while.
                let quiet = |x: usize| {
                    let mut seen = false;
                    for e in evs.iter().filter(|e| e.idx == Some(x)) {
                        seen = true;
                        if e.t + 400 > *t {
                            return false;
                        }
                    }
                    seen
                };
                if quiet(a) && quiet(b) && a != k && b != k && a != b && Some(a) != partner && Some(b) != partner && !silent(a) && !silent(b) {
                    evs.push(Ev { t: *t + 5, pos: (0, 0), idx: Some(a), down: true, held: false });
                    evs.push(Ev { t: *t + 10, pos: (0, 0), idx: Some(b), down: true, held: false });
                    // A ghost appears at the corner on a's row and b's column
                    // (only modelled when that position is unused; a ghost on a
                    // used key is the matrix veto's job).
                    let g = (pos[a].0, pos[b].1);
                    // matrix.c discards col 0 on rows 1..8 (no switch there).
                    let firmware_drops = g.1 == 0 && g.0 != 0;
                    if !used(g) && !firmware_drops && pos[a].1 != g.1 && pos[b].0 != g.0 {
                        evs.push(Ev { t: *t + 12, idx: None, pos: g, down: true, held: false });
                        evs.push(Ev { t: *t + 20, idx: None, pos: g, down: false, held: false });
                    }
                    evs.push(Ev { t: *t + hold + 30, pos: (0, 0), idx: Some(a), down: false, held: false });
                    evs.push(Ev { t: *t + hold + 35, pos: (0, 0), idx: Some(b), down: false, held: false });
                }
            }
            let up = *t + hold + DEBOUNCE_MS;
            evs.push(Ev { t: up, pos: (0, 0), idx: Some(k), down: false, held: false });
            if matches!(defect, Defect::Phantom(p) if p == k) {
                evs.push(Ev { t: *t, idx: None, pos: phantom_pos, down: true, held: false });
                evs.push(Ev { t: up, idx: None, pos: phantom_pos, down: false, held: false });
            }
            // Contact re-closes 26-38 ms after opening: past the debounce.
            let bounce = |rng: &mut Rng, evs: &mut Vec<Ev>, up: u32| -> u32 {
                let chatters = match defect {
                    Defect::Chatter(c) => c == k,
                    Defect::ChatterSometimes(c) => c == k && rng.chance(50),
                    _ => false,
                };
                if !chatters {
                    return up;
                }
                let reclose = up - DEBOUNCE_MS + rng.range(26, 38);
                evs.push(Ev { t: reclose, pos: (0, 0), idx: Some(k), down: true, held: false });
                evs.push(Ev { t: reclose + 5 + DEBOUNCE_MS, pos: (0, 0), idx: Some(k), down: false, held: false });
                reclose + 5 + DEBOUNCE_MS
            };
            let up = bounce(rng, evs, up);
            if rng.chance(w.double_tap) {
                // Accidental human double tap: finger travel >= 50 ms.
                let again = up - DEBOUNCE_MS + rng.range(50, 120);
                evs.push(Ev { t: again, pos: (0, 0), idx: Some(k), down: true, held: false });
                let up2 = again + rng.range(30, 120) + DEBOUNCE_MS;
                evs.push(Ev { t: up2, pos: (0, 0), idx: Some(k), down: false, held: false });
                let up2 = bounce(rng, evs, up2);
                *t = up2 + 100;
            }
            // Next key: often before this one is released (rolling).
            let rolling = !careful && rng.chance(w.rolling);
            *t = (*t).max(if rolling { *t + rng.range(3, hold) } else { up + rng.range(60, 300) });
        };
        let mut i = 0;
        while i < order.len() {
            let k = order[i];
            // Two fingers on one tick (3% of presses).
            let partner = if rng.chance(w.two_fingers) && i + 1 < order.len() { Some(order[i + 1]) } else { None };
            press(rng, &mut evs, &mut t, k, partner, false);
            i += if partner.is_some() { 2 } else { 1 };
        }

        // Replay in keyboard-time order, then let the worker fix the screen.
        let mut s = Session::new(layout);
        let feed = |s: &mut Session, evs: &mut Vec<Ev>| {
            evs.sort_by_key(|e| e.t);
            let now = Instant::now();
            for e in evs.drain(..) {
                let (r, c) = match e.idx {
                    Some(k) => (s.layout.keys[k].row, s.layout.keys[k].col),
                    None => e.pos,
                };
                s.on_key(r, c, e.down, e.t as u16, e.held, now);
            }
        };
        feed(&mut s, &mut evs);
        for _round in 0..3 {
            if s.verdict() != Verdict::Pass && s.verdict() != Verdict::Fail {
                let todo: Vec<usize> = (0..n).filter(|&k| !matches!(s.state[k], KeyState::Pass)).collect();
                t += 2000;
                // The worker re-presses what is not green, one key at a time.
                for k in todo {
                    press(rng, &mut evs, &mut t, k, None, true);
                }
                feed(&mut s, &mut evs);
            }
        }
        s
    }

    #[test]
    fn good_keyboards_never_fail() {
        // FT_UNITS / FT_SEED override the defaults for longer soak runs.
        let units: u32 = std::env::var("FT_UNITS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
        let seed: u64 = std::env::var("FT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x7A5E_ED01);
        let mut rng = Rng(seed);
        let mut not_pass = Vec::new();
        let mut needed_retry = 0;
        for u in 0..units {
            let pid = if u % 4 == 3 { PID_QWERTZMAX } else { PID_QWERTYMAX };
            let s = unit(&mut rng, pid, Defect::None);
            if s.chattered.iter().any(|c| *c) || !s.together_pairs.is_empty() || !s.ghosts.is_empty() {
                needed_retry += 1;
            }
            if s.verdict() != Verdict::Pass {
                not_pass.push((u, s.verdict(), s.problems(), s.untested_labels()));
            }
        }
        eprintln!(
            "{units} good units (seed {seed}): {} did not pass; {needed_retry} ({:.1}%) showed an orange key once",
            not_pass.len(),
            100.0 * needed_retry as f64 / units as f64
        );
        assert!(not_pass.is_empty(), "{} of {units} good units did not pass, first: {:?}", not_pass.len(), not_pass.first());
    }

    #[test]
    fn faulty_keyboards_never_pass() {
        let units: u32 = std::env::var("FT_UNITS").ok().and_then(|v| v.parse().ok()).unwrap_or(5_000);
        let seed: u64 = std::env::var("FT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0xBAD_C0DE);
        let mut rng = Rng(seed);
        let n = 163;
        for u in 0..units {
            let k = rng.range(0, n - 1) as usize;
            let mut k2 = rng.range(0, n - 1) as usize;
            if k2 == k {
                k2 = (k + 1) % n as usize;
            }
            let defect = match u % 5 {
                0 => Defect::Chatter(k),
                1 => Defect::Short(k, k2),
                2 => Defect::Dead(k),
                3 => Defect::Stuck(k),
                _ => Defect::Phantom(k),
            };
            let s = unit(&mut rng, PID_QWERTYMAX, defect);
            let v = s.verdict();
            assert_ne!(v, Verdict::Pass, "unit {u}: a faulty keyboard passed (defect #{})", u % 5);
            match u % 5 {
                0 | 1 => assert_eq!(v, Verdict::Fail, "unit {u}: chatter/short must be red"),
                _ => {}
            }
        }
    }

    /// How often a good keyboard shows an orange key (costs the worker a
    /// re-press) with a typical worker, and that it still always passes.
    #[test]
    fn typical_worker_rarely_sees_orange() {
        let mut rng = Rng(0x0C0F_FEE);
        let units = 10_000;
        let mut orange = 0;
        for _ in 0..units {
            let s = unit_with(&mut rng, PID_QWERTYMAX, Defect::None, TYPICAL);
            assert_eq!(s.verdict(), Verdict::Pass);
            if s.chattered.iter().any(|c| *c) || !s.together_pairs.is_empty() || !s.ghosts.is_empty() {
                orange += 1;
            }
        }
        let pct = 100.0 * orange as f64 / units as f64;
        eprintln!("typical worker: {pct:.2}% of good keyboards showed an orange key");
        assert!(pct < 1.0, "{pct:.2}% orange");
    }

    /// A switch that bounces on only half its presses is the hardest case. With
    /// one press per key, half the time that press is clean and nothing can
    /// see the fault; after a first bounce the key needs two clean presses, so
    /// expected detection is 0.5 * 0.75 = 37.5%. Pins that the retry rule does
    /// not make it worse. (`--nocapture` prints the rate.)
    #[test]
    fn intermittent_chatter_is_mostly_caught() {
        let mut rng = Rng(0x5EED_0F_C4A7);
        let units = 4_000;
        let mut passed = 0;
        for _ in 0..units {
            let k = rng.range(0, 162) as usize;
            if unit(&mut rng, PID_QWERTYMAX, Defect::ChatterSometimes(k)).verdict() == Verdict::Pass {
                passed += 1;
            }
        }
        let caught = 100.0 * (units - passed) as f64 / units as f64;
        eprintln!("intermittent (50%) chatter caught in {caught:.1}% of units");
        assert!(caught > 33.0, "only {caught:.1}% caught");
    }
}

/// The event stream the real firmware produced in the simulator for a full
/// pass over the keyboard (qmk_firmware tests/qwertymax_sim, test
/// DumpFullPassForTesterReplay, written with SIM_FT_DUMP). Ties the two
/// halves together: what the firmware sends is what this logic expects.
#[cfg(test)]
mod firmware_replay {
    use super::*;
    use crate::layout::{for_product, PID_QWERTYMAX};

    const DUMP: &str = include_str!("../testdata/firmware_full_pass.txt");

    fn events() -> Vec<(u8, u8, bool, u16, bool)> {
        DUMP.lines()
            .map(|l| {
                let f: Vec<u32> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
                (f[0] as u8, f[1] as u8, f[2] == 1, f[3] as u16, f[4] == 1)
            })
            .collect()
    }

    #[test]
    fn real_firmware_stream_passes() {
        let ev = events();
        assert_eq!(ev.len(), 2 * 163);
        let mut s = Session::new(for_product(PID_QWERTYMAX));
        for (r, c, d, t, h) in ev {
            s.on_key(r, c, d, t, h, Instant::now());
        }
        assert_eq!(s.verdict(), Verdict::Pass, "{:?} {:?}", s.problems(), s.untested_labels());
    }

    #[test]
    fn real_firmware_stream_with_one_key_missing_does_not_pass() {
        for skip in [0usize, 81, 162] {
            let ev = events();
            let (r0, c0) = (ev[skip * 2].0, ev[skip * 2].1);
            let mut s = Session::new(for_product(PID_QWERTYMAX));
            for (r, c, d, t, h) in ev.into_iter().filter(|e| (e.0, e.1) != (r0, c0)) {
                s.on_key(r, c, d, t, h, Instant::now());
            }
            assert_eq!(s.verdict(), Verdict::InProgress { done: 162, total: 163 });
        }
    }
}
