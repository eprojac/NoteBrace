//! Find and replace in one text.
//!
//! A [`Finder`] is a compiled pattern. Three things can run it:
//!
//! * a plain text goes to the same engine as a regular expression; of a long one only the start does, and
//!   the rest is compared (`literal`);
//! * a regular expression without look-around and back-references goes to `regex-automata`, whose time
//!   grows with the text and nothing else;
//! * the rest goes to a small backtracking matcher of our own (`machine`) that counts its steps.
//!
//! `fancy-regex` defines the syntax. All searches work under [`Limits`]: a pattern that would run for
//! minutes ends with [`Stop::TooSlow`]. The short methods ([`Finder::find_all`], [`Finder::next`]...)
//! then return what they have; use [`Finder::search`] or [`Finder::try_find_all`] to learn about it.

mod budget;
mod case;
mod literal;
mod machine;
mod node;
mod program;
#[cfg(test)]
mod reference_tests;
mod replace;
mod scan;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use regex_automata::meta;

pub use budget::{Limits, Stop};
pub use case::preserve as preserve_case;

use literal::Table;
use node::{Look, Node};
use program::Program;
use scan::Scan;

/// How a pattern is read and what counts as a match.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Options {
    /// The pattern is a regular expression. `^` and `$` match at the start and end of every line.
    pub regex: bool,
    pub case_sensitive: bool,
    /// A match may not begin or end in the middle of a word. Words are letters, digits, combining
    /// marks and `_`.
    pub whole_word: bool,
    /// Replacements follow the case of what they replace, see [`preserve_case`].
    pub preserve_case: bool,
}

/// How a long text can be searched piece by piece with the same result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pieces {
    /// No match is longer than this many bytes, and only the characters next to it matter: pieces of any
    /// kind, which overlap by this much.
    Overlap(usize),
    /// No match contains a line break, and nothing beyond its line matters: pieces of whole lines.
    Lines,
    /// Only the whole text tells.
    Whole,
}

/// Memory one compiled pattern may take.
const SIZE_LIMIT: usize = 10 << 20;
/// Longest regular expression, in bytes. The time for a search grows with the square of this.
const MAX_REGEX: usize = 10_000;
/// The engine searches for this many characters of a plain text; what is longer is compared.
const HEAD: usize = 64;

/// What runs the pattern.
#[derive(Clone)]
enum Engine {
    /// The empty pattern: finds nothing.
    Nothing,
    Literal {
        /// Finds the first [`HEAD`] characters.
        head: Linear,
        rest: Rest,
    },
    Linear(Linear),
    Backtrack {
        program: Arc<Program>,
        /// Finds the next place worth trying.
        filter: Option<Linear>,
    },
}

/// How to compare a plain text that is longer than its head.
#[derive(Clone)]
enum Rest {
    /// It is not longer.
    None,
    /// In exactly this case, anywhere: the standard library's search does that best.
    Exact,
    Compared(Arc<Table>),
}

/// A pattern for the linear engine. Cloning it gives the clone memory of its own to work with, so
/// threads do not wait for each other.
#[derive(Clone)]
struct Linear {
    regex: meta::Regex,
    /// No match contains a line break, so a long text can be searched piece by piece.
    by_line: bool,
    /// No match is longer than this many bytes.
    reach: usize,
}

/// A compiled pattern. Cheap to clone; give each thread its own clone.
#[derive(Clone)]
pub struct Finder {
    pattern: Arc<str>,
    options: Options,
    engine: Engine,
    pieces: Pieces,
    groups: usize,
    names: Arc<HashMap<String, usize>>,
}

/// What a search found, and whether it got to the end.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Found {
    /// In order, not overlapping. Can be empty ranges (`^` matches before the first character).
    pub ranges: Vec<Range<usize>>,
    /// Why the search ended early; `None` when the whole range was searched.
    pub stopped: Option<Stop>,
}

impl Finder {
    /// Compile a pattern. The error is a message for the user. An empty pattern is fine and finds
    /// nothing.
    pub fn new(pattern: &str, options: &Options) -> Result<Finder, String> {
        let fold = !options.case_sensitive;
        let (mut groups, mut names) = (0, HashMap::new());
        let mut pieces = Pieces::Overlap(pattern.chars().count() * char::MAX.len_utf8());
        let engine = if pattern.is_empty() {
            Engine::Nothing
        } else if options.regex {
            if pattern.len() > MAX_REGEX {
                return Err("The pattern is too long for a regular expression".into());
            }
            let parsed = node::parse(pattern, fold)?;
            (groups, names) = (parsed.groups, parsed.names);
            pieces = if parsed.node.stays_in_line() { Pieces::Lines } else { Pieces::Whole };
            let node =
                if options.whole_word { Node::Concat(vec![Node::Look(Look::Uncut), parsed.node, Node::Look(Look::Uncut)]) } else { parsed.node };
            if node.is_linear() {
                Engine::Linear(Linear::new(&node)?)
            } else {
                let filter = node.filter().map(|filter| Linear::new(&filter)).transpose()?;
                Engine::Backtrack { program: Arc::new(program::compile(&node, groups)?), filter }
            }
        } else {
            let cut = pattern.char_indices().nth(HEAD).map_or(pattern.len(), |(at, _)| at);
            let head = Linear::new(&node::literal(pattern.get(..cut).unwrap_or(pattern), fold))?;
            let rest = match (cut == pattern.len(), fold || options.whole_word) {
                (true, _) => Rest::None,
                (_, false) => Rest::Exact,
                (_, true) => Rest::Compared(Arc::new(Table::new(pattern, fold))),
            };
            Engine::Literal { head, rest }
        };
        Ok(Finder { pattern: pattern.into(), options: options.clone(), engine, pieces, groups, names: Arc::new(names) })
    }

