use std::ops::Range;

use crate::buffer::Buffer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CharClass {
    Space,
    Word,
    Punctuation,
}

pub fn is_word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c)
}

/// `separators` are the characters besides spaces that end a word; anything else is part of one.
fn class_of(c: char, separators: &str) -> CharClass {
    if c.is_whitespace() {
        CharClass::Space
    } else if separators.contains(c) {
        CharClass::Punctuation
    } else {
        CharClass::Word
    }
}

/// Characters read one after another from an offset, going either way, a chunk at a time.
struct Walk<'a> {
    buffer: &'a Buffer,
    at: usize,
}

impl Walk<'_> {
    fn next(&self) -> Option<char> {
        self.buffer.char_at(self.at)
    }
    fn prev(&self) -> Option<char> {
        self.buffer.char_before(self.at)
    }
    fn forward(&mut self, c: char) {
        self.at += c.len_utf8();
    }
    fn back(&mut self, c: char) {
        self.at -= c.len_utf8();
    }
}

/// The end of the word after `offset`: spaces are skipped, then a run of one class. A newline
/// stops the move when it is not the first thing met.
pub fn next_word_end(buffer: &Buffer, offset: usize, separators: &str) -> usize {
    let mut w = Walk { buffer, at: buffer.clamp(offset) };
    if w.next() == Some('\n') {
        w.forward('\n');
    }
    while let Some(c) = w.next().filter(|c| c.is_whitespace() && *c != '\n') {
        w.forward(c);
    }
    let Some(class) = w.next().filter(|c| *c != '\n').map(|c| class_of(c, separators)) else { return w.at };
    while let Some(c) = w.next().filter(|c| *c != '\n' && class_of(*c, separators) == class) {
        w.forward(c);
    }
    w.at
}

/// The start of the word before `offset`.
pub fn prev_word_start(buffer: &Buffer, offset: usize, separators: &str) -> usize {
    let mut w = Walk { buffer, at: buffer.clamp(offset) };
    if w.prev() == Some('\n') {
        w.back('\n');
    }
    while let Some(c) = w.prev().filter(|c| c.is_whitespace() && *c != '\n') {
        w.back(c);
    }
    let Some(class) = w.prev().filter(|c| *c != '\n').map(|c| class_of(c, separators)) else { return w.at };
    while let Some(c) = w.prev().filter(|c| *c != '\n' && class_of(*c, separators) == class) {
        w.back(c);
    }
    w.at
}

/// Whether a part of a compound word ends between `a` and `b`, with `c` after them:
/// `camel|Case`, `HTTP|Server`, `snake|_case`, `v|2`.
fn subword_break(a: char, b: char, c: Option<char>) -> bool {
    (a == '_') != (b == '_')
        || (a.is_lowercase() && b.is_uppercase())
        || (a.is_uppercase() && b.is_uppercase() && c.is_some_and(char::is_lowercase))
        || (a.is_numeric() != b.is_numeric())
}

/// Like [`next_word_end`], stopping inside `camelCase` and `snake_case` words too.
pub fn next_subword(buffer: &Buffer, offset: usize, separators: &str) -> usize {
    let end = next_word_end(buffer, offset, separators);
    let mut w = Walk { buffer, at: buffer.clamp(offset) };
    while let Some(c) = w.next().filter(|c| (c.is_whitespace() || *c == '_') && w.at < end) {
        w.forward(c);
    }
    let mut last: Option<char> = None;
    while w.at < end {
        let Some(c) = w.next() else { break };
        if let Some(a) = last
            && subword_break(a, c, buffer.char_at(w.at + c.len_utf8()))
        {
            return w.at;
        }
        last = Some(c);
        w.forward(c);
    }
    end
}

pub fn prev_subword(buffer: &Buffer, offset: usize, separators: &str) -> usize {
    let start = prev_word_start(buffer, offset, separators);
    let mut w = Walk { buffer, at: buffer.clamp(offset) };
    while let Some(c) = w.prev().filter(|c| (c.is_whitespace() || *c == '_') && w.at > start) {
        w.back(c);
    }
    let mut last: Option<char> = None;
    while w.at > start {
        let Some(c) = w.prev() else { break };
        if let Some(b) = last {
            let after = buffer.char_at(w.at + b.len_utf8());
            if subword_break(c, b, after) {
                return w.at;
            }
        }
        last = Some(c);
        w.back(c);
    }
    start
}

