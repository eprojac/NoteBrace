//! A plain text with undo that Vim works on, and cases that the real one has answered.
#![allow(dead_code)]

use std::collections::HashMap;
use std::ops::Range;

use notebrace_config::keys::{Chord, Key, Mods};
use notebrace_text::{Buffer, Edit, Sel, Selections, indent_columns, indent_text};
use notebrace_vim::{Host, Mode, Options, Place, Taken, Vim};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One step of undo: how to take it back and how to make it again, and the carets before and after it.
#[derive(Clone, Default)]
struct Step {
    undo: Vec<Vec<Edit>>,
    redo: Vec<Vec<Edit>>,
    before: Selections,
    after: Selections,
    /// `cut` as it was before it.
    cut: bool,
}

pub struct Plain {
    pub text: Buffer,
    pub id: u64,
    pub path: Option<String>,
    pub options: Options,
    pub carets: Selections,
    steps: Vec<Step>,
    undone: Vec<Step>,
    /// How many there ever were.
    pub made: usize,
    /// The last line has no line break, as far as anybody can tell.
    cut: bool,
    open: bool,
    pub clipboard: String,
    pub top: usize,
    pub height: usize,
    /// What was said, and the commands that were run.
    pub said: Vec<String>,
    pub ran: Vec<(String, Value)>,
    pub marked: Option<String>,
    pub settings: HashMap<String, Value>,
    pub folds: Vec<Range<usize>>,
    /// The text cannot be changed.
    pub locked: bool,
    /// Columns of a row, where lines wrap.
    pub wrap: Option<usize>,
    /// Brackets get their other half, and Enter takes the word that is offered, as in the editor.
    pub helps: bool,
    /// As in the editor while typing: one caret where the newest one is leaves the others where they are.
    pub carets_stay: bool,
}

impl Plain {
    pub fn new(text: &str) -> Self {
        Self {
            text: Buffer::new(text),
            id: 1,
            path: Some("/tmp/notes.txt".into()),
            options: Options {
                tab_width: 4,
                shift_width: 4,
                spaces: false,
                ctrl_keys: true,
                clipboard: false,
                leave_insert: String::new(),
                line_comment: Some("//".into()),
                auto_indent: false,
            },
            carets: Selections::caret(0),
            steps: Vec::new(),
            undone: Vec::new(),
            made: 0,
            cut: false,
            open: false,
            clipboard: String::new(),
            top: 0,
            height: 23,
            said: Vec::new(),
            ran: Vec::new(),
            marked: None,
            settings: HashMap::new(),
            folds: Vec::new(),
            locked: false,
            wrap: None,
            helps: false,
            carets_stay: false,
        }
    }

    /// Changes the text as the editor does it, for undo too.
    fn make(&mut self, edits: Vec<Edit>, after: Selections) {
        assert!(edits.windows(2).all(|two| two[0].range.end <= two[1].range.start), "the edits are in order: {edits:?}");
        for edit in &edits {
            let at = |offset: usize| offset <= self.text.len() && self.text.clamp(offset) == offset;
            assert!(at(edit.range.start) && at(edit.range.end), "the edit is between characters: {edit:?}");
        }
        if !self.open || self.steps.is_empty() {
            self.steps.push(Step { before: self.carets.clone(), cut: self.cut, ..Step::default() });
        }
        self.undone.clear();
        let back = self.text.apply(&edits);
        self.cut |= self.text.is_empty();
        let step = self.steps.last_mut().unwrap();
        step.undo.push(back);
        step.redo.push(edits);
        step.after = after.clone();
        self.carets = after;
    }

    /// Applies lists of edits and says what they changed.
    fn go(&mut self, lists: &[Vec<Edit>]) -> Range<usize> {
        let (mut start, mut tail) = (usize::MAX, usize::MAX);
        for edits in lists {
            let len = self.text.len();
            start = start.min(edits.iter().map(|edit| edit.range.start).min().unwrap());
            tail = tail.min(len - edits.iter().map(|edit| edit.range.end).max().unwrap());
            self.text.apply(edits);
        }
        start..start.max(self.text.len() - tail)
    }

