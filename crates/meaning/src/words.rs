//! The letters of a text: what counts as a word, and which words begin like typed ones.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Words that say nothing about what is looked for.
const EMPTY: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "do", "does", "for", "from", "how", "i", "in", "is", "it", "its", "me", "my", "not",
    "of", "on", "or", "out", "so", "that", "the", "this", "to", "up", "what", "when", "which", "with", "you", "your",
];
/// Endings that are cut off, so that "wrapping" and "wraps" meet. The longer ones come first.
const ENDINGS: &[&str] = &["ings", "ing", "ies", "ed", "es", "ly", "er", "s"];

/// Small letters without accents.
pub(crate) fn plain(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

/// The words of a text, without their endings.
pub(crate) fn stems(text: &str) -> Vec<String> {
    plain(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| stem(w).to_owned()).collect()
}

/// What was typed, without the words that say nothing, unless there are no others.
pub(crate) fn telling(typed: &str) -> Vec<String> {
    let all = plain(typed);
    let words = || all.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let telling: Vec<String> = words().filter(|w| !EMPTY.contains(w)).map(|w| stem(w).to_owned()).collect();
    if telling.is_empty() { words().map(str::to_owned).collect() } else { telling }
}

fn stem(word: &str) -> &str {
    ENDINGS.iter().filter_map(|end| word.strip_suffix(end)).find(|rest| rest.len() > 3).unwrap_or(word)
}

/// How well a word of a text fits a typed one, which may be only begun: 1 for the same word.
pub(crate) fn likeness(typed: &str, word: &str) -> f32 {
    if typed == word {
        1.0
    } else if typed.len() >= 2 && word.starts_with(typed) {
        0.55 + 0.4 * typed.len() as f32 / word.len() as f32
    } else if word.len() >= 5 && typed.starts_with(word) {
        0.6
    } else {
        0.0
    }
}

/// Where the words stand in `text` that begin like a typed one, to be marked for the reader.
pub fn marks(text: &str, typed: &str) -> Vec<Range<usize>> {
    let typed = telling(typed);
    let mut found = Vec::new();
    let mut from = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), from) {
            (true, None) => from = Some(i),
            (false, Some(start)) => {
                from = None;
                let word = text.get(start..i).map(plain).unwrap_or_default();
                if typed.iter().any(|t| likeness(t, stem(&word)) > 0.0) {
                    found.push(start..i);
                }
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_meet_without_their_endings() {
        assert_eq!(stems("Wrapping the Lines, wrapped!"), ["wrapp", "the", "line", "wrapp"]);
        assert_eq!(stems("ties es s"), ["ties", "es", "s"], "short words stay");
        assert_eq!(telling("how do I wrap it"), ["wrap"]);
        assert_eq!(telling("to be or not"), ["to", "be", "or", "not"], "nothing else was typed");
    }

    #[test]
    fn begun_words_fit_less_than_whole_ones() {
        assert_eq!(likeness("font", "font"), 1.0);
        assert!(likeness("fon", "font") > likeness("fo", "font"));
        let longer = likeness("settingspage", "settings");
        assert!(0.0 < longer && longer < 1.0, "more was typed than the word");
        assert_eq!(likeness("fontsize", "font"), 0.0, "a short word at the start says too little");
        assert_eq!(likeness("f", "font"), 0.0);
        assert_eq!(likeness("save", "font"), 0.0);
    }

    #[test]
    fn marks_stand_on_whole_words() {
        let text = "Fonts of the t\u{e9}xt";
        let marked: Vec<&str> = marks(text, "font tex").into_iter().map(|r| &text[r]).collect();
        assert_eq!(marked, ["Fonts", "t\u{e9}xt"]);
        assert!(marks("", "font").is_empty() && marks(text, "").is_empty());
    }
}
