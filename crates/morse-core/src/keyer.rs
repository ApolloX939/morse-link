//! Turns button activity into symbols. Times are milliseconds on any
//! steady clock, passed in by the caller.

use std::collections::VecDeque;

use crate::morse::{ERROR_DITS, Symbol, classify_press, classify_silence, unit_ms};

/// Two-button taps that can wait to be sent. Extra taps are ignored.
const MAX_QUEUED: usize = 64;

/// Handles both layouts: `press` and `release` for the single button, and
/// `tap_dit` and `tap_dah` for the pair. Call `poll` often for the rest.
#[derive(Debug)]
pub struct Keyer {
    unit_ms: u32,
    pressed_at: Option<u64>,
    /// A letter gap here holds back what follows until the letter has ended.
    queue: VecDeque<Symbol>,
    /// When the last dit or dah ended, which may be in the future.
    silent_since: u64,
    last: Option<Symbol>,
}

impl Keyer {
    pub fn new(wpm: u32) -> Self {
        Self {
            unit_ms: unit_ms(wpm),
            pressed_at: None,
            queue: VecDeque::new(),
            silent_since: 0,
            last: None,
        }
    }

    pub fn set_wpm(&mut self, wpm: u32) {
        self.unit_ms = unit_ms(wpm);
    }

    pub fn unit_ms(&self) -> u32 {
        self.unit_ms
    }

    pub fn press(&mut self, now: u64) {
        self.pressed_at = Some(now);
    }

    /// Returns the symbol just keyed.
    pub fn release(&mut self, now: u64) -> Option<Symbol> {
        let held = elapsed(self.pressed_at.take()?, now);
        self.silent_since = now;
        self.last = Some(classify_press(held, self.unit_ms));
        self.last
    }

    pub fn tap_dit(&mut self) {
        self.enqueue(Symbol::Dit);
    }

    pub fn tap_dah(&mut self) {
        self.enqueue(Symbol::Dah);
    }

    /// Queues the signal for a mistake, which erases the last word. It is
    /// kept apart from the letters around it.
    pub fn correct(&mut self) {
        let signal = [Symbol::Dit; ERROR_DITS as usize];
        if self.queue.len() + signal.len() + 2 <= MAX_QUEUED {
            self.queue.push_back(Symbol::LetterGap);
            self.queue.extend(signal);
            self.queue.push_back(Symbol::LetterGap);
        }
    }

    /// The next queued symbol, once the previous one has finished, or the gap
    /// that the current silence has grown into.
    pub fn poll(&mut self, now: u64) -> Option<Symbol> {
        if self.pressed_at.is_some() {
            return None;
        }
        let in_letter = matches!(self.last, Some(Symbol::Dit | Symbol::Dah));
        let letter_ends = self.silent_since + u64::from(self.unit_ms) * 3;
        if !in_letter && now >= letter_ends {
            self.queue.pop_front_if(|s| *s == Symbol::LetterGap);
        }
        let next_start = match self.last {
            Some(Symbol::Dit | Symbol::Dah) => self.silent_since + u64::from(self.unit_ms),
            _ => self.silent_since,
        };
        if now >= next_start
            && let Some(symbol) = self.queue.pop_front_if(|s| *s != Symbol::LetterGap)
        {
            self.silent_since = now + u64::from(symbol.on_ms(self.unit_ms));
            self.last = Some(symbol);
            return self.last;
        }

        let gap = classify_silence(elapsed(self.silent_since, now), self.unit_ms)?;
        let due = match (self.last?, gap) {
            (Symbol::Dit | Symbol::Dah, _) => Symbol::LetterGap,
            (Symbol::LetterGap, Symbol::WordGap) => Symbol::WordGap,
            _ => return None,
        };
        self.last = Some(due);
        self.last
    }

    /// Forgets all input, such as when the layout changes.
    pub fn reset(&mut self) {
        self.pressed_at = None;
        self.queue.clear();
        self.last = None;
    }

    fn enqueue(&mut self, symbol: Symbol) {
        if self.queue.len() < MAX_QUEUED {
            self.queue.push_back(symbol);
        }
    }
}

