//! `re/format/flags`: one regular-expression replacement with case changes.

use std::time::{Duration, Instant};

use regex::{Captures, Regex, RegexBuilder};

use crate::transform as text;

/// Compiled size limit of one pattern.
const REGEX_SIZE: usize = 1 << 20;

/// A longer value is left as it is.
const MAX_VALUE: usize = 100_000;
/// Finding every match can take time that grows with the square of the value. A value that needs longer
/// than this is left as it is, too.
const MAX_TIME: Duration = Duration::from_millis(150);

/// A compiled transform.
#[derive(Clone, Debug)]
pub(crate) struct Transform {
    regex: Regex,
    format: Vec<Part>,
    global: bool,
}

#[derive(Clone, Debug)]
enum Part {
    Text(String),
    Group(usize, Change),
    Case(Case),
}

#[derive(Clone, Debug)]
enum Change {
    None,
    Upcase,
    Downcase,
    Capitalize,
    Camelcase,
    Pascalcase,
    Snakecase,
    Kebabcase,
    /// Text when the group matched something (`None` is the group itself), text when it did not.
    If(Option<String>, String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Upper,
    Lower,
    End,
    UpperNext,
    LowerNext,
}

impl Transform {
    pub fn new(pattern: &str, format: &str, flags: &str) -> Result<Transform, String> {
        let mut builder = RegexBuilder::new(pattern);
        builder.size_limit(REGEX_SIZE);
        let mut global = false;
        for flag in flags.chars() {
            match flag {
                'g' => global = true,
                'i' => _ = builder.case_insensitive(true),
                'm' => _ = builder.multi_line(true),
                's' => _ = builder.dot_matches_new_line(true),
                'x' => _ = builder.ignore_whitespace(true),
                other => return Err(format!("\"{other}\" is not a transform flag; use g, i, m, s or x")),
            }
        }
        let regex = builder.build().map_err(|error| match error {
            regex::Error::CompiledTooBig(_) => "the pattern is too large".to_string(),
            error => format!("the pattern is not valid: {}", last_line(&error.to_string())),
        })?;
        let format = parse_format(format, &regex)?;
        Ok(Transform { regex, format, global })
    }

    /// `value` with the first match (all of them with the `g` flag) replaced.
    pub fn apply(&self, value: &str) -> String {
        if value.len() > MAX_VALUE {
            return value.to_string();
        }
        let started = Instant::now();
        let mut out = Writer::default();
        let mut done = 0;
        for captures in self.regex.captures_iter(value).take(if self.global { usize::MAX } else { 1 }) {
            let Some(whole) = captures.get(0) else { continue };
            out.text.push_str(crate::util::slice(value, done..whole.start()));
            self.write(&captures, &mut out);
            out.case(Case::End);
            done = whole.end();
            if started.elapsed() > MAX_TIME {
                return value.to_string();
            }
        }
        out.text.push_str(crate::util::slice(value, done..value.len()));
        out.text
    }

    fn write(&self, captures: &Captures, out: &mut Writer) {
        for part in &self.format {
            match part {
                Part::Text(text) => out.push(text),
                Part::Case(case) => out.case(*case),
                Part::Group(group, change) => {
                    let value = captures.get(*group).map_or("", |m| m.as_str());
                    match change {
                        Change::None => out.push(value),
                        Change::Upcase => out.push(&text::upper(value)),
                        Change::Downcase => out.push(&text::lower(value)),
                        Change::Capitalize => {
                            let mut chars = value.chars();
                            out.push(&chars.by_ref().take(1).flat_map(char::to_uppercase).collect::<String>());
                            out.push(chars.as_str());
                        }
                        Change::Camelcase => out.push(&text::camel(value)),
                        Change::Pascalcase => out.push(&text::pascal(value)),
                        Change::Snakecase => out.push(&text::snake(value)),
                        Change::Kebabcase => out.push(&text::kebab(value)),
                        Change::If(yes, no) => match (value.is_empty(), yes) {
                            (true, _) => out.push(no),
                            (false, Some(yes)) => out.push(yes),
                            (false, None) => out.push(value),
                        },
                    }
                }
            }
        }
    }
}

fn last_line(text: &str) -> &str {
    text.lines().last().unwrap_or(text).trim_start_matches("error: ")
}

/// Collects output while `\U`, `\u` and the like are in force.
#[derive(Default)]
struct Writer {
    text: String,
    mode: Option<Case>,
    next: Option<Case>,
}

impl Writer {
    fn case(&mut self, case: Case) {
        match case {
            Case::Upper | Case::Lower => self.mode = Some(case),
            Case::UpperNext | Case::LowerNext => self.next = Some(case),
            Case::End => (self.mode, self.next) = (None, None),
        }
    }

