//! Places that Vim remembers: marks, the last change, what was selected, and the jumps between them.

use notebrace_text::{Bias, Buffer, Edit, map_offset};

use crate::ed::{Ed, Fail, Res, say};
use crate::operate::LINE_END;
use crate::text::{Pos, Text};
use crate::{Mode, Vim, Want};

const JUMPS: usize = 100;

/// What was selected last, and whether `$` made a block reach to the end of every line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub mode: Mode,
    pub start: Pos,
    pub end: Pos,
    pub to_end: bool,
}

/// What is remembered for one text.
#[derive(Clone, Debug)]
pub struct Place {
    /// `a` to `z`.
    pub named: [Option<Pos>; 26],
    /// `'[` and `']`.
    pub start: Option<Pos>,
    pub end: Option<Pos>,
    /// `'.`
    pub change: Option<Pos>,
    /// `''`, and what it was before the last jump.
    pub jumped: Option<Pos>,
    pub jumped_before: Option<Pos>,
    pub area: Option<Area>,
    pub steps: Steps,
    /// The last line has no line break, so that an empty one at the end is a line.
    pub open: bool,
    /// The state of the text that all this belongs to.
    pub rev: u64,
}

/// What undo and redo bring back besides the text, as long as the text is in the state they left.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    pub rev: u64,
    /// The marks before each step.
    pub done: Vec<Marks>,
    /// Where the cursor was before each step that was undone, and the marks after it.
    pub undone: Vec<(usize, Marks)>,
}

/// The marks `a` to `z` that are set, and what was selected last.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    named: Vec<(usize, Pos)>,
    area: Option<Area>,
    /// Where the mark of the change goes when the step is undone, if not to its first line.
    pub change: Option<Pos>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub text: u64,
    pub path: Option<String>,
    pub at: Pos,
}

#[derive(Clone, Debug, Default)]
pub struct Jumps {
    pub list: Vec<Jump>,
    pub index: usize,
}

impl Default for Place {
    fn default() -> Self {
        // `''` leads to the start of the text before there was any jump.
        let jumped = Some(Pos::default());
        Self {
            named: [None; 26],
            start: None,
            end: None,
            change: None,
            jumped,
            jumped_before: None,
            area: None,
            steps: Steps::default(),
            open: false,
            rev: 0,
        }
    }
}

impl Place {
    pub fn seen(&mut self, b: &Buffer) {
        self.open |= b.line_len(b.line_count() - 1) > 0 || b.is_empty();
        self.rev = b.rev();
    }

    pub fn marks(&self) -> Marks {
        let named = self.named.iter().enumerate().filter_map(|(i, mark)| Some((i, (*mark)?))).collect();
        Marks { named, area: self.area, change: None }
    }

    pub fn bring_back(&mut self, marks: &Marks) {
        for (i, mark) in self.named.iter_mut().enumerate() {
            *mark = marks.named.iter().find(|(name, _)| *name == i).map(|(_, at)| *at).or(*mark);
        }
        self.area = marks.area.or(self.area);
        self.change = marks.change.or(self.change);
    }

    /// The steps that lead to the text as it is now.
    pub fn steps(&mut self, rev: u64) -> &mut Steps {
        if self.steps.rev != rev {
            self.steps = Steps { rev, ..Steps::default() };
        }
        &mut self.steps
    }

    /// The marks that go away with their line, and those that stay for the one that takes its place.
    fn all(&mut self) -> (impl Iterator<Item = &mut Option<Pos>>, impl Iterator<Item = &mut Pos>) {
        let area = self.area.iter_mut().flat_map(|a| [&mut a.start, &mut a.end]);
        (self.named.iter_mut().chain([&mut self.change, &mut self.jumped, &mut self.jumped_before]), area)
    }
}

