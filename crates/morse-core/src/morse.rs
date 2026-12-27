//! Morse timing, press classification, and decoding.

use std::mem;

use serde::{Deserialize, Serialize};

pub const MIN_WPM: u32 = 5;
pub const MAX_WPM: u32 = 40;

/// The longest pattern in [`TABLE`].
const MAX_PATTERN: usize = 6;

/// This many dits in a row, or more, are the signal for a mistake.
pub const ERROR_DITS: u32 = 8;

/// One keyed element, or the silence that ends a letter or word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Symbol {
    Dit,
    Dah,
    LetterGap,
    WordGap,
}

impl Symbol {
    /// How long the tone or light stays on for this symbol.
    pub fn on_ms(self, unit_ms: u32) -> u32 {
        match self {
            Symbol::Dit => unit_ms,
            Symbol::Dah => unit_ms * 3,
            Symbol::LetterGap | Symbol::WordGap => 0,
        }
    }

    /// How long the tone or light stays off afterward. A letter gap extends the
    /// gap after a dit or dah, and a word gap extends the letter gap before it.
    pub fn off_ms(self, unit_ms: u32) -> u32 {
        match self {
            Symbol::Dit | Symbol::Dah => unit_ms,
            Symbol::LetterGap => unit_ms * 2,
            Symbol::WordGap => unit_ms * 4,
        }
    }
}

/// Length of one dit in milliseconds, using the 50-unit word "PARIS".
pub fn unit_ms(wpm: u32) -> u32 {
    1200 / wpm.clamp(MIN_WPM, MAX_WPM)
}

/// Splits presses halfway between a dit (1 unit) and a dah (3 units).
pub fn classify_press(held_ms: u32, unit_ms: u32) -> Symbol {
    if held_ms < unit_ms * 2 {
        Symbol::Dit
    } else {
        Symbol::Dah
    }
}

/// Splits silences halfway between the standard gaps of 1, 3, and 7 units.
pub fn classify_silence(silent_ms: u32, unit_ms: u32) -> Option<Symbol> {
    if silent_ms >= unit_ms * 5 {
        Some(Symbol::WordGap)
    } else if silent_ms >= unit_ms * 2 {
        Some(Symbol::LetterGap)
    } else {
        None
    }
}

/// The dots and dashes of a character, if it has any.
pub fn pattern(character: char) -> Option<&'static str> {
    TABLE.iter().find(|(_, c)| *c == character).map(|(p, _)| *p)
}

/// The dits and dahs of a character, or nothing if it has none.
pub fn symbols(character: char) -> impl Iterator<Item = Symbol> {
    let marks = pattern(character).unwrap_or_default().chars();
    marks.map(|mark| match mark {
        '.' => Symbol::Dit,
        _ => Symbol::Dah,
    })
}

/// What a stream of symbols says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    Text(String),
    /// The sender made a mistake, and is about to repeat the last word.
    EraseWord,
}

impl Decoded {
    /// Changes the text decoded so far.
    pub fn apply(&self, text: &mut String) {
        match self {
            Self::Text(more) => text.push_str(more),
            Self::EraseWord => erase_word(text),
        }
    }
}

/// Removes the last word and any space after it.
pub fn erase_word(text: &mut String) {
    let kept = text
        .trim_end()
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, space)| i + space.len_utf8());
    text.truncate(kept);
}

/// Turns a stream of symbols into text, one letter at a time.
#[derive(Debug, Default)]
pub struct Decoder {
    pattern: String,
    /// Dits since the letter began or since its last dah.
    dits_in_a_row: u32,
    has_dahs: bool,
    in_word: bool,
}

impl Decoder {
    /// Returns what was completed by this symbol, if anything.
    pub fn push(&mut self, symbol: Symbol) -> Option<Decoded> {
        match symbol {
            Symbol::Dit => self.key('.'),
            Symbol::Dah => self.key('-'),
            Symbol::LetterGap => self.finish_letter(),
            Symbol::WordGap => {
                let mut text = match self.finish_letter() {
                    Some(Decoded::EraseWord) => return Some(Decoded::EraseWord),
                    Some(Decoded::Text(letter)) => letter,
                    None => String::new(),
                };
                if mem::take(&mut self.in_word) {
                    text.push(' ');
                }
                (!text.is_empty()).then_some(Decoded::Text(text))
            }
        }
    }

