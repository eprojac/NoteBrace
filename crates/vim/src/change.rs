//! Changes that no operator makes: `~`, `r` and `J`.

use crate::ed::{Ed, Fail, Res, Want};
use crate::keys;
use crate::normal::Cmd;
use crate::operate::{Op, change_case};
use crate::repeat::{Item, Redo};
use crate::text::Pos;

impl Ed<'_> {
    /// `~`: the case of characters under the cursor, which moves on.
    pub fn swap_case(&mut self, count: usize) -> Res {
        let text = self.text();
        if text.is_empty(self.cur.line) {
            return Err(Fail::Beep);
        }
        self.new_redo(Redo { count, keys: vec!['~'], ..Redo::default() });
        let (start, mut at) = (self.cur, self.cur);
        for _ in 0..count {
            at.col = text.after(at);
            if at.col >= text.len(at.line) {
                break;
            }
        }
        let old = text.slice(start, at);
        let new = change_case(Op::SwapCase, &old);
        at.col = at.col.saturating_add_signed(new.len() as isize - old.len() as isize);
        if new == old {
            self.cur = text.clamp(at, self.once.is_some());
        } else {
            self.replace(text.offset(start)..text.offset(Pos::new(start.line, start.col + old.len())), new)?;
            self.touched(start);
            let text = self.text();
            self.cur = text.clamp(at, self.once.is_some());
            self.set_changed(start, Pos::new(at.line, text.before(self.cur)));
        }
        self.want = Want::Here;
        Ok(())
    }

    /// `r`
    pub fn replace_chars(&mut self, cmd: &Cmd) -> Res {
        let (count, text) = (cmd.times(), self.text());
        if cmd.arg == keys::ESC || keys::is_named(cmd.arg) {
            return Err(Fail::Beep);
        }
        let mut end = self.cur;
        for _ in 0..count {
            let after = text.after(end);
            if after == end.col {
                return Err(Fail::Beep);
            }
            end.col = after;
        }
        if cmd.arg == keys::TAB && self.h.options().spaces {
            // Spaces for a tab are typed in replace mode, which `.` does again.
            let count = if cmd.count > 0 { cmd.count.to_string() } else { String::new() };
            self.play_first(count.chars().chain(['R', keys::TAB, keys::ESC]).map(Item::Key).collect());
            return Ok(());
        }
        self.new_redo(Redo { count, keys: cmd.keys(), ..Redo::default() });
        let range = text.offset(self.cur)..text.offset(end);
        if cmd.arg == keys::ENTER {
            return self.replace_with_line(range);
        }
        let start = self.cur;
        let new = cmd.arg.to_string().repeat(count);
        let mut last = start;
        last.col += new.len().saturating_sub(cmd.arg.len_utf8());
        self.replace(range, new)?;
        self.cur = last;
        self.touched(last);
        self.set_changed(start, last);
        self.want = Want::Here;
        Ok(())
    }

    /// `J`
    pub fn join_count(&mut self, cmd: &Cmd) -> Res {
        let mut count = cmd.count.max(2);
        let left = self.text().count() - self.cur.line;
        if count > left {
            if count == 2 {
                return Err(Fail::Beep);
            }
            count = left;
        }
        self.new_redo(Redo { count, keys: cmd.keys(), ..Redo::default() });
        self.join(self.cur.line, count, true)
    }
}
