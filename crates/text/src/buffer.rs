use std::borrow::Cow;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::columns::{byte_of_column, column_of, indent_columns, indent_len};
use crate::edit::Edit;

/// Bytes of a line that is never read in one piece while the user works: some files are one line of
/// hundreds of megabytes.
pub const LONG_LINE: usize = 1 << 20;
/// Enough of a line to see how it is indented.
const HEAD: usize = 4096;

/// A line and a byte column in it, both from zero.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

/// How far around an offset the grapheme search looks. Longer clusters are split.
const CLUSTER_WINDOW: usize = 256;

/// The text of one document. Cheap to clone: clones share the rope's nodes.
#[derive(Clone, Debug)]
pub struct Buffer {
    rope: Rope,
    rev: u64,
    whole: OnceLock<Arc<str>>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new("")
    }
}

impl Buffer {
    /// `text` must use `\n` line endings.
    pub fn new(text: &str) -> Self {
        Self { rope: Rope::from_str(text), rev: 0, whole: OnceLock::new() }
    }

    /// Goes up with every change.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn len(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// At least one: text that ends in a newline has an empty last line.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// The line `offset` is on. Past the end is the last line.
    pub fn line_of(&self, offset: usize) -> usize {
        self.rope.byte_to_line(offset.min(self.len()))
    }

    /// Where `line` starts. Past the last line is the end of the text.
    pub fn line_start(&self, line: usize) -> usize {
        if line >= self.line_count() { self.len() } else { self.rope.line_to_byte(line) }
    }

    /// Where `line`'s text ends, before its newline.
    pub fn line_end(&self, line: usize) -> usize {
        if line >= self.line_count() - 1 { self.len() } else { self.rope.line_to_byte(line + 1).saturating_sub(1) }
    }

    /// Where `line` ends, after its newline when it has one.
    pub fn line_end_full(&self, line: usize) -> usize {
        self.line_start(line.saturating_add(1))
    }

    pub fn line_len(&self, line: usize) -> usize {
        self.line_end(line).saturating_sub(self.line_start(line))
    }

