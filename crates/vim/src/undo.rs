//! Undo and redo, and where the cursor goes with them.

use std::ops::Range;

use crate::ed::{Ed, Res, Want, say};
use crate::marks::Marks;
use crate::text::{Pos, Text};

impl Ed<'_> {
    pub fn undo(&mut self, count: usize) -> Res {
        // What a register played before it is a step of its own now.
        self.finish_step();
        self.want = Want::Here;
        for done in 0..count {
            let before = self.text();
            let Some(range) = self.h.undo() else {
                return if done == 0 { say("There is nothing more to undo") } else { Ok(()) };
            };
            self.leave_mark();
            let stood = self.h.carets().newest().head;
            let mut after = self.place.marks();
            let steps = self.place.steps(before.buffer().rev());
            let marks = steps.done.pop().unwrap_or_default();
            // Redo gives the step back what undo needs of it.
            after.change = marks.change;
            steps.undone.push((stood, after));
            let text = self.text();
            self.went_back(&before, range, place(&text, stood));
            self.place.bring_back(&marks);
        }
        Ok(())
    }

    pub fn redo_undone(&mut self, count: usize) -> Res {
        self.finish_step();
        self.want = Want::Here;
        for done in 0..count {
            let before = self.text();
            let Some(range) = self.h.redo() else {
                return if done == 0 { say("There is nothing more to redo") } else { Ok(()) };
            };
            self.leave_mark();
            // The cursor goes to where it was before the change, and not after it.
            let (mut now, head) = (self.place.marks(), self.h.carets().newest().head);
            let steps = self.place.steps(before.buffer().rev());
            let (stood, mut marks) = steps.undone.pop().unwrap_or_else(|| (head, Marks::default()));
            now.change = marks.change.take();
            steps.done.push(now);
            // Where the cursor stood is a line and a column of the text before.
            self.went_back(&before, range, place(&before, stood));
            self.place.bring_back(&marks);
        }
        Ok(())
    }

    /// The cursor goes to where the change was made, or else to its first line. Where it stood before the
    /// change is `None` when that is gone with the last lines.
    fn went_back(&mut self, before: &Text, range: Range<usize>, stood: Option<Pos>) {
        // Whether the text ends with a line break is as it was then.
        self.v.place.open = false;
        self.v.place.seen(self.h.text());
        self.place.steps.rev = self.place.rev;
        let text = self.text();
        let (start, end) = (text.pos(range.start), text.pos(range.end));
        let (mut first, mut last) = (start.line, end.line);
        let (gone, stood) = match stood.filter(|stood| stood.line <= text.last()) {
            Some(stood) => (false, stood),
            None => (true, Pos::default()),
        };
        if start.col == 0 && end.col == 0 && stood.line < last {
            // Whole lines.
            last = last.saturating_sub(1).max(first);
        }
        let same = |line: usize| before.buffer().line(line) == text.buffer().line(line);
        // Lines that came back at the end: the change is said to begin in the line in front of them.
        let marked = first;
        if start.col > 0 && start.col == text.len(first) && same(first) {
            first += 1;
        }
        let marked = if range.end >= text.buffer().line_end(text.last()) { marked } else { first };
        let added = text.count() as isize - before.count() as isize;
        if added != 0 {
            // The marks in the lines that were changed go away with them.
            let after = (last + 1).saturating_add_signed(-added);
            if after > first {
                self.v.shift_marks(first, after - 1, None, added);
            } else {
                self.v.shift_marks(first, usize::MAX, Some(added), 0);
            }
        }
        let lines = last + 1 - first.min(last + 1);
        // Vim goes back to where the cursor stood if that is in the lines that changed, in the one above them
        // or in the one below them.
        let near = (first..=first + lines + 1).contains(&(stood.line + 1));
        let mut to = if gone || !near { Pos::new(first, LINE) } else { stood };
        if !gone && (stood.line + 1 == to.line || to.line == stood.line) {
            to = stood;
        }
        self.touched(Pos::new(first, 0));
        self.set_changed(Pos::new(marked.min(text.last()), 0), Pos::new(last.max(first).min(text.last()), 0));
        if to.col == LINE {
            self.cur.line = to.line.min(text.last());
            self.onto_first_char();
        } else {
            // After Ctrl-O the cursor may stay behind the end of the line, where typing goes on.
            self.cur = text.clamp(to, self.once.is_some());
        }
    }
}

/// Stands for the first character of a line that is not white space.
const LINE: usize = usize::MAX;

/// An offset as a line and a column, unless it is behind the last line.
fn place(text: &Text, offset: usize) -> Option<Pos> {
    let b = text.buffer();
    (offset <= b.len() && b.line_of(offset) <= text.last()).then(|| text.pos(b.clamp(offset)))
}
