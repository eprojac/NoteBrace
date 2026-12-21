//! The pattern as a tree. `fancy-regex` parses it; this tree is what the rest of the module works on:
//! it can be printed for the linear engine, asked what it may match, or compiled for the
//! backtracking matcher.

use std::collections::HashMap;

use fancy_regex::{Assertion, Error, Expr, LookAround, ParseError};

use crate::fold::has_case;

/// Text put in front of every pattern: `^` and `$` mean lines, not the whole text.
const PREFIX: &str = "(?m)";
const PREFIX_FOLD: &str = "(?mi)";

/// One character.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Set {
    Char(char),
    /// A letter in any case.
    Folded(char),
    /// Any character, line breaks included.
    Any,
    NotNewline,
    /// Anything else, written the way the linear engine reads it.
    Class(String),
}

/// A test between two characters. The linear engine knows all of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Look {
    TextStart,
    TextEnd,
    LineStart,
    LineEnd,
    WordStart,
    WordEnd,
    WordEdge,
    NotWordEdge,
    /// Not in the middle of a word: what "whole word" asks for at both ends of a match.
    Uncut,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Node {
    Empty,
    Set(Set),
    Look(Look),
    /// `\Z`: only line breaks follow.
    FinalBreaks,
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Group(usize, Box<Node>),
    /// `max == usize::MAX` means without end.
    Repeat {
        child: Box<Node>,
        min: usize,
        max: usize,
        greedy: bool,
    },
    Around {
        child: Box<Node>,
        behind: bool,
        negated: bool,
    },
    Backref {
        group: usize,
        fold: bool,
    },
    Atomic(Box<Node>),
    /// `\K`: the match starts here.
    KeepOut,
    /// `\G`: where the search started.
    Continue,
    /// Did this group take part in the match?
    HasGroup(usize),
    If {
        condition: Box<Node>,
        yes: Box<Node>,
        no: Box<Node>,
    },
}

/// A parsed pattern.
pub(super) struct Pattern {
    pub node: Node,
    /// Number of capture groups, the whole match not counted.
    pub groups: usize,
    pub names: HashMap<String, usize>,
}

/// Parse `pattern`, or say what is wrong with it.
pub(super) fn parse(pattern: &str, fold: bool) -> Result<Pattern, String> {
    let prefix = if fold { PREFIX_FOLD } else { PREFIX };
    let tree = Expr::parse_tree(&format!("{prefix}{pattern}")).map_err(|e| explain(&e, pattern, prefix.len()))?;
    let mut groups = 0;
    let node = convert(&tree.expr, &mut groups)?;
    check_groups(&node, groups)?;
    Ok(Pattern { node, groups, names: tree.named_groups.into_iter().collect() })
}

