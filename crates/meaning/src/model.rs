//! The table of word vectors, and the direction of a text in it.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::words::plain;

/// Made by `data/make.py`, which describes both files.
const TABLE: &[u8] = include_bytes!("../data/words.bin");
const NAMES: &str = include_str!("../data/words.txt");
/// The longest word that is looked up in pieces. The table has none of this length.
const LONGEST: usize = 64;

struct Model {
    /// How many numbers make a direction.
    size: usize,
    rows: &'static [u8],
    /// The row of each piece of a word. Pieces that do not begin one start with `##`.
    names: HashMap<&'static str, usize>,
}

fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let (size, rows) = TABLE.split_first_chunk().map_or((0, TABLE), |(size, rows)| (u32::from_le_bytes(*size) as usize, rows));
        Model { size, rows, names: NAMES.lines().enumerate().map(|(row, name)| (name, row)).collect() }
    })
}

/// The direction of a text: the mean of its words, with length 1. All zeros when the table knows
/// none of them.
pub(crate) fn direction(text: &str) -> Vec<f32> {
    let model = model();
    let mut sum = vec![0.0f32; model.size];
    for row in pieces(&plain(text), &model.names) {
        for (s, n) in sum.iter_mut().zip(model.rows.iter().skip(row * model.size)) {
            *s += f32::from(n.cast_signed());
        }
    }
    let length = sum.iter().map(|n| n * n).sum::<f32>().sqrt();
    if length > 0.0 {
        sum.iter_mut().for_each(|n| *n /= length);
    }
    sum
}

/// The cosine of the angle between two directions: 1 for the same, 0 for nothing in common.
pub(crate) fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// The rows for a text in plain letters: each word whole, or else in the longest pieces there are.
fn pieces(text: &str, names: &HashMap<&'static str, usize>) -> Vec<usize> {
    let mut rows = Vec::new();
    for part in text.split_whitespace() {
        let mut rest = part;
        while let Some(first) = rest.chars().next() {
            let end = if first.is_alphanumeric() { rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len()) } else { first.len_utf8() };
            let (word, after) = rest.split_at(end);
            rows.extend(cut(word, names).unwrap_or_default());
            rest = after;
        }
    }
    rows
}

/// One word as rows of the table, or nothing when a part of it is not there.
fn cut(word: &str, names: &HashMap<&'static str, usize>) -> Option<Vec<usize>> {
    if word.len() > LONGEST {
        return None;
    }
    let (mut rows, mut from, mut name) = (Vec::new(), 0, String::new());
    while from < word.len() {
        let ends = word.char_indices().map(|(i, c)| i + c.len_utf8()).rev().take_while(|end| *end > from);
        let found = ends.filter_map(|end| {
            name.clear();
            name.push_str(if from > 0 { "##" } else { "" });
            name.push_str(word.get(from..end)?);
            Some((end, *names.get(name.as_str())?))
        });
        let (end, row) = { found }.next()?;
        rows.push(row);
        from = end;
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_whole() {
        let model = model();
        assert_eq!(model.size, 64);
        assert_eq!(model.rows.len(), model.size * NAMES.lines().count());
        assert_eq!(model.names["font"], NAMES.lines().position(|n| n == "font").unwrap());
    }

    #[test]
    fn unknown_words_go_in_pieces() {
        let names = HashMap::from([("un", 0), ("##wrap", 1), ("##w", 2), ("wrap", 3), ("!", 4)]);
        assert_eq!(pieces("unwrap wrap!", &names), [0, 1, 3, 4]);
        assert_eq!(pieces("unwxyz wrap", &names), [3], "a word with a part that is missing counts for nothing");
        assert_eq!(pieces(&"un".repeat(500), &names), [0usize; 0]);
    }

    #[test]
    fn directions_have_length_one_and_close_meanings_are_close() {
        let near = |a: &str, b: &str| cosine(&direction(a), &direction(b));
        assert!((near("a dark theme", "a dark theme") - 1.0).abs() < 1e-5);
        assert!((near("caf\u{e9}", "cafe") - 1.0).abs() < 1e-5, "accents do not matter");
        assert!(near("cursor", "caret") > near("cursor", "banana"));
        assert!(near("bigger letters", "font size") > near("bigger letters", "save files"));
        for nothing in ["", "   ", "\u{0}"] {
            assert_eq!(near(nothing, "font"), 0.0, "{nothing:?}");
        }
    }
}