    /// Dots and dashes of the letter in progress.
    pub fn pending(&self) -> &str {
        &self.pattern
    }

    fn key(&mut self, mark: char) -> Option<Decoded> {
        // One mark past the longest pattern is enough to make it unknown.
        if self.pattern.len() <= MAX_PATTERN {
            self.pattern.push(mark);
        }
        if mark == '.' {
            self.dits_in_a_row = self.dits_in_a_row.saturating_add(1);
        } else {
            self.dits_in_a_row = 0;
            self.has_dahs = true;
        }
        None
    }

    fn finish_letter(&mut self) -> Option<Decoded> {
        if self.pattern.is_empty() {
            return None;
        }
        let pattern = mem::take(&mut self.pattern);
        let dits = mem::take(&mut self.dits_in_a_row);
        let has_dahs = mem::take(&mut self.has_dahs);
        if dits >= ERROR_DITS {
            // Dahs before the dits belong to a letter that was given up. If it
            // began a new word, then that is all there is to erase.
            let erases_word = self.in_word || !has_dahs;
            self.in_word = false;
            return erases_word.then_some(Decoded::EraseWord);
        }
        self.in_word = true;
        let letter = TABLE.iter().find(|(p, _)| *p == pattern);
        let letter = letter.map_or(char::REPLACEMENT_CHARACTER, |(_, c)| *c);
        Some(Decoded::Text(letter.into()))
    }
}

#[rustfmt::skip]
const TABLE: &[(&str, char)] = &[
    (".-", 'A'), ("-...", 'B'), ("-.-.", 'C'), ("-..", 'D'), (".", 'E'),
    ("..-.", 'F'), ("--.", 'G'), ("....", 'H'), ("..", 'I'), (".---", 'J'),
    ("-.-", 'K'), (".-..", 'L'), ("--", 'M'), ("-.", 'N'), ("---", 'O'),
    (".--.", 'P'), ("--.-", 'Q'), (".-.", 'R'), ("...", 'S'), ("-", 'T'),
    ("..-", 'U'), ("...-", 'V'), (".--", 'W'), ("-..-", 'X'), ("-.--", 'Y'),
    ("--..", 'Z'),
    ("-----", '0'), (".----", '1'), ("..---", '2'), ("...--", '3'), ("....-", '4'),
    (".....", '5'), ("-....", '6'), ("--...", '7'), ("---..", '8'), ("----.", '9'),
    (".-.-.-", '.'), ("--..--", ','), ("..--..", '?'), (".----.", '\''), ("-.-.--", '!'),
    ("-..-.", '/'), ("-.--.", '('), ("-.--.-", ')'), (".-...", '&'), ("---...", ':'),
    ("-.-.-.", ';'), ("-...-", '='), (".-.-.", '+'), ("-....-", '-'), ("..--.-", '_'),
    (".-..-.", '"'), (".--.-.", '@'),
];

#[cfg(test)]
mod tests {
    use super::*;
    use Symbol::*;

    #[test]
    fn unit_length_follows_the_paris_standard() {
        assert_eq!(unit_ms(20), 60);
        assert_eq!(unit_ms(12), 100);
    }

    #[test]
    fn speed_is_clamped_to_the_supported_range() {
        assert_eq!(unit_ms(0), unit_ms(MIN_WPM));
        assert_eq!(unit_ms(1000), unit_ms(MAX_WPM));
    }

    #[test]
    fn short_presses_are_dits_and_long_presses_are_dahs() {
        assert_eq!(classify_press(100, 100), Dit);
        assert_eq!(classify_press(199, 100), Dit);
        assert_eq!(classify_press(200, 100), Dah);
        assert_eq!(classify_press(300, 100), Dah);
    }

    #[test]
    fn silence_becomes_a_letter_gap_then_a_word_gap() {
        assert_eq!(classify_silence(100, 100), None);
        assert_eq!(classify_silence(200, 100), Some(LetterGap));
        assert_eq!(classify_silence(499, 100), Some(LetterGap));
        assert_eq!(classify_silence(500, 100), Some(WordGap));
    }

    #[test]
    fn only_dits_and_dahs_turn_the_signal_on() {
        assert_eq!(Dit.on_ms(100), 100);
        assert_eq!(Dah.on_ms(100), 300);
        assert_eq!(LetterGap.on_ms(100), 0);
        assert_eq!(WordGap.on_ms(100), 0);
    }

