//! Modes, motions, operators and the command line of Vim.
//!
//! [`Vim`] takes one key press after the other and works on a [`Host`]: the editor around it. It knows
//! nothing about windows and colours, so that it can be tested with a plain text, and compared with
//! the original.

mod add;
mod block;
mod change;
mod cmdline;
mod ed;
mod ex;
mod help;
mod host;
mod insert;
mod keys;
mod marks;
mod motion;
mod normal;
mod object;
mod operate;
mod pairs;
mod pattern;
mod put;
mod register;
mod repeat;
mod scroll;
mod search;
mod state;
mod text;
mod undo;
mod visual;
mod walk;

use std::collections::{HashMap, VecDeque};

use notebrace_config::keys::Chord;
use notebrace_text::{Buffer, Edit, Selections};

use ed::{Ed, Want};
use repeat::Item;
use text::Pos;

pub use help::help;
pub use host::{Host, Options, Place};

/// What the keys mean now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Replace,
    Visual,
    VisualLine,
    VisualBlock,
    /// A command after `:`, or what to search for after `/` and `?`.
    Command,
}

impl Mode {
    /// Whether text is selected.
    pub const fn is_visual(self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine | Mode::VisualBlock)
    }

    /// Whether what is typed goes into the text.
    pub const fn is_typing(self) -> bool {
        matches!(self, Mode::Insert | Mode::Replace)
    }

    /// As the status bar says it.
    pub const fn title(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Replace => "REPLACE",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "VISUAL LINE",
            Mode::VisualBlock => "VISUAL BLOCK",
            Mode::Command => "COMMAND",
        }
    }
}

/// What became of a key press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Taken {
    /// Vim used it, or waits for the next one.
    Yes,
    /// It means nothing to Vim here: the other key bindings may have it, and typing goes on as usual.
    No,
}

/// Everything Vim remembers between two keys, for all texts of a window.
#[derive(Debug, Default)]
pub struct Vim {
    mode: Mode,
    /// Where the cursor is, where the selection began, and the column that moves up and down keep.
    cur: Pos,
    anchor: Pos,
    want: Want,
    /// `want` as it was when the selection began, as long as the cursor is still there.
    start_want: Option<Want>,
    /// The carets as Vim put them last: others say that something else moved them.
    put: Option<Selections>,

    /// The keys of a command so far, and as they are shown.
    typed: Vec<char>,
    shown: String,
    op: Option<operate::Waiting>,
    reg: Option<char>,
    count: usize,
    last_cmd: normal::Cmd,
    moved: operate::Moved,

    /// Keys that wait while a recording or `.` is played.
    queue: VecDeque<Item>,
    playing: bool,
    /// What `.` did when it is played again, to have it back in the end.
    repeating: Option<repeat::Repeating>,
    redo: Option<repeat::Redo>,
    redo_before: Option<repeat::Redo>,
    redo_area: Option<operate::Size>,
    last_size: Option<operate::Size>,
    record: Option<repeat::Record>,
    played: Option<char>,

    /// A step of undo was begun.
    step: bool,
    /// Where undo puts the cursor back, when the step begins later than the key that asked for it.
    step_at: Option<Pos>,
    /// The mode of a selection that a capital letter such as `D` made one of lines, for `gv`.
    was: Option<Mode>,
    /// A command of the editor ran, which may have changed anything.
    ran: bool,

    insertion: insert::Insertion,
    once: Option<insert::Once>,

    text_id: u64,
    /// The cursor is in the empty line after the last line break.
    below: bool,
    place: marks::Place,
    places: HashMap<u64, marks::Place>,
    jumps: marks::Jumps,
    /// Marks `A` to `Z`.
    files: HashMap<char, marks::Jump>,
    registers: register::Registers,

    find: Option<motion::Find>,
    search: search::Search,
    /// `:set ic`
    ignore_case: bool,
    /// Lines of half a window, when a count changed them.
    half: Option<usize>,

    line: Option<cmdline::Line>,
    /// What was typed last into the line at the bottom.
    line_done: String,
    history: cmdline::History,
    asking: Option<ex::Asking>,
}

impl Vim {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The character that the cursor stands on in visual mode, where the carets say what is selected.
    /// `None` in the other modes: there it is where the newest caret is.
    pub fn cursor(&self, text: &Buffer) -> Option<usize> {
        self.mode.is_visual().then(|| text::Text::new(text, true, 1).offset(self.cur))
    }

