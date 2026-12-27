//! What a learner knows, and what to send them next.

use std::collections::BTreeMap;

use rand::Rng;
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};

use super::{Grade, KOCH, Press, SendReport, analyze, grade, words};

/// Answers remembered per character, for judging recent accuracy.
const MAX_RECENT: usize = 30;
const MAX_REACTIONS: usize = 20;
const MAX_SESSIONS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Learn,
    Copy,
    Drill,
    Send,
}

/// One finished practice session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// Seconds since 1970.
    pub at: u64,
    pub mode: Mode,
    /// How many characters the learner knew.
    pub known: u32,
    pub sent: u32,
    pub correct: u32,
    /// Percent correct, or the timing score for `Send`.
    pub score: u32,
    pub wpm: f64,
    /// Average reaction time, for `Drill`.
    pub reaction_ms: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharStats {
    pub sent: u32,
    pub correct: u32,
    /// Whether each of the latest answers was right, oldest first.
    pub recent: Vec<bool>,
    pub reactions_ms: Vec<u32>,
    /// What was typed instead, and how often.
    pub mistaken_for: BTreeMap<char, u32>,
}

impl CharStats {
    /// The share of recent answers that were right.
    pub fn recent_accuracy(&self) -> f64 {
        let right = self.recent.iter().filter(|r| **r).count();
        right as f64 / self.recent.len().max(1) as f64
    }

    /// Average reaction time, once there are enough to judge by.
    pub fn reaction_ms(&self) -> Option<u32> {
        let times = &self.reactions_ms;
        (times.len() >= 3).then(|| times.iter().sum::<u32>() / times.len() as u32)
    }
}

/// Everything remembered about a learner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    known: usize,
    pub chars: BTreeMap<char, CharStats>,
    pub sessions: Vec<Session>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            known: 2,
            chars: BTreeMap::new(),
            sessions: Vec::new(),
        }
    }
}

