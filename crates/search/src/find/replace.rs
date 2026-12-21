//! What a match is replaced with.

use std::ops::Range;

use super::budget::{Limits, Stop};
use super::scan::{self, Groups};
use super::{Finder, case};

/// One piece of a replacement.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Part {
    Text(String),
    Group(usize),
    Case(Case),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    /// `\U`: capitals from here on.
    Upper,
    /// `\L`: small letters from here on.
    Lower,
    /// `\E`: as written again.
    End,
    /// `\u`: one capital.
    UpperNext,
    /// `\l`: one small letter.
    LowerNext,
}

/// A replacement, taken apart once and used for every match.
pub(super) struct Template {
    parts: Vec<Part>,
}

impl Template {
    pub(super) fn new(finder: &Finder, replacement: &str) -> Template {
        if finder.options.regex { Template { parts: parse(finder, replacement) } } else { Template { parts: vec![Part::Text(replacement.into())] } }
    }

    /// Does it use any group besides the whole match?
    fn uses_groups(&self) -> bool {
        self.parts.iter().any(|part| matches!(part, Part::Group(number) if *number > 0))
    }

    fn fill(&self, text: &str, groups: &Groups) -> String {
        let mut out = Writer::default();
        for part in &self.parts {
            match part {
                Part::Text(text) => out.push(text),
                Part::Group(number) => {
                    let range = groups.get(*number).cloned().flatten();
                    out.push(range.and_then(|range| text.get(range)).unwrap_or_default());
                }
                Part::Case(case) => out.switch(*case),
            }
        }
        out.text
    }
}

/// Reads `$1`, `${12}`, `${name}`, `$0`, `$&`, `\1`, `$$`, `\n`, `\t`, `\r`, `\x41`, `\x{1F600}`,
/// `\U`, `\L`, `\E`, `\u`, `\l` and a backslash before punctuation. Anything else is itself, a
/// reference to a group the pattern does not have included.
fn parse(finder: &Finder, replacement: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = replacement;
    while let Some(at) = rest.find(['$', '\\']) {
        let (before, special) = rest.split_at(at);
        text.push_str(before);
        let (part, len) = if special.starts_with('$') { reference(finder, special) } else { escaped(finder, special) };
        match part {
            Part::Text(literal) => text.push_str(&literal),
            part => {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(part);
            }
        }
        rest = special.get(len..).unwrap_or_default();
    }
    text.push_str(rest);
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    parts
}

/// `text` starts with `$`. Returns the part and how much of the text it took.
fn reference(finder: &Finder, text: &str) -> (Part, usize) {
    let after = text.get(1..).unwrap_or_default();
    if let Some(inside) = after.strip_prefix('{')
        && let Some(end) = inside.find('}')
        && let Some(name) = inside.get(..end)
    {
        let number = finder.names.get(name).copied().or_else(|| name.parse().ok());
        if let Some(number) = number.filter(|number| *number <= finder.groups) {
            return (Part::Group(number), end + 3);
        }
    }
    match after.chars().next() {
        Some('$') => (Part::Text("$".into()), 2),
        Some('&') => (Part::Group(0), 2),
        _ => numbered(finder, after).map_or((Part::Text("$".into()), 1), |(number, len)| (Part::Group(number), len + 1)),
    }
}

/// A group number of one or two digits at the start of the text; two only when there are that many groups.
fn numbered(finder: &Finder, text: &str) -> Option<(usize, usize)> {
    [2, 1].into_iter().find_map(|len| {
        let digits = text.get(..len).filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))?;
        digits.parse().ok().filter(|number| *number <= finder.groups).map(|number| (number, len))
    })
}