/// The run of one class around `offset`, preferring a word when the offset is at its edge.
/// Empty on an empty line.
pub fn word_at(buffer: &Buffer, offset: usize, separators: &str) -> Range<usize> {
    let at = buffer.clamp(offset);
    let after = buffer.char_at(at).filter(|c| *c != '\n').map(|c| class_of(c, separators));
    let before = buffer.char_before(at).filter(|c| *c != '\n').map(|c| class_of(c, separators));
    let class = match (before, after) {
        (_, Some(CharClass::Word)) | (Some(CharClass::Word), _) => CharClass::Word,
        (_, Some(CharClass::Punctuation)) => CharClass::Punctuation,
        (Some(CharClass::Punctuation), _) => CharClass::Punctuation,
        (_, Some(c)) | (Some(c), None) => c,
        (None, None) => return at..at,
    };
    let (mut a, mut b) = (Walk { buffer, at }, Walk { buffer, at });
    while let Some(c) = a.prev().filter(|c| *c != '\n' && class_of(*c, separators) == class) {
        a.back(c);
    }
    while let Some(c) = b.next().filter(|c| *c != '\n' && class_of(*c, separators) == class) {
        b.forward(c);
    }
    a.at..b.at
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEP: &str = "./\\()\"'-:,.;<>~!@#$%^&*|+=[]{}`?";

    fn stops(text: &str, mut f: impl FnMut(&Buffer, usize) -> usize, from: usize) -> Vec<usize> {
        let b = Buffer::new(text);
        let mut at = from;
        let mut out = Vec::new();
        loop {
            let next = f(&b, at);
            if next == at {
                return out;
            }
            at = next;
            out.push(at);
        }
    }

    #[test]
    fn word_moves_stop_at_word_ends_punctuation_and_line_ends() {
        let text = "let x2 = foo.bar();\n\n  end";
        assert_eq!(stops(text, |b, o| next_word_end(b, o, SEP), 0), [3, 6, 8, 12, 13, 16, 19, 20, 26]);
        assert_eq!(stops(text, |b, o| prev_word_start(b, o, SEP), text.len()), [23, 21, 20, 16, 13, 12, 9, 7, 4, 0]);
    }

    #[test]
    fn subword_moves_stop_at_humps_and_underscores() {
        let text = "parseHTTPServer2_fast";
        assert_eq!(stops(text, |b, o| next_subword(b, o, SEP), 0), [5, 9, 15, 16, 21]);
        assert_eq!(stops(text, |b, o| prev_subword(b, o, SEP), text.len()), [17, 15, 9, 5, 0]);
    }

    #[test]
    fn letters_digits_and_accents_of_any_script_are_parts_of_words() {
        for c in "aZ_09\u{e9}\u{416}\u{540d}\u{301}".chars() {
            assert!(is_word_char(c), "{c:?}");
        }
        for c in " \t\n-.$\u{a0}\u{2014}\u{1f600}".chars() {
            assert!(!is_word_char(c), "{c:?}");
        }
    }

    #[test]
    fn the_word_at_an_edge_is_the_word_not_the_space() {
        let b = Buffer::new("foo  (bar) é_1");
        assert_eq!(word_at(&b, 0, SEP), 0..3);
        assert_eq!(word_at(&b, 3, SEP), 0..3);
        assert_eq!(word_at(&b, 4, SEP), 3..5);
        assert_eq!(word_at(&b, 5, SEP), 5..6);
        assert_eq!(word_at(&b, 6, SEP), 6..9);
        assert_eq!(word_at(&b, 10, SEP), 9..10, "nor the space after a bracket");
        assert_eq!(word_at(&b, b.len(), SEP), 11..15);
        assert_eq!(word_at(&Buffer::new(""), 0, SEP), 0..0);
    }
}
