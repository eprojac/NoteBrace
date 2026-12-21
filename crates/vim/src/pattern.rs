//! Vim's own language of patterns, written again in the one that the regex crates read.

use std::iter;
use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use crate::ed::{Res, say};

/// A pattern that can be looked for.
#[derive(Clone, Debug)]
pub struct Pattern {
    program: Program,
    /// The groups that stand for `\zs` and `\ze`, and those that the person made.
    starts: Vec<usize>,
    ends: Vec<usize>,
    groups: Vec<usize>,
    /// It ends with a letter or a sign that means itself.
    letter_last: bool,
    /// It may go over the end of a line. The others can be looked for in a piece of the text.
    pub over_lines: bool,
    /// For the editor, which marks everything that matches.
    pub marks: String,
}

/// Looking around and back references need another engine, which is slower.
#[derive(Clone, Debug)]
enum Program {
    Plain(regex::Regex),
    Fancy(Box<fancy_regex::Regex>),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    /// From `\zs` to `\ze`.
    pub range: Range<usize>,
    /// Where the pattern started.
    pub from: usize,
}

impl Pattern {
    pub fn new(pattern: &str, ignore_case: bool) -> Res<Self> {
        let mut reader = Reader { chars: pattern.chars().collect(), ..Reader::default() };
        reader.ignore = reader.case().unwrap_or(ignore_case);
        let body = reader.branches()?;
        let flags = if reader.ignore { "(?mi)" } else { "(?m)" };
        let source = flags.to_owned() + &body.replace([START, END], "()");
        let wrong = |_| say(format!("This pattern is too much: {pattern}"));
        let program = if reader.fancy {
            fancy_regex::Regex::new(&source).map(|program| Program::Fancy(Box::new(program))).or_else(|e| wrong(e.to_string()))?
        } else {
            regex::Regex::new(&source).map(Program::Plain).or_else(|e| wrong(e.to_string()))?
        };
        let marks = flags.to_owned() + &marks(&body);
        let Reader { starts, ends, groups, over_lines, letter, .. } = reader;
        Ok(Self { program, starts, ends, groups, letter_last: letter, over_lines, marks })
    }

    /// The first match that begins at `from` or after it.
    pub fn find(&self, text: &str, mut from: usize) -> Option<Found> {
        loop {
            let (found, end) = self.find_one(text, from)?;
            if !self.letter_last || found.range.end == end {
                return Some(found);
            }
            // A letter with an accent is another letter.
            from = found.from + text.get(found.from..)?.chars().next()?.len_utf8();
        }
    }

    /// A match, and where it ends without the accents behind it.
    fn find_one(&self, text: &str, from: usize) -> Option<(Found, usize)> {
        if self.starts.is_empty() && self.ends.is_empty() {
            let range = match &self.program {
                Program::Plain(program) => program.find_at(text, from)?.range(),
                Program::Fancy(program) => program.find_from_pos(text, from).ok()??.range(),
            };
            return Some((Found { from: range.start, range: range.start..whole(text, range.end) }, range.end));
        }
        let found = self.spans(text, from)?;
        let last = |marks: &[usize]| marks.iter().rev().find_map(|i| found.get(*i).cloned().flatten());
        let all = found.first().cloned().flatten()?;
        let start = last(&self.starts).map_or(all.start, |at| at.start);
        let end = last(&self.ends).map_or(all.end, |at| at.start).max(start);
        Some((Found { range: start..whole(text, end), from: all.start }, end))
    }

    /// What the groups of a match hold, the whole match first.
    pub fn parts(&self, text: &str, found: &Found) -> Vec<String> {
        let spans = self.spans(text, found.from).unwrap_or_default();
        let part = |i: &usize| spans.get(*i).cloned().flatten().and_then(|span| text.get(span)).unwrap_or_default().to_owned();
        iter::once(text.get(found.range.clone()).unwrap_or_default().to_owned()).chain(self.groups.iter().map(part)).collect()
    }