/// `text` starts with a backslash. Returns the part and how much of the text it took.
fn escaped(finder: &Finder, text: &str) -> (Part, usize) {
    let after = text.get(1..).unwrap_or_default();
    let literal = |s: &str| (Part::Text(s.into()), 2);
    match after.chars().next() {
        None => (Part::Text("\\".into()), 1),
        Some('n') => literal("\n"),
        Some('t') => literal("\t"),
        Some('r') => literal("\r"),
        Some('U') => (Part::Case(Case::Upper), 2),
        Some('L') => (Part::Case(Case::Lower), 2),
        Some('E') => (Part::Case(Case::End), 2),
        Some('u') => (Part::Case(Case::UpperNext), 2),
        Some('l') => (Part::Case(Case::LowerNext), 2),
        Some('x') => match char_code(after.get(1..).unwrap_or_default()) {
            Some((c, len)) => (Part::Text(c.into()), len + 2),
            None => literal("\\x"),
        },
        Some('0'..='9') => match numbered(finder, after) {
            Some((number, len)) => (Part::Group(number), len + 1),
            None => (Part::Text("\\".into()), 1),
        },
        Some(c) if c.is_ascii_punctuation() => (Part::Text(c.into()), 2),
        Some(_) => (Part::Text("\\".into()), 1),
    }
}

/// `41` or `{1F600}` at the start of the text: the character and how much was read.
fn char_code(text: &str) -> Option<(char, usize)> {
    let (digits, len) = match text.strip_prefix('{') {
        Some(inside) => inside.find('}').map(|end| (inside.get(..end), end + 2))?,
        None => (text.get(..2), 2),
    };
    let digits = digits.filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))?;
    u32::from_str_radix(digits, 16).ok().and_then(char::from_u32).map(|c| (c, len))
}

/// Puts the text together and follows the case switches.
#[derive(Default)]
struct Writer {
    text: String,
    mode: Option<Case>,
    next: Option<Case>,
}

impl Writer {
    fn switch(&mut self, case: Case) {
        match case {
            Case::Upper | Case::Lower => self.mode = Some(case),
            Case::End => (self.mode, self.next) = (None, None),
            Case::UpperNext | Case::LowerNext => self.next = Some(case),
        }
    }

    fn push(&mut self, text: &str) {
        for c in text.chars() {
            match self.next.take().or(self.mode) {
                Some(Case::Upper | Case::UpperNext) => self.text.extend(c.to_uppercase()),
                Some(Case::Lower | Case::LowerNext) => self.text.extend(c.to_lowercase()),
                _ => self.text.push(c),
            }
        }
    }
}

impl Finder {
    /// The text that replaces one match, which has to be one this finder returned for this text.
    ///
    /// With [`Options::regex`](super::Options::regex) the replacement may contain `$1`, `${name}`,
    /// `\1`, `$0` (the whole match), `\n`, `\t`, `\x41` and the case switches `\U \L \E \u \l`; `$$`
    /// and `\\` are the signs themselves, and what is not known stays as written. Without it the
    /// replacement is plain text. With `preserve_case` the result then takes over the case of the match.
    pub fn expand(&self, text: &str, found: &Range<usize>, replacement: &str) -> String {
        let template = Template::new(self, replacement);
        let groups = if template.uses_groups() { scan::groups(self, text, found, &Limits::default()) } else { vec![Some(found.clone())] };
        self.fill(&template, text, found, &groups)
    }

    fn fill(&self, template: &Template, text: &str, found: &Range<usize>, groups: &Groups) -> String {
        let filled = template.fill(text, groups);
        match text.get(found.clone()) {
            Some(old) if self.options.preserve_case => case::preserve(old, &filled),
            _ => filled,
        }
    }

    /// The edits that replace every match inside a range: what to replace and with what, in order.
    pub fn replacements(
        &self,
        text: &str,
        range: Range<usize>,
        replacement: &str,
        limits: &Limits<'_>,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        let template = Template::new(self, replacement);
        let mut edits = Vec::new();
        let stopped = self.each(text, range, limits, |scan, found| {
            let groups = if template.uses_groups() { scan.groups(&found) } else { vec![Some(found.clone())] };
            let new = self.fill(&template, text, &found, &groups);
            edits.push((found, new));
            true
        });
        match stopped.and_then(Stop::problem) {
            Some(problem) => Err(problem.into()),
            None => Ok(edits),
        }
    }

    /// The text with every match replaced, and how many there were.
    pub fn replace_all(&self, text: &str, replacement: &str) -> Result<(String, usize), String> {
        let edits = self.replacements(text, 0..text.len(), replacement, &Limits::default())?;
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for (range, new) in &edits {
            out.push_str(text.get(at..range.start).unwrap_or_default());
            out.push_str(new);
            at = range.end;
        }
        out.push_str(text.get(at..).unwrap_or_default());
        Ok((out, edits.len()))
    }
}