impl Progress {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut progress: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        progress.set_known(progress.known);
        Ok(progress)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("progress contains only plain data")
    }

    /// The characters learned so far, newest last.
    pub fn known(&self) -> &'static str {
        &KOCH[..self.known]
    }

    pub fn set_known(&mut self, count: usize) {
        self.known = count.clamp(2, KOCH.len());
    }

    /// Notes one answer. `typed` is `None` if the character was missed.
    pub fn record(&mut self, sent: char, typed: Option<char>, reaction_ms: Option<u32>) {
        let stats = self.chars.entry(sent).or_default();
        let is_right = typed == Some(sent);
        stats.sent += 1;
        push_limited(&mut stats.recent, is_right, MAX_RECENT);
        if is_right {
            stats.correct += 1;
            if let Some(ms) = reaction_ms {
                push_limited(&mut stats.reactions_ms, ms.min(60_000), MAX_REACTIONS);
            }
        } else if let Some(typed) = typed {
            *stats.mistaken_for.entry(typed).or_default() += 1;
        }
    }

    /// How much a character needs practice, from recent misses and slowness.
    pub fn weight(&self, character: char) -> f64 {
        let Some(stats) = self.chars.get(&character) else {
            return 1.9;
        };
        let misses = stats.recent.iter().filter(|r| !**r).count() as f64;
        let slowness = stats
            .reaction_ms()
            .map_or(0.0, |ms| ((f64::from(ms) - 700.0) / 1000.0).clamp(0.0, 1.5));
        0.4 + 3.0 * (misses + 1.0) / (stats.recent.len() as f64 + 2.0) + slowness
    }

    /// Random characters for `Learn`, favoring the newest and the weakest.
    pub fn next_group(&self, rng: &mut impl Rng) -> String {
        let newest = self
            .known()
            .chars()
            .last()
            .filter(|_| self.known < KOCH.len());
        let length = rng.random_range(2..=6);
        (0..length)
            .map(|_| {
                self.pick(rng, |c| {
                    self.weight(c) * if Some(c) == newest { 1.5 } else { 1.0 }
                })
            })
            .collect()
    }

    /// The next character for `Drill`.
    pub fn next_char(&self, previous: Option<char>, rng: &mut impl Rng) -> char {
        self.pick(rng, |c| {
            if Some(c) == previous {
                0.0
            } else {
                self.weight(c)
            }
        })
    }

    /// The next word for `Copy`, or `None` if too few characters are known.
    pub fn next_word(&self, rng: &mut impl Rng) -> Option<String> {
        words::pick(self.known(), |c| self.weight(c), rng)
    }

    /// A short text for `Send`.
    pub fn next_prompt(&self, rng: &mut impl Rng) -> String {
        let words: Vec<_> = (0..3)
            .map(|_| {
                self.next_word(rng).unwrap_or_else(|| {
                    let group = self.next_group(rng);
                    group[..group.len().min(3)].to_owned()
                })
            })
            .collect();
        words.join(" ")
    }

    /// Grades a `Learn` or `Copy` session and remembers how it went.
    pub fn finish(&mut self, mode: Mode, sent: &str, typed: &str, seconds: f64, at: u64) -> Grade {
        let grade = grade(sent, typed);
        for mark in &grade.marks {
            if let Some(sent) = mark.sent {
                self.record(sent, mark.typed, None);
            }
        }
        let minutes = seconds / 60.0;
        // A standard word is 5 characters.
        let words = f64::from(grade.correct) / 5.0;
        self.add_session(Session {
            at,
            mode,
            known: self.known as u32,
            sent: grade.sent,
            correct: grade.correct,
            score: (grade.accuracy() * 100.0).round() as u32,
            wpm: if minutes > 0.0 { words / minutes } else { 0.0 },
            reaction_ms: None,
        });
        grade
    }

    /// Remembers a drill, whose answers were already noted with `record`.
    pub fn finish_drill(&mut self, sent: u32, correct: u32, reaction_ms: Option<u32>, at: u64) {
        let share = f64::from(correct) / f64::from(sent.max(1));
        self.add_session(Session {
            at,
            mode: Mode::Drill,
            known: self.known as u32,
            sent,
            correct,
            score: (share * 100.0).round() as u32,
            wpm: 0.0,
            reaction_ms,
        });
    }

    /// Judges an attempt at sending `target` and remembers how it went.
    pub fn finish_sending(
        &mut self,
        presses: &[Press],
        unit_ms: u32,
        target: &str,
        at: u64,
    ) -> SendReport {
        let report = analyze(presses, unit_ms, target);
        let grade = grade(target, &report.text);
        self.add_session(Session {
            at,
            mode: Mode::Send,
            known: self.known as u32,
            sent: grade.sent,
            correct: grade.correct,
            score: report.timing,
            wpm: report.wpm,
            reaction_ms: None,
        });
        report
    }

    /// Every character practiced so far, in the order taught.
    pub fn practiced(&self) -> impl Iterator<Item = (char, &CharStats)> {
        KOCH.chars()
            .filter_map(|c| self.chars.get(&c).map(|stats| (c, stats)))
    }

    pub fn add_session(&mut self, session: Session) {
        push_limited(&mut self.sessions, session, MAX_SESSIONS);
    }

    /// Characters mistaken for others, as (sent, typed, times), worst first.
    pub fn mix_ups(&self) -> Vec<(char, char, u32)> {
        let mut all: Vec<_> = self
            .chars
            .iter()
            .flat_map(|(sent, s)| s.mistaken_for.iter().map(|(typed, n)| (*sent, *typed, *n)))
            .collect();
        all.sort_by_key(|(_, _, times)| std::cmp::Reverse(*times));
        all
    }

    fn pick(&self, rng: &mut impl Rng, weight: impl Fn(char) -> f64) -> char {
        let known: Vec<char> = self.known().chars().collect();
        *known
            .choose_weighted(rng, |c| weight(*c))
            .expect("at least two characters are known, and weights are positive")
    }
}

