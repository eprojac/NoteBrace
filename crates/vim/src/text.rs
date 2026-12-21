//! The text as Vim counts it: lines from zero, columns in bytes, and no line after the last line break.

use std::borrow::Cow;

use notebrace_text::{Buffer, LONG_LINE, cluster_at, cluster_width, pass_columns};

/// A character by its line and its first byte in it. At the end of a line it is the length of the line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// What a step to the next or the previous character met.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Another character of the line.
    Char,
    /// The end of the line, behind its last character.
    End,
    /// Another line.
    Line,
    /// Nothing: the text is over.
    Over,
}

/// What a character belongs to, for motions by words.
pub const BLANK: u8 = 0;
const SIGN: u8 = 1;
const WORD: u8 = 2;

/// One state of a text. Making one costs nothing.
#[derive(Clone, Debug)]
pub struct Text {
    b: Buffer,
    last: usize,
    tab: usize,
}

impl Text {
    /// `open` when an empty line after the last line break counts as a line.
    pub fn new(b: &Buffer, open: bool, tab: usize) -> Self {
        let last = b.line_count() - 1;
        let hidden = last > 0 && !open && b.line_len(last) == 0;
        Self { b: b.clone(), last: last - usize::from(hidden), tab: tab.max(1) }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.b
    }

    /// The last line.
    pub fn last(&self) -> usize {
        self.last
    }

    pub fn count(&self) -> usize {
        self.last + 1
    }

    pub fn len(&self, line: usize) -> usize {
        self.b.line_len(line)
    }

