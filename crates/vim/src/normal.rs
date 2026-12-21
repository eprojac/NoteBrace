//! Commands of normal mode: how their keys are read, and which part of this crate they run.

use serde_json::json;

use crate::Mode;
use crate::ed::{Ed, Fail, Res, Want};
use crate::keys;
use crate::operate::{Moved, Op, Waiting};
use crate::repeat::Redo;

/// The largest count, as in the real one.
const MOST: usize = 999_999_999;

/// One command: its count, its key, and for some keys one more: `sub` of a longer command such as `gg`,
/// `arg` for a character that belongs to the command.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cmd {
    pub count: usize,
    pub key: char,
    pub sub: char,
    pub arg: char,
}

impl Cmd {
    pub fn new(key: char) -> Self {
        Self { key, ..Self::default() }
    }

    pub fn times(&self) -> usize {
        self.count.max(1)
    }

    /// Its keys, without the count.
    pub fn keys(&self) -> Vec<char> {
        [self.key, self.sub, self.arg].into_iter().filter(|c| *c != '\0').collect()
    }
}

/// Where a command is read, which some keys depend on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    /// After an operator.
    pub waits: bool,
    pub visual: bool,
    /// Keys are recorded, or a recording is played.
    pub recorded: bool,
}

/// Reads a command. `None` while more keys belong to it.
fn read(typed: &[char], at: Reading) -> Option<Cmd> {
    let (count, rest) = take_count(typed);
    let (key, rest) = rest.split_first()?;
    let mut cmd = Cmd { count, ..Cmd::new(*key) };
    match key {
        key if takes_character(*key, at) => cmd.arg = *rest.first()?,
        'i' | 'a' if at.waits || at.visual => cmd.sub = *rest.first()?,
        'g' | 'z' => cmd.sub = *rest.first()?,
        '\x17' => {
            let (count, rest) = take_count(rest);
            (cmd.count, cmd.sub) = (if count > 0 { count } else { cmd.count }, *rest.first()?);
            // After a count there `g` and Ctrl-G wait for one more key.
            if count > 0 && matches!(cmd.sub, 'g' | '\x07') {
                cmd.arg = *rest.get(1)?;
            }
        }
        _ => {}
    }
    Some(cmd)
}

/// A count at the front: digits, of which the first is no zero. Delete takes the last one away.
fn take_count(mut rest: &[char]) -> (usize, &[char]) {
    let mut count: usize = 0;
    while let Some((first, others)) = rest.split_first() {
        match first.to_digit(10) {
            Some(digit) if digit > 0 || count > 0 => count = (count * 10 + digit as usize).min(MOST),
            None if *first == keys::DELETE && count > 0 => count /= 10,
            _ => break,
        }
        rest = others;
    }
    (count, rest)
}

/// Whether the keys of a command wait for a character of the text.
pub fn wants_character(typed: &[char], at: Reading) -> bool {
    matches!(take_count(typed).1, [key] if takes_character(*key, at))
}

/// Whether the keys are a command of windows that waits for its second key, which may be any key.
pub fn wants_window_key(typed: &[char]) -> bool {
    take_count(typed).1.first() == Some(&'\x17')
}

fn takes_character(key: char, at: Reading) -> bool {
    match key {
        '\'' | '`' | 'f' | 'F' | 't' | 'T' => true,
        // After an operator these mean nothing.
        '"' | 'm' | '@' | 'r' => !at.waits,
        'q' => !at.waits && !at.recorded,
        _ => false,
    }
}