    fn over_carets(&mut self, text: &str) {
        let edits: Vec<Edit> = self.carets.iter().map(|sel| Edit::replace(sel.range(), text)).collect();
        let after = self.carets.after(&edits);
        self.make(edits, after);
    }

    fn reveal(&mut self) {
        let line = self.text.line_of(self.carets.newest().head);
        let lines = self.text.line_count() - usize::from(self.text.line_len(self.text.line_count() - 1) == 0);
        // Far away it comes to the middle, as in the real one.
        if line < self.top {
            self.top = if self.top - line >= self.height / 2 - 1 { line.saturating_sub((self.height - 1) / 2) } else { line };
        } else if line >= self.top + self.height {
            let (more, below) = (line - self.top - self.height, lines.saturating_sub(line + 1));
            let far = 1 + more + more.min(below) > self.height;
            self.top = if far { (line - self.height / 2).min(lines.saturating_sub(self.height)) } else { line + 1 - self.height };
        }
    }
}

impl Host for Plain {
    fn text(&self) -> &Buffer {
        &self.text
    }

    fn text_id(&self) -> u64 {
        self.id
    }

    fn path(&self) -> Option<String> {
        self.path.clone()
    }

    fn options(&self) -> Options {
        self.options.clone()
    }

    fn carets(&self) -> Selections {
        self.carets.clone()
    }

    fn set_carets(&mut self, carets: Selections) {
        for sel in carets.iter() {
            assert!(sel.end() <= self.text.len() && self.text.clamp(sel.head) == sel.head, "the caret is between characters: {sel:?}");
        }
        if self.carets_stay && carets.len() == 1 && carets.newest().head == self.carets.newest().head {
            return;
        }
        self.carets = carets;
        self.reveal();
    }

    fn edit(&mut self, edits: Vec<Edit>, after: Selections) -> bool {
        if !self.locked {
            self.make(edits, after);
        }
        !self.locked
    }

    fn begin(&mut self) {
        assert!(!self.open, "a step was begun twice");
        self.open = true;
        self.steps.push(Step { before: self.carets.clone(), cut: self.cut, ..Step::default() });
    }

    fn end(&mut self) {
        assert!(self.open, "a step ended that was not begun");
        self.open = false;
        let before = self.steps.len() - 1;
        self.steps.retain(|step| !step.undo.is_empty());
        self.made += self.steps.len() - before;
        if let Some(step) = self.steps.last_mut() {
            step.after = self.carets.clone();
        }
    }

    fn undo(&mut self) -> Option<Range<usize>> {
        let step = self.steps.pop()?;
        let lists: Vec<Vec<Edit>> = step.undo.iter().rev().cloned().collect();
        let range = self.go(&lists);
        self.carets = step.before.clone();
        self.cut = step.cut;
        self.undone.push(step);
        Some(range)
    }

    fn redo(&mut self) -> Option<Range<usize>> {
        let step = self.undone.pop()?;
        let range = self.go(&step.redo.clone());
        self.carets = step.after.clone();
        self.steps.push(step);
        Some(range)
    }

    fn indent_at(&self, at: usize) -> String {
        let line = self.text.line_of(at);
        let (head, tab) = (self.text.line_head(line), self.options.tab_width);
        if self.options.auto_indent { indent_text(indent_columns(&head, tab), tab, !self.options.spaces) } else { String::new() }
    }

