//! The rows of a line too long to be handled in one piece. Some files are a single line of hundreds of
//! megabytes: it is cut into parts that break into rows on their own, so a key typed in it lays out
//! one part, and a picture of it reads the rows it shows.

use std::ops::Range;

use notebrace_text::{Buffer, LONG_LINE};

use crate::display::{Shape, break_line};
use crate::many;

/// About how long a part is. Its end is the end of a row.
const PART: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq, Debug)]
struct Part {
    len: usize,
    /// Where each row after the first starts, as bytes in the part.
    breaks: Box<[u32]>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LongLine {
    pub line: usize,
    parts: Vec<Part>,
    /// The text between `parts[..gap]` and `parts[gap..]` changed and has no parts yet.
    gap: Option<usize>,
    /// Where each part starts in the line and which row is its first, and the ends of the last one.
    at: Vec<(usize, usize)>,
    /// Columns its rows after the first are moved right.
    pub indent: usize,
}

/// The very long lines of a text, from the top.
pub fn all(buffer: &Buffer) -> Vec<usize> {
    let mut found = Vec::new();
    // A line longer than the distance between two places goes over one of them.
    for at in (0..buffer.len() / LONG_LINE + 1).map(|i| i * LONG_LINE) {
        let line = buffer.line_of(at);
        if found.last() != Some(&line) && buffer.is_long(line) {
            found.push(line);
        }
    }
    found
}

impl LongLine {
    /// A line whose rows are not known.
    pub fn new(line: usize) -> Self {
        Self { line, parts: Vec::new(), gap: Some(0), at: Vec::new(), indent: 0 }
    }

    /// Forgets the rows, as when the view has another width.
    pub fn forget(&mut self) {
        *self = Self::new(self.line);
    }

    /// What an edit leaves of a line: the parts before its first `head` bytes end, and those within its
    /// last `tail` bytes. A part that touches the edit goes, so that it grows or shrinks.
    fn kept(&self, head: usize, tail: usize) -> (Vec<Part>, Vec<Part>) {
        let within = |limit: usize| {
            let mut sum = 0;
            move |part: &&Part| {
                sum += part.len;
                sum < limit
            }
        };
        let before = self.parts.get(..self.gap.unwrap_or(self.parts.len())).unwrap_or_default();
        let after = self.parts.get(self.gap.unwrap_or(0)..).unwrap_or_default();
        let before = before.iter().take_while(within(head)).cloned().collect();
        let mut after: Vec<Part> = after.iter().rev().take_while(within(tail)).cloned().collect();
        after.reverse();
        (before, after)
    }

    /// Lines `first..first + old` became `new` lines. The first of them still starts with the same `head`
    /// bytes, the last one still ends with the same `tail` bytes.
    pub fn edited(all: &mut Vec<LongLine>, first: usize, old: usize, new: usize, head: usize, tail: usize) {
        let (a, b) = (all.partition_point(|l| l.line < first), all.partition_point(|l| l.line < first + old));
        for long in all.iter_mut().skip(b) {
            long.line = long.line + new - old;
        }
        let touched = all.get(a..b).unwrap_or_default();
        let of = |line: usize| touched.iter().find(|l| l.line == line).map(|l| l.kept(head, tail)).unwrap_or_default();
        let (mut before, after) = (of(first).0, of(first + old - 1).1);
        let mut made = Vec::new();
        if new == 1 {
            let gap = Some(before.len());
            before.extend(after);
            made.push(LongLine { parts: before, gap, ..Self::new(first) });
        } else {
            made.push(LongLine { gap: Some(before.len()), parts: before, ..Self::new(first) });
            made.push(LongLine { parts: after, ..Self::new(first + new - 1) });
        }
        made.retain(|l| !l.parts.is_empty());
        all.splice(a..b, made);
    }

    /// Lays out the rows that are not known.
    pub fn fill(&mut self, buffer: &Buffer, shape: &Shape) {
        let Some(mut from) = self.gap.take() else { return };
        self.indent = shape.hang(&buffer.line_head(self.line));
        let (start, len) = (buffer.line_start(self.line), buffer.line_len(self.line));
        let length = |parts: &[Part]| parts.iter().map(|p| p.len).sum::<usize>();
        let mut to = from;
        let mut missing = len.saturating_sub(length(&self.parts));
        // A short part would be a short row in the middle of the text: it takes its neighbour in.
        while missing < PART / 4 && self.parts.len() > to - from {
            let next = if from > 0 { from - 1 } else { to };
            missing += self.parts.get(next).map_or(0, |p| p.len);
            if from > 0 { from -= 1 } else { to += 1 }
        }
        let begin = length(self.parts.get(..from).unwrap_or_default());
        let count = (missing / PART).max(1);
        let cut = |i: usize| match i {
            0 => begin,
            _ if i == count => begin + missing,
            _ => buffer.snap(start + begin + missing / count * i) - start,
        };
        let made = many::map(count, |i| {
            let range = cut(i)..cut(i + 1);
            let first = if range.start == 0 { 0 } else { self.indent };
            let text = buffer.slice_cow(start + range.start..start + range.end);
            Part { len: range.len(), breaks: break_line(&text, shape.width, shape.tab, first, self.indent) }
        });
        self.parts.splice(from..to, made);
        self.at.clear();
        let (mut at, mut row) = (0, 0);
        self.at.push((at, row));
        for part in &self.parts {
            at += part.len;
            row += part.breaks.len() + 1;
            self.at.push((at, row));
        }
    }

    pub fn row_count(&self) -> usize {
        self.at.last().map_or(1, |l| l.1)
    }

    /// The bytes of the line on its row `row`.
    pub fn row(&self, row: usize) -> Range<usize> {
        let i = self.at.partition_point(|(_, first)| *first <= row).saturating_sub(1).min(self.parts.len().saturating_sub(1));
        let (Some((start, first)), Some(part)) = (self.at.get(i), self.parts.get(i)) else { return 0..0 };
        let row = (row - first).min(part.breaks.len());
        let from = row.checked_sub(1).and_then(|i| part.breaks.get(i)).map_or(0, |b| *b as usize);
        let to = part.breaks.get(row).map_or(part.len, |b| *b as usize);
        start + from..start + to
    }

    /// The row byte `column` of the line is on.
    pub fn row_of(&self, column: usize) -> usize {
        let i = self.at.partition_point(|(start, _)| *start <= column).saturating_sub(1).min(self.parts.len().saturating_sub(1));
        let (Some((start, first)), Some(part)) = (self.at.get(i), self.parts.get(i)) else { return 0 };
        first + part.breaks.partition_point(|b| start + *b as usize <= column)
    }
}