    fn spans(&self, text: &str, from: usize) -> Option<Vec<Option<Range<usize>>>> {
        Some(match &self.program {
            Program::Plain(program) => program.captures_at(text, from)?.iter().map(|group| group.map(|group| group.range())).collect(),
            Program::Fancy(program) => program.captures_from_pos(text, from).ok()??.iter().map(|group| group.map(|group| group.range())).collect(),
        })
    }
}

/// Accents belong to the character before them.
fn whole(text: &str, end: usize) -> usize {
    let rest = text.get(end..).unwrap_or_default();
    end + rest.chars().take_while(|c| !c.is_ascii() && c.width() == Some(0)).map(char::len_utf8).sum::<usize>()
}

/// In the place of `\zs` and `\ze` until the whole pattern is known.
const START: char = '\u{e000}';
const END: char = '\u{e001}';

/// The same pattern for an engine that knows no groups: what comes before `\zs` is kept out, and what
/// comes after `\ze` is only looked at.
fn marks(body: &str) -> String {
    let (mut out, mut depth, mut open) = (String::new(), 0_usize, 0);
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            START => out.push_str("\\K"),
            END if depth == 0 => {
                out.push_str("(?=");
                open += 1;
            }
            END => {}
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            c => {
                depth = match c {
                    '(' => depth + 1,
                    ')' => depth.saturating_sub(1),
                    _ => depth,
                };
                out.push(c);
            }
        }
    }
    out + &")".repeat(open)
}

/// How much means something special without a backslash.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
enum Magic {
    /// `\V`, `\M`, `\m` and `\v`
    Nothing,
    Little,
    #[default]
    Some,
    All,
}

/// One token: a character that means itself, or a command. `\+` and the `+` after `\v` are the same one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token {
    Char(char),
    Op(char),
}

#[derive(Default)]
struct Reader {
    chars: Vec<char>,
    at: usize,
    magic: Magic,
    ignore: bool,
    /// Where `^` and `*` depend on what came before.
    before: Option<Token>,
    /// The last piece is a letter or a sign that means itself, maybe in a group or several times.
    letter: bool,
    depth: usize,
    count: usize,
    starts: Vec<usize>,
    ends: Vec<usize>,
    groups: Vec<usize>,
    over_lines: bool,
    fancy: bool,
}

impl Reader {
    /// `\c` and `\C`, wherever they are. The last one counts.
    fn case(&self) -> Option<bool> {
        let (mut case, mut slash) = (None, false);
        for c in &self.chars {
            if slash && matches!(c, 'c' | 'C') {
                case = Some(*c == 'c');
            }
            slash = !slash && *c == '\\';
        }
        case
    }

    fn char_at(&self, at: usize) -> Option<char> {
        self.chars.get(at).copied()
    }

    /// The next token and how many characters it takes.
    fn peek(&self) -> Option<(Token, usize)> {
        let c = self.char_at(self.at)?;
        if c != '\\' {
            return Some((if self.is_special(c) { Token::Op(c) } else { Token::Char(c) }, 1));
        }
        let Some(c) = self.char_at(self.at + 1) else { return Some((Token::Char('\\'), 1)) };
        let token = match c {
            't' => Token::Char('\t'),
            'r' => Token::Char('\r'),
            c if c.is_ascii_alphanumeric() || matches!(c, '_' | '&') => Token::Op(c),
            '^' | '$' if self.magic == Magic::Nothing => Token::Op(c),
            '.' | '*' | '[' if self.magic < Magic::Some => Token::Op(c),
            '+' | '=' | '?' | '{' | '(' | ')' | '|' | '@' | '%' | '<' | '>' if self.magic < Magic::All => Token::Op(c),
            c => Token::Char(c),
        };
        Some((token, 2))
    }

    /// Whether a character is a command as it stands.
    fn is_special(&self, c: char) -> bool {
        let first = matches!(self.before, None | Some(Token::Op('(' | '|')));
        match c {
            '^' => self.magic == Magic::All || (self.magic > Magic::Nothing && (first || self.before == Some(Token::Op('n')))),
            '$' => self.magic == Magic::All || (self.magic > Magic::Nothing && self.ends_here()),
            '*' => self.magic > Magic::Little && !first && self.before != Some(Token::Op('^')),
            '.' | '[' => self.magic > Magic::Little,
            '+' | '=' | '?' | '{' | '(' | ')' | '|' | '&' | '@' | '%' | '<' | '>' => self.magic == Magic::All,
            _ => false,
        }
    }