    fn press(&mut self, chord: Chord) {
        match chord.key {
            Key::Enter => {
                let at = self.carets.newest().head;
                let line = self.text.line_of(at);
                let (mut indent, mut end) = (String::new(), at);
                if self.options.auto_indent {
                    let (head, tab) = (self.text.line_head(line), self.options.tab_width);
                    let before = head.len().min(at - self.text.line_start(line));
                    indent = indent_text(indent_columns(&head[..before], tab), tab, !self.options.spaces);
                    let rest = self.text.slice(at..self.text.line_end(line));
                    end += rest.len() - rest.trim_start().len();
                }
                if self.carets.len() == 1 {
                    let after = Selections::caret(at + 1 + indent.len());
                    self.make(vec![Edit::replace(at..end, format!("\n{indent}"))], after);
                } else {
                    self.over_carets(&format!("\n{indent}"));
                }
            }
            Key::Tab if self.options.spaces => {
                let width = self.options.tab_width;
                let column = self.text.column(self.carets.newest().head, width);
                self.over_carets(&" ".repeat(width - column % width));
            }
            Key::Tab => self.over_carets("\t"),
            Key::Backspace | Key::Delete => {
                let step = |at: usize| if chord.key == Key::Backspace { self.text.prev_grapheme(at)..at } else { at..self.text.next_grapheme(at) };
                let edits: Vec<Edit> = self
                    .carets
                    .iter()
                    .map(|sel| if sel.is_empty() { step(sel.head) } else { sel.range() })
                    .filter(|r| !r.is_empty())
                    .map(Edit::delete)
                    .collect();
                let after = self.carets.after(&edits);
                if !edits.is_empty() {
                    self.make(edits, after);
                }
            }
            Key::Char('(') if self.helps => {
                self.over_carets("()");
                self.carets = self.carets.map(|sel| Sel::caret(sel.head - 1));
            }
            Key::Char(_) if chord.mods.ctrl => {}
            Key::Char(c) => self.over_carets(&if chord.mods.shift { c.to_uppercase().to_string() } else { c.to_string() }),
            Key::Space => self.over_carets(" "),
            _ => {}
        }
    }

    fn clipboard(&mut self) -> String {
        self.clipboard.clone()
    }

    fn set_clipboard(&mut self, text: String) {
        self.clipboard = text;
    }

    fn shown(&self) -> Range<usize> {
        self.top..(self.top + self.height).min(self.text.line_count())
    }

    fn height(&self) -> usize {
        self.height
    }

    fn scroll_to(&mut self, line: usize, place: Place) {
        self.top = match place {
            Place::Top => line,
            Place::Middle => line.saturating_sub(self.height / 2),
            Place::Bottom => (line + 1).saturating_sub(self.height),
        };
    }

    fn by_rows(&self, from: usize, rows: isize) -> usize {
        let line = self.text.line_of(from);
        let Some(width) = self.wrap else {
            let to = line.saturating_add_signed(rows).min(self.text.line_count() - 1);
            return self.text.at_column(to, self.text.column(from, 4), 4);
        };
        let at = from - self.text.line_start(line);
        let to = at.saturating_add_signed(rows * width as isize);
        self.text.line_start(line) + to.min(self.text.line_len(line))
    }

    fn row(&self, at: usize) -> Range<usize> {
        let line = self.text.line_of(at);
        let (start, end) = (self.text.line_start(line), self.text.line_end(line));
        let Some(width) = self.wrap else { return start..end };
        let first = start + (at - start) / width * width;
        first..(first + width).min(end)
    }

    fn folded(&self, line: usize) -> Range<usize> {
        self.folds.iter().find(|fold| fold.contains(&line)).cloned().unwrap_or(line..line + 1)
    }

