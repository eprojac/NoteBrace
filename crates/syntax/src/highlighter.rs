//! The tokens of a document, kept up to date with its edits.

use std::time::{Duration, Instant};

use crate::gap::GapList;
use crate::lexer::lex_line;
use crate::registry::LangId;
use crate::scope::Token;
use crate::stale::Stale;
use crate::state::{LineState, initial_state};
use crate::symbols::Lines;

#[derive(Clone, Default)]
struct LineEntry {
    tokens: Box<[Token]>,
    /// The state after the line when it was last lexed. For lines inserted by an edit: what the line
    /// after the edit was lexed with, so that lexing can stop when it comes out the same.
    after: Option<LineState>,
}

/// Per-document token cache.
///
/// `lines` covers the document from the top as far as it was ever lexed. The lines in `stale` have to
/// be lexed again; every other cached line is right, provided the line before it is.
pub struct Highlighter {
    lang: LangId,
    initial: LineState,
    lines: GapList<LineEntry>,
    stale: Stale,
}

/// Lines lexed between two looks at the clock, and bytes.
const LINES_PER_CHECK: usize = 16;
const BYTES_PER_CHECK: usize = 8 << 10;
/// A line is lexed again with each letter typed in it, so one of megabytes is lexed only up to here
/// and stays plain after it.
const LONGEST: usize = 512 * 1024;

impl Highlighter {
    pub fn new(lang: LangId) -> Self {
        Highlighter { lang, initial: initial_state(lang), lines: GapList::new(), stale: Stale::default() }
    }

    pub fn lang(&self) -> LangId {
        self.lang
    }

    /// Switches the language and forgets every token.
    pub fn set_lang(&mut self, lang: LangId) {
        *self = Highlighter::new(lang);
    }

    /// Lines `first .. first + old` were replaced by `new` lines. Cached tokens after them shift and
    /// stay (stale but usable) until `advance` proves them right or lexes them again.
    pub fn invalidate(&mut self, first: usize, old: usize, new: usize) {
        let known = self.lines.len();
        if first >= known {
            return;
        }
        let last = first.saturating_add(old).min(known);
        if last == known {
            // Nothing known after the edit: lex on from there.
            self.lines.truncate(first);
            self.stale.replace(first..usize::MAX, 0);
            return;
        }
        let before_next = self.known_before(last);
        self.lines.replace(first..last, new);
        self.stale.replace(first..last, new);
        if let Some(line) = new.checked_sub(1).and_then(|more| self.lines.get_mut(first + more)) {
            line.after = before_next;
            self.stale.mark(first..first + new);
        } else if before_next != self.known_before(first) {
            self.stale.mark(first..first + 1);
        }
    }

    /// What the line was lexed with, if it was.
    fn known_before(&self, line: usize) -> Option<LineState> {
        match line.checked_sub(1) {
            Some(above) => self.lines.get(above)?.after.clone(),
            None => Some(self.initial.clone()),
        }
    }

    /// Lexes until every line below `upto` is valid or `budget` is spent, but always makes some
    /// progress. True when valid to `upto`. Stops early when a line comes out in the state the next
    /// one was lexed with.
    pub fn advance(&mut self, lines: &dyn Lines, upto: usize, budget: Duration) -> bool {
        let count = lines.line_count();
        if self.lines.len() > count {
            self.lines.truncate(count);
            self.stale.replace(count..usize::MAX, 0);
        }
        let upto = upto.min(count);
        let started = Instant::now();
        let mut tokens = Vec::new();
        let (mut steps, mut bytes) = (0, 0);
        loop {
            let index = self.valid_to();
            if index >= upto {
                return true;
            }
            if steps >= LINES_PER_CHECK || bytes >= BYTES_PER_CHECK {
                (steps, bytes) = (0, 0);
                if started.elapsed() >= budget {
                    return false;
                }
            }
            let text = lines.line_up_to(index, LONGEST + 4);
            let before = self.state_before(index);
            let mut after = lex_line(&before, text.get(..text.floor_char_boundary(LONGEST)).unwrap_or(&text), &mut tokens);
            if text.len() > LONGEST {
                after = before;
            }
            steps += 1;
            bytes += text.len();
            let entry = LineEntry { tokens: tokens.as_slice().into(), after: Some(after) };
            let Some(line) = self.lines.get_mut(index) else {
                self.lines.push(entry);
                continue;
            };
            self.stale.drop_first();
            let old = std::mem::replace(line, entry);
            if old.after != line.after && index + 1 < self.lines.len() {
                self.stale.mark(index + 1..index + 2);
            }
        }
    }

    /// Every line before this one has the right tokens.
    pub fn valid_to(&self) -> usize {
        self.stale.first().unwrap_or(self.lines.len())
    }

    /// The tokens of a line; empty when it was never lexed.
    pub fn tokens(&self, line: usize) -> &[Token] {
        self.lines.get(line).map_or(&[], |entry| &entry.tokens)
    }

    /// The state before a line: exact up to `valid_to`, after that the best known.
    pub fn state_before(&self, line: usize) -> LineState {
        let after = |line: usize| self.lines.get(line.checked_sub(1)?).and_then(|entry| entry.after.clone());
        after(line).or_else(|| after(self.valid_to().min(line))).unwrap_or_else(|| self.initial.clone())
    }
}
