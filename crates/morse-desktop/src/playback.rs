//! Plays received code. Times are milliseconds on any steady clock.

use std::collections::VecDeque;

use morse_core::morse::Symbol;

const MAX_QUEUED: usize = 256;
/// Symbols this late start a new rhythm instead of rushing to catch up.
const LATE_MS: u64 = 30;

/// Turns the beep on or off at a certain time.
pub type Switch = (bool, u64);

/// Plays symbols one after another, which also smooths out network delays.
#[derive(Debug, Default)]
pub struct Playback {
    queue: VecDeque<(Symbol, u32)>,
    off_at: Option<u64>,
    /// When the next symbol may start.
    next: u64,
}

impl Playback {
    pub fn add(&mut self, symbol: Symbol, unit_ms: u32) {
        if self.queue.len() == MAX_QUEUED {
            self.queue.pop_front();
        }
        self.queue.push_back((symbol, unit_ms));
    }

    /// The next change that is due. Call it often, and until it returns `None`.
    pub fn poll(&mut self, now: u64) -> Option<Switch> {
        if let Some(at) = self.off_at {
            return (now >= at).then(|| {
                self.off_at = None;
                (false, at)
            });
        }
        while now >= self.next {
            let (symbol, unit_ms) = self.queue.pop_front()?;
            let is_late = now - self.next > LATE_MS;
            let start = if is_late { now } else { self.next };
            let lit = u64::from(symbol.on_ms(unit_ms));
            self.next = start + lit + u64::from(symbol.off_ms(unit_ms));
            if lit > 0 {
                self.off_at = Some(start + lit);
                return Some((true, start));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Polls at uneven times, as happens in practice.
    fn play(playback: &mut Playback, from: u64, to: u64) -> Vec<Switch> {
        let mut heard = Vec::new();
        let mut now = from;
        while now <= to {
            while let Some(switch) = playback.poll(now) {
                heard.push(switch);
            }
            now += 3 + now % 5;
        }
        heard
    }

    #[test]
    fn keeps_exact_time() {
        let mut playback = Playback::default();
        for symbol in [Symbol::Dit, Symbol::Dah, Symbol::LetterGap, Symbol::Dit] {
            playback.add(symbol, 60);
        }
        let heard = play(&mut playback, 1000, 2000);
        let expected = [
            (true, 1000),
            (false, 1060),
            (true, 1120),
            (false, 1300),
            (true, 1480),
            (false, 1540),
        ];
        assert_eq!(heard, expected);
    }

    #[test]
    fn starts_over_after_a_pause() {
        let mut playback = Playback::default();
        playback.add(Symbol::Dit, 60);
        play(&mut playback, 1000, 1500);
        playback.add(Symbol::Dit, 60);
        assert_eq!(
            play(&mut playback, 5000, 5200),
            [(true, 5000), (false, 5060)]
        );
    }
}