impl Vim {
    /// Lines were moved by `by`, or taken out when that is `None`; what comes after them moves by `rest`.
    pub fn shift_marks(&mut self, first: usize, last: usize, by: Option<isize>, rest: isize) {
        let moved = |line: usize| match by {
            Some(by) if (first..=last).contains(&line) => Some(line.saturating_add_signed(by)),
            None if (first..=last).contains(&line) => None,
            _ if line > last => Some(line.saturating_add_signed(rest)),
            _ => Some(line),
        };
        let (gone, kept) = self.place.all();
        for mark in gone {
            *mark = mark.and_then(|at| Some(Pos::new(moved(at.line)?, at.col)));
        }
        for at in kept {
            at.line = moved(at.line).unwrap_or(first);
        }
        let text = self.text_id;
        for jump in self.jumps.list.iter_mut().filter(|jump| jump.text == text) {
            jump.at.line = moved(jump.at.line).unwrap_or(first);
        }
        for jump in self.files.values_mut().filter(|jump| jump.text == text) {
            jump.at.line = moved(jump.at.line).unwrap_or(jump.at.line);
        }
    }

    /// What stood in `line` is in another line now, `by` bytes further.
    pub fn shift_columns(&mut self, line: usize, to: usize, by: isize) {
        let (gone, kept) = self.place.all();
        let moved = |at: &mut Pos| {
            if at.line == line {
                *at = Pos::new(to, at.col.saturating_add_signed(by));
            }
        };
        gone.flatten().chain(kept).for_each(moved);
        let text = self.text_id;
        let jumps = self.jumps.list.iter_mut().chain(self.files.values_mut());
        jumps.filter(|jump| jump.text == text).for_each(|jump| moved(&mut jump.at));
    }

    /// Something else changed the text: everything remembered in it goes with the characters.
    pub fn follow(&mut self, id: u64, before: &Buffer, after: &Buffer, edits: &[Edit]) {
        let (old, new) = (Text::new(before, true, 1), Text::new(after, true, 1));
        let moved = |at: &mut Pos| {
            let there = Pos::new(at.line.min(old.last()), at.col);
            *at = new.pos(map_offset(edits, old.offset(there), Bias::Before));
        };
        let place = if id == self.text_id { Some(&mut self.place) } else { self.places.get_mut(&id) };
        if let Some(place) = place {
            let (gone, kept) = place.all();
            gone.flatten().chain(kept).for_each(moved);
        }
        let jumps = self.jumps.list.iter_mut().chain(self.files.values_mut());
        jumps.filter(|jump| jump.text == id).for_each(|jump| moved(&mut jump.at));
    }

    /// Where a mark of this text is. It may be in a line that is not there any more.
    pub fn place_of(&self, name: char) -> Option<Pos> {
        let place = &self.place;
        let area = place.area.map(|a| {
            let (start, end) = (a.start.min(a.end), a.start.max(a.end));
            if a.mode == Mode::VisualLine { (Pos::new(start.line, 0), Pos::new(end.line, LINE_END)) } else { (start, end) }
        });
        match name {
            'a'..='z' => place.named.get(name as usize - 'a' as usize).copied().flatten(),
            'A'..='Z' => self.files.get(&name).filter(|jump| jump.text == self.text_id).map(|jump| jump.at),
            '\'' | '`' => place.jumped,
            '[' => place.start,
            ']' => place.end,
            '.' => place.change,
            '<' => area.map(|(start, _)| start),
            '>' => area.map(|(_, end)| end),
            _ => None,
        }
    }
}

