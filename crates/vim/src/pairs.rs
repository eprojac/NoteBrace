//! Brackets that belong together.

use crate::text::{Pos, Text};

const PAIRS: [(char, char); 3] = [('(', ')'), ('{', '}'), ('[', ']')];

/// Looks for the bracket that belongs to another one.
struct Search {
    open: u8,
    close: u8,
    forward: bool,
    /// Brackets in quotes do not count, unless the quotes make no sense.
    quotes: bool,
    /// An odd number of backslashes is in front of the bracket it starts from.
    escaped: bool,
}

/// Whether an odd number of backslashes is in front of `at`.
fn is_escaped(line: &[u8], at: usize) -> bool {
    line.iter().take(at).rev().take_while(|b| **b == b'\\').count() % 2 == 1
}

fn byte(line: &[u8], at: usize) -> u8 {
    line.get(at).copied().unwrap_or(0)
}

/// `%`: the bracket that belongs to the one under the cursor or the next one in its line, and whether
/// it went from one `#if`, `#else` or `#endif` to the next instead.
pub fn matching(text: &Text, from: Pos) -> Option<(Pos, bool)> {
    let line = text.line(from.line);
    let bytes = line.as_bytes();
    let (here, next) = (byte(bytes, from.col), byte(bytes, from.col + 1));
    let before = from.col.checked_sub(1).map_or(0, |at| byte(bytes, at));
    let hash = line.trim_start().starts_with('#');
    if hash && from.col <= text.indent_len(from.line) {
        return condition(text, from.line).map(|at| (at, true));
    }
    let comment = match (before, here, next) {
        (_, b'/', b'*') => comment(text, from, true),
        (b'/', b'*', next) if next != b'/' => comment(text, Pos::new(from.line, from.col - 1), true),
        (b'*', b'/', _) => comment(text, Pos::new(from.line, from.col - 1), false),
        (_, b'*', b'/') => comment(text, from, false),
        _ => return bracket(text, from, hash),
    };
    comment.map(|at| (at, false))
}

/// The bracket under or after the cursor, or else on a line with `#` the next `#if`, `#else` or `#endif`.
fn bracket(text: &Text, from: Pos, hash: bool) -> Option<(Pos, bool)> {
    let line = text.line(from.line);
    let bytes = line.as_bytes();
    let start = if from.col >= line.len() { text.last_col(from.line) } else { from.col };
    let found = line.get(start..).unwrap_or_default().char_indices();
    let found = found.filter_map(|(i, c)| PAIRS.iter().find(|(open, close)| *open == c || *close == c).map(|pair| (start + i, c, *pair)));
    let Some((col, c, (open, close))) = found.into_iter().next() else {
        return condition(text, from.line).filter(|_| hash).map(|at| (at, true));
    };
    let search = Search { open: open as u8, close: close as u8, forward: c == open, quotes: true, escaped: is_escaped(bytes, col) };
    search.run(text, Pos::new(from.line, col)).map(|at| (at, false))
}

/// The bracket around `from`, which is not closed before it, or not opened after it.
pub fn around(text: &Text, from: Pos, open: char, close: char, forward: bool, quotes: bool) -> Option<Pos> {
    Search { open: open as u8, close: close as u8, forward, quotes, escaped: false }.run(text, from)
}

impl Search {
    fn run(&self, text: &Text, from: Pos) -> Option<Pos> {
        let (same, other) = if self.forward { (self.open, self.close) } else { (self.close, self.open) };
        let (mut depth, mut line_no, mut col) = (0usize, from.line, from.col);
        let mut line = text.line(line_no);
        let mut marks = Quotes { on: false, inside: false, start: None };
        // Where the search goes on from: forward the character it starts on is behind it.
        let next = if self.forward { line.get(from.col..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8) } else { 0 };
        marks.enter(self, text, line_no, &line, Some(from.col + next));
        loop {
            let bytes = line.as_bytes();
            if self.forward {
                if col >= bytes.len() {
                    if line_no >= text.last() {
                        return None;
                    }
                    line_no += 1;
                    line = text.line(line_no);
                    col = 0;
                    marks.enter(self, text, line_no, &line, None);
                } else {
                    col += 1;
                }
            } else if col == 0 {
                line_no = line_no.checked_sub(1)?;
                line = text.line(line_no);
                col = line.len();
                marks.enter(self, text, line_no, &line, None);
            } else {
                col -= 1;
            }
            let bytes = line.as_bytes();
            match byte(bytes, col) {
                0 if col >= bytes.len() => {
                    if col == 0 || byte(bytes, col - 1) != b'\\' {
                        marks.inside = false;
                        marks.start = Some(false);
                    }
                }
                b'"' if marks.on => {
                    if !is_escaped(bytes, col) {
                        marks.inside = !marks.inside;
                        marks.start = Some(false);
                    }
                }
                b'\'' if self.quotes => col = self.over_char(bytes, col),
                c if (c == same || c == other) && (!marks.inside || marks.start == Some(true)) && is_escaped(bytes, col) == self.escaped => {
                    if c == same {
                        depth += 1;
                    } else if depth == 0 {
                        return Some(Pos::new(line_no, col));
                    } else {
                        depth -= 1;
                    }
                }
                _ => {}
            }
        }
    }

