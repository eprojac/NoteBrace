//! The search itself: entries with their directions and words, and how near each is to what is
//! typed.

use std::collections::HashMap;
use std::collections::HashSet;

use crate::model::{cosine, direction};
use crate::words::{likeness, stems, telling};

/// Something that can be found.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub title: String,
    /// A sentence about it.
    pub detail: String,
    /// What it stands under, such as the title of a page.
    pub place: String,
    /// What else people call it. These are never shown.
    pub words: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// Very likely what is looked for.
    Near,
    /// Has something to do with it.
    Far,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    /// Its place in the list the index was made from.
    pub entry: usize,
    /// How well it fits, from 0 to 1.
    pub closeness: f32,
    pub fit: Fit,
    /// The one of [`Entry::words`] it was found by, when neither the title nor the sentence says why.
    pub word: Option<usize>,
}

/// What the words in each part of an entry count.
const TITLE: f32 = 1.0;
const WORDS: f32 = 0.9;
const DETAIL: f32 = 0.6;
const PLACE: f32 = 0.35;

/// Typed words that are found count this much beside the meaning, which counts 1.
const LETTERS: f32 = 0.7;
/// A hit is near from this score on, and when it has this share of the best one.
const NEAR: (f32, f32) = (0.45, 0.55);
/// Below this it has nothing to do with what was typed.
const FAR: (f32, f32) = (0.3, 0.35);

struct Known {
    /// Directions of the title, the sentence, both together and every other name.
    parts: Vec<Vec<f32>>,
    /// The letters of the same.
    texts: Vec<Vec<(String, f32)>>,
    /// The direction of the title and the other names together.
    whole: Vec<f32>,
    words: Vec<(String, f32)>,
}

pub struct Index {
    entries: Vec<Known>,
    /// How many entries have a word. Rare words say more.
    spread: HashMap<String, usize>,
}

impl Known {
    fn new(entry: &Entry) -> Self {
        let together = format!("{}. {}", entry.title, entry.detail);
        let parts = [&entry.title, &entry.detail, &together].into_iter().chain(&entry.words).map(|t| direction(t)).collect();
        let places = [(&entry.title, TITLE), (&entry.detail, DETAIL), (&entry.place, PLACE)];
        let words = places.into_iter().chain(entry.words.iter().map(|w| (w, WORDS)));
        let plain = |text: &String| stems(text).into_iter().map(|w| (w, 1.0)).collect();
        Self {
            parts,
            texts: [&entry.title, &entry.detail, &together].into_iter().chain(&entry.words).map(plain).collect(),
            whole: direction(&format!("{} {}", entry.title, entry.words.join(", "))),
            words: words.flat_map(|(text, counts)| stems(text).into_iter().map(move |w| (w, counts))).collect(),
        }
    }

    /// Half the part that fits best, half everything together.
    fn meaning(&self, typed: &[f32]) -> f32 {
        let best = self.parts.iter().map(|p| cosine(p, typed)).fold(0.0, f32::max);
        (best + cosine(&self.whole, typed).max(0.0)) / 2.0
    }

    /// The share of the typed words that are here, rare ones counting more.
    fn letters(&self, typed: &[(String, f32)]) -> f32 {
        share(&self.words, typed)
    }

    /// The other name that fits best, if it fits better than what can be read.
    fn reason(&self, meaning: &[f32], typed: &[(String, f32)]) -> Option<usize> {
        let fits = self.parts.iter().zip(&self.texts).map(|(part, text)| cosine(part, meaning) + LETTERS * share(text, typed));
        let best = fits.enumerate().reduce(|best, next| if next.1 > best.1 { next } else { best })?;
        best.0.checked_sub(3)
    }
}

/// The share of the typed words that a text has, by what each of its words counts.
fn share(text: &[(String, f32)], typed: &[(String, f32)]) -> f32 {
    let total: f32 = typed.iter().map(|(_, weight)| weight).sum();
    let best = |word: &str| text.iter().map(|(w, counts)| likeness(word, w) * counts).fold(0.0, f32::max);
    let found: f32 = typed.iter().map(|(word, weight)| best(word) * weight).sum();
    if total > 0.0 { found / total } else { 0.0 }
}