    /// The other end of what is selected.
    pub fn anchor(&self, text: &Buffer) -> usize {
        text::Text::new(text, true, 1).offset(self.anchor)
    }

    /// Where a mark is in the text in front: its line from 1, and its byte in it from 0.
    pub fn mark(&self, name: char) -> Option<[usize; 2]> {
        self.place_of(name).map(|at| [at.line + 1, at.col])
    }

    /// What a register holds, and how it was cut: `v` for characters, `V` for lines, and for a block
    /// Ctrl-V with its width.
    pub fn register(&self, name: char) -> Option<(String, &str)> {
        self.registers.get(name).map(|register| (register.kind.sign(), register.text.as_str()))
    }

    /// The register that the keys are recorded into, if any.
    pub fn recording(&self) -> Option<char> {
        self.record.as_ref().map(|record| record.reg)
    }

    /// The keys of a command that is not complete yet, such as `2d`, for the status bar.
    pub fn pending(&self) -> &str {
        &self.shown
    }

    /// Whether the next key is a character of the text, such as after `f` and `r`, and no command.
    pub fn wants_character(&self) -> bool {
        match self.mode {
            Mode::Insert | Mode::Replace => self.insertion.wants_character(),
            Mode::Command => self.line.as_ref().is_some_and(cmdline::Line::wants_character),
            _ => normal::wants_character(&self.typed, self.reading()),
        }
    }

    fn reading(&self) -> normal::Reading {
        normal::Reading { waits: self.op.is_some(), visual: self.mode.is_visual(), recorded: self.record.is_some() || self.playing }
    }

    /// The line at the bottom while it is open, with its first character, and where the caret is in it.
    pub fn command_line(&self) -> Option<(&str, usize)> {
        self.line.as_ref().map(|line| (line.text.as_str(), line.at))
    }

    /// Takes one key press. Typed characters come as [`Chord::character`].
    pub fn press(&mut self, chord: Chord, host: &mut dyn Host) -> Taken {
        let Some(key) = keys::of_chord(chord).filter(|key| self.knows(*key, host)) else {
            if self.once.is_some() {
                // After Ctrl-O a key that means nothing here is the one command, as in the real one.
                let mut ed = Ed { v: self, h: host };
                ed.sync_in();
                ed.go_on_inserting();
                ed.settle();
            }
            return Taken::No;
        };
        let mut ed = Ed { v: self, h: host };
        ed.sync_in();
        if let Some(record) = &mut ed.v.record {
            record.keys.push(key);
        }
        ed.work(key);
        ed.settle();
        Taken::Yes
    }

    /// Whether the key means something in this mode.
    fn knows(&self, key: char, host: &dyn Host) -> bool {
        let special = key.is_ascii_control() && !matches!(key, keys::ESC | keys::ENTER | keys::TAB);
        let window = !self.mode.is_typing() && self.mode != Mode::Command && normal::wants_window_key(&self.typed);
        if !special || window || self.wants_character() {
            return true;
        }
        let known = match self.mode {
            Mode::Insert | Mode::Replace => "\x04\x0f\x12\x14\x15\x17",
            Mode::Command => "\x12\x15\x17",
            _ => "\x01\x02\x04\x06\x0f\x12\x15\x16\x17\x18",
        };
        known.contains(key) && host.options().ctrl_keys
    }

    /// The carets were moved by something else, such as the mouse or another command: what is selected
    /// now decides between normal and visual mode.
    pub fn moved(&mut self, host: &mut dyn Host) {
        let mut ed = Ed { v: self, h: host };
        ed.v.put = None;
        ed.sync_in();
        ed.settle();
    }

    /// Something else than Vim changed the text: the marks go with it. `before` and `after` are the text
    /// before and after `edits`, which are in ascending order and do not overlap.
    pub fn edited(&mut self, text_id: u64, before: &Buffer, after: &Buffer, edits: &[Edit]) {
        self.follow(text_id, before, after, edits);
    }

    /// Another text comes to the front, or the window loses the keyboard: what was begun is given up.
    pub fn leave(&mut self, host: &mut dyn Host) {
        Ed { v: self, h: host }.give_up();
    }
}