fn convert(expr: &Expr, groups: &mut usize) -> Result<Node, String> {
    let mut all = |list: &[Expr]| list.iter().map(|e| convert(e, groups)).collect::<Result<Vec<_>, _>>();
    Ok(match expr {
        Expr::Empty => Node::Empty,
        Expr::Any { newline: true } => Node::Set(Set::Any),
        Expr::Any { newline: false } => Node::Set(Set::NotNewline),
        Expr::Assertion(assertion) => Node::Look(match assertion {
            Assertion::StartText => Look::TextStart,
            Assertion::EndText => Look::TextEnd,
            Assertion::StartLine { .. } => Look::LineStart,
            Assertion::EndLine { .. } => Look::LineEnd,
            Assertion::LeftWordBoundary => Look::WordStart,
            Assertion::RightWordBoundary => Look::WordEnd,
            Assertion::WordBoundary => Look::WordEdge,
            Assertion::NotWordBoundary => Look::NotWordEdge,
        }),
        Expr::Literal { val, casei } => {
            let mut chars: Vec<Node> = val.chars().map(|c| Node::Set(character(c, *casei))).collect();
            if chars.len() == 1 { chars.remove(0) } else { Node::Concat(chars) }
        }
        Expr::Concat(list) => Node::Concat(all(list)?),
        Expr::Alt(list) => Node::Alt(all(list)?),
        Expr::Group(child) => {
            *groups += 1;
            let number = *groups;
            Node::Group(number, Box::new(convert(child, groups)?))
        }
        Expr::LookAround(child, kind) => {
            let (behind, negated) = match kind {
                LookAround::LookAhead => (false, false),
                LookAround::LookAheadNeg => (false, true),
                LookAround::LookBehind => (true, false),
                LookAround::LookBehindNeg => (true, true),
            };
            Node::Around { child: Box::new(convert(child, groups)?), behind, negated }
        }
        Expr::Repeat { child, lo, hi, greedy } => {
            if lo > hi {
                return Err(format!("A repeat counts up: {{{hi},{lo}}}, not {{{lo},{hi}}}"));
            }
            Node::Repeat { child: Box::new(convert(child, groups)?), min: *lo, max: *hi, greedy: *greedy }
        }
        Expr::Delegate { size: 0, .. } => Node::FinalBreaks,
        Expr::Delegate { inner, casei, .. } => Node::Set(match inner.as_str() {
            r"[\s\S]" | r"[\S\s]" | r"[\w\W]" | r"[\W\w]" | r"[\d\D]" | r"[\D\d]" => Set::Any,
            _ if *casei => Set::Class(format!("(?i:{inner})")),
            _ => Set::Class(inner.clone()),
        }),
        Expr::Backref { group, casei } => Node::Backref { group: *group, fold: *casei },
        Expr::AtomicGroup(child) => Node::Atomic(Box::new(convert(child, groups)?)),
        Expr::KeepOut => Node::KeepOut,
        Expr::ContinueFromPreviousMatchEnd => Node::Continue,
        Expr::BackrefExistsCondition(group) => Node::HasGroup(*group),
        Expr::Conditional { condition, true_branch, false_branch } => Node::If {
            condition: Box::new(convert(condition, groups)?),
            yes: Box::new(convert(true_branch, groups)?),
            no: Box::new(convert(false_branch, groups)?),
        },
        Expr::SubroutineCall(_) | Expr::UnresolvedNamedSubroutineCall { .. } | Expr::BackrefWithRelativeRecursionLevel { .. } => {
            return Err("Calling a group as a pattern (\\g) is not supported".into());
        }
    })
}

/// A character of the pattern.
fn character(c: char, fold: bool) -> Set {
    if fold && has_case(c) { Set::Folded(c) } else { Set::Char(c) }
}

/// The pattern that matches exactly `text`.
pub(super) fn literal(text: &str, fold: bool) -> Node {
    Node::Concat(text.chars().map(|c| Node::Set(character(c, fold))).collect())
}

fn check_groups(node: &Node, groups: usize) -> Result<(), String> {
    if let Node::Backref { group, .. } | Node::HasGroup(group) = node
        && (*group == 0 || *group > groups)
    {
        return Err(format!("\\{group} refers to a group the pattern does not have"));
    }
    node.children().try_for_each(|child| check_groups(child, groups))
}

