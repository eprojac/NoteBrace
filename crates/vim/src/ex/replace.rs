//! `:s`: other text in the place of what a pattern finds, maybe asking for each match.

use notebrace_text::{Edit, Sel, Selections};

use super::Call;
use crate::Mode;
use crate::cmdline::Line;
use crate::ed::{Ed, Fail, Res, Want, say};
use crate::keys;
use crate::operate::{lower, upper};
use crate::pattern::Pattern;
use crate::search::{Area, pattern_len};
use crate::text::{Pos, Text};

/// One match and what takes its place.
#[derive(Clone, Debug)]
struct One {
    start: usize,
    end: usize,
    new: String,
}

/// `:s` with the flag `c` while it waits for an answer.
#[derive(Clone, Debug)]
pub struct Asking {
    /// The last one first.
    rest: Vec<One>,
    /// By how much the text in front of the next match has grown.
    grown: isize,
    /// The lines of the command, while any of them was changed.
    first: usize,
    last: usize,
    changed: bool,
    /// Where the last answer was given.
    at: Pos,
    /// All the rest was replaced without asking: up and down forget the column from before.
    all: bool,
}

impl Ed<'_> {
    pub(super) fn ex_substitute(&mut self, call: &Call) -> Res {
        let mut typed = call.arg.chars();
        let delimiter = typed.next().filter(|c| !c.is_ascii_alphanumeric() && !matches!(c, '\\' | '"' | '|'));
        let Some(delimiter) = delimiter else { return say("What to look for is missing, as in :s/old/new/") };
        let typed = typed.as_str();
        let (pattern, rest) = typed.split_at(pattern_len(typed, delimiter));
        let rest = rest.strip_prefix(delimiter).unwrap_or(rest);
        let (with, rest) = rest.split_at(replacement_len(rest, delimiter));
        let flags = rest.strip_prefix(delimiter).unwrap_or(rest);
        if pattern == "\\n" && with.is_empty() && matches!(flags, "" | "g") {
            return self.join_by_pattern(call);
        }
        let (flags, count) = flags.split_at(flags.find(|c| !matches!(c, 'g' | 'c' | 'i')).unwrap_or(flags.len()));
        // A count after the flags: so many lines from the last one.
        let (first, last) = match count.trim_start() {
            "" => (call.first, call.last),
            count => match count.parse::<usize>() {
                Ok(lines) if lines > 0 && count.bytes().all(|b| b.is_ascii_digit()) => {
                    (call.last, call.last.saturating_add(lines - 1).min(self.text().last()))
                }
                _ => return say(format!("Nothing is known for this: {count}")),
            },
        };
        if with.starts_with("\\=") {
            return say("Nothing is calculated after \\=");
        }
        let with = &with_before(with, &self.search.with);
        self.search.with.clone_from(with);
        let mut program = self.use_pattern(pattern)?;
        if flags.contains('i') {
            program = Pattern::new(&self.search.pattern, true)?;
            self.h.mark_found(Some(&program.marks));
        }
        let text = self.text();
        let mut found = replacements(&text, &program, first, last, flags.contains('g'), with);
        if found.is_empty() {
            return Err(self.not_found());
        }
        self.leave_mark();
        if flags.contains('c') {
            found.reverse();
            self.asking = Some(Asking { rest: found, grown: 0, first, last, changed: false, at: self.cur, all: false });
            // The column that moves up and down keep is the one from before the questions.
            self.wanted(&text);
            return self.ask_next();
        }
        let count = found.len();
        let mut lines: Vec<usize> = found.iter().map(|one| text.pos(one.start).line).collect();
        lines.dedup();
        self.cur = found.first().map_or(self.cur, |one| Pos::new(text.pos(one.start).line, 0));
        let changed = self.cur;
        self.cur.line = self.put_in(found)?.1.line;
        self.set_changed(Pos::new(first, 0), Pos::new((last + self.text().count()).saturating_sub(text.count()), 0));
        self.touched(changed);
        self.onto_first_char();
        if count > 2 {
            self.h.say(&format!("{count} replacements on {} {}", lines.len(), if lines.len() == 1 { "line" } else { "lines" }));
        }
        Ok(())
    }

    /// `:s/\n//`: the lines of the command and the one below them become one, with nothing put between
    /// them, as the real one does it.
    fn join_by_pattern(&mut self, call: &Call) -> Res {
        self.search.with.clear();
        self.use_pattern("\\n")?;
        let last = self.text().last();
        let count = call.last - call.first + 1 + usize::from(call.last < last);
        self.cur.line = call.first;
        if count < 2 {
            return Ok(());
        }
        self.join(call.first, count, false)?;
        if count > 3 {
            self.h.say(&format!("{} replacements on 1 line", count - 1));
        }
        Ok(())
    }

    /// Replaces matches. Marks go with the lines that are added and taken out. Returns where the last new
    /// text starts and ends.
    fn put_in(&mut self, found: Vec<One>) -> Res<(Pos, Pos)> {
        let text = self.text();
        let (mut grown, mut lines, mut last) = (0, 0, 0..0);
        for one in &found {
            let (start, end) = (text.pos(one.start).line, text.pos(one.end).line);
            let (gone, added) = (end - start, one.new.matches('\n').count());
            let line = start.saturating_add_signed(lines);
            if gone > 0 {
                self.v.shift_marks(line + 1, line + gone, None, -(gone as isize));
            }
            if added > 0 {
                self.v.shift_marks(line + 1, usize::MAX, Some(added as isize), 0);
            }
            lines += added as isize - gone as isize;
            let start = one.start.saturating_add_signed(grown);
            last = start..start + one.new.len();
            grown += one.new.len() as isize - (one.end - one.start) as isize;
        }
        self.cur = found.first().map_or(self.cur, |first| Pos::new(text.pos(first.start).line, 0));
        self.change(found.into_iter().map(|one| Edit::replace(one.start..one.end, one.new)).collect())?;
        let text = self.text();
        Ok((text.pos(last.start), text.pos(last.end)))
    }

    /// Shows the next match and asks, or ends.
    fn ask_next(&mut self) -> Res {
        let Some(asking) = self.asking.take() else { return Err(Fail::Beep) };
        let Some(one) = asking.rest.last() else { return self.end_asking(&asking) };
        let (start, end) = (one.start.saturating_add_signed(asking.grown), one.end.saturating_add_signed(asking.grown));
        self.cur = self.text().pos(start);
        let shown: String = one.new.chars().map(keys::shown).collect();
        self.line = Some(Line::new(format!("Put in {shown}? y: yes, n: no, a: all, l: this last one, q: no more"), self.cur));
        self.mode = Mode::Command;
        self.h.set_carets(Selections::one(Sel::new(end, start)));
        self.asking = Some(asking);
        Ok(())
    }

    /// The answer to whether a match is replaced.
    pub fn answer(&mut self, key: char) -> Res {
        let Some(mut asking) = self.asking.take() else { return Err(Fail::Beep) };
        match key {
            'y' | 'l' | 'a' => {
                let left = if key == 'a' { 0 } else { asking.rest.len().saturating_sub(1) };
                let mut chosen = asking.rest.split_off(left);
                chosen.reverse();
                for one in &mut chosen {
                    one.start = one.start.saturating_add_signed(asking.grown);
                    one.end = one.end.saturating_add_signed(asking.grown);
                }
                let before = self.text();
                let line = self.cur.line;
                asking.at = Pos::new(self.put_in(chosen)?.1.line, 0);
                let after = self.text();
                asking.grown += after.buffer().len() as isize - before.buffer().len() as isize;
                asking.last = (asking.last + after.count()).saturating_sub(before.count());
                if key == 'l' {
                    asking.rest.clear();
                    asking.last = asking.at.line;
                }
                asking.changed = true;
                asking.all |= key == 'a';
                self.touched(if key == 'a' { Pos::new(line, 0) } else { asking.at });
            }
            'n' => {
                asking.at = self.cur;
                asking.rest.pop();
            }
            'q' | keys::ESC => {
                asking.at = self.cur;
                asking.rest.clear();
            }
            _ => {}
        }
        self.asking = Some(asking);
        self.ask_next()
    }

    fn end_asking(&mut self, asking: &Asking) -> Res {
        self.line = None;
        self.mode = Mode::Normal;
        if asking.changed {
            self.set_changed(Pos::new(asking.first, 0), Pos::new(asking.last, 0));
        }
        self.cur = self.text().clamp(asking.at, false);
        if asking.all {
            // No more asking: as without it, at the first character of the line that is not white space.
            self.onto_first_char();
            self.want = Want::Here;
        }
        self.settle_mark();
        self.sync_out();
        Ok(())
    }
}

