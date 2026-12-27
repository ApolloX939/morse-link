//! Words to practice with.

use rand::Rng;
use rand::seq::{IndexedRandom, IteratorRandom};

/// Sending fewer different words than this would teach the words instead.
const MIN_WORDS: usize = 5;

pub fn common() -> impl Iterator<Item = &'static str> {
    include_str!("words/common.txt").split_whitespace()
}

/// Abbreviations and codes used in amateur radio.
pub fn ham() -> impl Iterator<Item = &'static str> {
    include_str!("words/ham.txt").split_whitespace()
}

/// Picks a word that can be spelled with `known`, or `None` if few can be.
pub fn pick(known: &str, weight: impl Fn(char) -> f64, rng: &mut impl Rng) -> Option<String> {
    let fits = |word: &&str| word.chars().all(|c| known.contains(c));
    let common: Vec<_> = common().filter(fits).collect();
    let ham: Vec<_> = ham().filter(fits).collect();
    let enough = common.len() + ham.len() >= MIN_WORDS;

    let roll = rng.random_range(0..100);
    if roll < 15
        && let Some(callsign) = callsign(known, rng)
    {
        return Some(callsign);
    }
    let list = if (roll < 40 && !ham.is_empty()) || common.is_empty() {
        ham
    } else {
        common
    };
    let average = |word: &&str| word.chars().map(&weight).sum::<f64>() / word.len() as f64;
    let word = list.choose_weighted(rng, average).ok()?;
    enough.then(|| (*word).to_owned())
}

/// Makes up a callsign in the style of the United States.
fn callsign(known: &str, rng: &mut impl Rng) -> Option<String> {
    let letters = || known.chars().filter(char::is_ascii_alphabetic);
    let mut callsign = String::new();
    callsign.push(letters().filter(|c| "AKNW".contains(*c)).choose(rng)?);
    // Those starting with A always have a second letter, from A to L.
    if callsign == "A" {
        callsign.push(letters().filter(|c| ('A'..='L').contains(c)).choose(rng)?);
    } else if rng.random_bool(0.5) {
        callsign.push(letters().choose(rng)?);
    }
    callsign.push(known.chars().filter(char::is_ascii_digit).choose(rng)?);
    for _ in 0..rng.random_range(1..=3) {
        callsign.push(letters().choose(rng)?);
    }
    Some(callsign)
}