fn push_limited<T>(list: &mut Vec<T>, item: T, limit: usize) {
    list.push(item);
    if list.len() > limit {
        list.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    fn at_lesson(known: usize) -> Progress {
        let mut progress = Progress::default();
        progress.set_known(known);
        progress
    }

    #[test]
    fn starts_with_two_characters_and_stays_in_range() {
        let mut progress = Progress::default();
        assert_eq!(progress.known(), "KM");
        progress.set_known(0);
        assert_eq!(progress.known(), "KM");
        progress.set_known(3);
        assert_eq!(progress.known(), "KMU");
        progress.set_known(1000);
        assert_eq!(progress.known(), KOCH);
    }

    #[test]
    fn groups_use_only_known_characters() {
        let (progress, mut rng) = (at_lesson(5), rng());
        for _ in 0..200 {
            let group = progress.next_group(&mut rng);
            assert!((2..=6).contains(&group.len()));
            assert!(group.chars().all(|c| "KMURE".contains(c)), "{group}");
        }
    }

    #[test]
    fn missed_and_slow_characters_come_up_more_often() {
        let mut progress = at_lesson(4);
        for _ in 0..10 {
            progress.record('K', Some('K'), Some(300));
            progress.record('M', Some('U'), None);
            progress.record('R', Some('R'), Some(2000));
        }
        assert!(progress.weight('M') > progress.weight('R'));
        assert!(progress.weight('R') > progress.weight('K'));
        let mut rng = rng();
        let sent: String = (0..300).map(|_| progress.next_group(&mut rng)).collect();
        assert!(sent.matches('M').count() > 2 * sent.matches('K').count());
    }

    #[test]
    fn a_drill_does_not_repeat_the_previous_character() {
        let (progress, mut rng) = (at_lesson(2), rng());
        for _ in 0..50 {
            assert_eq!(progress.next_char(Some('K'), &mut rng), 'M');
        }
    }

    #[test]
    fn copy_words_wait_until_enough_can_be_spelled() {
        let mut rng = rng();
        assert_eq!(at_lesson(2).next_word(&mut rng), None);
        let progress = at_lesson(12);
        for _ in 0..200 {
            let word = progress.next_word(&mut rng).unwrap();
            assert!(word.chars().all(|c| progress.known().contains(c)), "{word}");
        }
    }

    #[test]
    fn copy_includes_callsigns_once_digits_are_known() {
        let (progress, mut rng) = (at_lesson(41), rng());
        let words: Vec<_> = (0..300)
            .filter_map(|_| progress.next_word(&mut rng))
            .collect();
        let is_callsign = |w: &String| {
            w.len() >= 3
                && w.starts_with(['A', 'K', 'N', 'W'])
                && w.contains(|c: char| c.is_ascii_digit())
                && w.ends_with(|c: char| c.is_ascii_alphabetic())
        };
        assert!(words.iter().any(is_callsign));
        assert!(
            words
                .iter()
                .any(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_alphabetic()))
        );
    }

    #[test]
    fn there_is_always_something_to_send() {
        let mut rng = rng();
        for known in 2..=41 {
            let progress = at_lesson(known);
            let prompt = progress.next_prompt(&mut rng);
            assert!(prompt.split(' ').count() >= 2, "{prompt}");
            assert!(
                prompt
                    .chars()
                    .all(|c| c == ' ' || progress.known().contains(c))
            );
        }
    }

    #[test]
    fn a_graded_session_is_remembered() {
        let mut progress = at_lesson(3);
        // 12 seconds for 4 correct characters is 20 a minute, or 4 WPM.
        let result = progress.finish(Mode::Learn, "KM KMU", "KM KU", 12.0, 1000);
        assert_eq!(result.correct, 4);
        assert_eq!(
            progress.sessions,
            [Session {
                at: 1000,
                mode: Mode::Learn,
                known: 3,
                sent: 5,
                correct: 4,
                score: 80,
                wpm: 4.0,
                reaction_ms: None,
            }]
        );
        assert_eq!(
            (progress.chars[&'M'].sent, progress.chars[&'M'].correct),
            (2, 1)
        );
        assert_eq!(
            (progress.chars[&'K'].sent, progress.chars[&'K'].correct),
            (2, 2)
        );
    }

    #[test]
    fn mix_ups_are_listed_most_common_first() {
        let mut progress = at_lesson(5);
        progress.record('K', Some('R'), None);
        for _ in 0..3 {
            progress.record('U', Some('M'), None);
        }
        progress.record('E', None, None);
        assert_eq!(progress.mix_ups(), [('U', 'M', 3), ('K', 'R', 1)]);
    }

    #[test]
    fn progress_survives_saving() {
        let mut progress = at_lesson(6);
        progress.record('K', Some('M'), Some(500));
        progress.finish(Mode::Copy, "KM", "KM", 5.0, 1);
        assert_eq!(Progress::from_json(&progress.to_json()), Ok(progress));
        assert!(Progress::from_json("junk").is_err());
    }

    #[test]
    fn history_does_not_grow_forever() {
        let mut progress = Progress::default();
        for at in 0..MAX_SESSIONS as u64 + 5 {
            progress.finish(Mode::Learn, "K", "K", 1.0, at);
        }
        assert_eq!(progress.sessions.len(), MAX_SESSIONS);
        assert_eq!(progress.sessions[0].at, 5);
        let stats = &progress.chars[&'K'];
        assert!(stats.recent.len() <= MAX_RECENT);
    }

    #[test]
    fn remembers_drills_and_sending() {
        let mut progress = Progress::default();
        progress.finish_drill(3, 2, Some(900), 7);
        let presses = [Press { down: 0, up: 100 }];
        let report = progress.finish_sending(&presses, 100, "E", 8);
        assert_eq!(report.text, "E");

        let [drill, send] = &progress.sessions[..] else {
            panic!("expected two sessions");
        };
        assert_eq!((drill.mode, drill.score, drill.at), (Mode::Drill, 67, 7));
        assert_eq!((send.mode, send.correct, send.at), (Mode::Send, 1, 8));
    }

    #[test]
    fn lists_practiced_characters_in_the_order_taught() {
        let mut progress = Progress::default();
        for c in ['A', 'M', 'K'] {
            progress.record(c, Some(c), None);
        }
        let order: String = progress.practiced().map(|(c, _)| c).collect();
        assert_eq!(order, "KMA");
    }
}
