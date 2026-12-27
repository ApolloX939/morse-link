//! Runs practice sessions. Times are milliseconds on any steady clock.

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use morse_core::morse::{self, Symbol};
use morse_core::training::{Grade, KOCH, Mode, Press, Progress, SendReport, Spacing};

use crate::playback::Switch;

const SESSION_MS: u64 = 60_000;
const LEAD_IN_MS: u64 = 800;
const TYPING_PAUSE_MS: u64 = 5_000;
const KEYING_PAUSE_MS: u64 = 3_000;
const AFTER_ANSWER_MS: u64 = 500;
const AFTER_MISS_MS: u64 = 1_500;
/// After a delay this long, such as when the computer slept, everything moves back.
const LATE_MS: u64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Code is being played.
    Playing,
    /// All code has been played, and the learner may still be typing.
    Finishing,
    /// A drill is waiting for an answer.
    Answering,
    /// The learner is keying.
    Sending,
}

/// An answer in a drill. `typed` is `None` for giving up, and `reaction_ms` is
/// known only for right answers at the first try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub sent: char,
    pub typed: Option<char>,
    pub reaction_ms: Option<u32>,
}

impl Answer {
    pub fn is_right(&self) -> bool {
        self.typed == Some(self.sent)
    }
}

/// Something that happens at a set time.
#[derive(Debug, Clone, Copy)]
enum Cue {
    Begin,
    On,
    Off,
    Played(char),
    WordEnd,
    Ask,
    NextQuestion,
}

pub struct Training {
    pub progress: Progress,
    pub spacing: Spacing,
    /// How long a dit should be when sending.
    pub sending_unit_ms: u32,
    mode: Mode,
    phase: Phase,
    sent: String,
    typed: String,
    grade: Option<Grade>,
    report: Option<SendReport>,
    answer: Option<Answer>,
    answered: u32,
    right: u32,
    problem: Option<&'static str>,
    next_character: Option<char>,

    cues: VecDeque<(u64, Cue)>,
    finish_at: Option<u64>,
    sounding: bool,
    /// When to stop a sound that was cut short.
    silence_at: Option<u64>,
    started_at: u64,
    played_until: u64,
    question: Option<char>,
    /// `None` once the question has been repeated.
    heard_at: Option<u64>,
    reactions: Vec<u32>,
    presses: Vec<Press>,
    has_news: bool,
}

impl Training {
    pub fn new(progress: Progress, spacing: Spacing, sending_unit_ms: u32) -> Self {
        Self {
            progress,
            spacing,
            sending_unit_ms,
            mode: Mode::Learn,
            phase: Phase::Idle,
            sent: String::new(),
            typed: String::new(),
            grade: None,
            report: None,
            answer: None,
            answered: 0,
            right: 0,
            problem: None,
            next_character: None,
            cues: VecDeque::new(),
            finish_at: None,
            sounding: false,
            silence_at: None,
            started_at: 0,
            played_until: 0,
            question: None,
            heard_at: None,
            reactions: Vec::new(),
            presses: Vec::new(),
            has_news: false,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// What has been played, or what to key when sending.
    pub fn sent(&self) -> &str {
        &self.sent
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn grade(&self) -> Option<&Grade> {
        self.grade.as_ref()
    }

    pub fn report(&self) -> Option<&SendReport> {
        self.report.as_ref()
    }

    /// The latest answer in a drill.
    pub fn answer(&self) -> Option<Answer> {
        self.answer
    }

    /// Answers in this drill so far, and how many of them were right.
    pub fn score(&self) -> (u32, u32) {
        (self.answered, self.right)
    }

    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    /// The character to learn next, once the lesson is passed.
    pub fn next_character(&self) -> Option<char> {
        self.next_character
    }

    /// Whether there is progress to save. Returns true once per change.
    pub fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.has_news)
    }

    pub fn start(&mut self, mode: Mode, now: u64) {
        self.cancel(now);
        self.clear();
        self.mode = mode;
        match mode {
            Mode::Copy if self.progress.next_word(&mut rand::rng()).is_none() => {
                self.problem =
                    Some("Copy needs more characters to spell words. Learn a few more first.");
            }
            Mode::Learn | Mode::Copy | Mode::Drill => {
                self.phase = Phase::Playing;
                self.cues.push_back((now + LEAD_IN_MS, Cue::Begin));
            }
            Mode::Send => {
                self.sent = self.progress.next_prompt(&mut rand::rng());
                self.phase = Phase::Sending;
            }
        }
    }

    /// Stops without grading. Answers already given in a drill still count.
    pub fn cancel(&mut self, now: u64) {
        if self.mode == Mode::Drill {
            self.finish(now);
        }
        self.stop(now);
    }

    /// Forgets the last result, such as when switching modes.
    pub fn clear(&mut self) {
        self.sent.clear();
        self.typed.clear();
        self.grade = None;
        self.report = None;
        self.answer = None;
        self.answered = 0;
        self.right = 0;
        self.problem = None;
        self.next_character = None;
        self.reactions.clear();
        self.presses.clear();
    }

    /// Takes everything typed so far, or a single answer in a drill.
    pub fn type_text(&mut self, text: &str, now: u64) {
        let mut clean = text
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| *c == ' ' || KOCH.contains(*c));
        if self.mode == Mode::Drill {
            let last = clean.rfind(|c| *c != ' ');
            self.typed = last.into_iter().collect();
            if last.is_some() {
                self.reply(last, now);
            }
        } else {
            self.typed = clean.collect();
            if self.phase == Phase::Finishing {
                self.finish_at = Some(now + TYPING_PAUSE_MS);
            }
        }
    }

