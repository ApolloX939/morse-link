//! Compares what was sent with what was typed.

use super::{KOCH, PASS};

/// One character sent, typed, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// `None` if the character was typed but not sent.
    pub sent: Option<char>,
    /// `None` if the character was missed.
    pub typed: Option<char>,
    /// Which word this belongs to, counting from 0.
    pub word: u32,
}

impl Mark {
    pub fn is_correct(&self) -> bool {
        self.sent == self.typed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grade {
    pub marks: Vec<Mark>,
    pub sent: u32,
    pub correct: u32,
    pub extra: u32,
    pub words: u32,
    pub perfect_words: u32,
}

impl Grade {
    /// The share of sent characters that were typed correctly.
    pub fn accuracy(&self) -> f64 {
        f64::from(self.correct) / f64::from(self.sent.max(1))
    }

    /// Whether this is good enough to learn the next character.
    pub fn passed(&self) -> bool {
        self.accuracy() >= PASS
    }
}

/// Lines up two texts, so that one mistake doesn't spoil everything after it.
/// Spaces count only for telling the sent words apart.
pub fn grade(sent: &str, typed: &str) -> Grade {
    let sent: Vec<(char, u32)> = (0..)
        .zip(sent.split_whitespace())
        .flat_map(|(i, word)| word.chars().map(move |c| (c, i)))
        .collect();
    let typed: Vec<char> = typed
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| KOCH.contains(*c))
        .collect();

    let sent_characters: Vec<char> = sent.iter().map(|(c, _)| *c).collect();
    let mut word = 0;
    let marks: Vec<Mark> = align(&sent_characters, &typed)
        .into_iter()
        .map(|(s, t)| {
            word = s.map_or(word, |s| sent[s].1);
            let (sent, typed) = (s.map(|s| sent[s].0), t.map(|t| typed[t]));
            Mark { sent, typed, word }
        })
        .collect();

    let words = sent.last().map_or(0, |(_, i)| i + 1);
    let is_perfect = |i: &u32| marks.iter().filter(|m| m.word == *i).all(Mark::is_correct);
    let count = |test: fn(&Mark) -> bool| marks.iter().filter(|m| test(m)).count() as u32;
    Grade {
        sent: sent.len() as u32,
        correct: count(Mark::is_correct),
        extra: count(|m| m.sent.is_none()),
        words,
        perfect_words: (0..words).filter(is_perfect).count() as u32,
        marks,
    }
}

/// Pairs up positions using the fewest edits. An unpaired position was
/// dropped, if in `a`, or added, if in `b`.
pub(super) fn align(a: &[char], b: &[char]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut cost = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            cost[i][j] = match (i, j) {
                (0, n) | (n, 0) => n,
                _ => (cost[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]))
                    .min(cost[i - 1][j] + 1)
                    .min(cost[i][j - 1] + 1),
            };
        }
    }

    let (mut i, mut j) = (a.len(), b.len());
    let mut pairs = Vec::new();
    while i > 0 || j > 0 {
        let both = i > 0 && j > 0;
        if both && cost[i][j] == cost[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]) {
            (i, j) = (i - 1, j - 1);
            pairs.push((Some(i), Some(j)));
        } else if i > 0 && cost[i][j] == cost[i - 1][j] + 1 {
            i -= 1;
            pairs.push((Some(i), None));
        } else {
            j -= 1;
            pairs.push((None, Some(j)));
        }
    }
    pairs.reverse();
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(sent: &str, typed: &str) -> Vec<(Option<char>, Option<char>)> {
        grade(sent, typed)
            .marks
            .iter()
            .map(|m| (m.sent, m.typed))
            .collect()
    }

    #[test]
    fn a_dropped_character_does_not_spoil_the_rest() {
        let result = grade("KMRSU", "KRSU");
        assert_eq!((result.sent, result.correct, result.extra), (5, 4, 0));
        assert_eq!(
            pairs("KMR", "KR"),
            [
                (Some('K'), Some('K')),
                (Some('M'), None),
                (Some('R'), Some('R')),
            ]
        );
    }

    #[test]
    fn wrong_and_extra_characters_are_told_apart() {
        assert_eq!(
            pairs("KM", "KRM"),
            [
                (Some('K'), Some('K')),
                (None, Some('R')),
                (Some('M'), Some('M')),
            ]
        );
        assert_eq!(pairs("K", "M"), [(Some('K'), Some('M'))]);
    }

    #[test]
    fn typing_is_forgiving_about_case_and_spaces() {
        let result = grade("KM RS", " k mrs\n");
        assert_eq!(result.correct, 4);
        assert_eq!(result.accuracy(), 1.0);
    }

    #[test]
    fn counts_perfect_words() {
        let result = grade("KM RS UE", "KM RT UE");
        assert_eq!((result.words, result.perfect_words), (3, 2));
        let words: Vec<_> = result.marks.iter().map(|m| m.word).collect();
        assert_eq!(words, [0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn nothing_sent_or_typed_is_fine() {
        assert_eq!(grade("", "").accuracy(), 0.0);
        assert_eq!(grade("KM", "").correct, 0);
        assert_eq!(grade("", "KM").extra, 2);
    }
}
