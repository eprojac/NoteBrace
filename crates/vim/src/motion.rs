//! Motions: where the cursor goes, and whether it goes by characters or by lines.

use crate::ed::{Ed, Fail, Res, Want};
use crate::keys;
use crate::normal::Cmd;
use crate::operate::Op;
use crate::pairs;
use crate::text::{Pos, Text};
use crate::walk::Walk;

/// The last `f`, `F`, `t` or `T`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Find {
    pub c: char,
    pub forward: bool,
    /// `t`: up to the character and not on it.
    pub until: bool,
}

impl Ed<'_> {
    /// Runs the command if it is a motion.
    pub fn motion(&mut self, cmd: &Cmd) -> Option<Res> {
        let count = cmd.times();
        let before = self.cur;
        let wanted = self.want;
        self.want = Want::Here;
        let done = match (cmd.key, cmd.sub) {
            ('h' | keys::LEFT, _) => self.left(count, false),
            (keys::BACKSPACE, _) => self.left(count, true),
            ('l' | keys::RIGHT, _) => self.right(count, false),
            (' ', _) => self.right(count, true),
            // A line break comes with lines that are played from a register.
            ('j' | keys::DOWN | '\n', _) => self.vertical(wanted, count, true),
            ('k' | keys::UP, _) => self.vertical(wanted, count, false),
            (keys::ENTER, _) => self.vertical(wanted, count, true).map(|()| self.onto_first_char()),
            ('w' | 'W', _) => self.word(cmd.key == 'W', count),
            ('e' | 'E', _) => self.word_end(cmd.key == 'E', count, false),
            ('b' | 'B', _) => self.word_back(cmd.key == 'B', count),
            ('0', _) => {
                self.cur.col = 0;
                Ok(())
            }
            (keys::HOME, _) => {
                self.cur.col = 0;
                self.want = Want::Column(0);
                Ok(())
            }
            ('^', _) => {
                self.onto_first_char();
                Ok(())
            }
            ('$' | keys::END, _) => self.line_end(count),
            ('G', _) => self.go_to_line(if cmd.count > 0 { cmd.count - 1 } else { usize::MAX }),
            ('g', 'g') => self.go_to_line(count - 1),
            ('g', 'j' | keys::DOWN) => self.rows(count, wanted, true),
            ('g', 'k' | keys::UP) => self.rows(count, wanted, false),
            ('%', _) => self.percent(cmd.count),
            ('H' | 'M' | 'L', _) => self.in_window(cmd.key, count),
            ('f' | 'F' | 't' | 'T', _) => self.find_char(cmd, count),
            (';' | ',', _) => self.find_again(cmd.key == ',', count),
            ('}' | '{', _) => self.paragraph(count, cmd.key == '}'),
            ('\'' | '`', _) => self.go_to_mark(cmd.arg, cmd.key == '\''),
            ('n' | 'N', _) => self.search_again(cmd.key == 'N', count),
            ('*' | '#', _) => self.search_word(cmd.key == '*', count),
            ('/' | '?', _) => {
                self.want = wanted;
                self.open_line_for(cmd.key, "");
                return Some(Ok(()));
            }
            _ => {
                self.want = wanted;
                return None;
            }
        };
        let jump = matches!(cmd.key, '\'' | '`' | 'n' | 'N' | '*' | '#');
        // Words take the column of the cursor even where they cannot go on.
        let words = matches!(cmd.key, 'w' | 'W' | 'e' | 'E' | 'b' | 'B');
        if done.is_err() && self.cur == before && self.want != Want::End && !jump && !words {
            self.want = wanted;
        }
        if done.is_err() && matches!(cmd.key, '{' | '}') {
            self.want = Want::Here;
        }
        if jump && done.is_err() && !matches!(cmd.key, '\'' | '`') {
            self.start_want = None;
        }
        Some(done)
    }

    fn left(&mut self, count: usize, wrap: bool) -> Res {
        let text = self.text();
        for left in (0..count).rev() {
            if self.cur.col > 0 {
                self.cur.col = text.before(self.cur);
            } else if wrap && self.cur.line > 0 {
                let line = self.cur.line - 1;
                self.cur = self.in_column(&text, line, Want::End);
                // Where a line break is deleted, the place is behind the last character.
                if self.op.is_some_and(|w| matches!(w.op, Op::Delete | Op::Change)) && !text.is_empty(line) {
                    self.cur.col = text.len(line);
                    self.moved.exact = true;
                }
            } else {
                if self.op.is_none() && left + 1 == count {
                    return Err(Fail::Beep);
                }
                break;
            }
        }
        Ok(())
    }

    fn right(&mut self, count: usize, wrap: bool) -> Res {
        let text = self.text();
        let past = self.mode.is_visual();
        for left in (0..count).rev() {
            let (after, len) = (text.after(self.cur), text.len(self.cur.line));
            if if past { self.cur.col < len } else { after < len } {
                self.cur.col = after;
                continue;
            }
            if wrap && self.cur.line < text.last() {
                // For an operator the line break counts as a character too.
                if self.op.is_some() && !self.moved.inclusive && len > 0 {
                    self.moved.inclusive = true;
                } else {
                    self.cur = Pos::new(self.cur.line + 1, 0);
                    self.moved.inclusive = false;
                }
                continue;
            }
            if self.op.is_none() {
                if left + 1 == count {
                    return Err(Fail::Beep);
                }
            } else if len > 0 {
                self.moved.inclusive = true;
            }
            break;
        }
        Ok(())
    }

    fn vertical(&mut self, wanted: Want, count: usize, down: bool) -> Res {
        self.moved.lines = true;
        self.want = wanted;
        self.lines_by(count, down)
    }

    /// `gj` and `gk`
    fn rows(&mut self, count: usize, wanted: Want, down: bool) -> Res {
        self.want = wanted;
        let text = self.text();
        self.wanted(&text);
        let from = text.offset(self.cur);
        let rows = count.min(isize::MAX as usize) as isize * if down { 1 } else { -1 };
        let to = self.h.by_rows(from, rows);
        let at = text.pos(to);
        self.moved.inclusive = self.want == Want::End;
        // Where there are not as many rows, the way back leads further than to the start.
        let row = self.h.row(from);
        let short = self.h.text().line_of(to) > text.last() || self.h.row(to) == row || self.h.row(self.h.by_rows(to, -rows)) != row;
        if at.line != self.cur.line {
            self.cur = self.in_row_column(&text, at);
        } else if !short {
            self.cur = at;
        } else if row.len() == text.len(at.line) {
            self.cur = self.in_column(&text, at.line, self.want);
        }
        if short { Err(Fail::Beep) } else { Ok(()) }
    }

    /// The column that is aimed for, unless the line is wrapped.
    fn in_row_column(&self, text: &Text, at: Pos) -> Pos {
        let row = self.h.row(text.offset(at));
        if row.len() < text.len(at.line) { at } else { self.in_column(text, at.line, self.want) }
    }

    fn word(&mut self, big: bool, count: usize) -> Res {
        let text = self.text();
        let op = self.op.map(|waiting| waiting.op);
        if op == Some(Op::Change) && text.char(self.cur).is_some_and(|c| !matches!(c, ' ' | '\t')) {
            // To change a word leaves the space after it alone.
            return self.word_end(big, count, true);
        }
        let start = self.cur;
        let mut walk = Walk::new(&text, start, big);
        let found = walk.word(count, op.is_some());
        self.cur = walk.at;
        self.back_on_char(&text, start);
        self.past_last(&text, found);
        if found || op.is_some() { Ok(()) } else { Err(Fail::Beep) }
    }

    /// What is selected reaches behind the last character of the text where a word cannot go on.
    fn past_last(&mut self, text: &Text, found: bool) {
        if !found && self.mode.is_visual() && self.cur.line == text.last() {
            self.cur.col = text.len(self.cur.line);
        }
    }

    /// The end of a line is no place for the cursor, unless it was there.
    fn back_on_char(&mut self, text: &Text, start: Pos) {
        if start < self.cur && self.cur.col > 0 && text.char(self.cur).is_none() && !self.mode.is_visual() {
            self.cur.col = text.before(self.cur);
            self.moved.inclusive = true;
        }
    }

    fn word_end(&mut self, big: bool, count: usize, stop: bool) -> Res {
        let (text, start) = (self.text(), self.cur);
        self.moved.inclusive = true;
        let mut walk = Walk::new(&text, start, big);
        let found = walk.word_end(count, stop, false);
        self.cur = walk.at;
        self.back_on_char(&text, start);
        self.past_last(&text, found);
        if found || self.op.is_some() { Ok(()) } else { Err(Fail::Beep) }
    }

    fn word_back(&mut self, big: bool, count: usize) -> Res {
        let text = self.text();
        let mut walk = Walk::new(&text, self.cur, big);
        let found = walk.word_back(count, false);
        self.cur = walk.at;
        if found { Ok(()) } else { Err(Fail::Beep) }
    }

    fn line_end(&mut self, count: usize) -> Res {
        self.moved.inclusive = true;
        self.want = Want::End;
        self.lines_by(count - 1, true)
    }

    pub fn go_to_line(&mut self, line: usize) -> Res {
        self.moved.lines = true;
        self.leave_mark();
        self.cur.line = line.min(self.text().last());
        self.onto_first_char();
        Ok(())
    }

    fn percent(&mut self, count: usize) -> Res {
        self.moved.inclusive = true;
        if count > 100 {
            return Err(Fail::Beep);
        }
        let text = self.text();
        if count > 0 {
            return self.go_to_line((text.count() * count).div_ceil(100).max(1) - 1);
        }
        let Some((at, condition)) = pairs::matching(&text, self.cur) else { return Err(Fail::Beep) };
        // From one `#if`, `#else` or `#endif` to the next an operator works on lines.
        self.moved.lines = condition;
        self.leave_mark();
        self.cur = at;
        Ok(())
    }

    /// `H`, `M` and `L`: a line by its place in the window.
    fn in_window(&mut self, key: char, count: usize) -> Res {
        let last = self.text().last();
        let shown = self.h.shown();
        let bottom = shown.end.saturating_sub(1).min(last).max(shown.start);
        self.moved.lines = true;
        self.leave_mark();
        self.cur.line = match key {
            'H' => (shown.start + count - 1).min(bottom),
            // An operator may go further than the window.
            'L' => (bottom + 1).saturating_sub(count).max(if self.op.is_some() { 0 } else { shown.start }),
            _ => shown.start + (bottom - shown.start) / 2,
        };
        self.onto_first_char();
        Ok(())
    }

    fn find_char(&mut self, cmd: &Cmd, count: usize) -> Res {
        let forward = matches!(cmd.key, 'f' | 't');
        let find = Find { c: cmd.arg, forward, until: matches!(cmd.key, 't' | 'T') };
        if keys::is_named(cmd.arg) {
            return Err(Fail::Beep);
        }
        if self.repeating.is_none() {
            self.find = Some(find);
        }
        self.run_find(find, count, true)
    }

    fn find_again(&mut self, other_way: bool, count: usize) -> Res {
        let Some(mut find) = self.find else { return Err(Fail::Beep) };
        find.forward ^= other_way;
        // The character right next to the cursor would be found again and again.
        let near = !(find.until && count == 1);
        self.run_find(find, count, near)
    }

    fn run_find(&mut self, find: Find, count: usize, mut near: bool) -> Res {
        self.moved.inclusive = find.forward;
        let (text, mut at) = (self.text(), self.cur);
        for _ in 0..count {
            loop {
                let next = if find.forward { text.after(at) } else { text.before(at) };
                if next == at.col || next >= text.len(at.line) {
                    return Err(Fail::Beep);
                }
                at.col = next;
                if text.char(at) == Some(find.c) && near {
                    break;
                }
                near = true;
            }
        }
        if find.until {
            // Going back, the real one stops behind the bytes of the character it looked for: inside a letter
            // with combining marks, so that the cursor goes to its start. An operator leaves the letter whole.
            let inside = at.col + find.c.len_utf8() < text.after(at) && self.op.is_none();
            at.col = if find.forward {
                text.before(at)
            } else if inside {
                at.col
            } else {
                text.after(at)
            };
        }
        self.cur = at;
        Ok(())
    }

    /// `}` and `{`
    fn paragraph(&mut self, count: usize, forward: bool) -> Res {
        let text = self.text();
        let mut line = self.cur.line;
        for left in (0..count).rev() {
            let mut seen_text = !text.is_empty(line);
            loop {
                let next = if forward { line + 1 } else { line.wrapping_sub(1) };
                if next > text.last() {
                    if left > 0 {
                        return Err(Fail::Beep);
                    }
                    break;
                }
                line = next;
                seen_text |= !text.is_empty(line);
                if seen_text && starts_part(&text, line) {
                    break;
                }
            }
        }
        self.leave_mark();
        self.cur = Pos::new(line, 0);
        if line == text.last() && forward {
            self.cur.col = text.last_col(line);
            self.moved.inclusive = !text.is_empty(line);
        }
        Ok(())
    }

    /// `'` and the back tick
    fn go_to_mark(&mut self, name: char, line: bool) -> Res {
        self.moved.lines = line;
        if let Some(jump) = self.files.get(&name).filter(|jump| jump.text != self.text_id).cloned() {
            if self.op.is_some() {
                return Err(Fail::Beep);
            }
            self.note_jump();
            self.open_at(&jump)?;
            if line {
                self.onto_first_char();
            }
            return Ok(());
        }
        let at = self.mark_or_say(name)?;
        self.leave_mark();
        self.cur = self.text().clamp(at, self.past_end());
        if line {
            self.onto_first_char();
        }
        Ok(())
    }
}