    /// Plays the current character of a drill again.
    pub fn replay(&mut self, now: u64) {
        if self.phase == Phase::Answering
            && self.cues.is_empty()
            && let Some(character) = self.question
        {
            self.heard_at = None;
            self.play(character, now);
        }
    }

    pub fn give_up(&mut self, now: u64) {
        self.reply(None, now);
    }

    pub fn key_down(&mut self) {
        if self.phase == Phase::Sending {
            self.finish_at = None;
        }
    }

    /// Takes one finished press of the key.
    pub fn keyed(&mut self, press: Press) {
        if self.phase == Phase::Sending {
            self.finish_at = Some(press.up + KEYING_PAUSE_MS);
            self.presses.push(press);
        }
    }

    /// Ends the session and grades it.
    pub fn finish(&mut self, now: u64) {
        if self.phase == Phase::Idle {
            return;
        }
        self.stop(now);
        let at = SystemTime::now().duration_since(UNIX_EPOCH);
        let at = at.map_or(0, |t| t.as_secs());
        match self.mode {
            Mode::Learn | Mode::Copy => {
                if self.sent.trim().is_empty() {
                    return;
                }
                let seconds = self.played_until.saturating_sub(self.started_at) as f64 / 1000.0;
                let grade = self
                    .progress
                    .finish(self.mode, &self.sent, &self.typed, seconds, at);
                if self.mode == Mode::Learn && grade.passed() {
                    self.next_character = KOCH.chars().nth(self.progress.known().len());
                }
                self.grade = Some(grade);
            }
            Mode::Drill => {
                if self.answered == 0 {
                    return;
                }
                let count = self.reactions.len() as u32;
                let average = self.reactions.iter().sum::<u32>().checked_div(count);
                self.progress
                    .finish_drill(self.answered, self.right, average, at);
            }
            Mode::Send => {
                if self.presses.is_empty() {
                    return;
                }
                let (presses, unit_ms) = (&self.presses, self.sending_unit_ms);
                let report = self
                    .progress
                    .finish_sending(presses, unit_ms, &self.sent, at);
                self.report = Some(report);
            }
        }
        self.has_news = true;
    }

    /// Sets how many characters are known.
    pub fn jump_to(&mut self, count: usize) {
        self.progress.set_known(count);
        self.next_character = None;
        self.has_news = true;
    }

    /// The next change of the beep that is due. Call it often, and until it
    /// returns `None`.
    pub fn poll(&mut self, now: u64) -> Option<Switch> {
        if let Some(at) = self.silence_at.take() {
            return Some((false, at));
        }
        if self.finish_at.is_some_and(|at| now >= at) {
            self.finish(now);
        }
        if let Some((at, _)) = self.cues.front()
            && now > at + LATE_MS
        {
            let late = now - at;
            for (at, _) in &mut self.cues {
                *at += late;
            }
        }
        while let Some((at, cue)) = self.cues.pop_front_if(|(at, _)| now >= *at) {
            match cue {
                Cue::On | Cue::Off => {
                    self.sounding = matches!(cue, Cue::On);
                    return Some((self.sounding, at));
                }
                Cue::Begin => {
                    self.started_at = at;
                    if self.mode == Mode::Drill {
                        self.ask(at);
                    } else {
                        self.play_word(at);
                    }
                }
                Cue::Played(character) => {
                    self.played_until = at;
                    self.sent.push(character);
                }
                Cue::WordEnd => {
                    self.sent.push(' ');
                    if at - self.started_at < SESSION_MS {
                        self.play_word(at);
                    } else {
                        self.phase = Phase::Finishing;
                        self.finish_at = Some(at + TYPING_PAUSE_MS);
                    }
                }
                Cue::Ask => {
                    self.phase = Phase::Answering;
                    self.heard_at = Some(at);
                }
                Cue::NextQuestion => self.ask(at),
            }
        }
        None
    }

