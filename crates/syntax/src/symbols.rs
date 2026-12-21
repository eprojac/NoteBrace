//! The outline of a file: definitions, headings, selectors and keys, with their nesting.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::definition::{Branch, Nesting};
use crate::lexer::{Event, opener_indent, run};
use crate::registry::{LangId, registry};
use crate::scope::{Scope, Token};
use crate::state::initial_state;

/// The text of a document by line, without line endings.
pub trait Lines {
    fn line_count(&self) -> usize;
    fn line(&self, i: usize) -> Cow<'_, str>;

    /// The beginning of a line: up to about `limit` bytes, or all of it.
    fn line_up_to(&self, i: usize, _limit: usize) -> Cow<'_, str> {
        self.line(i)
    }
}

impl Lines for Vec<&str> {
    fn line_count(&self) -> usize {
        self.len()
    }

    fn line(&self, i: usize) -> Cow<'_, str> {
        Cow::Borrowed(self.get(i).copied().unwrap_or(""))
    }
}

/// What a symbol is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SymbolKind {
    Function,
    Method,
    Type,
    Module,
    Constant,
    Variable,
    Macro,
    Heading,
    Selector,
    Key,
    Tag,
    Other,
}

impl SymbolKind {
    /// One word for the user.
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Type => "type",
            SymbolKind::Module => "module",
            SymbolKind::Constant => "constant",
            SymbolKind::Variable => "variable",
            SymbolKind::Macro => "macro",
            SymbolKind::Heading => "heading",
            SymbolKind::Selector => "selector",
            SymbolKind::Key => "key",
            SymbolKind::Tag => "tag",
            SymbolKind::Other => "symbol",
        }
    }

    /// One letter for a badge in a list.
    pub fn letter(self) -> char {
        match self {
            SymbolKind::Function => 'f',
            SymbolKind::Method => 'm',
            SymbolKind::Type => 't',
            SymbolKind::Module => 'n',
            SymbolKind::Constant => 'c',
            SymbolKind::Variable => 'v',
            SymbolKind::Macro => '!',
            SymbolKind::Heading => '#',
            SymbolKind::Selector => 's',
            SymbolKind::Key => 'k',
            SymbolKind::Tag => '<',
            SymbolKind::Other => '\u{b7}',
        }
    }
}

/// A named place in a file. `start..end` are the byte columns of the name in `line`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    /// How many other symbols it is inside of.
    pub depth: usize,
}

/// What a grammar rule says about the symbol it found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SymbolRole {
    Plain(SymbolKind),
    /// One of several clauses of a function: listed if the symbol before it is another function.
    Clause,
    /// The header of a section, whose keys follow it.
    Section,
    /// Announced here and perhaps defined later; only listed if it is not.
    Declaration,
    /// A heading of this level; 0 counts the `#` in front of it.
    Heading(u8),
    /// The line above is a heading of this level (an underline).
    Underline(u8),
    /// Not a symbol: `#if` and what belongs to it.
    Branch(Branch),
}

impl SymbolRole {
    pub fn parse(text: &str) -> Option<SymbolRole> {
        let level = |prefix: &str| text.strip_prefix(prefix).and_then(|n| n.parse().ok());
        Some(match text {
            "function" => SymbolRole::Plain(SymbolKind::Function),
            "method" => SymbolRole::Plain(SymbolKind::Method),
            "type" => SymbolRole::Plain(SymbolKind::Type),
            "module" => SymbolRole::Plain(SymbolKind::Module),
            "constant" => SymbolRole::Plain(SymbolKind::Constant),
            "variable" => SymbolRole::Plain(SymbolKind::Variable),
            "macro" => SymbolRole::Plain(SymbolKind::Macro),
            "selector" => SymbolRole::Plain(SymbolKind::Selector),
            "key" => SymbolRole::Plain(SymbolKind::Key),
            "tag" => SymbolRole::Plain(SymbolKind::Tag),
            "other" => SymbolRole::Plain(SymbolKind::Other),
            "declaration" => SymbolRole::Declaration,
            "clause" => SymbolRole::Clause,
            "section" => SymbolRole::Section,
            "heading" => SymbolRole::Heading(0),
            _ => match level("heading-") {
                Some(level) => SymbolRole::Heading(level),
                None => SymbolRole::Underline(level("underline-")?),
            },
        })
    }
}

/// Longest name listed, in bytes.
const MAX_NAME: usize = 200;

/// A symbol that others may still be inside of.
#[derive(Clone)]
struct Open {
    /// The brackets or the column it was found at.
    level: usize,
    is_type: bool,
    /// A name for a value, which ends with its line unless a bracket is open.
    is_value: bool,
    /// Its block was closed on this line; another one may still open, as in `f(): {} {`.
    closed: bool,
}

/// What was open at an `#if` and after the first part of it that left something else.
struct Parts {
    before: (Vec<Open>, usize),
    first: Option<(Vec<Open>, usize)>,
}

