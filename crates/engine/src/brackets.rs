//! Finding bracket pairs, leaving out brackets in strings and comments.

use std::ops::Range;

use notebrace_syntax::{Highlighter, Scope, Token};
use notebrace_text::{Buffer, Sel};

/// The offsets of an opening bracket and the one that closes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pair {
    pub open: usize,
    pub close: usize,
}

/// Bytes looked through in each direction before giving up.
const LIMIT: usize = 2_000_000;
/// Bytes of text read at once.
const BLOCK: usize = 64 * 1024;

/// The scope of byte `column` of a line with these tokens.
pub fn scope_in(tokens: &[Token], column: usize) -> Scope {
    let i = tokens.partition_point(|t| t.end as usize <= column);
    tokens.get(i).filter(|t| t.start as usize <= column).map_or(Scope::Text, |t| t.scope)
}

pub fn scope_at(buffer: &Buffer, hl: &Highlighter, offset: usize) -> Scope {
    let line = buffer.line_of(offset);
    scope_in(hl.tokens(line), offset - buffer.line_start(line))
}

fn quiet(scope: Scope) -> bool {
    scope.is_comment() || scope.is_string()
}

pub struct Finder<'a> {
    pub buffer: &'a Buffer,
    pub hl: &'a Highlighter,
    pub brackets: &'a [(char, char)],
}