    fn play_word(&mut self, start: u64) {
        let rng = &mut rand::rng();
        let word = match self.mode {
            Mode::Copy => self.progress.next_word(rng).unwrap_or_default(),
            _ => self.progress.next_group(rng),
        };
        let mut time = start;
        for (i, character) in word.chars().enumerate() {
            if i > 0 {
                time += u64::from(self.spacing.letter_gap_ms);
            }
            time = self.play(character, time);
            self.cues.push_back((time, Cue::Played(character)));
        }
        time += u64::from(self.spacing.word_gap_ms);
        self.cues.push_back((time, Cue::WordEnd));
    }

    fn ask(&mut self, start: u64) {
        let character = self.progress.next_char(self.question, &mut rand::rng());
        self.phase = Phase::Playing;
        self.question = Some(character);
        self.typed.clear();
        let end = self.play(character, start);
        self.cues.push_back((end, Cue::Ask));
    }

    fn reply(&mut self, typed: Option<char>, now: u64) {
        let Some(sent) = self.question.filter(|_| self.phase == Phase::Answering) else {
            return;
        };
        self.stop_sound(now);
        let is_right = typed == Some(sent);
        let reaction_ms = self
            .heard_at
            .filter(|_| is_right)
            .map(|at| now.saturating_sub(at).try_into().unwrap_or(u32::MAX));
        self.progress.record(sent, typed, reaction_ms);
        self.answer = Some(Answer {
            sent,
            typed,
            reaction_ms,
        });
        self.answered += 1;
        self.right += u32::from(is_right);
        self.reactions.extend(reaction_ms);

        self.phase = Phase::Playing;
        let mut time = now + AFTER_ANSWER_MS;
        if !is_right {
            time = self.play(sent, time) + AFTER_MISS_MS;
        }
        self.cues.push_back((time, Cue::NextQuestion));
    }

    /// Plans one character and returns when it ends, without the gap after it.
    fn play(&mut self, character: char, start: u64) -> u64 {
        let unit = self.spacing.unit_ms;
        let mut time = start;
        for (i, symbol) in morse::symbols(character).enumerate() {
            if i > 0 {
                time += u64::from(Symbol::Dit.off_ms(unit));
            }
            self.cues.push_back((time, Cue::On));
            time += u64::from(symbol.on_ms(unit));
            self.cues.push_back((time, Cue::Off));
        }
        time
    }

    fn stop(&mut self, now: u64) {
        self.phase = Phase::Idle;
        self.finish_at = None;
        self.question = None;
        self.stop_sound(now);
    }

    fn stop_sound(&mut self, now: u64) {
        self.cues.clear();
        if std::mem::take(&mut self.sounding) {
            self.silence_at = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 4;

    fn training(known: usize) -> Training {
        let mut progress = Progress::default();
        progress.set_known(known);
        Training::new(progress, Spacing::new(20, 20), 100)
    }

    /// Advances to `until` and returns how the beep changed.
    fn run(training: &mut Training, now: &mut u64, until: u64) -> Vec<Switch> {
        let mut heard = Vec::new();
        while *now < until {
            *now += STEP;
            while let Some(switch) = training.poll(*now) {
                heard.push(switch);
            }
        }
        heard
    }

    fn run_to(training: &mut Training, now: &mut u64, phase: Phase) -> Vec<Switch> {
        let limit = *now + 120_000;
        let mut heard = Vec::new();
        while training.phase != phase {
            assert!(*now < limit, "never reached {phase:?}");
            let until = *now + STEP;
            heard.extend(run(training, now, until));
        }
        heard
    }

    #[test]
    fn learn_plays_a_minute_and_grades_what_was_typed() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Learn, now);
        run_to(&mut training, &mut now, Phase::Finishing);
        assert!((60_000..75_000).contains(&now), "{now}");

        let sent = training.sent().to_lowercase();
        training.type_text(&sent, now);
        run_to(&mut training, &mut now, Phase::Idle);
        let grade = training.grade().unwrap();
        assert!(grade.passed());
        assert_eq!(grade.correct, grade.sent);
        assert_eq!(training.next_character(), Some('U'));
        assert_eq!(training.progress.sessions.len(), 1);
        assert!(training.take_news());
        assert!(!training.take_news());
    }