    /// The text of `line` without its newline; empty past the end.
    pub fn line(&self, line: usize) -> Cow<'_, str> {
        self.slice_cow(self.line_start(line)..self.line_end(line))
    }

    /// The beginning of `line`, for what only looks at that.
    pub fn line_head(&self, line: usize) -> Cow<'_, str> {
        let start = self.line_start(line);
        self.slice_cow(start..self.line_end(line).min(start + HEAD))
    }

    /// Longer than anything should read for one key or one picture.
    pub fn is_long(&self, line: usize) -> bool {
        self.line_len(line) > LONG_LINE
    }

    /// The text of the line before `offset`. Of a very long one only the part next to it.
    pub fn before(&self, offset: usize) -> Cow<'_, str> {
        let start = self.line_start(self.line_of(offset));
        self.slice_cow(start.max(offset.saturating_sub(LONG_LINE))..offset)
    }

    /// The text of the line from `offset` on. Of a very long one only the part next to it.
    pub fn after(&self, offset: usize) -> Cow<'_, str> {
        self.slice_cow(offset..self.line_end(self.line_of(offset)).min(offset + LONG_LINE))
    }

    /// Bytes of spaces and tabs at the start of `line`.
    pub fn indent_len(&self, line: usize) -> usize {
        indent_len(&self.line_head(line))
    }

    /// Columns of indentation of `line`; nothing when it is blank.
    pub fn indent(&self, line: usize, tab: usize) -> Option<usize> {
        let head = self.line_head(line);
        let blank = head.trim().is_empty() && head.len() == self.line_len(line);
        (!blank).then(|| indent_columns(&head, tab))
    }

    /// Characters in `range`. Counting them does not read them.
    pub fn count_chars(&self, range: Range<usize>) -> usize {
        let at = |offset: usize| self.rope.byte_to_char(offset.min(self.len()));
        at(range.end).saturating_sub(at(range.start))
    }

    /// The display column of `offset` in its line. In a very long line every character counts as one.
    pub fn column(&self, offset: usize, tab: usize) -> usize {
        let start = self.line_start(self.line_of(offset));
        if offset - start > LONG_LINE { self.count_chars(start..offset) } else { column_of(&self.slice_cow(start..offset), usize::MAX, tab) }
    }

    /// The offset at display column `column` of `line`.
    pub fn at_column(&self, line: usize, column: usize, tab: usize) -> usize {
        let (start, end) = (self.line_start(line), self.line_end(line));
        if end - start > LONG_LINE {
            let char = self.rope.byte_to_char(start).saturating_add(column).min(self.rope.len_chars());
            return self.rope.char_to_byte(char).min(end);
        }
        start + byte_of_column(&self.line(line), column, tab)
    }

    /// The text in `range`, cut to character boundaries inside the text.
    pub fn slice(&self, range: Range<usize>) -> String {
        self.slice_cow(range).into_owned()
    }

    pub fn slice_cow(&self, range: Range<usize>) -> Cow<'_, str> {
        let (a, b) = (self.clamp(range.start), self.clamp(range.end));
        match (a < b).then(|| self.rope.get_byte_slice(a..b)).flatten() {
            Some(slice) => slice.into(),
            None => Cow::Borrowed(""),
        }
    }

    /// Copies the whole text. [`Self::text`] is for what asks for it again and again.
    pub fn to_text(&self) -> String {
        String::from(&self.rope)
    }

    /// The whole text. Kept until the next change, so asking again is free.
    pub fn text(&self) -> Arc<str> {
        self.whole.get_or_init(|| Arc::from(self.to_text())).clone()
    }

    /// `offset` moved back to the nearest character boundary inside the text.
    pub fn clamp(&self, offset: usize) -> usize {
        let offset = offset.min(self.len());
        self.rope.char_to_byte(self.rope.byte_to_char(offset))
    }

    pub fn char_at(&self, offset: usize) -> Option<char> {
        if offset >= self.len() {
            return None;
        }
        self.rope.get_char(self.rope.byte_to_char(offset))
    }

    pub fn char_before(&self, offset: usize) -> Option<char> {
        let at = self.rope.byte_to_char(offset.min(self.len()));
        at.checked_sub(1).and_then(|i| self.rope.get_char(i))
    }

    /// The offset of `point`; a column past the line's end is the line's end.
    pub fn offset(&self, point: Point) -> usize {
        if point.line >= self.line_count() {
            return self.len();
        }
        let start = self.line_start(point.line);
        self.clamp(start.saturating_add(point.column).min(self.line_end(point.line)))
    }

    /// The next place a caret can stand: a newline or a whole grapheme further.
    pub fn next_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        if offset >= self.len() {
            return self.len();
        }
        let end = self.line_end(self.line_of(offset));
        if offset >= end {
            return offset + 1;
        }
        let window = self.slice_cow(offset..end.min(offset + CLUSTER_WINDOW));
        offset + window.graphemes(true).next().map_or(1, str::len)
    }

    pub fn prev_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        if offset == 0 {
            return 0;
        }
        let start = self.line_start(self.line_of(offset));
        if offset == start {
            return offset - 1;
        }
        let window = self.slice_cow(start.max(offset.saturating_sub(CLUSTER_WINDOW))..offset);
        offset - window.graphemes(true).next_back().map_or(1, str::len)
    }

    /// `offset` moved back to a place a caret can stand: not inside a flag or between a letter and its
    /// accent.
    pub fn snap(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        let before = self.prev_grapheme(offset);
        if offset == 0 || self.next_grapheme(before) == offset { offset } else { before }
    }

    /// Makes every edit at once. `edits` are in ascending order, do not overlap, and all address
    /// the text as it was before the first one. Returns the edits that undo them.
    pub fn apply(&mut self, edits: &[Edit]) -> Vec<Edit> {
        if edits.is_empty() {
            return Vec::new();
        }
        let mut inverse = Vec::with_capacity(edits.len());
        let (mut added, mut removed) = (0usize, 0usize);
        for edit in edits {
            let start = edit.range.start + added - removed;
            inverse.push(Edit { range: start..start + edit.text.len(), text: self.slice(edit.range.clone()) });
            added += edit.text.len();
            removed += edit.range.len();
        }
        for edit in edits.iter().rev() {
            let (a, b) = (self.rope.byte_to_char(edit.range.start), self.rope.byte_to_char(edit.range.end));
            if a < b {
                self.rope.remove(a..b);
            }
            if !edit.text.is_empty() {
                self.rope.insert(a, &edit.text);
            }
        }
        self.rev += 1;
        self.whole = OnceLock::new();
        inverse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_exclude_their_newline_and_a_final_newline_opens_an_empty_line() {
        let b = Buffer::new("one\ntwo\n");
        assert_eq!(b.line_count(), 3);
        assert_eq!((b.line(0), b.line(1), b.line(2)), ("one".into(), "two".into(), "".into()));
        assert_eq!((b.line_start(1), b.line_end(1), b.line_end_full(1)), (4, 7, 8));
        assert_eq!(b.line(99), "");
        assert_eq!((Buffer::default().line_count(), Buffer::default().is_empty(), b.is_empty()), (1, true, false));
    }

    #[test]
    fn the_indentation_of_a_line_is_its_spaces_and_tabs() {
        let b = Buffer::new("a\n \t b \n\t\n");
        assert_eq!([0, 1, 2, 3, 99].map(|line| b.indent_len(line)), [0, 3, 1, 0, 0]);
        assert_eq!([0, 1, 2, 3].map(|line| b.indent(line, 4)), [Some(0), Some(5), None, None]);
    }

    #[test]
    fn only_a_line_feed_breaks_a_line() {
        let b = Buffer::new("a\u{2028}b\u{b}c\rd\ne");
        assert_eq!(b.line_count(), 2);
    }

    #[test]
    fn a_very_long_line_is_read_in_parts() {
        let long = format!("  é{}", "ab,".repeat(LONG_LINE));
        let b = Buffer::new(&format!("\n{long}\n \t\nx"));
        assert_eq!([0, 1, 2, 3].map(|i| b.is_long(i)), [false, true, false, false]);
        assert_eq!([0, 1, 2, 3].map(|i| b.indent(i, 4)), [None, Some(2), None, Some(0)]);
        assert!(b.line_head(1).starts_with("  é") && b.line_head(1).len() <= HEAD);
        let at = b.line_start(1) + 2_000_000;
        assert_eq!((b.before(at).len(), b.after(at).len(), b.after(at + 1_000_000).len()), (LONG_LINE, LONG_LINE, long.len() - 3_000_000));
        assert_eq!((b.before(5), b.after(b.line_end(1) - 2)), ("  é".into(), "b,".into()));
        // The accented letter is two bytes and one column.
        assert_eq!((b.column(at, 4), b.column(5, 4)), (1_999_999, 3));
        assert_eq!((b.at_column(1, 1_999_999, 4), b.at_column(1, usize::MAX, 4), b.at_column(2, 4, 4)), (at, b.line_end(1), b.line_end(2)));
        assert_eq!(b.count_chars(0..b.len()), b.text().chars().count());
    }

    #[test]
    fn offsets_never_split_a_character() {
        let b = Buffer::new("aé😀");
        assert_eq!(b.clamp(2), 1);
        assert_eq!(b.clamp(5), 3);
        assert_eq!(b.slice(2..99), "é😀");
        assert_eq!(b.offset(Point { line: 0, column: 4 }), 3);
        assert_eq!(b.offset(Point { line: 7, column: 4 }), b.len());
    }

    #[test]
    fn a_caret_steps_over_whole_graphemes_and_newlines() {
        let text = "e\u{301}👨‍👩‍👧\nx";
        let b = Buffer::new(text);
        let mut at = 0;
        let mut stops = vec![0];
        while at < b.len() {
            at = b.next_grapheme(at);
            stops.push(at);
        }
        assert_eq!(stops, [0, 3, 21, 22, 23]);
        let mut back = vec![at];
        while at > 0 {
            at = b.prev_grapheme(at);
            back.push(at);
        }
        back.reverse();
        assert_eq!(back, stops);
        assert_eq!((b.prev_grapheme(0), b.next_grapheme(b.len()), b.next_grapheme(99)), (0, 23, 23), "it stays in the text");
        for offset in 0..30 {
            let stop = stops.iter().rev().find(|stop| **stop <= offset);
            assert_eq!(Some(&b.snap(offset)), stop, "{offset} is moved back to where a caret can stand");
        }
    }

    #[test]
    fn several_edits_apply_together_and_their_inverse_restores_the_text() {
        let mut b = Buffer::new("foo bar foo");
        let edits = [Edit { range: 0..3, text: "ab".into() }, Edit { range: 4..4, text: "<".into() }, Edit { range: 8..11, text: String::new() }];
        let inverse = b.apply(&edits);
        assert_eq!(&*b.text(), "ab <bar ");
        b.apply(&inverse);
        assert_eq!(&*b.text(), "foo bar foo");
        assert_eq!((b.apply(&[]), b.rev()), (vec![], 2), "no edits are no change");
    }
}
