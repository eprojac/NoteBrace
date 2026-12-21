//! Operators: what they work on, and what they do with it.

use std::ops::Range;

use notebrace_text::{Edit, indent_columns, indent_text};
use serde_json::json;

use crate::block::{Block, Cut, piece};
use crate::ed::{Ed, Fail, Res, Want, line_range};
use crate::marks::Area;
use crate::normal::Cmd;
use crate::register::{Kind, Register};
use crate::text::{Pos, Text};
use crate::{Mode, keys};

/// The column of the end of a line, whatever its length: as far as a mark goes.
pub const LINE_END: usize = i32::MAX as usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Delete,
    Change,
    Yank,
    ShiftRight,
    ShiftLeft,
    SwapCase,
    Lower,
    Upper,
    Comment,
    Reindent,
    Join,
    Replace,
    Insert,
    Append,
    Add,
    Subtract,
}

impl Op {
    /// The operator of a key, or of `g` and a key.
    pub fn of(key: char, sub: char) -> Option<Op> {
        Some(match (key, sub) {
            ('d', _) => Op::Delete,
            ('c', _) => Op::Change,
            ('y', _) => Op::Yank,
            ('>', _) => Op::ShiftRight,
            ('<', _) => Op::ShiftLeft,
            ('=', _) => Op::Reindent,
            ('g', '~') => Op::SwapCase,
            ('g', 'u') => Op::Lower,
            ('g', 'U') => Op::Upper,
            ('g', 'c') => Op::Comment,
            _ => return None,
        })
    }

    /// Its keys, of those that take a motion.
    pub fn keys(self) -> &'static str {
        const KEYS: [(Op, &str); 9] = [
            (Op::Delete, "d"),
            (Op::Change, "c"),
            (Op::ShiftRight, ">"),
            (Op::ShiftLeft, "<"),
            (Op::SwapCase, "g~"),
            (Op::Lower, "gu"),
            (Op::Upper, "gU"),
            (Op::Comment, "gc"),
            (Op::Reindent, "="),
        ];
        KEYS.iter().find(|(op, _)| *op == self).map_or("", |(_, keys)| keys)
    }

    /// Whole lines, whatever the motion says.
    fn takes_lines(self) -> bool {
        matches!(self, Op::ShiftLeft | Op::ShiftRight | Op::Reindent | Op::Join | Op::Comment)
    }
}

/// An operator that waits for its motion.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Waiting {
    pub op: Op,
    pub start: Pos,
    /// `v`, `V` or Ctrl-V after the operator: how to take the motion.
    pub force: Option<char>,
}

/// What a motion says about the text that it goes over.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Moved {
    pub lines: bool,
    pub inclusive: bool,
    /// The end is what is meant, also when it is the start of a line.
    pub exact: bool,
}

/// What an operator works on: from the start to the end, which belongs to it when it is inclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
    pub lines: bool,
    pub inclusive: bool,
    pub block: Option<Block>,
    pub visual: bool,
    pub forced: bool,
}

impl Span {
    pub fn of_lines(first: usize, last: usize) -> Self {
        let (start, end) = (Pos::new(first, 0), Pos::new(last, 0));
        Self { start, end, lines: true, inclusive: false, block: None, visual: false, forced: false }
    }

    pub fn count(&self) -> usize {
        self.end.line - self.start.line + 1
    }

    pub fn is_empty(&self) -> bool {
        !self.lines && !self.inclusive && self.start == self.end
    }

    /// The bytes of a piece of text that is neither lines nor a block.
    fn range(&self, text: &Text) -> Range<usize> {
        let end = if self.inclusive { Pos::new(self.end.line, text.after(self.end)) } else { self.end };
        let start = text.offset(self.start);
        start..text.offset(end).max(start)
    }
}