    #[test]
    fn plays_with_exact_timing() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Learn, now);
        let heard = run_to(&mut training, &mut now, Phase::Finishing);
        assert_eq!(heard[0], (true, LEAD_IN_MS));
        assert_eq!(heard.len() % 2, 0);
        for pair in heard.chunks(2) {
            let [(true, on), (false, off)] = pair else {
                panic!("on and off should alternate");
            };
            assert!([60, 180].contains(&(off - on)), "{}", off - on);
        }
        for [(_, off), (_, on)] in heard[1..].as_chunks().0 {
            let length = on - off;
            // The formula for the longer gaps rounds a little.
            assert!([60, 180, 419, 420, 421].contains(&length), "{length}");
        }
    }

    #[test]
    fn drill_asks_again_after_each_answer() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Drill, now);
        run_to(&mut training, &mut now, Phase::Answering);
        let first = training.question.unwrap();
        now += 700;
        training.type_text(&first.to_string().to_lowercase(), now);
        let answer = training.answer().unwrap();
        assert!(answer.is_right());
        assert!((700..=705).contains(&answer.reaction_ms.unwrap()));
        assert_eq!(training.typed(), first.to_string());

        run_to(&mut training, &mut now, Phase::Answering);
        assert_eq!(training.typed(), "");
        let second = training.question.unwrap();
        assert_ne!(first, second);
        training.give_up(now);
        assert_eq!(training.answer().unwrap().typed, None);
        // The missed character is played once more.
        let heard = run_to(&mut training, &mut now, Phase::Answering);
        assert!(heard.len() > 4, "{heard:?}");

        training.finish(now);
        assert_eq!(training.score(), (2, 1));
        let session = &training.progress.sessions[0];
        assert_eq!((session.sent, session.correct), (2, 1));
    }

    #[test]
    fn drill_ignores_answers_that_come_too_early() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Drill, now);
        training.type_text("k", now);
        run_to(&mut training, &mut now, Phase::Answering);
        assert_eq!(training.score(), (0, 0));
    }

    #[test]
    fn replaying_gives_no_reaction_time() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Drill, now);
        run_to(&mut training, &mut now, Phase::Answering);
        training.replay(now);
        // Answering cuts the replay short.
        let until = now + 20;
        assert_eq!(run(&mut training, &mut now, until).len(), 1);
        let question = training.question.unwrap().to_string();
        training.type_text(&question, now);
        assert_eq!(training.poll(now), Some((false, now)));
        assert_eq!(training.answer().unwrap().reaction_ms, None);
    }

    #[test]
    fn send_is_graded_after_a_pause() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Send, now);
        assert_eq!(training.phase(), Phase::Sending);
        training.keyed(Press { down: 0, up: 300 });
        let until = 2_000;
        run(&mut training, &mut now, until);
        training.key_down();
        run(&mut training, &mut now, 6_000);
        assert_eq!(training.phase(), Phase::Sending, "the key is still down");
        training.keyed(Press {
            down: 2_000,
            up: 6_000,
        });
        run(&mut training, &mut now, 9_100);
        assert_eq!(training.phase(), Phase::Idle);
        assert!(training.report().is_some());
    }

    #[test]
    fn copy_needs_enough_characters() {
        let mut few = training(2);
        few.start(Mode::Copy, 0);
        assert_eq!(few.phase(), Phase::Idle);
        assert!(few.problem().is_some());

        let (mut all, mut now) = (training(KOCH.len()), 0);
        all.start(Mode::Copy, now);
        run(&mut all, &mut now, 10_000);
        assert!(!all.sent().is_empty());
    }

    #[test]
    fn canceling_stops_the_sound_and_grades_nothing() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Learn, now);
        run(&mut training, &mut now, LEAD_IN_MS + 20);
        training.cancel(now);
        assert_eq!(training.poll(now), Some((false, now)));
        assert_eq!(training.poll(now + 9_999), None);
        assert!(training.progress.sessions.is_empty());
    }

    #[test]
    fn does_not_rush_after_the_computer_slept() {
        let (mut training, mut now) = (training(2), 0);
        training.start(Mode::Learn, now);
        run(&mut training, &mut now, 1_000);
        now = 50_000;
        let heard = run(&mut training, &mut now, 50_200);
        assert!(heard.len() <= 4, "{heard:?}");
    }
}
