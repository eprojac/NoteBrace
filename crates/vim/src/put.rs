//! Putting registers into the text.

use notebrace_text::{Edit, cluster_at, cluster_width, column_of};

use crate::Mode;
use crate::ed::{Ed, Res, Want};
use crate::marks::Area;
use crate::normal::Cmd;
use crate::operate::Op;
use crate::register::{Kind, Register};
use crate::repeat::Redo;
use crate::text::{Pos, Text};

/// Where a register goes, and how.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    pub forward: bool,
    pub count: usize,
    /// Whatever the register holds goes in as lines.
    pub lines: bool,
    /// Lines divide the line they are put into.
    pub split: bool,
    /// A piece of one line goes into each line down to this one.
    pub down_to: Option<usize>,
}

impl Ed<'_> {
    /// `p` and `P`
    pub fn put_command(&mut self, cmd: &Cmd) -> Res {
        self.set_redo(cmd);
        let cur = self.cur;
        self.set_changed(cur, cur);
        let register = self.register_or_say(self.reg)?;
        self.put(&register, &How { forward: cmd.key == 'p', count: cmd.times(), ..How::default() })
    }

    fn put(&mut self, register: &Register, how: &How) -> Res {
        let kind = if how.lines { Kind::Lines } else { register.kind };
        self.want = Want::Here;
        match kind {
            Kind::Lines => self.put_lines(register, how),
            Kind::Block(width) => self.put_block(register, width, how),
            Kind::Chars if register.text.contains('\n') => self.put_several(register, how),
            Kind::Chars => self.put_chars(&register.text, how),
        }
    }

    /// Where characters go: in front of the cursor, or behind its character.
    fn place_for_chars(&self, text: &Text, forward: bool) -> Pos {
        if forward { Pos::new(self.cur.line, text.after(self.cur)) } else { self.cur }
    }

    fn put_chars(&mut self, new: &str, how: &How) -> Res {
        let text = self.text();
        let at = self.place_for_chars(&text, how.forward);
        let new = new.repeat(how.count);
        let mut edits = vec![Edit::insert(text.offset(at), new.clone())];
        let mut last = at.line;
        if let Some(down_to) = how.down_to.filter(|line| *line > at.line) {
            let column = text.columns(at).0;
            for line in at.line + 1..=down_to.min(text.last()) {
                let col = text.at_column(line, column);
                if text.columns(Pos::new(line, col)).0 == column {
                    edits.push(Edit::insert(text.start(line) + col, new.clone()));
                }
                last = line;
            }
        }
        if new.is_empty() {
            self.set_changed(self.cur, self.cur);
            return Ok(());
        }
        self.change(edits)?;
        let text = self.text();
        let end = Pos::new(at.line, at.col + new.len());
        self.cur = if self.once.is_some() { end } else { Pos::new(at.line, text.before(end)) };
        self.touched(Pos::new(last, at.col));
        self.set_changed(at, Pos::new(at.line, text.before(end)));
        Ok(())
    }

    /// Characters with line breaks between them.
    fn put_several(&mut self, register: &Register, how: &How) -> Res {
        let text = self.text();
        let at = self.place_for_chars(&text, how.forward);
        let new = register.text.repeat(how.count);
        self.replace(text.offset(at)..text.offset(at), new.clone())?;
        let added = new.matches('\n').count();
        self.v.shift_marks(at.line + 1, usize::MAX, Some(added as isize), 0);
        let len = register.text.rsplit('\n').next().map_or(0, str::len);
        self.touched(at);
        let text = self.text();
        let end = Pos::new(at.line + added, len);
        let start = if new.starts_with('\n') { self.cur } else { at };
        self.set_changed(start, if len > 0 { Pos::new(end.line, text.before(end)) } else { end });
        self.cur = at;
        Ok(())
    }

    fn put_lines(&mut self, register: &Register, how: &How) -> Res {
        let mut text = self.text();
        let mut forward = how.forward;
        if how.split {
            // The line breaks where the register goes.
            let at = self.place_for_chars(&text, forward);
            self.replace(text.offset(at)..text.offset(at), "\n")?;
            self.v.shift_marks(at.line + 1, usize::MAX, Some(1), 0);
            text = self.text();
            forward = true;
        }
        let fold = self.h.folded(self.cur.line);
        let line = if forward { fold.end.saturating_sub(1).min(text.last()).max(self.cur.line) + 1 } else { fold.start.min(self.cur.line) };
        let mut lines = register.text.clone();
        if !lines.ends_with('\n') || register.kind != Kind::Lines {
            lines.push('\n');
        }
        let count = lines.matches('\n').count() * how.count;
        self.insert_lines(line, &lines.repeat(how.count))?;
        self.touched(Pos::new(line, 0));
        let text = self.text();
        let end = line + count - 1;
        self.set_changed(Pos::new(line, 0), Pos::new(end, text.last_col(end)));
        self.cur.line = line;
        self.onto_first_char();
        Ok(())
    }

    fn put_block(&mut self, register: &Register, width: usize, how: &How) -> Res {
        let text = self.text();
        let first = self.cur.line;
        let (start, after) = text.columns(self.cur);
        let column = if how.forward && text.char(self.cur).is_some() { after } else { start };
        let (mut edits, mut added, mut last) = (Vec::new(), String::new(), Pos::default());
        let mut at_first = self.cur.col;
        for (i, part) in register.text.split('\n').enumerate() {
            let line = first + i;
            let exists = line <= text.last();
            let old = if exists { text.line(line).into_owned() } else { String::new() };
            let (mut at, mut vcol, mut wide) = (0, 0, 0);
            while vcol < column && at < old.len() {
                let cluster = cluster_at(&old, at);
                wide = cluster_width(cluster, vcol, text.tab());
                vcol += wide;
                at += cluster.len();
            }
            let short = at >= old.len();
            // Spaces fill up what is missing, and stand for a tab that the block goes into.
            let (mut before, mut behind, mut taken) = (column.saturating_sub(vcol), 0, 0);
            if vcol > column {
                behind = vcol - column;
                before = wide - behind;
                if old.get(..at).is_some_and(|old| old.ends_with('\t')) {
                    (at, taken) = (at - 1, 1);
                } else {
                    at = text.before(Pos::new(line, at));
                    (before, behind) = (before, 0);
                }
            }
            let columns = column_of(part, part.len(), text.tab());
            let fill = width.saturating_sub(columns);
            let mut new = " ".repeat(before);
            let mut len = 0;
            for n in 0..how.count {
                new.push_str(part);
                len += part.len() + fill;
                if n + 1 < how.count || !short {
                    new.extend(std::iter::repeat_n(' ', fill));
                }
            }
            new.extend(std::iter::repeat_n(' ', behind));
            if i == 0 {
                at_first = at + before;
            }
            last = Pos::new(line, at + before + behind + len);
            if exists {
                let start = text.start(line) + at;
                edits.push(Edit::replace(start..start + taken, new));
            } else {
                added.push('\n');
                added.push_str(&new);
            }
        }
        if !added.is_empty() {
            // The last line may get its part and more lines behind it in one place.
            match edits.last_mut().filter(|edit| edit.range.end == text.end()) {
                Some(edit) => edit.text.push_str(&added),
                None => edits.push(Edit::insert(text.end(), added)),
            }
        }
        self.change(edits)?;
        self.touched(Pos::new(first, 0));
        last.col = self.text().before(last);
        self.set_changed(Pos::new(first, at_first), last);
        self.cur = Pos::new(first, at_first);
        Ok(())
    }

    /// `p` and `P` over what is selected, which `p` keeps in its place.
    pub fn put_over(&mut self, cmd: &Cmd) -> Res {
        let name = self.reg;
        let register = self.register_or_say(name);
        let (mode, count) = (self.mode, cmd.times());
        let all = self.text().count();
        self.reg = (cmd.key == 'P').then_some('_');
        let mut span = self.visual_span(Op::Delete);
        // What `.` does is only to delete as much.
        let redo = Redo { reg: self.reg, keys: vec!['d'], area: self.last_size, ..Redo::default() };
        self.cur = span.start;
        self.want = Want::Here;
        let whole = span.lines && span.count() == all || self.h.text().is_empty();
        self.op_delete(&mut span, Op::Delete)?;
        self.cur = self.text().clamp(self.cur, false);
        let at = self.cur;
        let gone = self.place.start.unwrap_or(at);
        let forward = if mode == Mode::VisualLine { at.line < gone.line } else { at.col < gone.col };
        self.set_changed(at, at);
        let other_end = self.place.area.map_or(span.end.line, |area| area.end.line);
        self.place.area = Some(Area { mode, start: at, end: at, to_end: false });
        self.new_redo(redo);
        self.reg = None;
        let register = register?;
        let mut how = How { forward, count, ..How::default() };
        how.lines = mode == Mode::VisualLine;
        how.split = mode == Mode::Visual;
        if mode == Mode::VisualBlock {
            how.down_to = Some(span.end.line);
            if register.kind == Kind::Lines {
                // Lines go below the block, or above it.
                how.forward |= cmd.key == 'p';
                self.cur.line = if cmd.key == 'p' { other_end } else { span.start.line };
            }
        }
        self.put(&register, &how)?;
        if whole {
            self.drop_empty_line()?;
        }
        // Both marks were set above, and the put sets them again.
        let (start, end) = (self.place.start.unwrap_or(at), self.place.end.unwrap_or(at));
        self.place.area = Some(Area { mode, start, end, to_end: false });
        Ok(())
    }

    /// Where everything was replaced, the empty line that a text always has goes, if it is the last one: lines
    /// put below a block leave it above them, as in Vim.
    fn drop_empty_line(&mut self) -> Res {
        let text = self.text();
        let last = text.last();
        if last > 0 && text.is_empty(last) {
            self.delete_lines(last, last)?;
        }
        Ok(())
    }
}
