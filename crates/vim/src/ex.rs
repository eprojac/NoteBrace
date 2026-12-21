//! Commands after `:`. A line is taken apart here; `:s` and `:set` are in the files of the folder `ex`.

mod replace;
mod set;

use serde_json::json;

use crate::ed::{Ed, Res, say};
use crate::operate::{Op, Span};
use crate::register::is_register;
use crate::search::{find, pattern_len};
use crate::text::Pos;

pub use replace::Asking;

/// A command as it was typed.
pub struct Call<'a> {
    pub name: &'static str,
    /// The lines it is for, from the first to the last.
    pub first: usize,
    pub last: usize,
    pub bang: bool,
    pub arg: &'a str,
}

/// A command: its name, how much of it has to be typed, and whether something comes after it.
struct Command(&'static str, usize, bool);

const COMMANDS: &[Command] = &[
    Command("bnext", 2, false),
    Command("bprevious", 2, false),
    Command("delete", 1, true),
    Command("edit", 1, true),
    Command("nohlsearch", 3, false),
    Command("qall", 2, false),
    Command("quit", 1, false),
    Command("set", 2, true),
    Command("split", 2, true),
    Command("substitute", 1, true),
    Command("vsplit", 2, true),
    Command("wall", 2, false),
    Command("wq", 2, false),
    Command("write", 1, true),
    Command("xit", 1, false),
];

impl Ed<'_> {
    /// Runs a line: the lines it is for, and a command. Without a command the cursor goes to the last line.
    pub fn ex_line(&mut self, line: &str) -> Res {
        let mut rest = line.trim_start_matches([' ', '\t', ':']);
        let range = self.read_lines(&mut rest)?;
        let line = rest.trim_matches([' ', '\t']);
        let last = self.text().last();
        if line.is_empty() {
            if let Some((_, to)) = range {
                self.cur.line = (to.max(1) as usize - 1).min(last);
                self.onto_first_char();
            }
            return Ok(());
        }
        let (name, rest) = line.split_at(line.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(line.len()));
        let Some(Command(name, _, more)) = COMMANDS.iter().find(|Command(full, short, _)| name.len() >= *short && full.starts_with(name)) else {
            return say(format!("There is no such command: {line}"));
        };
        let (from, to) = range.unwrap_or((self.cur.line as isize + 1, self.cur.line as isize + 1));
        if from > to {
            return say("The first line comes after the last one");
        }
        if from < 0 || to > last as isize + 1 {
            return say("There are no such lines");
        }
        let all = from <= 1 && to == last as isize + 1;
        if range.is_some() && !matches!(*name, "substitute" | "delete") && !(all && *name == "write") {
            return say(format!("No lines can be given for :{name}"));
        }
        let arg = rest.trim_start_matches('!');
        let bang = arg.len() < rest.len();
        let arg = arg.trim_start_matches([' ', '\t']);
        if !more && !arg.is_empty() {
            return say(format!("Nothing is known for this: {arg}"));
        }
        // What is folded away belongs to the line that stands for it. A fold may take in the end of the last
        // line, which the editor counts as one more.
        let first = self.h.folded(from.max(1) as usize - 1).start;
        let last = (self.h.folded(to.max(1) as usize - 1).end - 1).min(last);
        self.ex_command(&Call { name, first, last, bang, arg })
    }

    fn ex_command(&mut self, call: &Call) -> Res {
        let path = json!({ "path": call.arg });
        match call.name {
            "substitute" => self.ex_substitute(call),
            "delete" => self.ex_delete(call),
            "set" => call.arg.split_whitespace().try_for_each(|one| self.set_one(one)).and_then(|()| self.tell_settings(call.arg)),
            "nohlsearch" => {
                self.h.mark_found(None);
                Ok(())
            }
            "write" if call.arg.is_empty() => self.run("file.save", json!({})),
            "write" => self.run("file.saveAs", path),
            "wall" => self.run("file.saveAll", json!({})),
            "wq" | "xit" => {
                // A text without a file is asked about when it closes, and saved then.
                if self.h.path().is_some() {
                    self.run("file.save", json!({}))?;
                }
                self.run("file.close", json!({}))
            }
            "quit" => self.run("file.close", if call.bang { json!({ "force": true }) } else { json!({}) }),
            "qall" => self.run("app.quit", json!({})),
            "edit" if !call.arg.is_empty() => self.run_jump("file.open", path),
            "edit" if call.bang => self.run("file.revert", json!({})),
            "edit" => say("The name of a file is missing, or ! to read this one again"),
            "bnext" => self.run_jump("tab.next", json!({})),
            "bprevious" => self.run_jump("tab.previous", json!({})),
            _ if call.arg.is_empty() => self.run("tab.secondView", json!({})),
            _ => self.run("file.open", json!({ "path": call.arg, "beside": true })),
        }
    }

    fn ex_delete(&mut self, call: &Call) -> Res {
        let mut name = call.arg.chars();
        self.reg = name.next();
        if self.reg.is_some_and(|name| !is_register(name)) || name.next().is_some() {
            return say(format!("Nothing is known for this: {}", call.arg));
        }
        self.leave_mark();
        self.cur = self.text().first_char(call.first);
        self.op_delete(&mut Span::of_lines(call.first, call.last), Op::Delete)
    }

    /// The lines in front of a command, if there are any. They count from 1, and 0 is the place in front of all.
    /// Of more than two the last two count; after `;` the next one counts from the one before it.
    fn read_lines(&mut self, rest: &mut &str) -> Res<Option<(isize, isize)>> {
        if let Some(more) = rest.strip_prefix('%') {
            *rest = more;
            return Ok(Some((1, self.text().count() as isize)));
        }
        let mut here = self.cur.line;
        let mut lines = Vec::new();
        loop {
            let line = self.read_address(rest, here)?;
            lines.push(line);
            let Some(more) = rest.strip_prefix([',', ';']) else { break };
            if rest.starts_with(';') {
                here = line.map_or(here, |line| (line.max(1) as usize - 1).min(self.text().last()));
            }
            *rest = more.trim_start_matches([' ', '\t']);
        }
        let last = lines.pop().flatten();
        let Some(first) = lines.pop() else { return Ok(last.map(|line| (line, line))) };
        let here = here as isize + 1;
        Ok(Some((first.unwrap_or(here), last.unwrap_or(here))))
    }

    /// One line: a number, `.`, `$`, a mark or a pattern, and what is added to it. A pattern right
    /// after another line is looked for from there.
    fn read_address(&mut self, rest: &mut &str, here: usize) -> Res<Option<isize>> {
        let text = self.text();
        let mut chars = rest.chars();
        let mut line = match chars.next() {
            Some('.') => Some(here as isize + 1),
            Some('$') => Some(text.count() as isize),
            Some('\'') => Some(self.mark_or_say(chars.next().unwrap_or(' '))?.line as isize + 1),
            _ => {
                let (number, after) = take_number(rest);
                chars = after.chars();
                number
            }
        };
        *rest = chars.as_str();
        while let Some(delimiter) = rest.chars().next().filter(|c| matches!(c, '/' | '?')) {
            let backward = delimiter == '?';
            let inside = rest.get(1..).unwrap_or_default();
            let (typed, after) = inside.split_at(pattern_len(inside, delimiter));
            let pattern = self.use_pattern(typed)?;
            self.search.backward = backward;
            let from = line.filter(|line| *line > 0).map_or(here, |line| (line as usize - 1).min(text.last()));
            let from = Pos::new(from, if backward { 0 } else { text.len(from) + 1 });
            let (at, _) = find(&text, &pattern, from, backward).ok_or_else(|| self.not_found())?;
            *rest = after.strip_prefix(delimiter).unwrap_or(after);
            // A number right behind it moves from the line found, but not out of the text.
            let (by, after) = take_offset(rest).unwrap_or((0, rest));
            *rest = after;
            line = Some((at.line as isize + 1 + by).clamp(1, text.count() as isize));
        }
        loop {
            *rest = rest.trim_start_matches([' ', '\t']);
            let Some((by, after)) = take_offset(rest) else { return Ok(line) };
            *rest = after;
            line = Some(line.unwrap_or(here as isize + 1) + by);
        }
    }
}

/// A number that is added to a line: `+` and `-` alone are one, and a number without a sign is added too.
fn take_offset(text: &str) -> Option<(isize, &str)> {
    let sign = text.chars().next().filter(|c| matches!(c, '+' | '-' | '0'..='9'))?;
    let (by, after) = take_number(text.strip_prefix(['+', '-']).unwrap_or(text));
    let by = by.unwrap_or(1);
    Some((if sign == '-' { -by } else { by }, after))
}

/// The number at the start, and what comes after it.
fn take_number(text: &str) -> (Option<isize>, &str) {
    let (number, rest) = text.split_at(text.bytes().take_while(u8::is_ascii_digit).count());
    // As far as the numbers of a 32-bit system go, in a web page.
    let most = isize::try_from(1_i64 << 40).unwrap_or(isize::MAX);
    ((!number.is_empty()).then(|| number.parse::<isize>().map_or(most, |n| n.min(most))), rest)
}