fn elapsed(since: u64, now: u64) -> u32 {
    now.saturating_sub(since).try_into().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Symbol::*;

    /// 12 WPM, so one unit is 100 ms.
    fn keyer() -> Keyer {
        Keyer::new(12)
    }

    /// Polls every 10 ms and records when each symbol came out.
    fn run(keyer: &mut Keyer, from: u64, to: u64) -> Vec<(u64, Symbol)> {
        (from..=to)
            .step_by(10)
            .filter_map(|now| keyer.poll(now).map(|symbol| (now, symbol)))
            .collect()
    }

    #[test]
    fn single_button_uses_press_length() {
        let mut keyer = keyer();
        keyer.press(1000);
        assert_eq!(keyer.release(1080), Some(Dit));
        keyer.press(1180);
        assert_eq!(keyer.release(1500), Some(Dah));
    }

    #[test]
    fn release_without_a_press_is_ignored() {
        assert_eq!(keyer().release(1000), None);
    }

    #[test]
    fn silence_after_a_press_ends_the_letter_then_the_word_once() {
        let mut keyer = keyer();
        keyer.press(1000);
        keyer.release(1100);
        assert_eq!(
            run(&mut keyer, 1100, 9000),
            [(1300, LetterGap), (1600, WordGap)]
        );
    }

    #[test]
    fn no_gap_is_reported_while_the_button_is_down() {
        let mut keyer = keyer();
        keyer.press(1000);
        keyer.release(1100);
        keyer.press(1200);
        assert_eq!(run(&mut keyer, 1200, 5000), []);
    }

    #[test]
    fn a_late_poll_still_ends_the_letter_before_the_word() {
        let mut keyer = keyer();
        keyer.press(1000);
        keyer.release(1100);
        assert_eq!(keyer.poll(9000), Some(LetterGap));
        assert_eq!(keyer.poll(9000), Some(WordGap));
        assert_eq!(keyer.poll(9000), None);
    }

    #[test]
    fn nothing_happens_before_the_first_symbol() {
        assert_eq!(run(&mut keyer(), 0, 5000), []);
    }

    #[test]
    fn two_button_taps_go_out_at_the_set_speed() {
        let mut keyer = keyer();
        keyer.tap_dit();
        keyer.tap_dah();
        keyer.tap_dit();
        // Dit: 100 on + 100 off. Dah: 300 on + 100 off.
        assert_eq!(
            run(&mut keyer, 1000, 1700),
            [(1000, Dit), (1200, Dah), (1600, Dit)]
        );
    }

    #[test]
    fn two_button_gaps_count_from_the_end_of_the_symbol() {
        let mut keyer = keyer();
        keyer.tap_dah();
        assert_eq!(
            run(&mut keyer, 1000, 5000),
            [(1000, Dah), (1500, LetterGap), (1800, WordGap)]
        );
    }

    #[test]
    fn speed_changes_apply_to_the_next_symbol() {
        let mut keyer = keyer();
        keyer.set_wpm(24);
        assert_eq!(keyer.unit_ms(), 50);
        keyer.tap_dit();
        keyer.tap_dit();
        assert_eq!(run(&mut keyer, 1000, 1140), [(1000, Dit), (1100, Dit)]);
    }

    #[test]
    fn mashing_the_buttons_does_not_queue_forever() {
        let mut keyer = keyer();
        for _ in 0..10_000 {
            keyer.tap_dit();
        }
        let sent = run(&mut keyer, 0, 100_000);
        assert_eq!(sent.iter().filter(|(_, s)| *s == Dit).count(), MAX_QUEUED);
    }

    #[test]
    fn reset_forgets_queued_and_unfinished_input() {
        let mut keyer = keyer();
        keyer.tap_dit();
        keyer.poll(1000);
        keyer.tap_dah();
        keyer.press(1050);
        keyer.reset();
        assert_eq!(keyer.release(1100), None);
        assert_eq!(run(&mut keyer, 1100, 5000), []);
    }

    /// Polls until `end` and returns what was keyed, and when.
    fn run_timed(keyer: &mut Keyer, start: u64, end: u64) -> Vec<(u64, Symbol)> {
        (start..end)
            .filter_map(|now| keyer.poll(now).map(|symbol| (now, symbol)))
            .collect()
    }

    #[test]
    fn a_correction_is_eight_dits_on_their_own() {
        let mut keyer = Keyer::new(12);
        keyer.tap_dah();
        keyer.correct();
        keyer.tap_dit();
        let keyed = run_timed(&mut keyer, 1_000, 6_000);
        let symbols: Vec<_> = keyed.iter().map(|(_, symbol)| *symbol).collect();
        let mut expected = vec![Symbol::Dah, Symbol::LetterGap];
        expected.extend([Symbol::Dit; 8]);
        expected.extend([
            Symbol::LetterGap,
            Symbol::Dit,
            Symbol::LetterGap,
            Symbol::WordGap,
        ]);
        assert_eq!(symbols, expected);
        // The dah ends at 1300, and a letter gap is 300 long.
        assert_eq!(keyed[2].0, 1_600);
        assert_eq!(keyed[3].0, 1_800);
    }

    #[test]
    fn a_correction_starts_right_away_after_silence() {
        let mut keyer = Keyer::new(12);
        keyer.correct();
        assert_eq!(keyer.poll(1_000), Some(Symbol::Dit));

        let mut keyer = Keyer::new(12);
        keyer.tap_dah();
        run_timed(&mut keyer, 1_000, 5_000);
        keyer.correct();
        assert_eq!(keyer.poll(5_000), Some(Symbol::Dit));
    }

    #[test]
    fn a_correction_is_never_cut_short() {
        let mut keyer = Keyer::new(40);
        for _ in 0..MAX_QUEUED - 3 {
            keyer.tap_dah();
        }
        keyer.correct();
        let keyed = run_timed(&mut keyer, 1_000, 60_000);
        assert!(keyed.iter().all(|(_, symbol)| *symbol != Symbol::Dit));
    }
}