    /// Nothing more comes after `$` in this branch.
    fn ends_here(&self) -> bool {
        let mut at = self.at + 1;
        while self.char_at(at) == Some('\\') && matches!(self.char_at(at + 1), Some('c' | 'C' | 'm' | 'M' | 'v' | 'V')) {
            at += 2;
        }
        match self.char_at(at) {
            None => true,
            Some('\\') => matches!(self.char_at(at + 1), Some('|' | ')' | 'n')),
            _ => false,
        }
    }

    fn take(&mut self) -> Option<Token> {
        let (token, len) = self.peek()?;
        self.at += len;
        self.before = Some(token);
        self.letter = matches!(token, Token::Char(_)) || (self.letter && matches!(token, Token::Op(')' | '*' | '+' | '=' | '?' | '{' | '|')));
        Some(token)
    }

    fn next_is(&self, op: char) -> bool {
        matches!(self.peek(), Some((Token::Op(c), _)) if c == op)
    }

    /// `a\|b`
    fn branches(&mut self) -> Res<String> {
        let mut out = self.pieces()?;
        while self.next_is('|') {
            self.take();
            out.push('|');
            out += &self.pieces()?;
        }
        Ok(out)
    }

    fn pieces(&mut self) -> Res<String> {
        let mut out = String::new();
        while let Some((token, _)) = self.peek() {
            match token {
                Token::Op('|') => break,
                Token::Op(')') if self.depth > 0 => break,
                Token::Op(')') => return say("There is \\) without \\("),
                _ => {}
            }
            self.take();
            let atom = self.atom(token)?;
            out += &self.times(atom)?;
        }
        Ok(out)
    }

    /// How often the atom may come.
    fn times(&mut self, atom: String) -> Res<String> {
        let Some((Token::Op(op), _)) = self.peek() else { return Ok(atom) };
        let times = match op {
            '*' => "*".to_owned(),
            '+' => "+".to_owned(),
            '=' | '?' => "?".to_owned(),
            '{' => {
                self.take();
                let times = self.range()?;
                return self.once_only(format!("(?:{atom}){times}"));
            }
            '@' => {
                self.take();
                let around = self.around(&atom)?;
                return self.once_only(around);
            }
            _ => return Ok(atom),
        };
        self.take();
        self.once_only(format!("(?:{atom}){times}"))
    }

    fn once_only(&self, piece: String) -> Res<String> {
        match self.peek() {
            Some((Token::Op(op @ ('*' | '+' | '=' | '?' | '{')), _)) if !piece.is_empty() => say(format!("There is {op} after another count")),
            _ => Ok(piece),
        }
    }

    /// `\{n,m}`, after the bracket.
    fn range(&mut self) -> Res<String> {
        let rest: String = self.chars.iter().skip(self.at).take_while(|c| **c != '}').collect();
        self.at += rest.chars().count() + 1;
        let inner = rest.strip_suffix('\\').unwrap_or(&rest);
        let (inner, lazy) = inner.strip_prefix('-').map_or((inner, ""), |inner| (inner, "?"));
        let (least, most) = inner.split_once(',').unwrap_or((inner, inner));
        let number = |n: &str| n.is_empty() || n.parse::<u32>().is_ok();
        if self.at > self.chars.len() || !number(least) || !number(most) {
            return unknown(format!("\\{{{rest}"));
        }
        let (least, most) = match (least.parse::<u32>(), most.parse::<u32>()) {
            (Ok(a), Ok(b)) if a > b => (b.to_string(), a.to_string()),
            _ => (if least.is_empty() { "0" } else { least }.to_owned(), most.to_owned()),
        };
        Ok(format!("{{{least},{most}}}{lazy}"))
    }