    fn push(&mut self, text: &str) {
        let mut chars = text.chars();
        if let Some(case) = self.next
            && let Some(first) = chars.next()
        {
            if case == Case::UpperNext {
                self.text.extend(first.to_uppercase());
            } else {
                self.text.extend(first.to_lowercase());
            }
            self.next = None;
        }
        match self.mode {
            Some(Case::Upper) => self.text.push_str(&chars.as_str().to_uppercase()),
            Some(Case::Lower) => self.text.push_str(&chars.as_str().to_lowercase()),
            _ => self.text.push_str(chars.as_str()),
        }
    }
}

fn parse_format(format: &str, regex: &Regex) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        let part = match c {
            '\\' => match chars.next() {
                Some('n') => {
                    text.push('\n');
                    continue;
                }
                Some('t') => {
                    text.push('\t');
                    continue;
                }
                Some('U') => Part::Case(Case::Upper),
                Some('L') => Part::Case(Case::Lower),
                Some('E') => Part::Case(Case::End),
                Some('u') => Part::Case(Case::UpperNext),
                Some('l') => Part::Case(Case::LowerNext),
                other => {
                    text.push(other.unwrap_or(c));
                    continue;
                }
            },
            '$' => match chars.peek().copied() {
                Some(d) if d.is_ascii_digit() => {
                    let mut name = String::new();
                    while let Some(d) = chars.next_if(char::is_ascii_digit) {
                        name.push(d);
                    }
                    Part::Group(group(&name, regex)?, Change::None)
                }
                Some('{') => {
                    chars.next();
                    let inner = braced(&mut chars);
                    let mut halves = inner.splitn(2, |c| *c == Sign::Colon);
                    let name = plain(halves.next().unwrap_or_default());
                    let change = halves.next().map_or(Ok(Change::None), parse_change)?;
                    Part::Group(group(&name, regex)?, change)
                }
                _ => {
                    text.push('$');
                    continue;
                }
            },
            _ => {
                text.push(c);
                continue;
            }
        };
        if !text.is_empty() {
            parts.push(Part::Text(std::mem::take(&mut text)));
        }
        parts.push(part);
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(parts)
}

fn group(name: &str, regex: &Regex) -> Result<usize, String> {
    if let Ok(number) = name.parse::<usize>() {
        // A group the pattern does not have is empty, like one that did not take part in the match.
        return Ok(number);
    }
    regex.capture_names().position(|n| n == Some(name)).ok_or_else(|| format!("the pattern has no group called \"{name}\""))
}

/// A character between the braces of a group. A colon that was written as `\:` is a plain one.
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Plain(char),
    Colon,
}

impl Sign {
    fn char(self) -> char {
        match self {
            Sign::Plain(c) => c,
            Sign::Colon => ':',
        }
    }
}

/// What stands between `${` and the next `}` without a backslash.
fn braced(chars: &mut impl Iterator<Item = char>) -> Vec<Sign> {
    let mut inner = Vec::new();
    while let Some(c) = chars.next() {
        inner.push(match c {
            '}' => break,
            ':' => Sign::Colon,
            '\\' => Sign::Plain(match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                other => other.unwrap_or(c),
            }),
            c => Sign::Plain(c),
        });
    }
    inner
}

fn plain(signs: &[Sign]) -> String {
    signs.iter().map(|sign| sign.char()).collect()
}

/// What follows the `:` behind a group.
fn parse_change(signs: &[Sign]) -> Result<Change, String> {
    let Some((first, rest)) = signs.split_first() else { return Ok(Change::If(None, String::new())) };
    Ok(match first.char() {
        '/' => match plain(rest).as_str() {
            "upcase" => Change::Upcase,
            "downcase" => Change::Downcase,
            "capitalize" => Change::Capitalize,
            "camelcase" => Change::Camelcase,
            "pascalcase" => Change::Pascalcase,
            "snakecase" => Change::Snakecase,
            "kebabcase" => Change::Kebabcase,
            other => {
                return Err(format!(
                    "\"/{other}\" is not a case change; use upcase, downcase, capitalize, camelcase, pascalcase, snakecase or kebabcase"
                ));
            }
        },
        '+' => Change::If(Some(plain(rest)), String::new()),
        '-' => Change::If(None, plain(rest)),
        '?' => {
            let mut halves = rest.splitn(2, |sign| *sign == Sign::Colon).map(plain);
            let yes = halves.next().unwrap_or_default();
            Change::If(Some(yes), halves.next().unwrap_or_default())
        }
        _ => Change::If(None, plain(signs)),
    })
}
