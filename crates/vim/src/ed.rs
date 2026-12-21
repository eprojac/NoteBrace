//! Vim and the editor around it while a key is worked on, and what all commands need of both.

use std::ops::{Deref, DerefMut, Range};

use notebrace_text::{Edit, Selections};

use crate::host::Host;
use crate::text::{Pos, Text};
use crate::{Mode, Vim};

/// Why a command did not work. Either way the rest of a macro is not played.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Fail {
    /// Nothing to say about it: there is no such word, or no such command.
    Beep,
    Say(String),
}

pub type Res<T = ()> = Result<T, Fail>;

pub fn say<T>(text: impl Into<String>) -> Res<T> {
    Err(Fail::Say(text.into()))
}

/// The display column that moves up and down aim for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    /// Where the cursor is.
    Here,
    Column(usize),
    /// The end of every line.
    End,
}

impl Default for Want {
    fn default() -> Self {
        Want::Column(0)
    }
}

pub struct Ed<'a> {
    pub v: &'a mut Vim,
    pub h: &'a mut dyn Host,
}

impl Deref for Ed<'_> {
    type Target = Vim;
    fn deref(&self) -> &Vim {
        self.v
    }
}

impl DerefMut for Ed<'_> {
    fn deref_mut(&mut self) -> &mut Vim {
        self.v
    }
}

impl Ed<'_> {
    pub fn text(&self) -> Text {
        let b = self.h.text();
        Text::new(b, self.v.place.open || self.v.below, self.h.options().tab_width)
    }

    /// Whether the cursor may stand behind the last character of a line.
    pub fn past_end(&self) -> bool {
        self.mode.is_visual() || matches!(self.mode, Mode::Insert | Mode::Replace) || self.once.is_some()
    }

    /// Makes changes, all at once and in ascending order. The first one of a command begins a step of undo.
    /// The carets stay in front of it; whoever calls says later where the cursor goes.
    pub fn change(&mut self, edits: Vec<Edit>) -> Res {
        let Some(first) = edits.first() else { return Ok(()) };
        let (at, text) = (first.range.start, self.text());
        self.begin(&text);
        if !self.h.edit(edits, Selections::caret(at)) {
            return Err(Fail::Beep);
        }
        self.v.place.seen(self.h.text());
        Ok(())
    }

    pub fn begin(&mut self, text: &Text) {
        if !self.step {
            // An operator on lines may leave the column of another line.
            let caret = |at: Pos| Selections::caret(text.buffer().clamp(text.offset(at)));
            if let Some(at) = self.v.step_at.take() {
                // Undo comes back there, and the cursor is where it is.
                self.h.set_carets(caret(at));
                self.h.begin();
                self.h.set_carets(caret(self.cur));
            } else {
                self.h.set_carets(caret(self.cur));
                self.h.begin();
            }
            self.step = true;
            let marks = self.place.marks();
            self.place.steps(text.buffer().rev()).done.push(marks);
        }
    }

    /// Ends the step of undo, if one was begun.
    pub fn finish_step(&mut self) {
        self.v.step_at = None;
        if std::mem::take(&mut self.step) {
            self.h.end();
            let rev = self.h.text().rev();
            self.place.steps.rev = rev;
            self.place.steps.undone.clear();
        }
    }

    pub fn replace(&mut self, range: Range<usize>, text: impl Into<String>) -> Res {
        self.change(vec![Edit::replace(range, text)])
    }

    /// Puts the text between two places of one line in place of what is there.
    pub fn replace_in_line(&mut self, line: usize, cols: Range<usize>, with: impl Into<String>) -> Res {
        let start = self.h.text().line_start(line);
        self.replace(start + cols.start..start + cols.end, with)
    }

    /// Takes whole lines out. The last line that is left takes over the missing line break of the end.
    pub fn delete_lines(&mut self, first: usize, last: usize) -> Res {
        let text = self.text();
        let range = line_range(&text, first, last);
        self.replace(range, "")?;
        self.v.shift_marks(first, last, None, -((last - first + 1) as isize));
        Ok(())
    }

    /// Puts lines, each with its line break, in front of `line`, which may be the one after the last.
    pub fn insert_lines(&mut self, line: usize, lines: &str) -> Res {
        let text = self.text();
        let count = lines.matches('\n').count();
        if line > text.last() {
            let lines = lines.strip_suffix('\n').unwrap_or(lines);
            self.replace(text.end()..text.end(), format!("\n{lines}"))?;
        } else {
            self.replace(text.start(line)..text.start(line), lines)?;
        }
        self.v.shift_marks(line, usize::MAX, Some(count as isize), 0);
        Ok(())
    }

    /// The cursor at the first character of its line that is not white space.
    pub fn onto_first_char(&mut self) {
        self.cur = self.text().first_char(self.cur.line);
        self.want = Want::Here;
    }

    /// The column that moves up and down keep.
    pub fn wanted(&mut self, text: &Text) -> Want {
        if let Some(want) = self.start_want.filter(|_| self.want == Want::Here && self.mode.is_visual()) {
            self.want = want;
        }
        if self.want == Want::Here {
            let (first, after) = text.columns(text.clamp(self.cur, true));
            // The cursor stands on the last column of a tab, but on the first one at the start of what is selected.
            let behind = self.mode == Mode::Normal || self.mode.is_visual() && self.cur > self.anchor;
            let on_tab = text.char(self.cur) == Some('\t') && behind && self.once.is_none();
            self.want = Want::Column(if on_tab { after - 1 } else { first });
        }
        self.want
    }

    /// The cursor in another line, at the column it aims for.
    pub fn onto_line(&mut self, text: &Text, line: usize) {
        let want = self.wanted(text);
        self.cur = self.in_column(text, line, want);
    }

    pub fn in_column(&self, text: &Text, line: usize, want: Want) -> Pos {
        let col = match want {
            Want::Column(column) => text.at_column(line, column),
            _ => text.len(line),
        };
        text.clamp(Pos::new(line, col), self.past_end())
    }

    /// Remembers where the text was changed, for `` `. ``.
    pub fn touched(&mut self, at: Pos) {
        self.place.change = Some(at);
    }

    /// What the last change was about, for `` `[ `` and `` `] ``.
    pub fn set_changed(&mut self, start: Pos, end: Pos) {
        self.place.start = Some(start);
        self.place.end = Some(end);
    }
}

/// The bytes of whole lines, with a line break that goes with them.
pub fn line_range(text: &Text, first: usize, last: usize) -> Range<usize> {
    let b = text.buffer();
    if last < text.last() || first == 0 {
        return text.start(first)..if last < text.last() { text.start(last + 1) } else { b.len() };
    }
    // The line before keeps the line break of the last one, if there is any.
    b.line_end(first - 1)..b.line_end(last)
}