/// Counts brackets, and closes the symbols that end with one, with a semicolon or where the
/// indentation ends.
struct Nest {
    open: Vec<Open>,
    brackets: usize,
    nesting: Nesting,
    /// What was open at every `#if`.
    branches: Vec<Parts>,
}

/// Columns told apart inside of one bracket.
const COLUMNS: usize = 1 << 12;

impl Nest {
    /// Every part of an `#if` begins with what was open before it, and the first one with a bracket too many or too few
    /// decides what is open after the `#endif`. The lexer does the same with its contexts.
    fn branch(&mut self, branch: Branch) {
        match branch {
            Branch::Open => self.branches.push(Parts { before: (self.open.clone(), self.brackets), first: None }),
            Branch::Next => {
                if let Some(parts) = self.branches.last_mut() {
                    let after = (std::mem::replace(&mut self.open, parts.before.0.clone()), std::mem::replace(&mut self.brackets, parts.before.1));
                    if parts.first.is_none() && after.1 != parts.before.1 {
                        parts.first = Some(after);
                    }
                }
            }
            Branch::Close => {
                if let Some(first) = self.branches.pop().and_then(|parts| parts.first) {
                    (self.open, self.brackets) = first;
                }
            }
        }
    }

    fn read(&mut self, text: &[u8]) {
        for byte in text {
            match byte {
                b'{' | b'(' | b'[' => {
                    if *byte == b'{' && self.open.last().is_some_and(|top| self.outer(top.level)) {
                        self.open.iter_mut().rev().take(1).for_each(|top| top.closed = false);
                    }
                    self.brackets += 1;
                }
                b'}' | b')' | b']' => {
                    self.brackets = self.brackets.saturating_sub(1);
                    if *byte == b'}' && self.by_brackets() {
                        let level = self.level(0);
                        self.open.iter_mut().rev().take_while(|o| o.level >= level).for_each(|o| o.closed = true);
                    }
                }
                b';' if self.by_brackets() => self.close(self.level(0)),
                _ => {}
            }
        }
    }

    /// Closes the symbols found at this level or deeper.
    fn close(&mut self, level: usize) {
        while self.open.last().is_some_and(|o| o.level >= level) {
            self.open.pop();
        }
    }

    fn drop_closed(&mut self) {
        while self.open.last().is_some_and(|o| o.closed) {
            self.open.pop();
        }
    }

    /// Closes what does not reach into a line that starts at this column with `first`.
    fn start_line(&mut self, column: usize, first: u8) {
        self.drop_closed();
        let level = self.level(column);
        let goes_on = matches!(first, b'{' | b'}' | b')' | b']' | b'=' | b'(' | b'.');
        match self.nesting {
            Nesting::Brackets if !goes_on => {
                while self.open.last().is_some_and(|o| o.is_value && o.level >= level) {
                    self.open.pop();
                }
            }
            Nesting::Layout if !goes_on => self.close(level),
            Nesting::Indent if self.brackets == 0 => self.close(level),
            _ => {}
        }
    }

    fn by_brackets(&self) -> bool {
        matches!(self.nesting, Nesting::Brackets | Nesting::Layout)
    }

    /// How deep a symbol in a line with this indentation is.
    fn level(&self, column: usize) -> usize {
        match self.nesting {
            Nesting::Brackets => self.brackets,
            Nesting::Layout => self.brackets.saturating_mul(COLUMNS) + column.min(COLUMNS - 1),
            Nesting::Indent => column,
            Nesting::Sections => 1,
            Nesting::Heading | Nesting::Flat => 0,
        }
    }

    /// Whether a symbol of this level is outside of every bracket that is open now.
    fn outer(&self, level: usize) -> bool {
        match self.nesting {
            Nesting::Layout => level / COLUMNS == self.brackets,
            _ => level == self.brackets,
        }
    }
}