impl Node {
    fn children(&self) -> Box<dyn Iterator<Item = &Node> + '_> {
        match self {
            Node::Concat(list) | Node::Alt(list) => Box::new(list.iter()),
            Node::Group(_, child) | Node::Repeat { child, .. } | Node::Around { child, .. } | Node::Atomic(child) => {
                Box::new(std::iter::once(child.as_ref()))
            }
            Node::If { condition, yes, no } => Box::new([condition.as_ref(), yes.as_ref(), no.as_ref()].into_iter()),
            _ => Box::new(std::iter::empty()),
        }
    }

    /// True when the linear engine can run it.
    pub(super) fn is_linear(&self) -> bool {
        let own = !matches!(
            self,
            Node::FinalBreaks
                | Node::Around { .. }
                | Node::Backref { .. }
                | Node::Atomic(_)
                | Node::KeepOut
                | Node::Continue
                | Node::HasGroup(_)
                | Node::If { .. }
        );
        own && self.children().all(Node::is_linear)
    }

    /// True when what it matches depends on groups matched before.
    pub(super) fn refers_back(&self) -> bool {
        matches!(self, Node::Backref { .. } | Node::HasGroup(_)) || self.children().any(Node::refers_back)
    }

    /// True when a match may contain a line break.
    pub(super) fn crosses_lines(&self) -> bool {
        match self {
            Node::Set(set) => set.has_newline(),
            Node::Backref { .. } => true, // what it repeats is the group's business, but stay on the safe side
            _ => self.children().any(Node::crosses_lines),
        }
    }

    /// True when a match lies in one line and nothing outside of that line matters to it.
    pub(super) fn stays_in_line(&self) -> bool {
        fn asks_for_more(node: &Node) -> bool {
            let own = matches!(node, Node::Look(Look::TextStart | Look::TextEnd) | Node::FinalBreaks | Node::Continue);
            own || node.children().any(asks_for_more)
        }
        !self.crosses_lines() && !asks_for_more(self)
    }

    /// Smallest and largest number of characters a match takes; `usize::MAX` when there is no end.
    /// `seen` holds the widths of the groups met so far, for back-references.
    pub(super) fn width(&self, seen: &mut HashMap<usize, (usize, usize)>) -> (usize, usize) {
        match self {
            Node::Set(_) => (1, 1),
            Node::Concat(list) => list.iter().fold((0, 0), |(low, high), child| {
                let (a, b) = child.width(seen);
                (low.saturating_add(a), high.saturating_add(b))
            }),
            Node::Alt(list) => {
                let widths: Vec<_> = list.iter().map(|child| child.width(seen)).collect();
                (widths.iter().map(|w| w.0).min().unwrap_or(0), widths.iter().map(|w| w.1).max().unwrap_or(0))
            }
            Node::Group(number, child) => {
                let width = child.width(seen);
                seen.insert(*number, width);
                width
            }
            Node::Repeat { child, min, max, .. } => {
                let (a, b) = child.width(seen);
                (a.saturating_mul(*min), b.saturating_mul(*max))
            }
            Node::Backref { group, .. } => seen.get(group).copied().unwrap_or((0, usize::MAX)),
            Node::Atomic(child) => child.width(seen),
            Node::If { condition, yes, no } => {
                let (c, y, n) = (condition.width(seen), yes.width(seen), no.width(seen));
                (c.0.saturating_add(y.0).min(n.0), c.1.saturating_add(y.1).max(n.1))
            }
            _ => (0, 0),
        }
    }

    /// Print for the linear engine. Only for nodes that are [linear](Node::is_linear).
    pub(super) fn print(&self, out: &mut String) {
        match self {
            Node::Set(set) => set.print(out),
            Node::Look(look) => out.push_str(match look {
                Look::TextStart => r"\A",
                Look::TextEnd => r"\z",
                Look::LineStart => "(?m:^)",
                Look::LineEnd => "(?m:$)",
                Look::WordStart => r"\b{start}",
                Look::WordEnd => r"\b{end}",
                Look::WordEdge => r"\b",
                Look::NotWordEdge => r"\B",
                Look::Uncut => r"(?:\b{start-half}|\b{end-half})",
            }),
            Node::Concat(list) => list.iter().for_each(|child| child.print(out)),
            Node::Alt(list) => {
                out.push_str("(?:");
                for (i, child) in list.iter().enumerate() {
                    if i > 0 {
                        out.push('|');
                    }
                    child.print(out);
                }
                out.push(')');
            }
            Node::Group(_, child) => {
                out.push('(');
                child.print(out);
                out.push(')');
            }
            Node::Repeat { child, min, max, greedy } => {
                out.push_str("(?:");
                child.print(out);
                out.push(')');
                match (*min, *max) {
                    (0, 1) => out.push('?'),
                    (0, usize::MAX) => out.push('*'),
                    (1, usize::MAX) => out.push('+'),
                    (min, usize::MAX) => out.push_str(&format!("{{{min},}}")),
                    (min, max) => out.push_str(&format!("{{{min},{max}}}")),
                }
                if !greedy {
                    out.push('?');
                }
            }
            _ => {}
        }
    }

    /// A linear pattern that matches wherever this one can match, and starts where it starts. It may
    /// match in more places. The backtracking matcher uses it to skip to the next place worth trying.
    /// `None` when it would not narrow anything down.
    pub(super) fn filter(&self) -> Option<Node> {
        let (mut node, _) = loosen(self);
        shorten(&mut node);
        (node.width(&mut HashMap::new()).0 > 0 || node.is_anchored()).then_some(node)
    }

    /// Begins with a test that only few places pass.
    fn is_anchored(&self) -> bool {
        match self {
            Node::Look(look) => !matches!(look, Look::Uncut | Look::NotWordEdge),
            Node::Concat(list) => list.first().is_some_and(Node::is_anchored),
            _ => false,
        }
    }
}

