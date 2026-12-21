//! Keys that are played again: the last change with `.`, and what was recorded into a register.

use crate::ed::{Ed, Fail, Res};
use crate::normal::Cmd;
use crate::operate::Size;
use crate::register::{Kind, Register, is_register};

/// Keys one press may lead to. A recording that plays itself would never come to an end.
const MOST_KEYS: usize = 2_000_000;

/// Something to work on next.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Item {
    Key(char),
    /// Text that came into being in insert mode with the help of the editor: what was taken away in front
    /// of the cursor, what was put there, and how much of that ended up behind the cursor.
    Text {
        back: usize,
        text: String,
        behind: usize,
    },
    /// The end of what `.` plays.
    Repeated,
}

/// What `.` does again.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Redo {
    pub reg: Option<char>,
    pub count: usize,
    pub keys: Vec<char>,
    /// What was typed after it in insert mode.
    pub typed: Vec<Item>,
    /// As much is selected first.
    pub area: Option<Size>,
}

/// While `.` is played: what it does, what it did before that, and the size of what was selected last.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Repeating {
    redo: Redo,
    before: Redo,
    size: Option<Size>,
}

/// A recording: its register, and the keys so far.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record {
    pub reg: char,
    pub keys: String,
}

impl Ed<'_> {
    /// Works on everything that waits. The first thing that fails ends it.
    pub fn work_off(&mut self) {
        let mut left = MOST_KEYS;
        while let Some(item) = self.queue.pop_front() {
            left -= 1;
            if left == 0 {
                self.queue.clear();
                self.h.say("The recording never came to an end");
                break;
            }
            self.item(item);
        }
        self.playing = false;
    }

    /// `.`
    pub fn repeat(&mut self, count: usize) -> Res {
        // Right after something was typed, Ctrl-O and `.` mean the command before.
        let typed = self.once.is_some() && !self.insertion.moved;
        let redo = if typed { &self.redo_before } else { &self.redo };
        let Some(mut redo) = redo.clone() else { return Err(Fail::Beep) };
        // For what was selected only the count from then is good.
        let before = redo.clone();
        if count > 0 && redo.area.is_none() {
            redo.count = count;
        }
        let mut items = Vec::new();
        items.extend(redo.reg.iter().flat_map(|reg| [Item::Key('"'), Item::Key(*reg)]));
        if redo.count > 0 {
            items.extend(redo.count.to_string().chars().map(Item::Key));
        }
        items.extend(redo.keys.iter().copied().map(Item::Key));
        items.extend(redo.typed.iter().cloned());
        self.clear_command();
        items.push(Item::Repeated);
        self.play_first(items);
        self.repeating = Some(Repeating { redo: redo.clone(), before, size: self.last_size });
        if let Some(size) = redo.area {
            self.redo_area = Some(size);
            self.select_size(&size, 1);
        }
        Ok(())
    }

    /// What `.` did is what it does next time too, with a new count only if it worked.
    pub fn end_of_repeat(&mut self, worked: bool) {
        if let Some(Repeating { mut redo, before, size }) = self.repeating.take() {
            if let Some(now) = self.redo.as_ref().filter(|now| now.keys == redo.keys) {
                // `J` goes on with as many lines as there were.
                redo.count = now.count;
            }
            (self.redo, self.last_size) = (Some(if worked { redo } else { before }), size);
        }
        self.redo_area = None;
    }

    pub fn play_first(&mut self, items: Vec<Item>) {
        for item in items.into_iter().rev() {
            self.queue.push_front(item);
        }
    }

    /// `q`: begins to record, or ends it.
    pub fn record(&mut self, reg: char) -> Res {
        if let Some(mut record) = self.record.take() {
            // The q that ends it is no part of it.
            record.keys.pop();
            if record.reg.is_ascii_uppercase()
                && let Some(old) = self.registers.get(record.reg)
            {
                record.keys.insert_str(0, old.text.trim_end_matches('\n'));
            }
            self.registers.record(record.reg.to_ascii_lowercase(), Register::new(Kind::Chars, record.keys));
            return Ok(());
        }
        // What a recording plays is not recorded again.
        if !self.playing {
            if !reg.is_ascii_alphabetic() {
                return Err(Fail::Beep);
            }
            self.record = Some(Record { reg, keys: String::new() });
        }
        Ok(())
    }

    /// `@`
    pub fn play(&mut self, name: char, times: usize) -> Res {
        let name = if name == '@' { self.played.ok_or_else(|| Fail::Say("Nothing was played yet".into()))? } else { name };
        if !is_register(name) || name == '_' {
            return Err(Fail::Beep);
        }
        let register = self.register_or_say(Some(name))?;
        self.played = Some(name.to_ascii_lowercase());
        self.playing = true;
        for _ in 0..times.min(MOST_KEYS / register.text.len().max(1) + 1) {
            self.play_first(register.text.chars().map(Item::Key).collect());
        }
        Ok(())
    }

    /// What was typed in insert mode comes to what `.` does.
    pub fn redo_typed(&mut self, items: &[Item]) {
        // Every way into insert mode makes what `.` does first.
        self.v.redo.iter_mut().for_each(|redo| redo.typed.extend_from_slice(items));
    }

    /// A command whose keys `.` uses.
    pub fn set_redo(&mut self, cmd: &Cmd) {
        self.new_redo(Redo { reg: self.reg, count: cmd.count, keys: cmd.keys(), ..Redo::default() });
    }

    pub fn new_redo(&mut self, redo: Redo) {
        self.redo_before = self.redo.replace(redo);
    }
}
