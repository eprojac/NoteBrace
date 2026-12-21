use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::selection::Sel;

/// Replace `range` with `text`. An empty range inserts, an empty text deletes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self { range: at..at, text: text.into() }
    }

    pub fn delete(range: Range<usize>) -> Self {
        Self { range, text: String::new() }
    }

    pub fn replace(range: Range<usize>, text: impl Into<String>) -> Self {
        Self { range, text: text.into() }
    }
}

/// Which side of text inserted exactly at an offset that offset ends up on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bias {
    Before,
    After,
}

/// Sorts edits, drops the ones that do nothing and joins the ones that overlap, so the result can
/// be applied. Overlapping deletions merge, and an insertion inside a deletion is kept after what
/// the first edit inserts. Of two replacements that overlap only the first counts: a command that
/// makes one for each caret makes the same one twice for two carets in a word.
pub fn normalise(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.retain(|e| !(e.range.is_empty() && e.text.is_empty()));
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    let mut out: Vec<Edit> = Vec::with_capacity(edits.len());
    for edit in edits {
        match out.last_mut() {
            Some(last) if edit.range.start < last.range.end && !last.text.is_empty() && !edit.range.is_empty() && !edit.text.is_empty() => {}
            Some(last) if edit.range.start < last.range.end => {
                last.range.end = last.range.end.max(edit.range.end);
                last.text.push_str(&edit.text);
            }
            _ => out.push(edit),
        }
    }
    out
}

/// Where `offset` ends up after `edits` (ascending, not overlapping). An offset inside deleted
/// text goes to the edit's start or end, by `bias`.
pub fn map_offset(edits: &[Edit], offset: usize, bias: Bias) -> usize {
    map_from(edits, 0, 0, offset, bias)
}

fn map_from(edits: &[Edit], mut added: usize, mut removed: usize, offset: usize, bias: Bias) -> usize {
    for edit in edits {
        if edit.range.start > offset {
            break;
        }
        let start = edit.range.start + added - removed;
        let touches_start = edit.range.start == offset;
        if touches_start && !edit.range.is_empty() {
            // The edit takes the text after the offset away: the offset stays in front of it.
            return start;
        }
        if touches_start {
            // A pure insertion at the offset.
            if bias == Bias::Before {
                return start;
            }
        } else if offset < edit.range.end {
            return if bias == Bias::Before { start } else { start + edit.text.len() };
        }
        added += edit.text.len();
        removed += edit.range.len();
    }
    offset + added - removed
}

/// [`map_offset`] for many offsets. Going up through them takes one walk over the edits.
pub struct OffsetMap<'a> {
    edits: &'a [Edit],
    next: usize,
    added: usize,
    removed: usize,
    last: usize,
}

impl<'a> OffsetMap<'a> {
    pub fn new(edits: &'a [Edit]) -> Self {
        Self { edits, next: 0, added: 0, removed: 0, last: 0 }
    }

    pub fn map(&mut self, offset: usize, bias: Bias) -> usize {
        if offset < self.last {
            *self = Self::new(self.edits);
        }
        self.last = offset;
        while let Some(edit) = self.edits.get(self.next)
            && edit.range.end < offset
        {
            self.added += edit.text.len();
            self.removed += edit.range.len();
            self.next += 1;
        }
        map_from(&self.edits[self.next..], self.added, self.removed, offset, bias)
    }

    pub fn range(&mut self, range: &Range<usize>, start: Bias, end: Bias) -> Range<usize> {
        self.map(range.start, start)..self.map(range.end, end)
    }

    /// A caret goes after text inserted at it; a selection does not grow over text inserted at its
    /// edges.
    pub fn sel(&mut self, s: &Sel) -> Sel {
        if s.is_empty() {
            return Sel::caret(self.map(s.head, Bias::After));
        }
        let (a, b) = (self.map(s.start(), Bias::After), self.map(s.end(), Bias::Before));
        s.with_range(a.min(b)..b.max(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offset_moves_with_the_text_around_it() {
        let edits = [Edit::insert(2, "xx"), Edit::delete(5..8), Edit::replace(10..11, "long")];
        assert_eq!(map_offset(&edits, 1, Bias::After), 1);
        assert_eq!(map_offset(&edits, 2, Bias::Before), 2);
        assert_eq!(map_offset(&edits, 2, Bias::After), 4);
        assert_eq!(map_offset(&edits, 6, Bias::Before), 7);
        assert_eq!(map_offset(&edits, 8, Bias::After), 7);
        assert_eq!(map_offset(&edits, 10, Bias::After), 9);
        assert_eq!(map_offset(&edits, 11, Bias::After), 13);
        assert_eq!(map_offset(&edits, 12, Bias::After), 14);
    }

    #[test]
    fn a_marked_range_grows_at_the_ends_that_go_with_new_text() {
        let edits = [Edit::insert(2, "ab"), Edit::insert(5, "cd")];
        let range = |start, end| OffsetMap::new(&edits).range(&(2..5), start, end);
        assert_eq!(range(Bias::After, Bias::Before), 4..7, "only what it was");
        assert_eq!(range(Bias::Before, Bias::After), 2..9, "with everything put at its ends");
    }

    #[test]
    fn overlapping_deletions_become_one() {
        let edits = normalise(vec![Edit::delete(4..9), Edit::delete(0..5), Edit::insert(3, ""), Edit::delete(9..10)]);
        assert_eq!(edits, [Edit::delete(0..9), Edit::delete(9..10)]);
    }

    #[test]
    fn the_same_replacement_twice_is_made_once() {
        let edits = normalise(vec![
            Edit::replace(0..5, "HELLO"),
            Edit::replace(0..5, "HELLO"),
            Edit::replace(4..6, "x"),
            Edit::insert(6, "!"),
            Edit::insert(6, "!"),
        ]);
        assert_eq!(edits, [Edit::replace(0..5, "HELLO"), Edit::insert(6, "!"), Edit::insert(6, "!")]);
    }

    #[test]
    fn many_offsets_move_like_one() {
        let edits: Vec<Edit> = (0..40).map(|i| Edit::replace(i * 7..i * 7 + i % 5, "x".repeat(i % 4))).collect();
        let mut map = OffsetMap::new(&edits);
        for offset in (0..300).chain([5, 120, 119, 40, 299]) {
            for bias in [Bias::Before, Bias::After] {
                assert_eq!(map.map(offset, bias), map_offset(&edits, offset, bias), "{offset}");
            }
        }
    }
}
