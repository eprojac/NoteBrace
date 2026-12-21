//! Looking for a pattern: `/`, `?`, `n` and `*`.

use std::ops::Range;
use std::sync::Arc;

use crate::ed::{Ed, Fail, Res, Want, say};
use crate::pattern::{Found, Pattern};
use crate::text::{BLANK, Pos, Text, class, is_word};

/// What was looked for last.
#[derive(Clone, Debug, Default)]
pub struct Search {
    pub pattern: String,
    pub backward: bool,
    /// The new text of the last `:s`, for `~` in the next one.
    pub with: String,
}

/// Bytes of text that are looked at in one go.
const PIECE: usize = 1 << 20;

/// Whole lines of the text to look in.
pub struct Area {
    pub text: Arc<str>,
    /// Where the piece starts in the text, and its lines.
    base: usize,
    pub lines: Range<usize>,
}

impl Area {
    /// The lines from `first` on, or those up to `first` when `back`.
    pub fn new(text: &Text, pattern: &Pattern, first: usize, back: bool) -> Self {
        let b = text.buffer();
        let start = text.start(first);
        if back {
            let from = b.line_of(start.saturating_sub(PIECE)).min(first);
            let from = if b.len() < PIECE { 0 } else { from };
            if pattern.over_lines {
                return Self { text: b.text(), base: 0, lines: from..first + 1 };
            }
            let range = text.start(from)..b.line_end(first);
            return Self { base: range.start, text: b.slice_cow(range).into(), lines: from..first + 1 };
        }
        if pattern.over_lines {
            return Self { text: b.text(), base: 0, lines: first..text.count() };
        }
        let last = b.line_of((start + PIECE).min(b.len())).min(text.last());
        Self { base: start, text: b.slice_cow(start..b.line_end(last)).into(), lines: first..last + 1 }
    }

    /// Its first match that starts at `from` or later, in the offsets of the whole text.
    pub fn find(&self, pattern: &Pattern, from: usize) -> Option<Found> {
        let found = pattern.find(&self.text, from - self.base)?;
        Some(Found { range: found.range.start + self.base..found.range.end + self.base, from: found.from + self.base })
    }

    pub fn parts(&self, pattern: &Pattern, found: &Found) -> Vec<String> {
        let range = found.range.start - self.base..found.range.end - self.base;
        pattern.parts(&self.text, &Found { range, from: found.from - self.base })
    }
}

/// The starts of the matches in one line, each from the end of the one before.
fn in_line(text: &Text, area: &Area, pattern: &Pattern, line: usize, mut each: impl FnMut(Pos) -> bool) {
    let mut from = text.start(line);
    let end = text.buffer().line_end(line);
    while let Some(found) = area.find(pattern, from).filter(|found| found.from <= end) {
        if !each(text.pos(found.range.start)) {
            return;
        }
        from = found.range.end;
        if found.range.is_empty() {
            from = text.buffer().next_grapheme(from);
        }
        if from >= end {
            return;
        }
    }
}

/// The start of the next match from `at` on, without the one that is there; and whether that is at the other
/// end of the text.
pub fn find(text: &Text, pattern: &Pattern, at: Pos, backward: bool) -> Option<(Pos, bool)> {
    let found = if backward { before(text, pattern, at) } else { after(text, pattern, at) };
    let wrapped = || if backward { back_from(text, pattern, text.last(), None) } else { from_line(text, pattern, 0) };
    found.map(|at| (at, false)).or_else(|| wrapped().map(|at| (at, true)))
}

fn after(text: &Text, pattern: &Pattern, at: Pos) -> Option<Pos> {
    let next = if at.col < text.len(at.line) { text.after(at) } else { at.col + 1 };
    let area = Area::new(text, pattern, at.line, false);
    let mut found = None;
    in_line(text, &area, pattern, at.line, |start| {
        // The end of a line counts as its last character.
        let near = start.line == at.line && start.col - usize::from(start.col > 0 && text.char(start).is_none()) < next;
        found = (!near).then_some(start);
        near
    });
    found.or_else(|| from_line(text, pattern, at.line + 1))
}