impl Ed<'_> {
    pub fn normal_key(&mut self, key: char) -> Res {
        if self.typed.is_empty() && self.op.is_none() && self.reg.is_none() {
            self.shown.clear();
        }
        self.typed.push(key);
        self.shown.push_str(&keys::shown(key));
        let Some(mut cmd) = read(&self.typed, self.reading()) else { return Ok(()) };
        self.typed.clear();
        if self.op.is_none() && self.reg.is_none() {
            self.count = 0;
        }
        if self.count > 0 {
            cmd.count = cmd.times().saturating_mul(self.count).min(MOST);
        }
        self.count = cmd.count;
        let done = self.command(&cmd);
        if done.is_err() || (self.op.is_none() && self.reg.is_none()) || self.mode == Mode::Command {
            self.shown.clear();
        }
        done
    }

    /// Forgets the operator and the register that were begun.
    pub fn clear_command(&mut self) {
        (self.op, self.reg, self.count) = (None, None, 0);
        self.typed.clear();
    }

    fn command(&mut self, cmd: &Cmd) -> Res {
        self.moved = Moved::default();
        let waiting = self.op;
        self.last_cmd = *cmd;
        let done = self.dispatch(cmd);
        if done.is_err() {
            if self.cur != self.anchor {
                self.start_want = None;
            }
            self.clear_command();
            self.settle_mark();
            return done;
        }
        if self.mode == Mode::Command {
            return Ok(());
        }
        self.after_motion(waiting, cmd)
    }

    /// The motion of an operator is there: it does its work. Without one the cursor only has to stand well.
    pub fn after_motion(&mut self, waiting: Option<Waiting>, cmd: &Cmd) -> Res {
        let forces = matches!(cmd.key, 'v' | 'V' | '\x16');
        if let Some(waiting) = waiting.and(self.op).filter(|_| !forces) {
            let span = self.span(&waiting, self.moved);
            self.remember(waiting, cmd);
            let done = self.operate(waiting.op, span, cmd);
            self.clear_command();
            self.settle_mark();
            return done;
        }
        if self.op.is_none() && cmd.key != '"' {
            self.reg = None;
        }
        if self.mode == Mode::Normal || self.mode.is_visual() {
            self.cur = self.text().clamp(self.cur, self.past_end());
        }
        if self.cur != self.anchor {
            self.start_want = None;
        }
        self.settle_mark();
        Ok(())
    }

    /// What `.` does after an operator with a motion.
    fn remember(&mut self, waiting: Waiting, cmd: &Cmd) {
        if waiting.op == Op::Yank {
            return;
        }
        let mut redo = Redo { reg: self.reg, count: cmd.count, ..Redo::default() };
        redo.keys.extend(waiting.op.keys().chars());
        redo.keys.extend(waiting.force);
        redo.keys.extend(cmd.keys());
        if matches!(cmd.key, '/' | '?') {
            redo.keys.extend(self.line_done.chars());
            redo.keys.push(keys::ENTER);
        }
        self.new_redo(redo);
    }

    /// An operator begins, or its motion is the operator once more: whole lines.
    fn operator(&mut self, op: Op, cmd: &Cmd) -> Res {
        match self.op {
            Some(waiting) if waiting.op == op => {
                self.moved.lines = true;
                self.lines_by(cmd.times() - 1, true)?;
                if op != Op::Yank {
                    self.onto_first_char();
                }
                Ok(())
            }
            Some(_) => Err(Fail::Beep),
            None => {
                self.op = Some(Waiting { op, start: self.cur, force: None });
                Ok(())
            }
        }
    }

    /// The same as other keys: `x` is `dl`.
    fn as_keys(&mut self, cmd: &Cmd, op: Op, motion: char) -> Res {
        self.op = Some(Waiting { op, start: self.cur, force: None });
        self.command(&Cmd { count: cmd.count, ..Cmd::new(motion) })
    }

    fn dispatch(&mut self, cmd: &Cmd) -> Res {
        if let Some(done) = self.motion(cmd) {
            return done;
        }
        let waits = self.op.map(|waiting| waiting.op);
        match (cmd.key, waits) {
            (keys::ESC, _) => self.escape(),
            ('i' | 'a', Some(_)) => self.text_object(cmd),
            ('i' | 'a', _) if self.mode.is_visual() => self.text_object(cmd),
            ('v' | 'V' | '\x16', _) => self.visual_key(cmd),
            (':', Some(_)) => {
                self.clear_command();
                self.anywhere(cmd)
            }
            _ if self.mode.is_visual() => self.visual_command(cmd),
            // `guu`, `gUU`, `g~~` and `gcc`
            ('u', Some(op @ Op::Lower)) | ('U', Some(op @ Op::Upper)) | ('~', Some(op @ Op::SwapCase)) | ('c', Some(op @ Op::Comment)) => {
                self.operator(op, cmd)
            }
            _ => match Op::of(cmd.key, cmd.sub) {
                Some(op) => self.operator(op, cmd),
                None if waits.is_some() => Err(Fail::Beep),
                None => self.simple(cmd),
            },
        }
    }

    fn escape(&mut self) -> Res {
        if self.mode.is_visual() {
            // The column was worked out while selecting: on a tab in front of the other end it is where the tab
            // begins.
            let text = self.text();
            let (start, after) = text.columns(text.clamp(self.cur, false));
            let column = if self.cur < self.anchor { start } else { after.saturating_sub(1).max(start) };
            self.leave_visual();
            self.want = Want::Column(column);
        }
        self.clear_command();
        Ok(())
    }

    /// Commands that are neither motions nor operators.
    fn simple(&mut self, cmd: &Cmd) -> Res {
        match cmd.key {
            '"' => self.name_register(cmd.arg),
            'i' | 'a' | 'I' | 'A' => self.start_insert(cmd),
            'o' | 'O' => self.open_line(cmd),
            'R' => self.start_replace(cmd),
            'x' | keys::DELETE => self.as_keys(cmd, Op::Delete, 'l'),
            'X' => self.as_keys(cmd, Op::Delete, 'h'),
            'D' => self.as_keys(cmd, Op::Delete, '$'),
            'C' => self.as_keys(cmd, Op::Change, '$'),
            's' => self.as_keys(cmd, Op::Change, 'l'),
            'S' => self.as_keys(cmd, Op::Change, 'c'),
            'Y' => self.as_keys(cmd, Op::Yank, 'y'),
            'r' => self.replace_chars(cmd),
            '~' => self.swap_case(cmd.times()),
            'J' => self.join_count(cmd),
            'p' | 'P' => self.put_command(cmd),
            'u' => self.undo(cmd.times()),
            '\x12' => self.redo_undone(cmd.times()),
            '.' => self.repeat(cmd.count),
            '\x01' | '\x18' => self.add(cmd.times(), cmd.key == '\x18'),
            'g' => match cmd.sub {
                'v' => self.select_again(),
                'd' => self.run_jump("go.definition", json!({})),
                't' if cmd.count > 0 => self.run_jump("tab.select", json!({ "index": cmd.count - 1 })),
                't' => self.run_jump("tab.next", json!({})),
                'T' => {
                    self.run_jump("tab.previous", json!({}))?;
                    (1..cmd.times().min(1000)).try_for_each(|_| self.run("tab.previous", json!({})))
                }
                _ => Err(Fail::Beep),
            },
            _ => self.anywhere(cmd),
        }
    }

    /// Commands that are the same in visual mode.
    pub fn anywhere(&mut self, cmd: &Cmd) -> Res {
        match cmd.key {
            'm' => self.set_mark(cmd.arg),
            'q' => self.record(cmd.arg),
            '@' => self.play(cmd.arg, cmd.times()),
            '\x0f' => self.jump(-(cmd.times() as isize)),
            keys::TAB => self.jump(cmd.times() as isize),
            ':' => {
                self.open_command_line(cmd.count);
                Ok(())
            }
            'z' => self.z_command(cmd),
            '\x17' => self.window_command(cmd),
            _ => self.scroll_command(cmd),
        }
    }

    /// Runs a command of the editor. What it selects or where it goes is seen at the next key.
    pub fn run(&mut self, command: &str, args: serde_json::Value) -> Res {
        self.finish_step();
        self.sync_out();
        self.ran = true;
        self.h.run(command, args).map_err(Fail::Say)
    }

    /// Goes `count` lines down or up, as far as there are any. Only from the last line it fails. Lines that
    /// are folded away are gone over as one.
    pub fn lines_by(&mut self, count: usize, down: bool) -> Res {
        let text = self.text();
        let mut line = self.cur.line;
        if count > 0 && line == if down { text.last() } else { 0 } {
            return Err(Fail::Beep);
        }
        for _ in 0..count {
            let fold = self.h.folded(line);
            let next = if down { fold.end } else { fold.start.wrapping_sub(1) };
            if next > text.last() {
                break;
            }
            line = next;
        }
        if count > 0 && !down {
            line = self.h.folded(line).start;
        }
        self.onto_line(&text, line);
        Ok(())
    }
}
