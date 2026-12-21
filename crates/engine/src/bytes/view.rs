//! How a tab shows bytes: in which form, in how many columns, and what is selected.

use std::ops::Range;

use notebrace_bytes::overview::part_size;
use serde::{Deserialize, Serialize};

/// The form a file that is no text is shown in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shown {
    /// Two digits for each byte, and its character.
    #[default]
    Hex,
    /// Every byte as zeros and ones.
    Bits,
    /// The readable parts as a list.
    Text,
    /// The picture it is.
    Picture,
    /// What is where in the whole file.
    Map,
}

impl Shown {
    pub const ALL: [Shown; 5] = [Shown::Hex, Shown::Bits, Shown::Text, Shown::Picture, Shown::Map];

    /// Its name in commands.
    pub fn name(self) -> &'static str {
        match self {
            Shown::Hex => "hex",
            Shown::Bits => "bits",
            Shown::Text => "text",
            Shown::Picture => "picture",
            Shown::Map => "map",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shown::Hex => "Hex",
            Shown::Bits => "Bits",
            Shown::Text => "Text",
            Shown::Picture => "Picture",
            Shown::Map => "Map",
        }
    }

    pub fn by_name(name: &str) -> Option<Shown> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Rows of bytes, in which bytes can be selected.
    pub fn has_rows(self) -> bool {
        matches!(self, Shown::Hex | Shown::Bits)
    }
}

/// How rows of bytes are set. A new tab takes over the last choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    /// Bytes in a row; 0 takes as many as fit.
    pub row: u64,
    /// Bytes written without a space between them.
    pub block: u64,
    /// The last byte of a block comes first, as in a number that is stored with its low byte first.
    pub little: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Self { row: 0, block: 1, little: false }
    }
}

impl Columns {
    /// Bytes in a row to choose from. 0 is as many as fit.
    pub const ROWS: [u64; 4] = [0, 8, 16, 32];
    pub const BLOCKS: [u64; 4] = [1, 2, 4, 8];

    fn checked(self) -> Self {
        let row = if Self::ROWS.contains(&self.row) { self.row } else { 0 };
        let block = if Self::BLOCKS.contains(&self.block) { self.block } else { 1 };
        Self { row, block, ..self }
    }
}

/// The bytes side of a tab.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BytesView {
    pub shown: Shown,
    pub columns: Columns,
    /// The byte the caret is on, and the one at the other end of what is selected. Both belong to it.
    pub head: u64,
    pub anchor: u64,
    /// The selection is a rectangle between the two.
    pub rect: bool,
    /// Bytes in a row, as told by the window. The row at the top is one of rows of this width, so it
    /// is kept.
    pub width: u64,
    /// Tiles of the map in a row, as told by the window.
    #[serde(skip)]
    pub tiles: u64,
}

impl Default for BytesView {
    fn default() -> Self {
        Self { shown: Shown::Hex, columns: Columns::default(), head: 0, anchor: 0, rect: false, width: 16, tiles: 64 }
    }
}

/// The selected bytes: `count` pieces of `each` bytes, with `apart` bytes from one start to the next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Selected {
    pub start: u64,
    pub each: u64,
    pub apart: u64,
    pub count: u64,
    /// The last row of a rectangle may go on past the end of the file.
    end: u64,
}

impl Selected {
    pub fn piece(&self, i: u64) -> Range<u64> {
        let start = (self.start + i * self.apart).min(self.end);
        start..(start + self.each).min(self.end)
    }

    pub fn contains(&self, at: u64) -> bool {
        let from = at.wrapping_sub(self.start);
        at >= self.start && at < self.end && from / self.apart.max(1) < self.count && from % self.apart.max(1) < self.each
    }