/// The first match that starts in this line or below.
fn from_line(text: &Text, pattern: &Pattern, mut line: usize) -> Option<Pos> {
    while line <= text.last() {
        let area = Area::new(text, pattern, line, false);
        if let Some(found) = area.find(pattern, text.start(line)).filter(|found| found.from <= text.end()) {
            return Some(text.pos(found.range.start));
        }
        line = area.lines.end;
    }
    None
}

fn before(text: &Text, pattern: &Pattern, at: Pos) -> Option<Pos> {
    let line = if at.col == 0 { at.line.checked_sub(1)? } else { at.line };
    back_from(text, pattern, line, Some(at))
}

/// The last match that starts in this line or above, and before `limit`.
fn back_from(text: &Text, pattern: &Pattern, mut line: usize, limit: Option<Pos>) -> Option<Pos> {
    loop {
        let area = Area::new(text, pattern, line, true);
        let (mut last, mut next) = (None, area.lines.start);
        while next <= line {
            let Some(found) = area.find(pattern, text.start(next)) else { break };
            next = text.buffer().line_of(found.from);
            if next > line || found.from > text.end() {
                break;
            }
            in_line(text, &area, pattern, next, |start| {
                let good = limit.is_none_or(|limit| start < limit);
                if good {
                    last = Some(start);
                }
                good
            });
            next += 1;
        }
        if last.is_some() || area.lines.start == 0 {
            return last;
        }
        line = area.lines.start - 1;
    }
}

/// The length of a pattern in front of its delimiter, or of everything when that does not come.
pub fn pattern_len(command: &str, delimiter: char) -> usize {
    let mut chars = command.char_indices().peekable();
    // Whether `[` starts a collection as it stands.
    let mut magic = true;
    while let Some((i, c)) = chars.next() {
        let mut open = c == '[' && magic;
        if c == delimiter {
            return i;
        }
        if c == '\\' {
            match chars.next() {
                Some((_, 'v' | 'm')) => magic = true,
                Some((_, 'V' | 'M')) => magic = false,
                Some((_, '[')) => open = !magic,
                _ => {}
            }
        }
        if open {
            let from = chars.peek().map_or(command.len(), |(i, _)| *i);
            let Some(len) = command.get(from..).and_then(collection_len) else { return command.len() };
            while chars.peek().is_some_and(|(i, _)| *i < from + len) {
                chars.next();
            }
        }
    }
    command.len()
}

/// The length of a collection up to its closing bracket.
fn collection_len(rest: &str) -> Option<usize> {
    let mut chars = rest.char_indices().peekable();
    chars.next_if(|(_, c)| *c == '^');
    chars.next_if(|(_, c)| matches!(c, ']' | '-'));
    while let Some((i, c)) = chars.next() {
        match c {
            ']' => return Some(i),
            '\\' => _ = chars.next_if(|(_, c)| "]^-\\nrtebdoxuU".contains(*c)),
            '[' if rest.get(i..).is_some_and(|rest| rest.starts_with("[:") && rest.contains(":]")) => {
                let end = rest.get(i..).and_then(|rest| rest.find(":]")).unwrap_or(0);
                while chars.next_if(|(at, _)| *at < i + end + 2).is_some() {}
            }
            _ => {}
        }
    }
    None
}