impl Ed<'_> {
    /// The text between the operator and where the motion went.
    pub fn span(&mut self, waiting: &Waiting, moved: Moved) -> Span {
        let text = self.text();
        let cur = text.clamp(self.cur, true);
        let (mut start, mut end) = if waiting.start < cur { (waiting.start, cur) } else { (cur, waiting.start) };
        let mut span =
            Span { start, end, lines: moved.lines, inclusive: moved.inclusive, block: None, visual: false, forced: waiting.force.is_some() };
        match waiting.force {
            Some('v') => {
                span.inclusive = !moved.lines && !moved.inclusive;
                span.lines = false;
            }
            Some('V') => span.lines = true,
            Some(_) => {
                let to_end = self.want == Want::End;
                self.place.area = Some(Area { mode: Mode::VisualBlock, start: waiting.start, end: cur, to_end });
                let motion = !moved.lines && !moved.inclusive;
                if motion && start == end && matches!(waiting.op, Op::Delete | Op::Change) {
                    return Span { lines: false, ..span };
                }
                let mut span = self.block_span(&text, start, end, to_end, false);
                if motion && waiting.op == Op::Yank {
                    span.end.col = text.before(span.end);
                }
                return span;
            }
            None => {}
        }
        if span.lines {
            // A fold that is closed goes as a whole.
            start.line = self.h.folded(start.line).start;
            end.line = self.h.folded(end.line).end.saturating_sub(1).min(text.last()).max(end.line);
            (span.start, span.end) = (start, end);
        } else if !span.inclusive && !moved.exact && end.col == 0 && span.count() > 1 {
            span.end = Pos::new(end.line - 1, text.last_col(end.line - 1));
            if start.col <= text.indent_len(start.line) {
                span.lines = true;
            } else if !text.is_empty(end.line - 1) {
                span.inclusive = true;
                span.start = span.start.min(span.end);
            }
        }
        span
    }

    fn block_span(&mut self, text: &Text, start: Pos, end: Pos, to_end: bool, visual: bool) -> Span {
        let (a, b) = (text.columns(text.clamp(start, true)), text.columns(text.clamp(end, true)));
        let mut block = Block { first: a.0.min(b.0), last: a.1.max(b.1) - 1, to_end };
        if let Some(width) = self.redo_area.map(|area| area.columns) {
            block = Block { first: a.0, last: a.0 + width.max(1) - 1, to_end };
        }
        if to_end {
            let ends = (start.line..=end.line).map(|line| text.columns(Pos::new(line, text.len(line))).0);
            block.last = ends.max().unwrap_or(0).max(block.first);
        }
        let start = Pos::new(start.line, text.at_column(start.line, block.first));
        let end = Pos::new(end.line, text.at_column(end.line, block.last));
        let (start, end) = (text.clamp(start, true), text.clamp(end, true));
        Span { start, end, lines: false, inclusive: true, block: Some(block), visual, forced: false }
    }

    /// What is selected, which ends with this.
    pub fn visual_span(&mut self, op: Op) -> Span {
        let text = self.text();
        let (mode, to_end) = (self.mode, self.want == Want::End);
        let (mut anchor, cur) = (text.clamp(self.anchor, true), text.clamp(self.cur, true));
        if mode == Mode::VisualLine && self.redo_area.is_none() {
            anchor.col = 0;
        }
        let (mut start, mut end) = if anchor < cur { (anchor, cur) } else { (cur, anchor) };
        self.leave_visual();
        if mode == Mode::VisualBlock {
            let span = self.block_span(&text, start, end, to_end, true);
            self.last_size = span.block.map(|block| Size { mode, lines: span.count(), columns: block.last + 1 - block.first, to_end });
            return span;
        }
        let width = if start.line == end.line { text.columns(end).1 - text.columns(start).0 } else { text.columns(end).1 };
        self.last_size = Some(Size { mode, lines: end.line - start.line + 1, columns: width, to_end });
        let lines = mode == Mode::VisualLine;
        let mut inclusive = true;
        if lines {
            start.line = self.h.folded(start.line).start;
            end.line = self.h.folded(end.line).end.saturating_sub(1).min(text.last()).max(end.line);
        } else if end.col >= text.len(end.line) {
            inclusive = false;
            // The line break belongs to it.
            if !op.takes_lines() && end.line < text.last() {
                end = Pos::new(end.line + 1, 0);
            }
        }
        Span { start, end, lines, inclusive, block: None, visual: true, forced: false }
    }

    pub fn operate(&mut self, op: Op, mut span: Span, cmd: &Cmd) -> Res {
        self.want = Want::Here;
        self.cur = span.start;
        let empty = span.is_empty();
        let amount = if span.visual { cmd.count.max(1) } else { 1 };
        match op {
            Op::Delete if empty => {}
            Op::Yank => self.op_yank(&span),
            Op::Delete => self.op_delete(&mut span, op)?,
            Op::Change => return self.op_change(span),
            Op::ShiftLeft | Op::ShiftRight => {
                self.op_shift(&span, op == Op::ShiftLeft, amount)?;
                self.cur.line = span.start.line;
                if span.block.is_none() {
                    self.onto_first_char();
                } else if self.cur.col > self.text().len(self.cur.line) {
                    // Behind the end of the line that got shorter the cursor goes to its start.
                    self.cur.col = 0;
                }
            }
            Op::SwapCase | Op::Lower | Op::Upper => self.op_case(op, &span)?,
            Op::Comment => self.op_comment(&span)?,
            Op::Reindent => self.op_lines("lines.reindent", &span)?,
            Op::Join => {
                let count = span.count().max(2);
                if span.start.line + count - 1 > self.text().last() {
                    return Err(Fail::Beep);
                }
                self.join(span.start.line, count, true)?;
            }
            Op::Replace => self.op_replace(&span, cmd.arg)?,
            Op::Add | Op::Subtract => self.op_add(&span, op == Op::Subtract, amount)?,
            Op::Insert | Op::Append => return self.op_insert(span, op == Op::Append, cmd.count.max(1)),
        }
        self.cur = self.text().clamp(self.cur, self.once.is_some());
        Ok(())
    }

    /// What the span holds, as a register keeps it.
    pub fn cut(&self, text: &Text, span: &Span) -> Register {
        if let Some(block) = &span.block {
            let mut lines = Vec::new();
            for line in span.start.line..=span.end.line {
                let piece = piece(text, line, block, Cut::Yank);
                let middle = text.slice(Pos::new(line, piece.start), Pos::new(line, piece.end_byte()));
                let mut part = format!("{:1$}{middle}", "", piece.before);
                part.extend(std::iter::repeat_n(' ', piece.after));
                lines.push(part);
            }
            let width = block.last + 1 - block.first;
            let width = if block.to_end && width > 1 { width - 1 } else { width };
            return Register::new(Kind::Block(width), lines.join("\n"));
        }
        let b = text.buffer();
        if span.lines {
            let mut lines = b.slice(text.start(span.start.line)..b.line_end(span.end.line));
            lines.push('\n');
            return Register::new(Kind::Lines, lines);
        }
        // From the start of a line up to the start of another is kept as whole lines.
        let lines = !span.inclusive && !span.visual && span.start.col == 0 && span.end.col == 0 && span.count() > 1;
        Register::new(if lines { Kind::Lines } else { Kind::Chars }, b.slice(span.range(text)))
    }

    fn op_yank(&mut self, span: &Span) {
        let text = self.text();
        self.yank(self.cut(&text, span));
        if self.reg == Some('_') {
            return;
        }
        let whole = span.lines;
        let mut end = if whole { Pos::new(span.end.line, LINE_END) } else { span.end };
        let start = if whole { Pos::new(span.start.line, 0) } else { span.start };
        if !whole && !span.inclusive {
            text.prev_char(&mut end);
        }
        self.set_changed(start, end);
    }

    pub fn op_delete(&mut self, span: &mut Span, op: Op) -> Res {
        let text = self.text();
        if text.buffer().is_empty() {
            return Ok(());
        }
        // A deletion over several lines that leaves nothing but white space takes the lines.
        if op == Op::Delete && !span.visual && !span.forced && !span.lines && span.block.is_none() && span.count() > 1 {
            let end = if span.inclusive { text.after(span.end) } else { span.end.col };
            let rest = text.slice(Pos::new(span.end.line, end), Pos::new(span.end.line, text.len(span.end.line)));
            if rest.trim().is_empty() && span.start.col <= text.indent_len(span.start.line) {
                span.lines = true;
            }
        }
        let nothing = !span.lines && span.count() == 1 && text.is_empty(span.start.line);
        if nothing && op == Op::Delete {
            return Ok(());
        }
        self.keep_deleted(self.cut(&text, span));
        if nothing {
            return Ok(());
        }
        if let Some(block) = span.block {
            self.delete_block(&text, span, &block)?;
            self.set_changed(span.start, Pos::new(span.end.line, span.start.col));
            return Ok(());
        }
        if span.lines {
            if op == Op::Change {
                self.empty_lines(&text, span)?;
            } else {
                self.delete_lines(span.start.line, span.end.line)?;
                self.touched(Pos::new(span.start.line, 0));
                self.cur.line = span.start.line.min(self.text().last());
                self.onto_first_char();
            }
        } else {
            self.delete_chars(&text, span)?;
        }
        self.set_changed(span.start, span.start);
        Ok(())
    }

    fn delete_chars(&mut self, text: &Text, span: &Span) -> Res {
        self.replace(span.range(text), "")?;
        let (first, last) = (span.start.line, span.end.line);
        if last > first {
            if last > first + 1 {
                self.v.shift_marks(first + 1, last - 1, None, -((last - first - 1) as isize));
            }
            self.v.shift_columns(first + 1, first, span.start.col as isize);
            self.v.shift_marks(first + 1, first + 1, None, -1);
        }
        self.touched(if last > first { Pos::new(first + 1, 0) } else { span.start });
        Ok(())
    }

    fn delete_block(&mut self, text: &Text, span: &Span, block: &Block) -> Res {
        let (mut edits, mut after) = (Vec::new(), None);
        for line in span.start.line..=span.end.line {
            let piece = piece(text, line, block, Cut::Delete);
            if piece.len == 0 {
                continue;
            }
            if line == span.start.line {
                // Undo comes back to the character where the block begins, such as a tab.
                self.cur.col = piece.start;
                after = Some(piece.start + piece.before);
            }
            let start = text.start(line) + piece.start;
            edits.push(Edit::replace(start..start + piece.len, " ".repeat(piece.before + piece.after)));
        }
        self.change(edits)?;
        self.cur.col = after.unwrap_or(self.cur.col);
        let at = self.text().clamp(self.cur, false);
        self.touched(at);
        Ok(())
    }

    /// `cc`: one line is left, with its indentation when new lines get one.
    fn empty_lines(&mut self, text: &Text, span: &Span) -> Res {
        let (first, last) = (span.start.line, span.end.line);
        let keep = if self.h.options().auto_indent { text.indent_len(first) } else { 0 };
        self.replace(text.start(first) + keep..text.buffer().line_end(last), "")?;
        if last > first {
            self.v.shift_marks(first + 1, last, None, -((last - first) as isize));
        }
        self.cur = Pos::new(first, keep);
        self.touched(self.cur);
        Ok(())
    }

    /// `>` and `<`
    pub fn op_shift(&mut self, span: &Span, left: bool, amount: usize) -> Res {
        let (text, options) = (self.text(), self.h.options());
        let by = options.shift_width.max(1) * amount;
        let mut edits = Vec::new();
        for line in span.start.line..=span.end.line {
            let start = text.start(line);
            if text.is_empty(line) {
                continue;
            }
            if let Some(block) = &span.block {
                let cut = piece(&text, line, block, if left { Cut::Unshift } else { Cut::Shift });
                if !cut.short {
                    edits.push(if left { unshift_block(&text, line, block, by) } else { shift_block(&text, line, block, by, options.spaces) });
                }
                continue;
            }
            let head = text.buffer().line_head(line);
            let len = text.indent_len(line);
            let columns = indent_columns(&head, options.tab_width);
            let want = if left { columns.saturating_sub(by) } else { columns + by };
            let indent = indent_text(want, options.tab_width, !options.spaces);
            if head.get(..len) != Some(&indent) {
                edits.push(Edit::replace(start..start + len, indent));
            }
        }
        self.change(edits)?;
        let text = self.text();
        self.touched(Pos::new(span.start.line, 0));
        self.set_changed(span.start, Pos::new(span.end.line, text.last_col(span.end.line)));
        Ok(())
    }

    fn op_case(&mut self, op: Op, span: &Span) -> Res {
        let text = self.text();
        let mut edits = Vec::new();
        // Where one piece changes, the others are part of the change too: undo goes to the first of them.
        let mut changed = false;
        let mut swap = |range: Range<usize>| {
            let old = text.buffer().slice(range.clone());
            let new = change_case(op, &old);
            changed |= new != old;
            edits.push(Edit::replace(range, new));
        };
        let (mut start, mut end) = (span.start, span.end);
        if let Some(block) = &span.block {
            for line in start.line..=end.line {
                let piece = piece(&text, line, block, Cut::Yank);
                swap(text.start(line) + piece.start..text.start(line) + piece.end_byte());
            }
        } else if span.lines {
            swap(text.start(start.line)..text.buffer().line_end(end.line));
            (start.col, end.col) = (0, text.last_col(end.line));
        } else {
            if !span.inclusive {
                text.prev(&mut end);
            }
            // Nothing in front of a line makes it the rest of this line.
            let upto = if end.line < start.line { Pos::new(start.line, text.len(start.line)) } else { end };
            if start <= upto {
                swap(Span { end: upto, inclusive: true, ..*span }.range(&text));
            }
        }
        if changed {
            self.change(edits)?;
            self.touched(if span.block.is_some() { Pos::new(start.line, 0) } else { start });
        }
        self.set_changed(start, end);
        Ok(())
    }

    /// `gc`: the lines become comments, or text again when the first one is a comment.
    fn op_comment(&mut self, span: &Span) -> Res {
        let Some(sign) = self.h.options().line_comment.filter(|sign| !sign.is_empty()) else {
            return self.op_lines("lines.comment", span);
        };
        let text = self.text();
        let lines = || (span.start.line..=span.end.line).filter(|line| !text.is_blank(*line));
        let commented = |line: usize| text.buffer().after(text.start(line) + text.indent_len(line)).starts_with(&sign);
        let undo = lines().all(commented);
        let column = lines().map(|line| text.indent_len(line)).min().unwrap_or(0);
        let mut edits = Vec::new();
        for line in lines() {
            if undo {
                let start = text.start(line) + text.indent_len(line);
                let rest = text.buffer().after(start);
                let space = rest.get(sign.len()..).is_some_and(|rest| rest.starts_with(' '));
                edits.push(Edit::delete(start..start + sign.len() + usize::from(space)));
            } else {
                edits.push(Edit::insert(text.start(line) + column, format!("{sign} ")));
            }
        }
        self.change(edits)?;
        self.touched(Pos::new(span.start.line, 0));
        self.set_changed(Pos::new(span.start.line, 0), Pos::new(span.end.line, LINE_END));
        Ok(())
    }

    /// A command of the editor for whole lines.
    fn op_lines(&mut self, command: &str, span: &Span) -> Res {
        let text = self.text();
        let range = line_range(&text, span.start.line, span.end.line);
        self.begin(&text);
        self.h.set_carets(notebrace_text::Selections::one(notebrace_text::Sel::new(range.start, range.end)));
        self.run(command, json!({}))?;
        self.v.place.seen(self.h.text());
        self.touched(Pos::new(span.start.line, 0));
        self.set_changed(Pos::new(span.start.line, 0), Pos::new(span.end.line, LINE_END));
        self.cur = self.text().clamp(span.start, false);
        self.onto_first_char();
        Ok(())
    }

    /// Joins `count` lines from `first` on. With `spaces` the indentation of the lines below goes, and one
    /// space comes between them where there is none, two behind a sentence; without, only the line breaks
    /// go.
    pub fn join(&mut self, first: usize, count: usize, spaces: bool) -> Res {
        let text = self.text();
        let b = text.buffer();
        let (mut edits, mut len, mut col) = (Vec::new(), text.len(first), 0);
        let (start, mut shifts) = (len, Vec::new());
        // The last two characters of what is there so far, unless the last line gave nothing.
        let last_two = |line: usize, from: usize| {
            let (start, end) = (text.start(line) + from, b.line_end(line));
            let last = b.char_before(end).filter(|_| end > start);
            (last, last.and_then(|c| b.char_before(end - c.len_utf8()).filter(|_| end - c.len_utf8() > start)))
        };
        let mut before = last_two(first, 0);
        for line in first + 1..first + count {
            let skip = if spaces { text.indent_len(line) } else { 0 };
            let next = text.char(Pos::new(line, skip));
            let mut gap = 0;
            if spaces && next.is_some_and(|c| c != ')') && len > 0 && before.0 != Some('\t') {
                let blank = before.0 == Some(' ');
                let sentence = matches!(if blank { before.1 } else { before.0 }, Some('.' | '?' | '!'));
                gap = usize::from(!blank) + usize::from(sentence);
            }
            edits.push(Edit::replace(b.line_end(line - 1)..text.start(line) + skip, " ".repeat(gap)));
            col = len;
            len += gap + text.len(line) - skip;
            before = last_two(line, skip);
            shifts.push((line, len as isize - text.len(line) as isize));
        }
        self.change(edits)?;
        for (line, by) in shifts {
            self.v.shift_columns(line, first, by);
        }
        self.v.shift_marks(first + 1, first + count - 1, None, 1 - count as isize);
        self.place.start = Some(Pos::new(first, start));
        self.place.end = Some(Pos::new(first, len));
        // With nothing to join the change is behind the end of the line.
        self.touched(if count < 2 { Pos::new(first, len) } else { Pos::new(first + 1, 0) });
        self.cur = Pos::new(first, col);
        self.want = Want::Here;
        Ok(())
    }

    /// `r` over what is selected.
    fn op_replace(&mut self, span: &Span, with: char) -> Res {
        if span.is_empty() {
            return Ok(());
        }
        let text = self.text();
        let with = if with == keys::ENTER { '\n' } else { with };
        let mut edits = Vec::new();
        let (mut start, mut end) = (span.start, span.end);
        if let Some(block) = &span.block {
            for line in start.line..=end.line {
                let edit = replace_block(&text, line, block, with);
                if with == '\n' && edit.is_some() {
                    // The marks in the line right below stay where they are.
                    self.v.shift_marks(line + edits.len() + 2, usize::MAX, Some(1), 0);
                    end.line += 1;
                }
                edits.extend(edit);
            }
            if with != '\n' {
                // As far as the last byte of the character that was there.
                end.col = text.after(end).max(end.col + 1) - 1;
            }
        } else {
            if span.lines {
                (start.col, end) = (0, Pos::new(end.line, text.last_col(end.line)));
            } else if !span.inclusive {
                text.prev(&mut end);
            }
            for line in start.line..=end.line {
                let from = if line == start.line { start.col } else { 0 };
                let to = if line == end.line { text.after(end) } else { text.len(line) };
                let mut at = Pos::new(line, from);
                let mut new = String::new();
                while at.col < to {
                    new.push(with);
                    at.col = text.after(at);
                }
                if line == end.line && with != '\n' {
                    // Behind the line the mark ends behind the new text, but a tab that one byte takes the place of puts
                    // it back on the last character.
                    let old = text.line(line);
                    let tabs = with.len_utf8() == 1 && old.get(from..).is_some_and(|old| old.contains('\t'));
                    let last = |old: &str| old.chars().next_back().map_or(0, char::len_utf8);
                    let back = match end.col >= text.len(line) {
                        true if tabs => last(&old),
                        true => 0,
                        false if tabs => last(old.get(..to).unwrap_or_default()),
                        false => with.len_utf8(),
                    };
                    end.col = from + new.len().saturating_sub(back);
                }
                edits.push(Edit::replace(text.start(line) + from..text.start(line) + to.max(from), new));
            }
        }
        self.change(edits)?;
        self.touched(start);
        self.cur = start;
        self.set_changed(start, end);
        Ok(())
    }

    /// Leaves visual mode and remembers what was selected.
    pub fn leave_visual(&mut self) {
        // What `.` selects for itself does not count.
        if self.redo_area.is_none() {
            let area = Area { mode: self.was.take().unwrap_or(self.mode), start: self.anchor, end: self.cur, to_end: self.want == Want::End };
            self.place.area = Some(area);
        }
        self.mode = Mode::Normal;
    }
}