impl Ed<'_> {
    /// Remembers the place before a jump.
    pub fn leave_mark(&mut self) {
        self.place.jumped_before = self.place.jumped;
        self.place.jumped = Some(self.cur);
        self.note_jump();
    }

    /// Puts the place of the cursor at the end of the list of jumps.
    pub fn note_jump(&mut self) {
        let jump = Jump { text: self.text_id, path: self.h.path(), at: self.cur };
        if self.jumps.list.len() == JUMPS {
            self.jumps.list.remove(0);
        }
        self.jumps.list.push(jump);
        self.jumps.index = self.jumps.list.len();
    }

    /// After a command: a jump that led nowhere does not count for `''`.
    pub fn settle_mark(&mut self) {
        if self.mode.is_typing() {
            // The command goes on until Escape.
            return;
        }
        if self.place.jumped_before.is_some() && (self.place.jumped.is_none() || self.place.jumped == Some(self.cur)) {
            self.place.jumped = self.place.jumped_before;
        }
        self.place.jumped_before = None;
    }

    /// `m`
    pub fn set_mark(&mut self, name: char) -> Res {
        let at = self.cur;
        match name {
            'a'..='z' => self.place.named.iter_mut().skip(name as usize - 'a' as usize).take(1).for_each(|mark| *mark = Some(at)),
            'A'..='Z' => {
                let jump = Jump { text: self.text_id, path: self.h.path(), at };
                self.files.insert(name, jump);
            }
            _ => return Err(Fail::Beep),
        }
        Ok(())
    }

    pub fn mark_or_say(&self, name: char) -> Res<Pos> {
        match self.place_of(name) {
            Some(at) if at.line <= self.text().last() => Ok(at),
            Some(_) => say("The line of this mark is gone"),
            None => say(format!("The mark {name} is not set")),
        }
    }

    /// Goes `by` jumps back or forth, maybe to another text.
    pub fn jump(&mut self, by: isize) -> Res {
        if self.mode.is_visual() {
            return Err(Fail::Beep);
        }
        self.tidy_jumps();
        let steps = |index: usize, len: usize| index.checked_add_signed(by).filter(|to| *to < len);
        if steps(self.jumps.index, self.jumps.list.len()).is_none() {
            return Err(Fail::Beep);
        }
        if self.jumps.index == self.jumps.list.len() {
            // The first step back: the place it starts from comes to the end of the list.
            self.leave_mark();
            self.jumps.index -= 1;
        }
        let Some((to, jump)) = steps(self.jumps.index, self.jumps.list.len()).and_then(|to| Some((to, self.jumps.list.get(to)?.clone()))) else {
            return Err(Fail::Beep);
        };
        self.jumps.index = to;
        if jump.text != self.text_id {
            return self.open_at(&jump);
        }
        if jump.at.line > self.text().last() {
            // The line is gone, and there is none in its place.
            return Err(Fail::Beep);
        }
        self.cur = self.text().clamp(jump.at, false);
        self.want = Want::Here;
        Ok(())
    }

    /// Of the jumps from one line only the last one is kept.
    fn tidy_jumps(&mut self) {
        let (list, index) = (std::mem::take(&mut self.jumps.list), self.jumps.index);
        let again = |i: usize, jump: &Jump| list.iter().skip(i + 1).any(|later| later.text == jump.text && later.at.line == jump.at.line);
        let kept: Vec<bool> = list.iter().enumerate().map(|(i, jump)| !again(i, jump)).collect();
        self.jumps.index = kept.iter().take(index).filter(|kept| **kept).count();
        self.jumps.list = list.into_iter().zip(kept).filter_map(|(jump, kept)| kept.then_some(jump)).collect();
    }

    /// Goes to a place in another file, and goes on there.
    pub fn open_at(&mut self, jump: &Jump) -> Res {
        let Some(path) = &jump.path else { return say("That text is not open any more") };
        let args = serde_json::json!({ "path": path, "line": jump.at.line + 1, "column": jump.at.col + 1 });
        self.run("go.place", args)?;
        self.ran = false;
        self.sync_in();
        Ok(())
    }

    /// Runs a command of the editor that goes to another text or far away in this one: a jump, which
    /// Ctrl-O comes back from.
    pub fn run_jump(&mut self, command: &str, args: serde_json::Value) -> Res {
        self.note_jump();
        self.run(command, args)
    }
}
