//! Measures how evenly someone keys, and what a receiver would hear.

use super::grade;
use super::grade::align;
use crate::morse::{Decoder, Symbol, pattern};

/// One press of the key, in milliseconds on any steady clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub down: u64,
    pub up: u64,
}

/// Lengths are averages in units, and `None` if there was nothing to measure.
#[derive(Debug, Clone, PartialEq)]
pub struct SendReport {
    /// What a receiver would hear.
    pub text: String,
    /// The share of the text that a receiver would get, in percent.
    pub copied: u32,
    /// How close all lengths are to ideal, in percent.
    pub timing: u32,
    pub wpm: f64,
    pub dit: Option<f64>,
    pub dah: Option<f64>,
    pub inner_gap: Option<f64>,
    pub letter_gap: Option<f64>,
    pub word_gap: Option<f64>,
    /// Advice, most important first.
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    Inner,
    Letter,
    Word,
}

impl Gap {
    fn heard(units: f64) -> Self {
        match units {
            u if u < 2.0 => Self::Inner,
            u if u < 5.0 => Self::Letter,
            _ => Self::Word,
        }
    }

    fn ideal(self) -> f64 {
        match self {
            Self::Inner => 1.0,
            Self::Letter => 3.0,
            Self::Word => 7.0,
        }
    }
}

/// Judges an attempt at sending `target`. `expected_unit_ms` only settles
/// whether presses that are all alike are dits or dahs.
pub fn analyze(presses: &[Press], expected_unit_ms: u32, target: &str) -> SendReport {
    let lengths: Vec<f64> = presses
        .iter()
        .map(|p| p.up.saturating_sub(p.down) as f64)
        .collect();
    let (wanted, wanted_gaps) = elements(target);
    let unit = estimate_unit(&lengths, f64::from(expected_unit_ms), &wanted);

    let marks: Vec<f64> = lengths.iter().map(|l| l / unit).collect();
    let sent: Vec<char> = marks
        .iter()
        .map(|m| if *m > 2.0 { '-' } else { '.' })
        .collect();
    let gaps: Vec<f64> = presses
        .windows(2)
        .map(|w| w[1].down.saturating_sub(w[0].up) as f64 / unit)
        .collect();

    // Match what was keyed with the target, to know what each gap was meant to be.
    let mut meant_for = vec![None; sent.len()];
    for pair in align(&wanted, &sent) {
        if let (Some(w), Some(s)) = pair {
            meant_for[s] = Some(w);
        }
    }
    let meant: Vec<Gap> = gaps
        .iter()
        .enumerate()
        .map(|(i, units)| match (meant_for[i], meant_for[i + 1]) {
            (Some(a), Some(b)) if b == a + 1 => wanted_gaps[a],
            _ => Gap::heard(*units),
        })
        .collect();

    let text = decode(&sent, &gaps);
    let copied = (grade(target, &text).accuracy() * 100.0).round() as u32;
    let of_kind = |kind| -> Vec<f64> {
        gaps.iter()
            .zip(&meant)
            .filter(|(_, m)| **m == kind)
            .map(|(g, _)| *g)
            .collect()
    };
    let (dahs, dits): (Vec<f64>, Vec<f64>) = marks.iter().partition(|m| **m > 2.0);
    let mut report = SendReport {
        text,
        copied,
        timing: timing_score(&marks, &gaps, &meant),
        wpm: 1200.0 / unit,
        dit: mean(&dits),
        dah: mean(&dahs),
        inner_gap: mean(&of_kind(Gap::Inner)),
        letter_gap: mean(&of_kind(Gap::Letter)),
        word_gap: mean(&of_kind(Gap::Word)),
        tips: Vec::new(),
    };
    let unevenness = spread(&dits).max(spread(&dahs));
    report.tips = tips(&report, unevenness);
    report
}

/// The dots and dashes of a text, and the gap that belongs after each.
fn elements(text: &str) -> (Vec<char>, Vec<Gap>) {
    let (mut marks, mut gaps) = (Vec::new(), Vec::new());
    for word in text.split_whitespace() {
        for pattern in word.chars().filter_map(pattern) {
            for mark in pattern.chars() {
                marks.push(mark);
                gaps.push(Gap::Inner);
            }
            *gaps.last_mut().expect("patterns are not empty") = Gap::Letter;
        }
        if let Some(gap) = gaps.last_mut() {
            *gap = Gap::Word;
        }
    }
    (marks, gaps)
}

