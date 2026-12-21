//! The line at the bottom: typing a command or a pattern, with a history.

use notebrace_text::Selections;

use crate::Mode;
use crate::ed::{Ed, Fail, Res, Want};
use crate::keys::{self, ctrl};
use crate::normal::Cmd;
use crate::operate::{Moved, Waiting};
use crate::search::{find, pattern_len};
use crate::text::{Pos, class};

/// So many lines are remembered.
const HISTORY: usize = 200;

/// In a longer text the first match is not shown before Enter, so that typing stays fast.
const MOST_AS_TYPED: usize = 1 << 25;

/// The line while it is open.
#[derive(Clone, Debug)]
pub struct Line {
    /// `:`, `/` or `?`, and what is typed after it.
    pub text: String,
    pub at: usize,
    /// Where it was opened from: the mode, the place, and the operator that waits for the search.
    mode: Mode,
    from: Pos,
    waiting: Option<Waiting>,
    cmd: Cmd,
    /// Ctrl-R was typed.
    asks: bool,
    /// Where in the history it is, and what was typed before going there.
    old: Option<(usize, String)>,
}

/// What was typed into the line before, the newest last.
#[derive(Clone, Debug, Default)]
pub struct History {
    commands: Vec<String>,
    patterns: Vec<String>,
}

impl History {
    fn of(&mut self, first: char) -> &mut Vec<String> {
        if first == ':' { &mut self.commands } else { &mut self.patterns }
    }

    pub fn add(&mut self, first: char, text: &str) {
        let list = self.of(first);
        list.retain(|old| old != text);
        list.push(text.to_owned());
        if list.len() > HISTORY {
            list.remove(0);
        }
    }
}

impl Ed<'_> {
    pub fn open_line_for(&mut self, first: char, text: &str) {
        let text = format!("{first}{text}");
        self.line = Some(Line { mode: self.mode, waiting: self.op, cmd: self.last_cmd, ..Line::new(text, self.cur) });
        self.mode = Mode::Command;
    }

    /// `:`, with the lines that the count or what is selected stands for.
    pub fn open_command_line(&mut self, count: usize) {
        let range = match count {
            _ if self.mode.is_visual() => {
                let (text, anchor, cur) = (self.text(), self.anchor, self.cur);
                self.cur = match self.mode {
                    Mode::VisualLine => Pos::new(anchor.line, 0).min(cur),
                    Mode::VisualBlock => {
                        let line = anchor.line.min(cur.line);
                        Pos::new(line, text.at_column(line, text.columns(anchor).0.min(text.columns(cur).0)))
                    }
                    _ => anchor.min(cur),
                };
                let start = std::mem::replace(&mut self.cur, cur);
                self.leave_visual();
                (self.cur, self.want) = (start, Want::Here);
                "'<,'>".to_owned()
            }
            0 => String::new(),
            1 => ".".to_owned(),
            count => format!(".,.+{}", count - 1),
        };
        self.open_line_for(':', &range);
    }

    pub fn line_key(&mut self, key: char) -> Res {
        if self.asking.is_some() {
            return self.answer(key);
        }
        let Some(line) = &mut self.v.line else { return Err(Fail::Beep) };
        if std::mem::take(&mut line.asks) {
            self.put_register_in_line(key)?;
        } else {
            match key {
                keys::ENTER | '\n' => return self.run_line(),
                keys::BACKSPACE | keys::DELETE if line.text.len() == 1 => return self.close_line(),
                keys::ESC => return self.close_line(),
                keys::UP | keys::DOWN => self.old_line(key == keys::UP),
                '\x12' => line.asks = true,
                key => line.edit(key),
            }
        }
        self.look_as_typed();
        Ok(())
    }

    /// Takes the line away. Where it was opened from comes back.
    fn take_line(&mut self) -> Res<Line> {
        let line = self.line.take().ok_or(Fail::Beep)?;
        if line.text.len() > 1 {
            self.history.add(line.first(), line.typed());
        }
        (self.mode, self.cur) = (line.mode, line.from);
        Ok(line)
    }

    fn close_line(&mut self) -> Res {
        self.take_line()?;
        self.sync_out();
        self.clear_command();
        Ok(())
    }

    /// Enter
    fn run_line(&mut self) -> Res {
        let line = self.take_line()?;
        let typed = line.typed();
        self.op = line.waiting;
        typed.clone_into(&mut self.line_done);
        self.moved = Moved::default();
        let done = if line.first() == ':' { self.ex_line(typed) } else { self.search_typed(line.first() == '?', typed, line.cmd.times()) };
        if done.is_err() {
            self.clear_command();
            self.settle_mark();
            return done;
        }
        if self.mode == Mode::Command {
            return Ok(());
        }
        self.after_motion(line.waiting, &line.cmd)
    }

    fn put_register_in_line(&mut self, name: char) -> Res {
        let register = self.register(Some(name)).ok_or(Fail::Beep)?;
        let Some(line) = &mut self.v.line else { return Err(Fail::Beep) };
        // Line breaks go in as Enter, which runs nothing while it is in the line.
        register.text.chars().for_each(|c| line.insert(if c == '\n' { keys::ENTER } else { c }));
        Ok(())
    }

    /// Goes through what was typed before and starts the same.
    fn old_line(&mut self, up: bool) {
        let Some(line) = &mut self.v.line else { return };
        let list = self.v.history.of(line.first());
        let (from, typed) = line.old.take().unwrap_or_else(|| (list.len(), line.typed().to_owned()));
        let fits = |i: &usize| list.get(*i).is_some_and(|old| old.starts_with(&typed));
        let to = if up { (0..from).rev().find(fits) } else { (from + 1..list.len()).find(fits) };
        let (index, text) = match to.and_then(|i| Some((i, list.get(i)?.clone()))) {
            Some(found) => found,
            None if up => (from, line.typed().to_owned()),
            None => (list.len(), typed.clone()),
        };
        line.old = Some((index, typed));
        line.text.truncate(1);
        line.text += &text;
        line.at = line.text.len();
    }

    /// Shows the first match of a pattern that is being typed.
    fn look_as_typed(&mut self) {
        let text = self.text();
        let Some(line) = self.line.as_ref().filter(|line| line.first() != ':' && text.end() < MOST_AS_TYPED) else { return };
        let (first, typed, from) = (line.first(), line.typed(), line.from);
        let pattern = &typed[..pattern_len(typed, first)];
        let program = Some(pattern).filter(|pattern| !pattern.is_empty()).and_then(|pattern| self.compile(pattern).ok());
        let found = program.and_then(|program| {
            self.h.mark_found(Some(&program.marks));
            find(&text, &program, from, first == '?')
        });
        self.h.set_carets(Selections::caret(text.offset(found.map_or(from, |(at, _)| at))));
        self.want = Want::Here;
    }
}

