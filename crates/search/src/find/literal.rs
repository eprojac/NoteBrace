//! A plain text longer than the engine should look for by itself.

use super::budget::{Budget, Stop};
use super::machine::{following, holds};
use super::node::Look;
use crate::fold::fold;

/// A text to look for and how far to fall back when it stops matching, so that no character of the
/// searched text is looked at twice (Knuth, Morris and Pratt).
pub(super) struct Table {
    chars: Box<[char]>,
    /// For each place: the length of the longest start of the text that also ends there.
    back: Box<[usize]>,
    fold: bool,
}

/// How [`Table::find`] ended.
pub(super) enum Outcome {
    Found(std::ops::Range<usize>),
    /// No match starts before this place.
    Lost(usize),
    End,
}

impl Table {
    pub(super) fn new(text: &str, ignore_case: bool) -> Table {
        let chars: Box<[char]> = text.chars().map(|c| if ignore_case { fold(c) } else { c }).collect();
        let mut back = Vec::with_capacity(chars.len());
        let mut length = 0;
        for (i, c) in chars.iter().enumerate() {
            if i > 0 {
                while length > 0 && chars.get(length) != Some(c) {
                    length = length.checked_sub(1).and_then(|i| back.get(i)).copied().unwrap_or(0);
                }
                length += usize::from(chars.get(length) == Some(c));
            }
            back.push(length);
        }
        Table { chars, back: back.into(), fold: ignore_case }
    }

    /// Look for the text from `from` on. Ends early where no start of it is left, which is the moment
    /// to let a faster search find the next one.
    pub(super) fn find(&self, text: &str, from: usize, end: usize, whole_word: bool, budget: &mut Budget<'_>) -> Result<Outcome, Stop> {
        let bytes = text.as_bytes();
        // The last `matched` characters before `at` are the start of the text; they begin at `start`.
        let (mut start, mut at, mut matched) = (from, from, 0);
        let mut unreported = 0;
        for c in text.get(from..end).unwrap_or_default().chars() {
            unreported += 1;
            if unreported == 1 << 12 {
                budget.read(unreported * 16, 0)?;
                unreported = 0;
            }
            let wanted = if self.fold { fold(c) } else { c };
            while matched > 0 && self.chars.get(matched) != Some(&wanted) {
                matched = self.fall_back(matched, &mut start, bytes);
            }
            let fits = self.chars.get(matched) == Some(&wanted);
            at += c.len_utf8();
            if !fits {
                return Ok(Outcome::Lost(at));
            }
            matched += 1;
            if matched == self.chars.len() {
                if !whole_word || holds(Look::Uncut, text, at) && holds(Look::Uncut, text, start) {
                    return Ok(Outcome::Found(start..at));
                }
                matched = self.fall_back(matched, &mut start, bytes);
            }
        }
        Ok(Outcome::End)
    }

    /// The next shorter start of the text that ends at the same place.
    fn fall_back(&self, matched: usize, start: &mut usize, bytes: &[u8]) -> usize {
        let shorter = matched.checked_sub(1).and_then(|i| self.back.get(i)).copied().unwrap_or(0);
        (shorter..matched).for_each(|_| *start = following(bytes, *start));
        shorter
    }
}