    /// Over a character in single quotes, such as `'('`.
    fn over_char(&self, line: &[u8], col: usize) -> usize {
        let quote = |at: Option<usize>| at.is_some_and(|at| byte(line, at) == b'\'');
        if self.forward {
            let escaped = byte(line, col + 1) == b'\\' && byte(line, col + 2) != 0 && quote(Some(col + 3));
            let plain = byte(line, col + 1) != 0 && quote(Some(col + 2));
            col + if escaped {
                3
            } else if plain {
                2
            } else {
                0
            }
        } else {
            let plain = col > 1 && quote(col.checked_sub(2));
            let escaped = col > 2 && byte(line, col - 2) == b'\\' && quote(col.checked_sub(3));
            col - if plain {
                2
            } else if escaped {
                3
            } else {
                0
            }
        }
    }
}

/// Whether double quotes count in a line, and whether this is inside of them.
struct Quotes {
    on: bool,
    inside: bool,
    /// Whether the search started inside quotes; `None` as long as that is not known.
    start: Option<bool>,
}

impl Quotes {
    fn enter(&mut self, search: &Search, text: &Text, line_no: usize, line: &str, at: Option<usize>) {
        if !search.quotes {
            self.start = Some(false);
            return;
        }
        let bytes = line.as_bytes();
        // A line that goes on from the one above begins in a string, so the search starts in it after an even number
        // of quotes; and where a backslash takes the character, or behind the line.
        let (mut count, mut open, mut i) = (0, true, 0);
        while i < bytes.len() {
            if at == Some(i) {
                open = count % 2 == 0;
            }
            match byte(bytes, i) {
                b'"' if i == 0 || byte(bytes, i - 1) != b'\'' || byte(bytes, i + 1) != b'\'' => count += 1,
                b'\\' if i + 1 < bytes.len() => i += 1,
                _ => {}
            }
            i += 1;
        }
        self.on = count % 2 == 0;
        if !self.on {
            self.inside = false;
            if bytes.last() == Some(&b'\\') {
                self.on = true;
                if self.start.is_none() {
                    self.inside = true;
                    self.start = Some(true);
                } else if !search.forward {
                    self.inside = true;
                }
            }
            if line_no > 0 && text.line(line_no - 1).ends_with('\\') {
                self.on = true;
                if self.start.is_none() {
                    self.inside = open;
                    self.start = open.then_some(true);
                } else if search.forward {
                    self.inside = true;
                }
            }
        }
        self.start.get_or_insert(false);
    }
}

/// The other end of a comment such as `/* this */`, from its first or last sign.
fn comment(text: &Text, from: Pos, forward: bool) -> Option<Pos> {
    let mut line_no = from.line;
    let line = text.line(line_no);
    if forward {
        let mut found = line.get(from.col + 2..).and_then(|rest| rest.find("*/")).map(|i| from.col + 2 + i);
        while found.is_none() && line_no < text.last() {
            line_no += 1;
            found = text.line(line_no).find("*/");
        }
        return found.map(|col| Pos::new(line_no, col + 1));
    }
    let mut end = line.get(..from.col).unwrap_or_default().to_owned();
    loop {
        // The first start after the end of the comment before.
        let last = end.rfind("*/").map_or(0, |i| i + 2);
        if let Some(col) = end.get(last..).and_then(|rest| rest.find("/*")) {
            return Some(Pos::new(line_no, last + col));
        }
        if last > 0 || line_no == 0 {
            return None;
        }
        line_no -= 1;
        end = text.line(line_no).into_owned();
    }
}

/// The word of a line such as `#if`, with `else` for all that stand between.
fn word_of(line: &str) -> Option<&'static str> {
    let rest = line.trim_start().strip_prefix('#')?.trim_start();
    ["if", "endif", "el"].into_iter().find(|word| rest.starts_with(word))
}

/// From `#if` to its `#else`, from there to `#endif`, and from that back to `#if`.
fn condition(text: &Text, line: usize) -> Option<Pos> {
    let start = word_of(&text.line(line))?;
    let mut depth = 0usize;
    let mut look = |at: usize| {
        let word = word_of(&text.line(at))?;
        let (opens, closes) = if start == "endif" { ("endif", "if") } else { ("if", "endif") };
        if word == opens {
            depth += 1;
        } else if depth == 0 && (word == closes || start != "endif") {
            return Some(Pos::new(at, text.indent_len(at)));
        } else if word == closes {
            depth -= 1;
        }
        None
    };
    if start == "endif" { (0..line).rev().find_map(&mut look) } else { (line + 1..text.count()).find_map(&mut look) }
}