impl Finder<'_> {
    fn opens(&self, c: char) -> Option<(char, char)> {
        self.brackets.iter().copied().find(|(o, _)| *o == c)
    }
    fn closes(&self, c: char) -> Option<(char, char)> {
        self.brackets.iter().copied().find(|(_, k)| *k == c)
    }

    /// Which bytes are brackets.
    fn marks(&self) -> [bool; 256] {
        std::array::from_fn(|byte| {
            let c = char::from(byte as u8);
            c.is_ascii_punctuation() && self.brackets.iter().any(|(o, k)| *o == c || *k == c)
        })
    }

    /// Calls `f` with each bracket of code from `from` on, until it returns a value.
    fn forward<T>(&self, from: usize, mut f: impl FnMut(usize, char) -> Option<T>) -> Option<T> {
        let (b, marks) = (self.buffer, self.marks());
        let mut at = b.clamp(from);
        let mut line = b.line_of(at);
        let mut start = b.line_start(line);
        let last = b.clamp(from.saturating_add(LIMIT));
        while at < last {
            let text = b.slice_cow(at..b.clamp(at + BLOCK).min(last));
            for (n, part) in text.split('\n').enumerate() {
                if n > 0 {
                    at += 1;
                    (line, start) = (line + 1, at);
                }
                for (i, byte) in part.bytes().enumerate().filter(|(_, b)| marks.get(usize::from(*b)) == Some(&true)) {
                    if !quiet(scope_in(self.hl.tokens(line), at + i - start))
                        && let Some(found) = f(at + i, char::from(byte))
                    {
                        return Some(found);
                    }
                }
                at += part.len();
            }
        }
        None
    }

    /// Like [`Self::forward`] for the brackets that end at or before `to`, last first.
    fn backward<T>(&self, to: usize, mut f: impl FnMut(usize, char) -> Option<T>) -> Option<T> {
        let (b, marks) = (self.buffer, self.marks());
        let mut at = b.clamp(to);
        let mut line = b.line_of(at);
        let first = b.clamp(to.saturating_sub(LIMIT));
        while at > first {
            let from = b.clamp(at.saturating_sub(BLOCK)).max(first);
            let text = b.slice_cow(from..at);
            for (n, part) in text.rsplit('\n').enumerate() {
                if n > 0 {
                    at -= 1;
                    line -= 1;
                }
                at -= part.len();
                let mut start = None;
                for (i, byte) in part.bytes().enumerate().rev().filter(|(_, b)| marks.get(usize::from(*b)) == Some(&true)) {
                    // Only the part at the start of a block may be the rest of a line.
                    let start = *start.get_or_insert_with(|| if at > from { at } else { b.line_start(line) });
                    if !quiet(scope_in(self.hl.tokens(line), at + i - start))
                        && let Some(found) = f(at + i, char::from(byte))
                    {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    /// The first `close` from `from` on without an `open` before it.
    fn closing(&self, from: usize, open: char, close: char) -> Option<usize> {
        let mut depth = 0usize;
        self.forward(from, |at, c| {
            if c == open {
                depth += 1;
            } else if c == close {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
            None
        })
    }

    fn close_of(&self, open: usize) -> Option<Pair> {
        let (o, k) = self.buffer.char_at(open).and_then(|c| self.opens(c))?;
        self.closing(open + o.len_utf8(), o, k).map(|close| Pair { open, close })
    }

    fn open_of(&self, close: usize) -> Option<Pair> {
        let (o, k) = self.buffer.char_at(close).and_then(|c| self.closes(c))?;
        let mut depth = 0usize;
        self.backward(close, |at, c| {
            if c == k {
                depth += 1;
            } else if c == o {
                if depth == 0 {
                    return Some(Pair { open: at, close });
                }
                depth -= 1;
            }
            None
        })
    }

    /// The pair one of whose brackets touches `offset`: the one before the caret when both do.
    pub fn touching(&self, offset: usize) -> Option<Pair> {
        let before = self.buffer.char_before(offset).map(|c| (offset - c.len_utf8(), c));
        let after = self.buffer.char_at(offset).map(|c| (offset, c));
        [before, after].into_iter().flatten().find_map(|(at, c)| {
            if quiet(scope_at(self.buffer, self.hl, at)) {
                None
            } else if self.opens(c).is_some() {
                self.close_of(at)
            } else if self.closes(c).is_some() {
                self.open_of(at)
            } else {
                None
            }
        })
    }

    /// The innermost pair with all of `range` between its brackets.
    pub fn around(&self, range: Range<usize>) -> Option<Pair> {
        // For each kind: brackets closed so far going back, and where to look for what closes the next
        // open one. What closes the second lies behind what closes the first.
        let mut kinds: Vec<(char, char, usize, Option<usize>)> = self.brackets.iter().map(|(o, k)| (*o, *k, 0, Some(range.start))).collect();
        self.backward(range.start, |at, c| {
            if let Some((.., depth, _)) = kinds.iter_mut().find(|(_, k, ..)| *k == c) {
                *depth += 1;
                return None;
            }
            let (open, close, depth, next) = kinds.iter_mut().find(|(o, ..)| *o == c)?;
            if *depth > 0 {
                *depth -= 1;
                return None;
            }
            let closing = next.and_then(|from| self.closing(from, *open, *close));
            *next = closing.map(|at| at + close.len_utf8());
            if let Some(close) = closing.filter(|at| *at >= range.end) {
                return Some(Some(Pair { open: at, close }));
            }
            // Nothing is closed any more.
            kinds.iter().all(|(.., next)| next.is_none()).then_some(None)
        })
        .flatten()
    }

    /// What Select Inside Brackets takes next: the inside of the nearest pair, then the
    /// pair itself.
    pub fn expand(&self, sel: Sel) -> Option<Sel> {
        let pair = self.around(sel.range())?;
        let inside = pair.open + self.buffer.char_at(pair.open)?.len_utf8()..pair.close;
        let whole = pair.open..pair.close + self.buffer.char_at(pair.close)?.len_utf8();
        Some(Sel::new(0, 1).with_range(if sel.range() == inside { whole } else { inside }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

    /// The innermost pair around `at`, found the simple way.
    fn simple(text: &str, at: usize, end: usize) -> Option<Pair> {
        text[..at].char_indices().rev().find_map(|(open, c)| {
            let (o, k) = *BRACKETS.iter().find(|(o, _)| *o == c)?;
            let mut depth = 0;
            let close = text[open..].char_indices().find_map(|(i, c)| {
                depth += i32::from(c == o) - i32::from(c == k);
                (depth == 0).then_some(open + i)
            })?;
            // One that is closed by a bracket before `at` is not around it.
            (close >= end).then_some(Pair { open, close })
        })
    }

    #[test]
    fn the_pair_around_a_place_is_the_same_however_long_the_text_is() {
        let mut seed = 7u64;
        let mut dice = |sides: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % sides
        };
        let hl = Highlighter::new(notebrace_syntax::LangId(0));
        for round in 0..400 {
            let long = round % 40 == 0;
            let words = ["(", ")", "[", "]", "{", "}", "é", "\n", "a", " ", "\n\n"];
            let mut text: String = (0..dice(60)).map(|_| words[dice(words.len())]).collect();
            if long {
                // Over the ends of blocks, on one line and on many.
                let fill = ["x", "é()", "[y]\n"][dice(3)].repeat(BLOCK);
                let middle = text.floor_char_boundary(dice(text.len() + 1));
                text.insert_str(middle, &fill);
            }
            let buffer = Buffer::new(&text);
            let finder = Finder { buffer: &buffer, hl: &hl, brackets: &BRACKETS };
            for _ in 0..if long { 2 } else { 20 } {
                let (a, b) = (buffer.clamp(dice(text.len() + 1)), buffer.clamp(dice(text.len() + 1)));
                for range in [a..a, a.min(b)..a.max(b)] {
                    if long && range.start > 20_000 && range.end + 20_000 < text.len() && dice(4) > 0 {
                        continue;
                    }
                    assert_eq!(
                        finder.around(range.clone()),
                        simple(&text, range.start, range.end),
                        "{range:?} {:?}",
                        &text[..text.floor_char_boundary(300)]
                    );
                }
                if let Some(pair) = finder.around(a..a) {
                    assert_eq!((finder.close_of(pair.open), finder.open_of(pair.close)), (Some(pair), Some(pair)));
                }
            }
        }
    }
}