/// The length of a dit, judged from the presses themselves.
fn estimate_unit(lengths: &[f64], expected: f64, wanted: &[char]) -> f64 {
    let Some(average) = mean(lengths) else {
        return expected.max(1.0);
    };
    let mut sorted: Vec<f64> = lengths.iter().map(|l| l.max(1.0)).collect();
    sorted.sort_by(f64::total_cmp);

    // Dits and dahs are separated by the biggest jump in length.
    let jump = sorted
        .windows(2)
        .max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0])));
    let longest_dit = match jump {
        Some(j) if j[1] / j[0] >= 1.6 => (j[0] * j[1]).sqrt(),
        _ => {
            let only = |mark| !wanted.is_empty() && wanted.iter().all(|w| *w == mark);
            let all_dahs = only('-') || (!only('.') && average > 2.0 * expected);
            if all_dahs { 0.0 } else { f64::INFINITY }
        }
    };
    // The unit that best fits dits of 1 and dahs of 3.
    let (mut total, mut weight) = (0.0, 0.0);
    for length in sorted {
        let units = if length > longest_dit { 3.0 } else { 1.0 };
        total += units * length;
        weight += units * units;
    }
    total / weight
}

fn decode(sent: &[char], gaps: &[f64]) -> String {
    let mut decoder = Decoder::default();
    let mut text = String::new();
    for (i, mark) in sent.iter().enumerate() {
        let gap = gaps.get(i).map_or(Gap::Letter, |g| Gap::heard(*g));
        let symbols = [
            Some(if *mark == '-' {
                Symbol::Dah
            } else {
                Symbol::Dit
            }),
            (gap >= Gap::Letter).then_some(Symbol::LetterGap),
            (gap == Gap::Word).then_some(Symbol::WordGap),
        ];
        for symbol in symbols.into_iter().flatten() {
            if let Some(decoded) = decoder.push(symbol) {
                decoded.apply(&mut text);
            }
        }
    }
    text
}

fn timing_score(marks: &[f64], gaps: &[f64], meant: &[Gap]) -> u32 {
    let mark_errors = marks.iter().map(|m| {
        let ideal = if *m > 2.0 { 3.0 } else { 1.0 };
        (m / ideal - 1.0).abs()
    });
    let gap_errors = gaps.iter().zip(meant).map(|(units, meant)| {
        let error = units / meant.ideal() - 1.0;
        // Extra space between letters and words is only slow, not wrong.
        let error = if *meant != Gap::Inner && error > 0.0 {
            error / 2.0
        } else {
            error.abs()
        };
        match Gap::heard(*units).cmp(meant) {
            std::cmp::Ordering::Less => 1.0,
            std::cmp::Ordering::Greater => error.max(0.5),
            std::cmp::Ordering::Equal => error,
        }
    });
    let errors: Vec<f64> = mark_errors.chain(gap_errors).map(|e| e.min(1.0)).collect();
    mean(&errors).map_or(0, |e| (100.0 * (1.0 - e)).round() as u32)
}

fn tips(report: &SendReport, unevenness: f64) -> Vec<String> {
    let mut tips: Vec<(f64, String)> = Vec::new();
    let mut tip = |weight: f64, text: String| tips.push((weight, text));
    if let (Some(dit), Some(dah)) = (report.dit, report.dah) {
        let ratio = dah / dit;
        if ratio < 2.5 {
            tip(
                3.0 - ratio,
                format!(
                    "Your dahs are only {ratio:.1} times as long as your dits. Hold them longer, aiming for 3."
                ),
            );
        } else if ratio > 3.6 {
            tip(
                ratio - 3.0,
                format!("Your dahs are {ratio:.1} times as long as your dits. Aim for 3."),
            );
        }
    }
    if let Some(gap) = report.inner_gap {
        if gap > 1.6 {
            tip(
                gap - 1.0,
                format!(
                    "The gaps inside letters are {gap:.1} dits long and should be 1. Keep each letter tight, or it may break apart."
                ),
            );
        } else if gap < 0.6 {
            tip(
                1.0 - gap,
                format!(
                    "The gaps inside letters are only {gap:.1} dits long and should be 1. Finish each press cleanly before the next."
                ),
            );
        }
    }
    if let Some(gap) = report.letter_gap {
        if gap < 2.5 {
            tip(
                3.0 - gap,
                format!(
                    "Letters are running together, with {gap:.1} dits between them instead of 3. Pause a little longer."
                ),
            );
        } else if gap > 4.2 {
            tip(
                (gap - 3.0) / 2.0,
                format!(
                    "Letters are {gap:.1} dits apart instead of 3. That's fine while learning."
                ),
            );
        }
    }
    if let Some(gap) = report.word_gap
        && gap < 6.0
    {
        tip(
            (7.0 - gap) / 2.0,
            format!("Words are only {gap:.1} dits apart and should be 7. Leave a clear pause."),
        );
    }
    if unevenness > 0.25 {
        tip(
            unevenness * 2.0,
            "Your dits or dahs vary in length. Slowing down a little helps keep a steady rhythm."
                .into(),
        );
    }
    tips.sort_by(|a, b| b.0.total_cmp(&a.0));
    tips.into_iter().map(|(_, text)| text).collect()
}

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