    /// `\@=` and the like, after the `@`.
    fn around(&mut self, atom: &str) -> Res<String> {
        self.fancy = true;
        // How far to look back is only there to be faster.
        while self.char_at(self.at).is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let rest: String = self.chars.iter().skip(self.at).take(2).collect();
        let (len, start) = match rest.as_bytes() {
            [b'<', b'='] => (2, "(?<="),
            [b'<', b'!'] => (2, "(?<!"),
            [b'=', ..] => (1, "(?="),
            [b'!', ..] => (1, "(?!"),
            [b'>', ..] => (1, "(?>"),
            _ => return unknown(format!("\\@{rest}")),
        };
        self.at += len;
        Ok(format!("{start}{atom})"))
    }

    fn atom(&mut self, token: Token) -> Res<String> {
        let op = match token {
            Token::Char(c) => return Ok(literal(c)),
            Token::Op(op) => op,
        };
        Ok(match op {
            '^' => "^".into(),
            '$' => "$".into(),
            '.' => ".".into(),
            '<' => "\\<".into(),
            '>' => "\\>".into(),
            '[' => self.collection(false)?,
            '(' => {
                self.count += 1;
                self.groups.push(self.count);
                format!("({})", self.group()?)
            }
            '%' => self.percent()?,
            'n' => self.line_break().into(),
            'z' => self.edge_of_match()?,
            '_' => self.with_line_break()?,
            'v' => self.becomes(Magic::All),
            'm' => self.becomes(Magic::Some),
            'M' => self.becomes(Magic::Little),
            'V' => self.becomes(Magic::Nothing),
            'c' | 'C' => {
                self.before = self.before.filter(|_| self.at > 2);
                String::new()
            }
            '1'..='9' => {
                let group = self.groups.get(op as usize - '1' as usize).copied();
                let Some(group) = group else { return say(format!("There is no group {op} yet")) };
                self.fancy = true;
                format!("(?:\\{group})")
            }
            '*' | '+' | '=' | '?' | '{' | '@' => return say(format!("There is nothing in front of {op}")),
            op => match class(op) {
                Some((items, negated)) => self.class(items, negated, false),
                None => return unknown(format!("\\{op}")),
            },
        })
    }

    fn becomes(&mut self, magic: Magic) -> String {
        self.magic = magic;
        // What is first stays first.
        self.before = self.before.filter(|_| self.at > 2);
        String::new()
    }