    #[test]
    fn off_times_add_up_to_the_standard_gaps() {
        let letter_gap = Dit.off_ms(100) + LetterGap.off_ms(100);
        assert_eq!(Dit.off_ms(100), 100);
        assert_eq!(Dah.off_ms(100), 100);
        assert_eq!(letter_gap, 300);
        // A word gap always follows a letter gap.
        assert_eq!(letter_gap + WordGap.off_ms(100), 700);
    }

    fn decode(symbols: &[Symbol]) -> String {
        let mut decoder = Decoder::default();
        let mut text = String::new();
        for decoded in symbols.iter().filter_map(|s| decoder.push(*s)) {
            decoded.apply(&mut text);
        }
        text
    }

    #[test]
    fn decodes_letters_at_gaps() {
        let sos = [
            Dit, Dit, Dit, LetterGap, Dah, Dah, Dah, LetterGap, Dit, Dit, Dit, WordGap,
        ];
        assert_eq!(decode(&sos), "SOS ");
    }

    #[test]
    fn a_word_gap_after_a_letter_gap_adds_only_a_space() {
        assert_eq!(decode(&[Dit, LetterGap, WordGap, Dah, LetterGap]), "E T");
    }

    #[test]
    fn repeated_gaps_add_nothing() {
        assert_eq!(decode(&[WordGap, LetterGap, Dit, WordGap, WordGap]), "E ");
    }

    #[test]
    fn unknown_patterns_decode_to_a_replacement_character() {
        assert_eq!(
            decode(&[Dit; 7].into_iter().chain([LetterGap]).collect::<Vec<_>>()),
            "\u{fffd}"
        );
    }

    #[test]
    fn endless_input_does_not_grow_the_decoder() {
        let mut decoder = Decoder::default();
        for _ in 0..10_000 {
            decoder.push(Dit);
        }
        assert!(decoder.pending().len() <= MAX_PATTERN + 1);
    }

    #[test]
    fn table_has_no_duplicate_patterns() {
        let mut patterns: Vec<_> = TABLE.iter().map(|(p, _)| p).collect();
        patterns.sort();
        patterns.dedup();
        assert_eq!(patterns.len(), TABLE.len());
        assert!(TABLE.iter().all(|(p, _)| p.len() <= MAX_PATTERN));
    }

    #[test]
    fn gives_the_symbols_of_a_character() {
        let k: Vec<_> = symbols('K').collect();
        assert_eq!(k, [Symbol::Dah, Symbol::Dit, Symbol::Dah]);
        assert_eq!(symbols('*').count(), 0);
    }

    /// Keys patterns separated by spaces, or by slashes between words.
    fn transcribe(code: &str) -> String {
        let mut decoder = Decoder::default();
        let mut text = String::new();
        let mut push = |symbol| {
            if let Some(decoded) = decoder.push(symbol) {
                decoded.apply(&mut text);
            }
        };
        for mark in code.chars() {
            match mark {
                '.' => push(Symbol::Dit),
                '-' => push(Symbol::Dah),
                ' ' => push(Symbol::LetterGap),
                _ => {
                    push(Symbol::LetterGap);
                    push(Symbol::WordGap);
                }
            }
        }
        text
    }

    #[test]
    fn eight_dits_erase_the_last_word() {
        assert_eq!(transcribe(".- -/-. . ........ "), "AT ");
        assert_eq!(transcribe(".- -/-. ./........ "), "AT ", "after the word");
        assert_eq!(transcribe(".- -/-. ........ -- . "), "AT ME");
        assert_eq!(transcribe(".- -/-. ......../-- "), "AT M", "no extra space");
        assert_eq!(transcribe(".- -/-. ........ ........ "), "", "twice");
        assert_eq!(transcribe("........ "), "", "nothing to erase");
    }

    #[test]
    fn more_dits_erase_only_once() {
        assert_eq!(transcribe(".- -/-. ........... "), "AT ");
        assert_eq!(
            transcribe(".- -/-. ....... "),
            "AT N\u{fffd}",
            "seven are too few"
        );
        assert_eq!(
            transcribe(".- -/-. ........- "),
            "AT N\u{fffd}",
            "not only dits"
        );
    }

    #[test]
    fn eight_dits_erase_an_unfinished_letter() {
        assert_eq!(transcribe(".- -/-. -........ "), "AT ", "in a word");
        assert_eq!(
            transcribe(".- -/-........ "),
            "AT ",
            "at the start of a word"
        );
    }
}