impl Index {
    pub fn new(entries: &[Entry]) -> Self {
        let entries: Vec<Known> = entries.iter().map(Known::new).collect();
        let mut spread = HashMap::new();
        for entry in &entries {
            for word in entry.words.iter().map(|(w, _)| w).collect::<HashSet<_>>() {
                *spread.entry(word.clone()).or_insert(0) += 1;
            }
        }
        Self { entries, spread }
    }

    /// What fits the typed text, best first.
    pub fn search(&self, typed: &str) -> Vec<Hit> {
        let meaning = direction(typed);
        let all = self.entries.len() as f32;
        let rarity = |word: &String| (1.0 + all / (1.0 + self.spread.get(word).copied().unwrap_or(0) as f32)).ln();
        let words: Vec<(String, f32)> = telling(typed).into_iter().map(|w| (w.clone(), rarity(&w))).collect();
        let score = |entry: &Known| entry.meaning(&meaning) + LETTERS * entry.letters(&words);
        let mut scores: Vec<(usize, f32)> = self.entries.iter().map(score).enumerate().collect();
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        let best = scores.first().map_or(0.0, |(_, score)| *score);
        let passes = |score: f32, (least, share): (f32, f32)| score >= least.max(best * share);
        let hits = scores.into_iter().take_while(|(_, score)| passes(*score, FAR));
        hits.map(|(entry, score)| Hit {
            entry,
            closeness: (score / (1.0 + LETTERS)).clamp(0.0, 1.0),
            fit: if passes(score, NEAR) { Fit::Near } else { Fit::Far },
            word: self.entries.get(entry).and_then(|e| e.reason(&meaning, &words)),
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> Index {
        let entry = |title: &str, detail: &str, words: &str| Entry {
            title: title.into(),
            detail: detail.into(),
            place: "Page".into(),
            words: words.split(", ").map(str::to_owned).collect(),
        };
        Index::new(&[
            entry("Text size", "How large the letters are.", "font size, bigger text"),
            entry("Check spelling", "Underlines words that are not in the dictionary.", "typos"),
            entry("Colour mode", "Light or dark.", "theme, night, bright"),
        ])
    }

    fn first(typed: &str) -> Option<usize> {
        index().search(typed).first().map(|hit| hit.entry)
    }

    #[test]
    fn finds_by_words_by_beginnings_and_by_meaning() {
        assert_eq!(first("font"), Some(0));
        assert_eq!(first("spel"), Some(1));
        assert_eq!(first("my eyes hurt at night"), Some(2));
        assert_eq!(first("I cannot read such tiny letters"), Some(0));
    }

    #[test]
    fn a_hit_says_which_other_name_it_was_found_by() {
        let word = |typed: &str| index().search(typed).first().and_then(|hit| hit.word);
        assert_eq!(word("typos"), Some(0));
        assert_eq!(word("bright"), Some(2));
        assert_eq!(word("spelling"), None, "the title says it");
        assert_eq!(word("dictionary"), None, "the sentence says it");
    }

    #[test]
    fn hits_come_best_first_and_nonsense_finds_nothing() {
        let hits = index().search("bigger letters");
        assert!(hits.is_sorted_by(|a, b| a.closeness >= b.closeness));
        assert_eq!(hits[0].fit, Fit::Near);
        assert!(hits.iter().all(|h| h.closeness > 0.0 && h.closeness <= 1.0));
        for nothing in ["", "  ", "banana bread recipe", "\u{1f34b}\u{1f34b}", &"x".repeat(100_000)] {
            assert_eq!(index().search(nothing), [], "{:?}", nothing.chars().take(20).collect::<String>());
        }
        assert_eq!(Index::new(&[]).search("font"), []);
    }
}