impl Line {
    pub fn new(text: String, from: Pos) -> Self {
        Self { at: text.len(), text, mode: Mode::Normal, from, waiting: None, cmd: Cmd::default(), asks: false, old: None }
    }

    pub fn wants_character(&self) -> bool {
        self.asks
    }

    fn first(&self) -> char {
        self.text.chars().next().unwrap_or(':')
    }

    fn typed(&self) -> &str {
        self.text.get(1..).unwrap_or_default()
    }

    fn insert(&mut self, key: char) {
        self.text.insert(self.at, key);
        self.at += key.len_utf8();
        self.old = None;
    }

    fn before(&self) -> usize {
        self.text.get(..self.at).and_then(|text| text.char_indices().next_back()).map_or(1, |(i, _)| i.max(1))
    }

    fn after(&self) -> usize {
        self.at + self.text.get(self.at..).and_then(|rest| rest.chars().next()).map_or(0, char::len_utf8)
    }

    fn edit(&mut self, key: char) {
        match key {
            keys::LEFT => self.at = self.before(),
            keys::RIGHT => self.at = self.after(),
            keys::HOME => self.at = 1,
            keys::END => self.at = self.text.len(),
            keys::BACKSPACE => self.delete_to(self.before()),
            // At the end of the line it deletes what is before the cursor.
            keys::DELETE if self.at == self.text.len() => self.delete_to(self.before()),
            keys::DELETE => {
                let to = self.after();
                self.text.replace_range(self.at..to, "");
            }
            '\x15' => self.delete_to(1),
            key if key == ctrl('W') => {
                let typed = self.text.get(1..self.at).unwrap_or_default().trim_end_matches([' ', '\t']);
                let kind = typed.chars().next_back().map(class);
                let left = typed.trim_end_matches(|c| Some(class(c)) == kind);
                self.delete_to(1 + left.len());
            }
            key if key.is_ascii_control() || keys::is_named(key) => {}
            key => self.insert(key),
        }
    }

    fn delete_to(&mut self, to: usize) {
        self.text.replace_range(to..self.at, "");
        self.at = to;
        self.old = None;
    }
}