/// The node without what the linear engine lacks, and whether what follows it can still be told: after
/// a back-reference nobody knows where the pattern goes on.
fn loosen(node: &Node) -> (Node, bool) {
    match node {
        Node::Empty | Node::Set(_) | Node::Look(_) => (node.clone(), true),
        Node::FinalBreaks | Node::Around { .. } | Node::KeepOut | Node::Continue | Node::HasGroup(_) => (Node::Empty, true),
        Node::Backref { .. } => (Node::Empty, false),
        Node::Group(_, child) | Node::Atomic(child) => loosen(child),
        Node::Concat(list) => loosen_list(list.iter()),
        Node::Alt(list) => {
            let (nodes, open): (Vec<_>, Vec<_>) = list.iter().map(loosen).unzip();
            (Node::Alt(nodes), open.into_iter().all(|o| o))
        }
        Node::Repeat { child, min, max, greedy } => match loosen(child) {
            (child, true) => (Node::Repeat { child: Box::new(child), min: *min, max: *max, greedy: *greedy }, true),
            (child, false) if *min > 0 => (child, false),
            _ => (Node::Empty, false),
        },
        Node::If { condition, yes, no } => {
            let (first, a) = loosen_list([condition.as_ref(), yes.as_ref()].into_iter());
            let (second, b) = loosen(no);
            (Node::Alt(vec![first, second]), a && b)
        }
    }
}

fn loosen_list<'a>(list: impl Iterator<Item = &'a Node>) -> (Node, bool) {
    let mut out = Vec::new();
    for child in list {
        let (node, open) = loosen(child);
        if node != Node::Empty {
            out.push(node);
        }
        if !open {
            return (Node::Concat(out), false);
        }
    }
    (Node::Concat(out), true)
}

/// Cut open-ended repeats at the end: only where a match starts is of interest.
fn shorten(node: &mut Node) {
    match node {
        Node::Concat(list) => {
            while let Some(last) = list.last_mut() {
                shorten(last);
                if *last != Node::Empty {
                    break;
                }
                list.pop();
            }
            if list.is_empty() {
                *node = Node::Empty;
            }
        }
        Node::Alt(list) => list.iter_mut().for_each(shorten),
        Node::Repeat { min: 0, .. } => *node = Node::Empty,
        Node::Repeat { min, max, .. } => *max = *min,
        _ => {}
    }
}

impl Set {
    pub(super) fn print(&self, out: &mut String) {
        match self {
            Set::Char(c) => out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
            Set::Folded(c) => {
                out.push_str("(?i:");
                out.push(*c); // a letter needs no escape
                out.push(')');
            }
            Set::Any => out.push_str("(?s:.)"),
            Set::NotNewline => out.push_str("(?-s:.)"),
            Set::Class(source) => out.push_str(source),
        }
    }

    fn has_newline(&self) -> bool {
        match self {
            Set::Char(c) => *c == '\n',
            Set::Any => true,
            Set::NotNewline | Set::Folded(_) => false,
            Set::Class(source) => regex::Regex::new(source).is_ok_and(|r| r.is_match("\n")),
        }
    }
}

/// What to tell the user about a pattern that does not parse. Positions count characters from 1.
fn explain(error: &Error, pattern: &str, prefix: usize) -> String {
    let Error::ParseError(at, kind) = error else {
        // The parser has one complaint of another kind: CompileError::NamedBackrefOnly.
        return "Refer to groups by name here, as in \\k<name>: numbers do not work beside named groups".into();
    };
    let at = at.saturating_sub(prefix).min(pattern.len());
    let column = pattern.char_indices().take_while(|(i, _)| *i < at).count() + 1;
    let what = match kind {
        ParseError::UnclosedOpenParen => return "A group is not closed: ) is missing".into(),
        ParseError::InvalidClass => return "A character class is not closed: ] is missing".into(),
        ParseError::TrailingBackslash => return "The pattern ends in a lone backslash; write \\\\ for a backslash".into(),
        ParseError::RecursionExceeded => return "The groups are nested too deeply".into(),
        ParseError::TargetNotRepeatable => "There is nothing to repeat".to_string(),
        ParseError::InvalidEscape(text) => format!("{text} is not a known escape"),
        ParseError::UnclosedUnicodeName => "The name of the character group is not closed: } is missing".to_string(),
        ParseError::InvalidHex => "The character code is not valid".to_string(),
        ParseError::InvalidCodepointValue => "There is no character with this code".to_string(),
        ParseError::UnknownFlag(text) => format!("{text} is not a known flag or group"),
        ParseError::InvalidBackref => "The back-reference is not valid".to_string(),
        ParseError::InvalidGroupName => "The group name is not valid".to_string(),
        ParseError::InvalidGroupNameBackref(name) => format!("There is no group named \"{name}\" before this"),
        _ if pattern.as_bytes().get(at) == Some(&b')') => "A ) has no matching (".to_string(),
        _ => "The pattern is not valid".to_string(),
    };
    format!("{what} (character {column})")
}
