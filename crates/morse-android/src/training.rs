//! Exposes `morse_core::training` to Kotlin. Characters cross as strings,
//! because UniFFI has no character type.

use std::sync::Mutex;

use morse_core::morse::{self, Symbol};
use morse_core::training::{self, KOCH, Mode, Press, Progress, SendReport, Session, Spacing};

use crate::{ProtocolException, lock};

#[uniffi::remote(Enum)]
pub enum Mode {
    Learn,
    Copy,
    Drill,
    Send,
}

#[uniffi::remote(Record)]
pub struct Spacing {
    pub unit_ms: u32,
    pub letter_gap_ms: u32,
    pub word_gap_ms: u32,
}

#[uniffi::remote(Record)]
pub struct Session {
    pub at: u64,
    pub mode: Mode,
    pub known: u32,
    pub sent: u32,
    pub correct: u32,
    pub score: u32,
    pub wpm: f64,
    pub reaction_ms: Option<u32>,
}

#[uniffi::remote(Record)]
pub struct Press {
    pub down: u64,
    pub up: u64,
}

#[uniffi::remote(Record)]
pub struct SendReport {
    pub text: String,
    pub copied: u32,
    pub timing: u32,
    pub wpm: f64,
    pub dit: Option<f64>,
    pub dah: Option<f64>,
    pub inner_gap: Option<f64>,
    pub letter_gap: Option<f64>,
    pub word_gap: Option<f64>,
    pub tips: Vec<String>,
}

/// See [`training::Mark`].
#[derive(uniffi::Record)]
pub struct Mark {
    pub sent: Option<String>,
    pub typed: Option<String>,
    pub word: u32,
}

/// See [`training::Grade`].
#[derive(uniffi::Record)]
pub struct Grade {
    pub marks: Vec<Mark>,
    pub sent: u32,
    pub correct: u32,
    pub extra: u32,
    pub words: u32,
    pub perfect_words: u32,
    pub passed: bool,
}

/// How well one character is known.
#[derive(uniffi::Record)]
pub struct CharacterReport {
    pub character: String,
    pub sent: u32,
    pub correct: u32,
    /// Percent of recent answers that were right.
    pub recent: u32,
    pub reaction_ms: Option<u32>,
}

#[derive(uniffi::Record)]
pub struct MixUp {
    pub sent: String,
    pub typed: String,
    pub times: u32,
}

#[uniffi::export]
pub fn koch_order() -> String {
    KOCH.to_owned()
}

#[uniffi::export]
pub fn spacing(character_wpm: u32, overall_wpm: u32) -> Spacing {
    Spacing::new(character_wpm, overall_wpm)
}

/// The dits and dahs of the first character in `text`.
#[uniffi::export]
pub fn symbols_of(text: &str) -> Vec<Symbol> {
    let pattern = text
        .chars()
        .next()
        .and_then(morse::pattern)
        .unwrap_or_default();
    let symbol = |mark| {
        if mark == '.' {
            Symbol::Dit
        } else {
            Symbol::Dah
        }
    };
    pattern.chars().map(symbol).collect()
}

/// A learner's progress, and everything that depends on it.
#[derive(uniffi::Object)]
pub struct Trainer(Mutex<Progress>);

#[uniffi::export]
impl Trainer {
    /// Starts from the beginning if nothing was `saved`.
    #[uniffi::constructor]
    pub fn new(saved: Option<String>) -> Result<Self, ProtocolException> {
        let progress = saved.map_or(Ok(Progress::default()), |s| Progress::from_json(&s))?;
        Ok(Self(Mutex::new(progress)))
    }

    pub fn save(&self) -> String {
        lock(&self.0).to_json()
    }

    pub fn known(&self) -> String {
        lock(&self.0).known().to_owned()
    }

    pub fn set_known(&self, count: u32) {
        lock(&self.0).set_known(count as usize);
    }