    /// The pattern as it was given.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// How a long text can be searched in pieces.
    pub fn pieces(&self) -> Pieces {
        self.pieces
    }

    /// Every match, in order, not overlapping.
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        self.find_in(text, 0..text.len())
    }

    /// Every match, or the message for the user when the pattern is too slow for this text.
    pub fn try_find_all(&self, text: &str) -> Result<Vec<Range<usize>>, String> {
        let found = self.search(text, 0..text.len(), &Limits::default());
        match found.stopped.and_then(Stop::problem) {
            Some(problem) => Err(problem.into()),
            None => Ok(found.ranges),
        }
    }

    /// Every match inside a range. Anchors, word edges and look-around see the text around it.
    pub fn find_in(&self, text: &str, range: Range<usize>) -> Vec<Range<usize>> {
        self.search(text, range, &Limits::default()).ranges
    }

    /// Every match inside a range, under limits.
    pub fn search(&self, text: &str, range: Range<usize>, limits: &Limits<'_>) -> Found {
        let mut found = Found::default();
        found.stopped = self.each(text, range, limits, |_, range| {
            found.ranges.push(range);
            true
        });
        found
    }

    /// The first match that starts at `from` or later, then, with `wrap`, the first one in the text.
    ///
    /// An empty match right at `from` is passed over unless there is no other: the caret is already
    /// there, so this is what makes "find next" move on with a pattern like `^`.
    pub fn next(&self, text: &str, from: usize, wrap: bool) -> Option<Range<usize>> {
        let limits = Limits::default();
        let from = ceil_boundary(text, from);
        let mut here = None;
        let mut scan = Scan::new(self, text, from..text.len(), &limits);
        while let Ok(Some(range)) = scan.next_match() {
            if range != (from..from) {
                return Some(range);
            }
            here = Some(range);
        }
        if !wrap {
            return None;
        }
        let first = Scan::new(self, text, 0..text.len(), &limits).next_match().ok().flatten();
        first.filter(|range| range.start < from).or(here)
    }

    /// The last match that ends at `before` or earlier, then, with `wrap`, the last one in the text.
    /// The matches are the ones [`Finder::find_all`] gives. An empty match right at `before` is passed
    /// over as in [`Finder::next`].
    pub fn prev(&self, text: &str, before: usize, wrap: bool) -> Option<Range<usize>> {
        let before = floor_boundary(text, before);
        let (mut best, mut here, mut last) = (None, None, None);
        self.each(text, 0..text.len(), &Limits::default(), |_, range| {
            if range == (before..before) {
                here = Some(range);
            } else if range.end <= before {
                best = Some(range);
            } else {
                last = Some(range);
            }
            last.is_none() || wrap && best.is_none()
        });
        best.or_else(|| if wrap { last.or(here) } else { None })
    }

    /// Number of matches, at most `limit`.
    pub fn count(&self, text: &str, limit: usize) -> usize {
        let mut count = 0;
        self.each(text, 0..text.len(), &Limits { matches: limit, ..Limits::default() }, |_, _| {
            count += 1;
            true
        });
        count
    }

    /// Call `visit` with every match until it returns false. Returns why the search ended early.
    fn each<'a>(
        &'a self,
        text: &'a str,
        range: Range<usize>,
        limits: &Limits<'a>,
        mut visit: impl FnMut(&mut Scan<'a>, Range<usize>) -> bool,
    ) -> Option<Stop> {
        let mut scan = Scan::new(self, text, range, limits);
        let mut count = 0;
        loop {
            match scan.next_match() {
                Err(stop) => return Some(stop),
                Ok(None) => return None,
                Ok(Some(_)) if count >= limits.matches => return Some(Stop::Limit),
                Ok(Some(range)) => {
                    count += 1;
                    if !visit(&mut scan, range) {
                        return None;
                    }
                }
            }
        }
    }
}

impl Linear {
    fn new(node: &Node) -> Result<Linear, String> {
        let mut source = String::new();
        node.print(&mut source);
        let config = meta::Config::new().nfa_size_limit(Some(SIZE_LIMIT)).hybrid_cache_capacity(SIZE_LIMIT);
        let regex = meta::Builder::new().configure(config).build(&source).map_err(|error| match error.syntax_error() {
            Some(error) => explain_syntax(&error.to_string()),
            // All that can go wrong with a pattern of good syntax is that it passes the limit above.
            None => "The pattern is too large: use smaller repeat counts".into(),
        })?;
        let (_, longest) = node.width(&mut HashMap::new());
        Ok(Linear { regex, by_line: !node.crosses_lines(), reach: longest.saturating_mul(char::MAX.len_utf8()) })
    }
}

/// The engine reports an error with a picture of the pattern it was given, which is not the one the
/// user typed. Keep the last line, which says what is wrong.
fn explain_syntax(message: &str) -> String {
    let reason = message.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("not valid");
    format!("The pattern is not valid: {}", reason.trim().trim_start_matches("error: "))
}

/// A pattern that matches exactly `literal` when [`Options::regex`] is on.
pub fn escape(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len());
    for c in literal.chars() {
        if matches!(c, '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The nearest character boundary at or after `at`, at most the length of the text.
fn ceil_boundary(text: &str, at: usize) -> usize {
    (at..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len())
}

/// The nearest character boundary at or before `at`.
fn floor_boundary(text: &str, at: usize) -> usize {
    (0..=at.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0)
}