    /// How many bytes it is.
    pub fn len(&self) -> u64 {
        let last = self.piece(self.count.saturating_sub(1));
        self.count.saturating_sub(1) * self.each + (last.end - last.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl BytesView {
    /// As it was kept, for a file of `len` bytes now.
    pub(crate) fn checked(mut self, len: u64) -> Self {
        self.columns = self.columns.checked();
        self.width = self.width.clamp(1, 1024);
        self.clamp(len);
        self
    }

    /// The file has `len` bytes now.
    pub(crate) fn clamp(&mut self, len: u64) {
        self.head = self.head.min(len.saturating_sub(1));
        self.anchor = self.anchor.min(len.saturating_sub(1));
    }

    /// Rows a file of `len` bytes has.
    pub fn rows(&self, len: u64) -> u64 {
        len.div_ceil(self.width.max(1)).max(1)
    }

    /// Takes the number of bytes in a row from the window. A rectangle of other rows is another one,
    /// so only the caret stays of it.
    pub fn set_width(&mut self, width: u64) {
        if self.width != width && self.rect {
            (self.anchor, self.rect) = (self.head, false);
        }
        self.width = width.max(1);
    }

    /// What is selected in a file of `len` bytes: at least the byte the caret is on.
    pub fn selected(&self, len: u64) -> Selected {
        let (from, to) = (self.head.min(self.anchor), self.head.max(self.anchor));
        if len == 0 || !self.rect {
            let each = if len == 0 { 0 } else { to - from + 1 };
            return Selected { start: from, each, apart: each, count: 1, end: len };
        }
        let (width, block) = (self.width.max(1), self.columns.block.max(1));
        let (a, b) = (self.head % width, self.anchor % width);
        // Whole blocks.
        let left = a.min(b) / block * block;
        let right = ((a.max(b) / block + 1) * block).min(width);
        let (first, last) = (from / width, to / width);
        Selected { start: first * width + left, each: right - left, apart: width, count: last - first + 1, end: len }
    }

    /// Whether nothing but the byte at the caret is selected.
    pub fn is_caret(&self) -> bool {
        self.head == self.anchor && !self.rect
    }

    /// Puts the caret on a byte, or with `extend` selects up to it.
    pub fn put(&mut self, at: u64, extend: bool) {
        self.head = at;
        if !extend {
            (self.anchor, self.rect) = (at, false);
        }
    }

    pub fn select(&mut self, range: Range<u64>) {
        (self.anchor, self.head, self.rect) = (range.start, range.end.saturating_sub(1).max(range.start), false);
    }

    /// Where one step leads in a file of `len` bytes. `page` is the rows on screen.
    pub(crate) fn step(&self, by: &str, forward: bool, page: u64, len: u64) -> u64 {
        let last = len.saturating_sub(1);
        let (at, width, block) = (self.head, self.width.max(1), self.columns.block.max(1));
        if self.shown == Shown::Map {
            let part = part_size(len);
            let parts = if matches!(by, "lines" | "pages") { self.tiles.max(1) } else { 1 };
            let to = if forward { at / part + parts } else { (at / part).saturating_sub(parts) };
            return if to * part > last { at } else { to * part };
        }
        match by {
            "words" | "subwords" if forward => ((at / block + 1) * block).min(last),
            "words" | "subwords" => at.saturating_sub(1) / block * block,
            "lines" | "pages" => {
                let rows = if by == "pages" { page.saturating_sub(1).max(1) } else { 1 };
                let row = at / width;
                let to = if forward { (row + rows).min(last / width) } else { row.saturating_sub(rows) };
                (to * width + at % width).min(last)
            }
            _ if forward => (at + 1).min(last),
            _ => at.saturating_sub(1),
        }
    }

    /// The start or end of the caret's row, or of the file.
    pub(crate) fn place(&self, to: &str, len: u64) -> Option<u64> {
        let last = len.saturating_sub(1);
        let row = self.head / self.width.max(1) * self.width.max(1);
        Some(match to {
            "lineStart" | "hardLineStart" => row,
            "lineEnd" | "hardLineEnd" => (row + self.width.max(1) - 1).min(last),
            "fileStart" => 0,
            "fileEnd" => last,
            _ => return None,
        })
    }
}

/// The offset `text` names: `1234`, `0x4D2`, or `+16` and `-0x10` from `caret`.
pub fn parse_offset(text: &str, caret: u64) -> Option<u64> {
    let text: String = text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | ',')).collect();
    let (sign, digits) = match text.strip_prefix(['+', '-']) {
        Some(rest) => (text.chars().next(), rest),
        None => (None, text.as_str()),
    };
    // A second sign would be taken as part of the number.
    if digits.starts_with(['+', '-']) {
        return None;
    }
    let number = match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        Some(hex) if !hex.starts_with(['+', '-']) => u64::from_str_radix(hex, 16).ok()?,
        Some(_) => return None,
        None => digits.parse().ok()?,
    };
    match sign {
        Some('+') => caret.checked_add(number),
        Some(_) => caret.checked_sub(number),
        None => Some(number),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_read_in_every_way_they_are_written() {
        for (text, want) in [("0", Some(0)), ("1234", Some(1234)), ("0x4D2", Some(1234)), (" 1_000,000 ", Some(1_000_000)), ("0X10", Some(16))] {
            assert_eq!(parse_offset(text, 5), want, "{text}");
        }
        for (text, want) in [("+16", Some(116)), ("+0x10", Some(116)), ("-100", Some(0)), ("-101", None), ("+99999999999999999999", None)] {
            assert_eq!(parse_offset(text, 100), want, "{text}");
        }
        for text in ["", "x", "0x", "+", "--1", "+-1", "0x+1", "4D2", "1.5", "0xg"] {
            assert_eq!(parse_offset(text, 100), None, "{text}");
        }
    }

    #[test]
    fn a_rectangle_is_whole_blocks_of_its_rows() {
        let mut v =
            BytesView { columns: Columns { block: 4, ..Columns::default() }, rect: true, anchor: 5, head: 16 * 2 + 9, ..BytesView::default() };
        let s = v.selected(1000);
        assert_eq!((s.start, s.each, s.apart, s.count, s.len()), (4, 8, 16, 3, 24));
        assert!(s.contains(4) && s.contains(16 + 11) && !s.contains(3) && !s.contains(12) && !s.contains(16 * 3 + 5));
        // The last row ends with the file.
        let s = v.selected(42);
        assert_eq!((s.piece(2), s.len()), (36..42, 22));
        v.set_width(8);
        assert!(v.is_caret() && v.head == 41);
    }

    #[test]
    fn a_run_goes_both_ways_and_an_empty_file_has_none() {
        let v = BytesView { anchor: 9, head: 3, ..BytesView::default() };
        let s = v.selected(100);
        assert_eq!((s.piece(0), s.len(), s.contains(9), s.contains(10), s.contains(2)), (3..10, 7, true, false, false));
        let none = BytesView::default().selected(0);
        assert!(none.is_empty() && !none.contains(0));
        assert_eq!(BytesView::default().rows(0), 1);
    }

    #[test]
    fn steps_stay_in_the_file() {
        let at = |head: u64| BytesView { head, width: 16, ..BytesView::default() };
        assert_eq!((at(0).step("characters", false, 10, 40), at(39).step("characters", true, 10, 40)), (0, 39));
        assert_eq!((at(20).step("lines", true, 10, 40), at(30).step("lines", true, 10, 40), at(39).step("lines", true, 10, 40)), (36, 39, 39));
        assert_eq!((at(5).step("lines", false, 10, 40), at(20).step("lines", false, 10, 40)), (5, 4));
        assert_eq!((at(3).step("pages", true, 10, 4000), at(3).step("pages", false, 10, 4000)), (3 + 9 * 16, 3));
        let four = BytesView { columns: Columns { block: 4, ..Columns::default() }, ..at(6) };
        assert_eq!((four.step("words", true, 1, 40), four.step("words", false, 1, 40)), (8, 4));
        assert_eq!((at(20).place("lineStart", 40), at(38).place("lineEnd", 40), at(20).place("bracket", 40)), (Some(16), Some(39), None));
        assert_eq!((at(0).step("lines", true, 1, 0), at(0).place("fileEnd", 0)), (0, Some(0)));
    }
}