    pub fn next_group(&self) -> String {
        lock(&self.0).next_group(&mut rand::rng())
    }

    pub fn next_word(&self) -> Option<String> {
        lock(&self.0).next_word(&mut rand::rng())
    }

    pub fn next_character(&self, previous: Option<String>) -> String {
        let previous = previous.and_then(|p| p.chars().next());
        lock(&self.0)
            .next_char(previous, &mut rand::rng())
            .to_string()
    }

    pub fn next_prompt(&self) -> String {
        lock(&self.0).next_prompt(&mut rand::rng())
    }

    /// Grades a `Learn` or `Copy` session. `at` is in seconds since 1970.
    pub fn finish_copying(
        &self,
        mode: Mode,
        sent: &str,
        typed: &str,
        seconds: f64,
        at: u64,
    ) -> Grade {
        let grade = lock(&self.0).finish(mode, sent, typed, seconds, at);
        let text = |c: Option<char>| c.map(String::from);
        Grade {
            sent: grade.sent,
            correct: grade.correct,
            extra: grade.extra,
            words: grade.words,
            perfect_words: grade.perfect_words,
            passed: grade.accuracy() >= training::PASS,
            marks: grade
                .marks
                .iter()
                .map(|m| Mark {
                    sent: text(m.sent),
                    typed: text(m.typed),
                    word: m.word,
                })
                .collect(),
        }
    }

    /// Notes one answer in a drill. `typed` is `None` for giving up.
    pub fn record_answer(&self, sent: &str, typed: Option<String>, reaction_ms: Option<u32>) {
        let typed = typed.and_then(|t| t.chars().next());
        if let Some(sent) = sent.chars().next() {
            lock(&self.0).record(sent, typed, reaction_ms);
        }
    }

    pub fn finish_drill(&self, sent: u32, correct: u32, reaction_ms: Option<u32>, at: u64) {
        let mut progress = lock(&self.0);
        let known = progress.known().len() as u32;
        let score = (100.0 * f64::from(correct) / f64::from(sent.max(1))).round() as u32;
        let mode = Mode::Drill;
        progress.add_session(Session {
            at,
            mode,
            known,
            sent,
            correct,
            score,
            wpm: 0.0,
            reaction_ms,
        });
    }

    pub fn finish_sending(
        &self,
        presses: Vec<Press>,
        unit_ms: u32,
        target: &str,
        at: u64,
    ) -> SendReport {
        let report = training::analyze(&presses, unit_ms, target);
        let grade = training::grade(target, &report.text);
        let mut progress = lock(&self.0);
        let known = progress.known().len() as u32;
        progress.add_session(Session {
            at,
            mode: Mode::Send,
            known,
            sent: grade.sent,
            correct: grade.correct,
            score: report.timing,
            wpm: report.wpm,
            reaction_ms: None,
        });
        report
    }

    /// Finished sessions, oldest first.
    pub fn sessions(&self) -> Vec<Session> {
        lock(&self.0).sessions.clone()
    }

    /// Every character practiced so far, in the order taught.
    pub fn characters(&self) -> Vec<CharacterReport> {
        let progress = lock(&self.0);
        KOCH.chars()
            .filter_map(|c| {
                let stats = progress.chars.get(&c)?;
                Some(CharacterReport {
                    character: c.to_string(),
                    sent: stats.sent,
                    correct: stats.correct,
                    recent: (stats.recent_accuracy() * 100.0).round() as u32,
                    reaction_ms: stats.reaction_ms(),
                })
            })
            .collect()
    }

    /// The characters most often mistaken for others, worst first.
    pub fn mix_ups(&self, limit: u32) -> Vec<MixUp> {
        let all = lock(&self.0).mix_ups();
        all.into_iter()
            .take(limit as usize)
            .map(|(sent, typed, times)| MixUp {
                sent: sent.to_string(),
                typed: typed.to_string(),
                times,
            })
            .collect()
    }
}