/// A line that ends a paragraph: an empty one, one with a form feed at its start, or one that starts with a dot
/// and the name of a paragraph or section macro of nroff.
pub fn starts_part(text: &Text, line: usize) -> bool {
    match text.char(Pos::new(line, 0)) {
        None | Some('\x0c') => true,
        Some('.') => {
            let first = text.char(Pos::new(line, 1));
            let second = first.and_then(|_| text.char(Pos::new(line, text.after(Pos::new(line, 1)))));
            is_macro(first, second)
        }
        Some(_) => false,
    }
}

/// The names in Vim's options `paragraphs` and `sections` as they come: two letters each, where a space also
/// stands for the end of the line.
const MACROS: [[char; 2]; 21] = [
    ['I', 'P'],
    ['L', 'P'],
    ['P', 'P'],
    ['Q', 'P'],
    ['P', ' '],
    ['T', 'P'],
    ['H', 'P'],
    ['L', 'I'],
    ['P', 'p'],
    ['L', 'p'],
    ['I', 't'],
    ['p', 'p'],
    ['l', 'p'],
    ['i', 'p'],
    ['b', 'p'],
    ['S', 'H'],
    ['N', 'H'],
    ['H', ' '],
    ['H', 'U'],
    ['n', 'h'],
    ['s', 'h'],
];

/// Whether the two characters after the dot name a macro, as Vim's `inmacro` compares them.
fn is_macro(first: Option<char>, second: Option<char>) -> bool {
    let ends = |c: Option<char>| matches!(c, None | Some(' '));
    MACROS
        .iter()
        .any(|&[a, b]| (Some(a) == first || (a == ' ' && ends(first))) && (Some(b) == second || (b == ' ' && (first.is_none() || ends(second)))))
}