/// Every symbol of a file, in order.
pub fn symbols(lang: LangId, lines: &dyn Lines) -> Vec<Symbol> {
    let registry = registry();
    let rules = registry.grammar(lang).symbols;
    let mut state = initial_state(lang);
    let mut out = Vec::new();
    let mut declared = Vec::new();
    // By depth, the index of the symbol listed last.
    let mut last: Vec<usize> = Vec::new();
    let mut tokens: Vec<Token> = Vec::new();
    let mut events: Vec<Event> = Vec::new();
    let mut nest = Nest { open: Vec::new(), brackets: 0, nesting: rules.nesting, branches: Vec::new() };
    for index in 0..lines.line_count() {
        let line = lines.line(index);
        let bytes = line.as_bytes();
        events.clear();
        state = run(registry, &state, &line, &mut tokens, Some(&mut events));
        events.sort_by_key(|e| e.start);
        let column = opener_indent(bytes, bytes.len());
        if let Some((at, first)) = bytes.iter().enumerate().find(|(_, b)| !b.is_ascii_whitespace())
            && !tokens.first().is_some_and(|t| t.start as usize <= at && (t.scope.is_string() || t.scope.is_comment()))
        {
            nest.start_line(column, *first);
        }
        let mut seen = tokens.iter().filter(|t| matches!(t.scope, Scope::Bracket | Scope::Punctuation)).peekable();
        let mut read = |before: usize, nest: &mut Nest| {
            while let Some(token) = seen.next_if(|t| (t.start as usize) < before) {
                nest.read(bytes.get(token.start as usize..token.end as usize).unwrap_or_default());
            }
        };
        for event in &events {
            read(event.start, &mut nest);
            let (kind, level) = match event.role {
                SymbolRole::Plain(kind) => (kind, None),
                SymbolRole::Declaration | SymbolRole::Clause => (SymbolKind::Function, None),
                SymbolRole::Section => (SymbolKind::Key, Some(0)),
                SymbolRole::Heading(0) => {
                    let hashes = line.get(..event.start).unwrap_or("").bytes().filter(|b| *b == b'#').count();
                    (SymbolKind::Heading, Some(hashes.saturating_sub(1)))
                }
                SymbolRole::Branch(branch) => {
                    nest.branch(branch);
                    continue;
                }
                SymbolRole::Heading(level) | SymbolRole::Underline(level) => (SymbolKind::Heading, Some(level.saturating_sub(1) as usize)),
            };
            if rules.nesting == Nesting::Heading && kind != SymbolKind::Heading {
                continue; // a definition in an example
            }
            let (row, name) = match event.role {
                SymbolRole::Underline(_) if index > 0 => {
                    let above = lines.line(index - 1);
                    (index - 1, trimmed(&above, 0, above.trim_end().len()))
                }
                _ => (index, trimmed(&line, event.start, event.end)),
            };
            let Some((name, start, end)) = name else { continue };
            let level = level.unwrap_or_else(|| nest.level(column));
            nest.close(level);
            nest.drop_closed();
            let depth = nest.open.len();
            if depth >= rules.max_depth {
                continue;
            }
            let in_type = nest.open.last().is_some_and(|o| o.is_type);
            let kind = if in_type && kind == SymbolKind::Function { SymbolKind::Method } else { kind };
            if rules.nesting != Nesting::Flat {
                let is_value = matches!(kind, SymbolKind::Constant | SymbolKind::Variable);
                nest.open.push(Open { level, is_type: kind == SymbolKind::Type, is_value, closed: false });
            }
            last.truncate(depth + 1);
            let before = last.get(depth).and_then(|i: &usize| out.get(*i));
            if event.role == SymbolRole::Clause && before.is_some_and(|s: &Symbol| s.name == name && s.kind == kind) {
                continue;
            }
            last.resize(depth, out.len());
            last.push(out.len());
            if event.role == SymbolRole::Declaration {
                declared.push(out.len());
            }
            out.push(Symbol { name, kind, line: row, start, end, depth });
        }
        read(usize::MAX, &mut nest);
    }
    if !declared.is_empty() {
        let is_declaration: HashSet<usize> = declared.into_iter().collect();
        let defined: HashSet<String> = out.iter().enumerate().filter(|(i, _)| !is_declaration.contains(i)).map(|(_, s)| s.name.clone()).collect();
        let mut listed: HashSet<String> = HashSet::new();
        let mut index = 0;
        out.retain(|s| {
            index += 1;
            !is_declaration.contains(&(index - 1)) || (!defined.contains(&s.name) && listed.insert(s.name.clone()))
        });
    }
    out
}

/// The name without white space around it, and its columns. `None` for an empty one.
fn trimmed(line: &str, start: usize, end: usize) -> Option<(String, usize, usize)> {
    let text = line.get(start..end)?;
    let start = start + (text.len() - text.trim_start().len());
    let text = text.trim();
    let mut len = text.len().min(MAX_NAME);
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    let text = &text[..len];
    (!text.is_empty()).then(|| (text.to_string(), start, start + len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_told_apart_by_their_badge_and_by_their_word() {
        use SymbolKind::*;
        let all = [Function, Method, Type, Module, Constant, Variable, Macro, Heading, Selector, Key, Tag, Other];
        assert_eq!(all.map(SymbolKind::letter).into_iter().collect::<HashSet<_>>().len(), all.len());
        assert_eq!(all.map(SymbolKind::label).into_iter().collect::<HashSet<_>>().len(), all.len());
        for (kind, badge, word) in [(Function, 'f', "function"), (Type, 't', "type"), (Heading, '#', "heading"), (Variable, 'v', "variable")] {
            assert_eq!((kind.letter(), kind.label()), (badge, word));
        }
    }

    #[test]
    fn a_very_long_name_is_cut_at_a_whole_character() {
        let markdown = registry().by_key("markdown").unwrap();
        let line = format!("# a{}", "\u{e9}".repeat(1000));
        let list = symbols(markdown, &vec![line.as_str()]);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.len(), &line[list[0].start..list[0].end]), (MAX_NAME - 1, list[0].name.as_str()));
    }
}