impl Ed<'_> {
    pub fn compile(&self, pattern: &str) -> Res<Pattern> {
        Pattern::new(pattern, self.ignore_case)
    }

    /// The pattern that was used last.
    pub fn last_pattern(&self) -> Res<String> {
        if self.search.pattern.is_empty() { say("Nothing was looked for yet") } else { Ok(self.search.pattern.clone()) }
    }

    /// The pattern that was typed, or the last one when there is none. It is the last one from now on.
    pub fn use_pattern(&mut self, typed: &str) -> Res<Pattern> {
        let pattern = if typed.is_empty() { self.last_pattern()? } else { typed.to_owned() };
        self.search.pattern.clone_from(&pattern);
        let program = self.compile(&pattern)?;
        self.h.mark_found(Some(&program.marks));
        Ok(program)
    }

    pub fn not_found(&self) -> Fail {
        Fail::Say(format!("E486: Pattern not found: {}", self.search.pattern))
    }

    /// What was typed after `/` or `?`, as a motion.
    pub fn search_typed(&mut self, backward: bool, typed: &str, count: usize) -> Res {
        self.search.backward = backward;
        let delimiter = if backward { '?' } else { '/' };
        let (pattern, rest) = typed.split_at(pattern_len(typed, delimiter));
        // What follows the pattern means nothing, unless it would move from the match.
        if let Some(rest) = rest.get(1..).filter(|rest| rest.starts_with(|c: char| "esb+-;".contains(c) || c.is_ascii_digit())) {
            return say(format!("Nothing is known for this: {rest}"));
        }
        let pattern = if backward { pattern.replace("\\?", "?") } else { pattern.to_owned() };
        (self.want, self.start_want) = (Want::Here, None);
        self.go_to_match(&pattern, backward, count)
    }

    /// `n` and `N`
    pub fn search_again(&mut self, reverse: bool, count: usize) -> Res {
        self.go_to_match("", self.search.backward != reverse, count)
    }

    fn go_to_match(&mut self, pattern: &str, backward: bool, count: usize) -> Res {
        let at = self.look_for(pattern, backward, count)?;
        self.leave_mark();
        // `$` finds the end of a line, but there is no character to stand on.
        self.cur = self.text().clamp(at, self.past_end());
        Ok(())
    }

    fn look_for(&mut self, pattern: &str, backward: bool, count: usize) -> Res<Pos> {
        let program = self.use_pattern(pattern)?;
        let (text, mut at, mut wrapped) = (self.text(), self.cur, false);
        for _ in 0..count {
            let Some((next, over)) = find(&text, &program, at, backward) else { return Err(self.not_found()) };
            at = next;
            wrapped |= over;
        }
        if wrapped {
            self.h.say(if backward { "The search went on from the end of the text" } else { "The search went on from the start of the text" });
        }
        Ok(at)
    }

    /// `*` and `#`: the word at the cursor or after it.
    pub fn search_word(&mut self, forward: bool, count: usize) -> Res {
        let text = self.text();
        let Some((start, word)) = word_at(&text, self.cur) else { return say("There is no word at the cursor") };
        let signs = if forward { "/.*~[^$\\" } else { "/?.*~[^$\\" };
        let plain: String = word.chars().flat_map(|c| signs.contains(c).then_some('\\').into_iter().chain([c])).collect();
        let edge = |c: Option<char>, sign: &'static str| if c.is_some_and(is_word) { sign } else { "" };
        let pattern = format!("{}{plain}{}", edge(word.chars().next(), "\\<"), edge(word.chars().next_back(), "\\>"));
        self.history.add('/', &pattern);
        self.search.backward = !forward;
        self.leave_mark();
        // From its start, or the word itself would be the one before.
        self.cur.col = start;
        // Looking back, `\?` is the delimiter itself.
        let used = if forward { pattern } else { pattern.replace("\\?", "?") };
        self.cur = self.look_for(&used, !forward, count)?;
        Ok(())
    }
}

/// The word at the cursor or after it, or else what stands there without white space.
pub fn word_at(text: &Text, at: Pos) -> Option<(usize, String)> {
    let line = text.line(at.line);
    let find = |of: &dyn Fn(char) -> bool| {
        let first = at.col + line.get(at.col..)?.find(of)?;
        let kind = class(line.get(first..)?.chars().next()?);
        Some((first, kind))
    };
    let (first, kind, word) = match find(&is_word) {
        Some((first, kind)) => (first, kind, true),
        None => find(&|c| class(c) != BLANK).map(|(first, kind)| (first, kind, false))?,
    };
    let start = line.get(..first)?.char_indices().rev().take_while(|(_, c)| class(*c) == kind).last().map_or(first, |(i, _)| i);
    let rest = line.get(start..)?;
    let len = rest.find(|c| if word { class(c) != kind } else { class(c) == BLANK }).unwrap_or(rest.len());
    Some((start, rest.get(..len)?.to_owned()))
}