    fn line_break(&mut self) -> &'static str {
        self.over_lines = true;
        "\\n"
    }

    /// Up to the closing bracket, which goes too.
    fn group(&mut self) -> Res<String> {
        self.depth += 1;
        let inner = self.branches()?;
        self.depth -= 1;
        if self.take() != Some(Token::Op(')')) {
            return say("There is \\( without \\)");
        }
        Ok(inner)
    }

    /// `\zs` and `\ze`
    fn edge_of_match(&mut self) -> Res<String> {
        self.count += 1;
        let (edges, mark) = match self.char_at(self.at) {
            Some('s') => (&mut self.starts, START),
            Some('e') => (&mut self.ends, END),
            _ => return unknown("\\z"),
        };
        edges.push(self.count);
        self.at += 1;
        Ok(mark.to_string())
    }

    /// `\_s`, `\_.` and `\_[a]`
    fn with_line_break(&mut self) -> Res<String> {
        let op = self.char_at(self.at);
        self.at += 1;
        match op {
            Some('.') => {
                self.over_lines = true;
                Ok("(?s:.)".into())
            }
            Some('[') => self.collection(true),
            op => match op.and_then(class) {
                Some((items, negated)) => Ok(self.class(items, negated, true)),
                None => unknown("\\_"),
            },
        }
    }

    /// The characters of a class. Whatever is negated has no line break in it either, unless it is asked for.
    fn class(&mut self, items: &str, negated: bool, line_break: bool) -> String {
        self.over_lines |= line_break;
        let (not, also) = (if negated { "^" } else { "" }, if negated != line_break { "\\n" } else { "" });
        // The classes tell large from small letters in any case.
        let (open, close) = if self.ignore { ("(?-i:", ")") } else { ("", "") };
        format!("{open}[{not}{items}{also}]{close}")
    }

    /// `\%(`: a group that is not counted.
    fn percent(&mut self) -> Res<String> {
        if self.char_at(self.at) != Some('(') {
            return unknown("\\%");
        }
        self.at += 1;
        self.before = Some(Token::Op('('));
        Ok(format!("(?:{})", self.group()?))
    }

    /// `[...]`, after the bracket. Without its end the bracket means itself.
    fn collection(&mut self, line_break: bool) -> Res<String> {
        let start = self.at;
        let negated = self.char_at(self.at) == Some('^');
        self.at += usize::from(negated);
        let (mut items, mut first, mut breaks) = (String::new(), true, line_break);
        loop {
            let Some(c) = self.char_at(self.at) else {
                self.at = start;
                return Ok("\\[".into());
            };
            if c == ']' && !first {
                break;
            }
            first = false;
            if let Some(class) = self.named_class()? {
                items += class;
                continue;
            }
            let from = self.one_of();
            let Some(from) = from else {
                breaks |= !negated;
                self.over_lines |= !negated;
                continue;
            };
            let ranges = self.char_at(self.at) == Some('-') && self.char_at(self.at + 1).is_some_and(|c| c != ']');
            items += &literal(from);
            if ranges {
                self.at += 1;
                let to = self.one_of().unwrap_or('\n');
                if to < from {
                    return say("Reverse range in character class");
                }
                items.push('-');
                items += &literal(to);
            }
        }
        self.at += 1;
        self.over_lines |= breaks;
        let (not, also) = (if negated { "^" } else { "" }, if negated != breaks { "\\n" } else { "" });
        Ok(if items.is_empty() && also.is_empty() { "(?s:.)".into() } else { format!("[{not}{items}{also}]") })
    }

    /// One character of a collection. `None` for the line break.
    fn one_of(&mut self) -> Option<char> {
        let c = self.char_at(self.at).unwrap_or_default();
        self.at += 1;
        let meant = match self.char_at(self.at).filter(|_| c == '\\') {
            Some(next @ (']' | '^' | '-' | '\\')) => Some(next),
            Some('n') => None,
            Some('t') => Some('\t'),
            Some('r') => Some('\r'),
            Some('e') => Some('\x1b'),
            Some('b') => Some('\x08'),
            _ => return Some(c),
        };
        self.at += 1;
        meant
    }

    /// `[:alpha:]` in a collection.
    fn named_class(&mut self) -> Res<Option<&'static str>> {
        let rest: String = self.chars.iter().skip(self.at).take(14).collect();
        let Some((name, _)) = rest.strip_prefix("[:").and_then(|rest| rest.split_once(":]")) else { return Ok(None) };
        let items = match name {
            "alpha" => "A-Za-z",
            "digit" => "0-9",
            "alnum" => "0-9A-Za-z",
            "lower" => "\\p{Lowercase}",
            "upper" => "\\p{Uppercase}",
            "punct" => "!-/:-@\\[-`\\{-~",
            "space" => " \\t-\\r",
            "blank" => " \\t",
            "xdigit" => "0-9A-Fa-f",
            _ => return unknown(format!("[:{name}:]")),
        };
        self.at += name.len() + 4;
        Ok(Some(items))
    }
}

fn unknown<T>(what: impl std::fmt::Display) -> Res<T> {
    say(format!("This is not known in a pattern: {what}"))
}

/// The characters of `\s` and the like, and whether all others are meant.
fn class(op: char) -> Option<(&'static str, bool)> {
    let items = match op.to_ascii_lowercase() {
        's' => " \\t",
        'd' => "0-9",
        'w' => "0-9A-Za-z_",
        'a' => "A-Za-z",
        'l' => "a-z",
        'u' => "A-Z",
        'h' => "A-Za-z_",
        'o' => "0-7",
        'x' => "0-9A-Fa-f",
        _ => return None,
    };
    Some((items, op.is_ascii_uppercase()))
}

/// A character that means itself.
fn literal(c: char) -> String {
    match c {
        c if "\\.+*?()|[]{}^$#&-~".contains(c) => format!("\\{c}"),
        c => c.into(),
    }
}
