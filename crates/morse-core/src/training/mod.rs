//! Practice in receiving and sending, after the Koch method.

mod grade;
mod progress;
mod sending;
mod words;

pub use grade::{Grade, Mark, grade};
pub use progress::{CharStats, Mode, Progress, Session};
pub use sending::{Press, SendReport, analyze};

use crate::morse::{MAX_WPM, MIN_WPM, unit_ms};

/// Every character taught, in the order used by LCWO.
pub const KOCH: &str = "KMURESNAPTLWI.JZ=FOY,VG5/Q92H38B?47C1D60X";

/// The share of characters to get right before learning the next one.
pub const PASS: f64 = 0.9;

/// Timing that sends characters fast but spaces them out, known as Farnsworth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spacing {
    pub unit_ms: u32,
    pub letter_gap_ms: u32,
    pub word_gap_ms: u32,
}

impl Spacing {
    /// `overall_wpm` has no effect if it is faster than `character_wpm`.
    pub fn new(character_wpm: u32, overall_wpm: u32) -> Self {
        let character_wpm = character_wpm.clamp(MIN_WPM, MAX_WPM);
        let overall_wpm = overall_wpm.clamp(MIN_WPM, character_wpm);
        let (c, s) = (f64::from(character_wpm), f64::from(overall_wpm));
        // The ARRL's formula for the silence in each word, which has 19 units of it.
        let silence_ms = 1000.0 * (60.0 * c - 37.2 * s) / (s * c);
        Self {
            unit_ms: unit_ms(character_wpm),
            letter_gap_ms: (silence_ms * 3.0 / 19.0).round() as u32,
            word_gap_ms: (silence_ms * 7.0 / 19.0).round() as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morse::pattern;

    #[test]
    fn equal_speeds_give_standard_gaps() {
        let expected = Spacing {
            unit_ms: 60,
            letter_gap_ms: 180,
            word_gap_ms: 420,
        };
        assert_eq!(Spacing::new(20, 20), expected);
        assert_eq!(Spacing::new(20, 30), expected);
    }

    #[test]
    fn a_slower_overall_speed_stretches_only_the_gaps() {
        // "PARIS " has 31 units inside letters, 4 letter gaps, and 1 word gap.
        let spacing = Spacing::new(20, 10);
        assert_eq!(spacing.unit_ms, 60);
        let word = 31 * 60 + 4 * spacing.letter_gap_ms + spacing.word_gap_ms;
        assert!(word.abs_diff(60_000 / 10) < 20, "{word}");
    }

    #[test]
    fn every_taught_character_has_a_pattern_and_appears_once() {
        assert_eq!(KOCH.len(), 41);
        for (i, c) in KOCH.char_indices() {
            assert!(pattern(c).is_some(), "{c}");
            assert_eq!(KOCH.find(c), Some(i));
        }
    }
}
