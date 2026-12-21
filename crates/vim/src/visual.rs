//! Visual mode: selecting, and the commands that mean something else, or something only, there.

use crate::Mode;
use crate::ed::{Ed, Fail, Res, Want};
use crate::keys;
use crate::marks::Area;
use crate::normal::Cmd;
use crate::operate::{Op, Size};
use crate::repeat::Redo;

impl Ed<'_> {
    /// `v`, `V` and Ctrl-V. After an operator they say how to take the motion.
    pub fn visual_key(&mut self, cmd: &Cmd) -> Res {
        if let Some(waiting) = &mut self.v.op {
            waiting.force = Some(cmd.key);
            return Ok(());
        }
        let mode = match cmd.key {
            'v' => Mode::Visual,
            'V' => Mode::VisualLine,
            _ => Mode::VisualBlock,
        };
        if self.mode == mode {
            self.leave_visual();
        } else if self.mode.is_visual() {
            self.mode = mode;
        } else {
            self.start_visual(mode, cmd.count);
        }
        Ok(())
    }

    /// `{count}v` selects as much as was selected before, or that many characters.
    fn start_visual(&mut self, mode: Mode, count: usize) {
        let text = self.text();
        // The column of the cursor, for up and down after a jump that fails.
        let want = std::mem::replace(&mut self.want, Want::Here);
        self.start_want = Some(self.wanted(&text));
        if want != Want::Here {
            self.want = want;
        }
        self.anchor = self.cur;
        self.mode = mode;
        match self.last_size.filter(|_| count > 0) {
            Some(size) => self.select_size(&size, count),
            None if count > 1 && mode == Mode::VisualLine => {
                let line = (self.cur.line + count - 1).min(text.last());
                self.onto_line(&text, line);
            }
            None => {
                for _ in 1..count {
                    self.cur.col = text.after(self.cur);
                    self.want = Want::Here;
                }
            }
        }
    }

    /// Selects from the cursor on as much as was selected another time.
    pub fn select_size(&mut self, size: &Size, count: usize) {
        let text = self.text();
        let (first, after) = text.columns(self.cur);
        // In normal mode the cursor stands on the last column of a tab.
        let from = if text.char(self.cur) == Some('\t') && self.once.is_none() { after - 1 } else { first };
        (self.anchor, self.mode) = (self.cur, size.mode);
        if size.mode != Mode::Visual || size.lines > 1 {
            self.cur.line = (self.cur.line + size.lines * count - 1).min(text.last());
        }
        let column = match size.mode {
            Mode::Visual if size.lines > 1 => size.columns - 1,
            _ => from + size.columns * count - 1,
        };
        let want = if size.to_end { Want::End } else { Want::Column(column) };
        if size.mode != Mode::VisualLine || size.to_end {
            self.want = want;
            self.cur = self.in_column(&text, self.cur.line, want);
        } else {
            self.cur = text.clamp(self.cur, true);
            self.want = Want::Here;
        }
    }

    /// `gv`
    pub fn select_again(&mut self) -> Res {
        let text = self.text();
        let Some(area) = self.place.area.filter(|area| area.start.line <= text.last()) else { return Err(Fail::Beep) };
        if self.mode.is_visual() {
            let to_end = self.want == Want::End;
            self.place.area = Some(Area { mode: self.mode, start: self.anchor, end: self.cur, to_end });
        }
        self.mode = area.mode;
        self.anchor = text.clamp(area.start, true);
        self.cur = text.clamp(area.end, true);
        self.want = if area.to_end { Want::End } else { Want::Here };
        Ok(())
    }

    pub fn visual_command(&mut self, cmd: &Cmd) -> Res {
        let op = match (cmd.key, cmd.sub) {
            ('x' | 'X' | 'D' | keys::DELETE, _) => Op::Delete,
            ('s' | 'S' | 'C' | 'R', _) => Op::Change,
            ('Y', _) => Op::Yank,
            ('u', _) => Op::Lower,
            ('U', _) => Op::Upper,
            ('~', _) => Op::SwapCase,
            ('J', _) => Op::Join,
            // Escape after `r` ends only the `r`.
            ('r', _) if cmd.arg == keys::ESC => return Ok(()),
            ('r', _) if keys::is_named(cmd.arg) => return Err(Fail::Beep),
            ('r', _) => Op::Replace,
            ('I', _) => Op::Insert,
            ('A', _) => Op::Append,
            ('\x01', _) => Op::Add,
            ('\x18', _) => Op::Subtract,
            ('"', _) => return self.name_register(cmd.arg),
            ('p' | 'P', _) => return self.put_over(cmd),
            ('g', 'v') => return self.select_again(),
            ('o', _) => {
                std::mem::swap(&mut self.v.anchor, &mut self.v.cur);
                self.want = Want::Here;
                return Ok(());
            }
            (key, sub) => match Op::of(key, sub) {
                Some(op) => op,
                None => return self.anywhere(cmd),
            },
        };
        let (mode, block) = (self.mode, self.mode == Mode::VisualBlock);
        // The capital letters mean whole lines, and in a block up to the end of each.
        match cmd.key {
            'C' | 'D' if block => self.want = Want::End,
            'X' | 'Y' | 'I' | 'A' if block => {}
            'C' | 'D' | 'S' | 'R' | 'X' | 'Y' | 'I' | 'A' => (self.v.was, self.mode) = (Some(mode), Mode::VisualLine),
            _ => {}
        }
        let done = self.visual_operator(op, cmd);
        self.v.was = None;
        done
    }

    /// An operator on what is selected.
    fn visual_operator(&mut self, op: Op, cmd: &Cmd) -> Res {
        let span = self.visual_span(op);
        if op != Op::Yank {
            self.new_redo(Redo { reg: self.reg, count: cmd.count, keys: cmd.keys(), area: self.last_size, ..Redo::default() });
        }
        let done = self.operate(op, span, cmd);
        self.clear_command();
        done
    }
}