    fn run(&mut self, command: &str, args: Value) -> Result<(), String> {
        self.ran.push((command.to_owned(), args.clone()));
        match command {
            "settings.set" => {
                self.settings.insert(args["name"].as_str().unwrap().to_owned(), args["value"].clone());
                Ok(())
            }
            "file.close" if self.path.is_none() => Err("There is nothing to close".into()),
            "go.definition" => {
                self.carets = Selections::caret(0);
                Ok(())
            }
            // The file of a mark or a jump comes to the front, with the same text.
            "go.place" => {
                let place = |name: &str| args[name].as_u64().map_or(0, |n| n as usize - 1);
                self.id = if args["path"] == "/tmp/notes.txt" { 1 } else { 2 };
                self.path = args["path"].as_str().map(str::to_owned);
                self.carets = Selections::caret(self.text.line_start(place("line")) + place("column"));
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn setting(&self, name: &str) -> Value {
        self.settings.get(name).cloned().unwrap_or(Value::Null)
    }

    fn say(&mut self, text: &str) {
        self.said.push(text.to_owned());
    }

    fn mark_found(&mut self, pattern: Option<&str>) {
        self.marked = pattern.map(str::to_owned);
    }
}

/// The key press of a character. Keys without one have a place in the private part of Unicode.
pub fn chord(c: char) -> Chord {
    const NAMED: [(char, Key); 14] = [
        ('\x1b', Key::Escape),
        ('\r', Key::Enter),
        ('\t', Key::Tab),
        (' ', Key::Space),
        ('\u{f700}', Key::Up),
        ('\u{f701}', Key::Down),
        ('\u{f702}', Key::Left),
        ('\u{f703}', Key::Right),
        ('\u{f728}', Key::Delete),
        ('\u{f729}', Key::Home),
        ('\u{f72b}', Key::End),
        ('\u{f72c}', Key::PageUp),
        ('\u{f72d}', Key::PageDown),
        ('\u{f7ff}', Key::Backspace),
    ];
    match NAMED.iter().find(|(named, _)| *named == c) {
        Some((_, key)) => Chord::new(Mods::NONE, *key),
        None if c.is_ascii_control() => Chord::new(Mods::CTRL, Key::Char(((c as u8) ^ 0x40).to_ascii_lowercase() as char)),
        None => Chord::character(c),
    }
}

/// Presses the keys one after the other. What Vim leaves alone goes to the text, as in the editor.
pub fn press(vim: &mut Vim, host: &mut Plain, keys: &str) {
    for c in keys.chars() {
        if vim.press(chord(c), host) == Taken::No {
            host.press(chord(c));
        }
    }
}

/// A text, where the cursor is in it, and keys; and what the real Vim made of them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Case {
    /// The text. There is a line break after the last line, which is not written down.
    pub t: String,
    /// The line from 1 and the byte from 0.
    pub c: [usize; 2],
    pub k: String,
    /// Options, as `:set` takes them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub o: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<Answer>,
    /// The keys with something between the commands, for who makes the case shorter.
    #[serde(default, skip_serializing)]
    pub p: String,
}

/// What became of it. Only what is worth telling is written down.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Answer {
    /// The text, when it is another one now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<String>,
    pub c: [usize; 2],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub m: String,
    /// The registers `"`, `0` and `a`, each with its kind in front, as far as they are not empty.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub r: HashMap<String, String>,
    /// The marks `[` and `]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub k: Vec<[usize; 2]>,
    /// The other end of what is selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<[usize; 2]>,
    /// The line at the bottom.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub l: String,
    /// How many steps of undo were made, where that tells something.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u: usize,
    /// Something happened that the real one does in another way.
    #[serde(skip)]
    pub n: bool,
    /// The text had no character at some time.
    #[serde(skip)]
    pub e: bool,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What our Vim makes of a case, and whether it waits for another key.
pub fn ours(case: &Case) -> (Answer, bool) {
    let mut host = Plain::new(&format!("{}\n", case.t));
    if case.t.is_empty() {
        host = Plain::new("");
    }
    let mut vim = Vim::default();
    for option in case.o.split_whitespace() {
        match option.split_once('=') {
            Some(("ts" | "sw", width)) => (host.options.tab_width, host.options.shift_width) = (width.parse().unwrap(), width.parse().unwrap()),
            _ if option == "et" => host.options.spaces = true,
            _ if option == "ai" => host.options.auto_indent = true,
            _ => press(&mut vim, &mut host, &format!(":set {option}\r")),
        }
    }
    let start = host.text.line_start(case.c[0] - 1) + case.c[1];
    host.set_carets(Selections::caret(start));
    host.scroll_to(case.c[0] - 1, Place::Middle);
    let (mut odd, mut emptied) = (false, false);
    for c in case.k.chars() {
        odd |= c == ':' && vim.mode() == Mode::Normal && !vim.pending().is_empty() && !vim.wants_character();
        // The real one types the keys in a register that Ctrl-R puts in, which are put in here as they are.
        odd |= case.k.contains('\x12') && holds_keys(&vim);
        press(&mut vim, &mut host, c.encode_utf8(&mut [0; 4]));
        emptied |= host.text.is_empty();
    }
    (Answer { e: emptied, ..tell(&vim, &host, case, odd) }, !vim.pending().is_empty())
}

/// Whether a register holds keys that are no characters, such as from a recording.
fn holds_keys(vim: &Vim) -> bool {
    let key = |c: char| ('\u{f700}'..='\u{f7ff}').contains(&c) || c == '\x1b';
    "\"0abcdefghijklmnopqrstuvwxyz".chars().any(|name| vim.register(name).is_some_and(|(_, text)| text.contains(key)))
}

fn tell(vim: &Vim, host: &Plain, case: &Case, odd: bool) -> Answer {
    let before = case.t.as_str();
    let at = vim.cursor(&host.text).unwrap_or(host.carets.newest().head);
    let place = |offset: usize| {
        let line = host.text.line_of(offset);
        [line + 1, offset - host.text.line_start(line)]
    };
    let text = host.text.to_text();
    // An empty text has no line break at its end, and gets none.
    let text = if before.is_empty() || host.cut { text } else { text.strip_suffix('\n').unwrap_or(&text).to_owned() };
    let mode = match vim.mode() {
        Mode::Normal => "",
        Mode::Insert => "i",
        Mode::Replace => "R",
        Mode::Visual => "v",
        Mode::VisualLine => "V",
        Mode::VisualBlock => "\x16",
        Mode::Command => "c",
    };
    let mut r = HashMap::new();
    for name in ['"', '0', 'a'] {
        if let Some((kind, text)) = vim.register(name).filter(|(_, text)| !text.is_empty()) {
            // The real one keeps a key with a name in a way of its own.
            let named = |c: char| ('\u{f700}'..='\u{f7ff}').contains(&c);
            r.insert(name.to_string(), kind + &text.replace(named, ""));
        }
    }
    let start = |[line, col]: [usize; 2]| {
        let line_start = host.text.line_start((line - 1).min(host.text.line_count() - 1));
        let inside = col < host.text.line_len((line - 1).min(host.text.line_count() - 1));
        let at = host.text.clamp(line_start + col);
        let before = host.text.prev_grapheme(at);
        let at = if inside && host.text.next_grapheme(before) > at { before } else { at };
        [line, if inside { at - line_start } else { col }]
    };
    let marks = [vim.mark('['), vim.mark(']')].map(|mark| mark.map_or([1, 0], start));
    let named = case.k.contains(['p', 'P', '\x12'])
        && ['"', '0', 'a'].iter().any(|name| vim.register(*name).is_some_and(|(_, text)| text.contains(|c| ('\u{f700}'..='\u{f7ff}').contains(&c))));
    Answer {
        t: (text != before).then_some(text),
        c: if vim.mode() == Mode::Command { [0, 0] } else { place(at) },
        m: mode.into(),
        r,
        k: if marks == [[1, 0], [1, 0]] { Vec::new() } else { marks.to_vec() },
        v: vim.mode().title().starts_with('V').then(|| vim.anchor(&host.text)).map(place),
        l: vim.command_line().map(|(line, _)| line.to_owned()).unwrap_or_default(),
        u: host.made,
        n: odd || named,
        e: false,
    }
}