/// The size of what was selected, for `.` and for a count in front of `v`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Size {
    pub mode: Mode,
    pub lines: usize,
    /// Of a block and of a part of one line its width, else the column of the end in the last line.
    pub columns: usize,
    pub to_end: bool,
}

pub fn change_case(op: Op, text: &str) -> String {
    text.chars()
        .map(|c| match op {
            // The operators have a capital for ß, which `\u` of `:s` leaves as it is.
            Op::Upper | Op::SwapCase if c == '\u{df}' => '\u{1e9e}',
            Op::Upper => upper(c),
            Op::Lower => lower(c),
            Op::SwapCase if c.is_lowercase() => upper(c),
            Op::SwapCase if c.is_uppercase() => lower(c),
            _ => c,
        })
        .collect()
}

/// The capital of a letter, as the real one makes it: one character for one, so that columns stay.
pub fn upper(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// The small letter of a capital, one character for one: `İ`, the only one with more, becomes `i`.
pub fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The end of the white space from `at` on, and its column.
fn pass_blanks(text: &Text, mut at: Pos) -> (Pos, usize) {
    while matches!(text.char(at), Some(' ' | '\t')) {
        at.col = text.after(at);
    }
    (at, text.columns(at).0)
}

fn shift_block(text: &Text, line: usize, block: &Block, by: usize, spaces: bool) -> Edit {
    let cut = piece(text, line, block, Cut::Shift);
    let start = text.start(line);
    let tab = text.tab();
    // White space around the edge of the block is put together with the new one.
    let split = cut.before > 0 && text.after(Pos::new(line, cut.start)) == cut.start + 1;
    let from = if split { cut.start + 1 } else { cut.start };
    let before = if cut.before > 0 && !split { 0 } else { cut.first - cut.blank };
    let (rest, column) = pass_blanks(text, Pos::new(line, from));
    let total = by + cut.blank + column - text.columns(Pos::new(line, from)).0;
    let tabs = if spaces { 0 } else { (before % tab + total) / tab };
    let fill = if tabs > 0 { (before % tab + total) % tab } else { total };
    let at = cut.start + usize::from(split) - cut.blank_len.min(cut.start + usize::from(split));
    Edit::replace(start + at..start + rest.col, "\t".repeat(tabs) + &" ".repeat(fill))
}

fn unshift_block(text: &Text, line: usize, block: &Block, by: usize) -> Edit {
    let cut = piece(text, line, block, Cut::Unshift);
    let start = text.start(line);
    let from = Pos::new(line, if cut.before > 0 && !cut.one_char { text.after(Pos::new(line, cut.start)) } else { cut.start });
    let (rest, column) = pass_blanks(text, from);
    let room = column.saturating_sub(block.first);
    let to = column - room.min(by);
    // As much of the line as ends before the new column stays as it is.
    let mut keep = Pos::new(line, cut.start);
    while keep.col < rest.col && text.columns(keep).1 <= to {
        keep.col = text.after(keep);
    }
    let fill = to.saturating_sub(text.columns(keep).0);
    Edit::replace(start + keep.col..start + rest.col.max(keep.col), " ".repeat(fill))
}

fn replace_block(text: &Text, line: usize, block: &Block, with: char) -> Option<Edit> {
    let cut = piece(text, line, block, Cut::Replace);
    if cut.len == 0 {
        return None;
    }
    let mut count = block.last + 1 - block.first;
    if cut.short {
        count -= block.last + 1 - cut.end;
    }
    let start = text.start(line) + cut.start;
    let wide = notebrace_text::cluster_width(with.encode_utf8(&mut [0; 4]), 0, 1).max(1);
    let after = if cut.short { 0 } else { cut.after + count % wide };
    let middle = if with == '\n' { "\n".to_owned() } else { with.to_string().repeat(count / wide) };
    Some(Edit::replace(start..start + cut.len, format!("{:2$}{middle}{:3$}", "", "", cut.before, after)))
}