    pub fn line(&self, line: usize) -> Cow<'_, str> {
        self.b.line(line)
    }

    /// Where the line break of the last line is, or would be.
    pub fn end(&self) -> usize {
        self.b.line_end(self.last)
    }

    pub fn start(&self, line: usize) -> usize {
        self.b.line_start(line)
    }

    pub fn offset(&self, at: Pos) -> usize {
        (self.b.line_start(at.line) + at.col).min(self.b.line_end(at.line))
    }

    /// Of a place behind the last line it is the end of that one.
    pub fn pos(&self, offset: usize) -> Pos {
        let line = self.b.line_of(offset).min(self.last);
        Pos::new(line, offset.saturating_sub(self.b.line_start(line)).min(self.len(line)))
    }

    /// The character at `at`, without the accents that follow. `None` at the end of the line.
    pub fn char(&self, at: Pos) -> Option<char> {
        self.b.char_at(self.b.line_start(at.line) + at.col).filter(|c| *c != '\n')
    }

    /// The column after the character at `at`.
    pub fn after(&self, at: Pos) -> usize {
        let offset = self.offset(at);
        if at.col >= self.len(at.line) { at.col } else { at.col + self.b.next_grapheme(offset) - offset }
    }

    /// The column of the character before `at`; the first one has none before it.
    pub fn before(&self, at: Pos) -> usize {
        if at.col == 0 { 0 } else { self.b.prev_grapheme(self.offset(at)).saturating_sub(self.b.line_start(at.line)) }
    }

    /// The whole character at `at`.
    pub fn cluster(&self, at: Pos) -> String {
        let start = self.offset(at);
        self.b.slice(start..start + self.after(at) - at.col)
    }

    /// The last character of a line, or its start when it is empty.
    pub fn last_col(&self, line: usize) -> usize {
        self.before(Pos::new(line, self.len(line)))
    }

    /// `at` moved to a line and a character that are there.
    pub fn clamp(&self, at: Pos, past_end: bool) -> Pos {
        if at.line > self.last {
            return self.clamp(Pos::new(self.last, at.col), past_end);
        }
        let len = self.len(at.line);
        if at.col >= len {
            return Pos::new(at.line, if past_end { len } else { self.last_col(at.line) });
        }
        let start = self.b.line_start(at.line);
        Pos::new(at.line, self.b.snap(start + at.col).max(start) - start)
    }

    pub fn next(&self, at: &mut Pos) -> Step {
        let len = self.len(at.line);
        if at.col < len {
            at.col = self.after(*at);
            return if at.col < len { Step::Char } else { Step::End };
        }
        if at.line >= self.last {
            return Step::Over;
        }
        *at = Pos::new(at.line + 1, 0);
        Step::Line
    }

    pub fn prev(&self, at: &mut Pos) -> Step {
        if at.col > 0 {
            at.col = self.before(*at);
            return Step::Char;
        }
        if at.line == 0 {
            return Step::Over;
        }
        *at = Pos::new(at.line - 1, self.len(at.line - 1));
        Step::Line
    }

    /// As [`Self::next`], but the end of a line that is not empty does not count.
    pub fn next_char(&self, at: &mut Pos) -> Step {
        match self.next(at) {
            Step::End => self.next(at),
            Step::Line if at.col > 0 => self.next(at),
            step => step,
        }
    }

    /// As [`Self::prev`], but the end of a line that is not empty does not count.
    pub fn prev_char(&self, at: &mut Pos) -> Step {
        match self.prev(at) {
            Step::Line if at.col > 0 => self.prev(at),
            step => step,
        }
    }

    pub fn class(&self, at: Pos, big: bool) -> u8 {
        self.char(at).map_or(BLANK, |c| if big { class(c).min(1) } else { class(c) })
    }

    pub fn is_empty(&self, line: usize) -> bool {
        self.len(line) == 0
    }

    /// Whether there is nothing but white space in the line.
    pub fn is_blank(&self, line: usize) -> bool {
        self.b.indent(line, 1).is_none()
    }

    /// The first character of a line that is not white space; the last one when all are.
    pub fn first_char(&self, line: usize) -> Pos {
        let indent = self.b.indent_len(line);
        if indent < self.len(line) { Pos::new(line, indent) } else { Pos::new(line, self.last_col(line)) }
    }

    /// Bytes of white space at the start of the line.
    pub fn indent_len(&self, line: usize) -> usize {
        self.b.indent_len(line)
    }

    /// The display columns that the character at `at` takes: the first one and the one after the last. At
    /// the end of the line there is one more, where the cursor may stand.
    pub fn columns(&self, at: Pos) -> (usize, usize) {
        let first = self.b.column(self.offset(at), self.tab);
        let wide = if at.col < self.len(at.line) { cluster_width(&self.cluster(at), first, self.tab) } else { 1 };
        (first, first + wide.max(1))
    }

    /// The byte of the character that covers the display column, or the length of a line that ends before.
    pub fn at_column(&self, line: usize, column: usize) -> usize {
        if self.len(line) > LONG_LINE {
            return self.b.at_column(line, column, self.tab) - self.b.line_start(line);
        }
        let text = self.line(line);
        let at = pass_columns(&text, 0, column, self.tab).0;
        // What takes no columns belongs to the character before.
        if at >= text.len() || cluster_width(cluster_at(&text, at), 0, self.tab) > 0 { at } else { self.after(Pos::new(line, at)) }
    }

    pub fn tab(&self) -> usize {
        self.tab
    }

    /// The text from `from` up to `to`, with the line breaks between.
    pub fn slice(&self, from: Pos, to: Pos) -> String {
        self.b.slice(self.offset(from)..self.offset(to))
    }
}

/// Whether a word can hold this character: letters, digits and the underscore of any language.
pub fn is_word(c: char) -> bool {
    class(c) >= WORD
}

/// White space, signs, letters, and the scripts that do not put spaces between their words: where the
/// class changes, a word ends.
pub fn class(c: char) -> u8 {
    match c {
        ' ' | '\t' | '\0' => BLANK,
        '_' => WORD,
        '\x01'..='\x7f' => {
            if c.is_ascii_alphanumeric() {
                WORD
            } else {
                SIGN
            }
        }
        '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200b}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => BLANK,
        '\u{b5}' | '\u{aa}' | '\u{ba}' | '\u{c0}'..='\u{ff}' => WORD,
        '\u{80}'..='\u{bf}' => SIGN,
        '\u{2010}'..='\u{2060}' | '\u{20a0}'..='\u{27ff}' | '\u{2900}'..='\u{2e7f}' | '\u{3001}'..='\u{3020}' | '\u{ff01}'..='\u{ff0f}' => SIGN,
        '\u{2070}'..='\u{207f}' => 3,
        '\u{2080}'..='\u{2094}' => 4,
        '\u{2800}'..='\u{28ff}' => 5,
        '\u{3040}'..='\u{309f}' => 6,
        '\u{30a0}'..='\u{30ff}' => 7,
        '\u{ac00}'..='\u{d7a3}' => 8,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2fa1f}' => 9,
        '\u{1f000}'..='\u{1faff}' => 10,
        _ => WORD,
    }
}