/// The new text with `~` in it standing for the new text of the `:s` before.
fn with_before(with: &str, before: &str) -> String {
    let mut out = String::new();
    let mut chars = with.chars();
    while let Some(c) = chars.next() {
        match c {
            '~' => out.push_str(before),
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            c => out.push(c),
        }
    }
    out
}

/// The length of the new text in front of its delimiter.
fn replacement_len(rest: &str, delimiter: char) -> usize {
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == delimiter {
            return i;
        }
    }
    rest.len()
}

/// All matches in these lines, or the first one of each, and what takes their place.
fn replacements(text: &Text, pattern: &Pattern, mut line: usize, last: usize, all: bool, with: &str) -> Vec<One> {
    let parts = with.contains(['\\', '&']);
    let (mut found, end) = (Vec::new(), text.end());
    while line <= last {
        let area = Area::new(text, pattern, line, false);
        let stop = area.lines.end.min(last + 1);
        let mut from = text.start(line);
        // Where the last match ended: nothing right behind it does not count.
        let mut ended = None;
        while let Some(one) = area.find(pattern, from).filter(|one| from <= end && one.from <= end && text.pos(one.from).line < stop) {
            let line_end = text.buffer().line_end(text.pos(one.range.start).line);
            if one.range.is_empty() && ended.take() == Some(one.range.start) {
                from = text.buffer().next_grapheme(one.range.start);
            } else {
                let new = if parts { fill(with, &area.parts(pattern, &one)) } else { with.to_owned() };
                found.push(One { start: one.range.start, end: one.range.end.min(end), new });
                from = one.range.end;
                ended = Some(from);
            }
            // The next line. A match that took the end of this one goes on in it.
            if from == line_end || !(all || from > line_end) {
                (from, ended) = (line_end + 1, None);
            }
        }
        // Never the same line again, also where it is past the end of the text.
        line = stop.max(line + 1);
    }
    found
}

/// The new text with the parts of the match in it.
fn fill(with: &str, parts: &[String]) -> String {
    let mut out = String::new();
    // Whether the next character, and whether all that follow, become large or small letters.
    let (mut once, mut always) = (None, None);
    let mut chars = with.chars();
    while let Some(c) = chars.next() {
        let part = |i: usize| parts.get(i).cloned().unwrap_or_default();
        let new = match c {
            '&' => part(0),
            '\\' => match chars.next().unwrap_or(c) {
                digit @ '0'..='9' => part(digit as usize - '0' as usize),
                'r' | 'n' => "\n".to_owned(),
                't' => "\t".to_owned(),
                change => {
                    match change {
                        'u' => once = Some(true),
                        'l' => once = Some(false),
                        'U' => always = Some(true),
                        'L' => always = Some(false),
                        'e' | 'E' => (once, always) = (None, None),
                        c => out.push(c),
                    }
                    continue;
                }
            },
            c => c.to_string(),
        };
        for c in new.chars() {
            match once.take().or(always) {
                Some(true) => out.push(upper(c)),
                Some(false) => out.push(lower(c)),
                None => out.push(c),
            }
        }
    }
    out
}