/// Standard deviation relative to the average, or 0 if there are too few.
fn spread(values: &[f64]) -> f64 {
    let Some(average) = mean(values).filter(|_| values.len() >= 3) else {
        return 0.0;
    };
    let squares: Vec<f64> = values.iter().map(|v| (v - average).powi(2)).collect();
    mean(&squares).map_or(0.0, f64::sqrt) / average.max(f64::MIN_POSITIVE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morse::pattern;

    /// Keys `text`, with lengths given in milliseconds.
    fn key(text: &str, dit: u64, dah: u64, gap: u64, letter: u64, word: u64) -> Vec<Press> {
        let (mut now, mut presses) = (1000, Vec::new());
        for (w, spelled) in text.split(' ').enumerate() {
            now += if w > 0 { word - letter } else { 0 };
            for c in spelled.chars() {
                for mark in pattern(c).unwrap().chars() {
                    let up = now + if mark == '.' { dit } else { dah };
                    presses.push(Press { down: now, up });
                    now = up + gap;
                }
                now += letter - gap;
            }
        }
        presses
    }

    #[test]
    fn perfect_keying_scores_100() {
        let report = analyze(&key("PARIS KM", 100, 300, 100, 300, 700), 100, "PARIS KM");
        assert_eq!(report.text, "PARIS KM");
        assert_eq!((report.timing, report.copied), (100, 100));
        assert!((report.wpm - 12.0).abs() < 0.1);
        assert_eq!(report.tips, Vec::<String>::new());
    }

    #[test]
    fn speed_comes_from_the_keying_and_not_the_setting() {
        let report = analyze(&key("PARIS", 60, 180, 60, 180, 420), 100, "PARIS");
        assert_eq!(report.text, "PARIS");
        assert!((report.wpm - 20.0).abs() < 0.1);
    }

    #[test]
    fn short_dahs_are_pointed_out() {
        let report = analyze(&key("PARIS KM", 100, 210, 100, 300, 700), 100, "PARIS KM");
        assert!(report.timing < 95);
        assert!(report.dah.unwrap() / report.dit.unwrap() < 2.5);
        assert!(report.tips[0].contains("dahs"), "{:?}", report.tips);
    }

    #[test]
    fn letters_run_together_are_misread() {
        let report = analyze(&key("KM KM", 100, 300, 100, 150, 700), 100, "KM KM");
        assert!(report.copied < 100);
        assert!(
            report.tips.iter().any(|t| t.contains("running together")),
            "{:?}",
            report.tips
        );
    }

    #[test]
    fn a_text_of_only_dahs_or_dits_is_understood() {
        assert_eq!(
            analyze(&key("MOM", 100, 300, 100, 300, 700), 100, "MOM").text,
            "MOM"
        );
        assert_eq!(
            analyze(&key("HIS", 100, 300, 100, 300, 700), 100, "HIS").text,
            "HIS"
        );
    }

    #[test]
    fn nothing_keyed_is_fine() {
        let report = analyze(&[], 100, "KM");
        assert_eq!(
            (report.text.as_str(), report.timing, report.copied),
            ("", 0, 0)
        );
    }

    #[test]
    fn instant_presses_do_not_break_the_math() {
        let report = analyze(
            &[Press { down: 5, up: 5 }, Press { down: 5, up: 5 }],
            100,
            "KM",
        );
        assert!(report.wpm.is_finite());
    }
}
