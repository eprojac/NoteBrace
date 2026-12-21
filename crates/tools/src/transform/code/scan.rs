//! Cuts source code of the languages with braces into pieces: words, numbers, texts, comments and signs.
//! Our own layout works on them, and so does the comparison of what a program made of the code.

use super::{Code, Trouble};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    /// A name or a keyword, and what Rust writes as `'a`.
    Word,
    Number,
    /// A string or a character with its quotes. It can go over many lines.
    Text,
    Comment,
    /// A bracket, an operator or anything else.
    Sign,
    /// A whole line that begins with `#`, with the lines it goes on in.
    Directive,
}

/// A piece of the text: the bytes `start..end`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Piece {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

const OPEN_TEXT: &str = "this text never ends";
const OPEN_COMMENT: &str = "this comment never ends";

/// Operators of more than one character, the longest first.
const COMMON: &[&str] = &["==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "->", "++", "--"];
const C: &[&str] = &["<<=", ">>=", "...", "<<", ">>", "##"];
const CPP: &[&str] = &["<<=", ">>=", "...", "->*", "<=>", "::", ".*", "<<", ">>", "##"];
const CSHARP: &[&str] = &[">>>=", "<<=", ">>=", "??=", "=>", "??", "?.", "..", "::", "<<", ">>"];
const JAVA: &[&str] = &[">>>=", ">>>", "<<=", ">>=", "...", "::", "<<", ">>"];
const RUST: &[&str] = &["<<=", ">>=", "...", "..=", "=>", "..", "::", "<<", ">>"];
const QSHARP: &[&str] =
    &["&&&=", "|||=", "^^^=", "<<<=", ">>>=", "&&&", "|||", "^^^", "~~~", "<<<", ">>>", "...", "w/=", "and=", "or=", "=>", "<-", "..", "::", "w/"];

fn long_signs(code: Code) -> &'static [&'static str] {
    match code {
        Code::Cpp => CPP,
        Code::CSharp => CSHARP,
        Code::Java => JAVA,
        Code::Rust => RUST,
        Code::QSharp => QSHARP,
        _ => C,
    }
}

/// The pieces of `text` in their order. Between them is only white space.
pub(super) fn pieces(text: &str, code: Code) -> Result<Vec<Piece>, Trouble> {
    let mut scan = Scan { text, bytes: text.as_bytes(), code, at: 0, line_begins: true };
    let mut out = Vec::with_capacity(text.len() / 5);
    while let Some(piece) = scan.next()? {
        out.push(piece);
    }
    Ok(out)
}

struct Scan<'t> {
    text: &'t str,
    bytes: &'t [u8],
    code: Code,
    at: usize,
    /// Only white space came in this line.
    line_begins: bool,
}

type End = Result<usize, Trouble>;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Scan<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(at).copied().unwrap_or(0)
    }

    fn rest(&self, at: usize) -> &str {
        self.text.get(at..).unwrap_or_default()
    }

    fn is_c(&self) -> bool {
        matches!(self.code, Code::C | Code::Cpp)
    }

    fn next(&mut self) -> Result<Option<Piece>, Trouble> {
        while matches!(self.byte(self.at), b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c) {
            self.line_begins |= self.byte(self.at) == b'\n';
            self.at += 1;
        }
        let start = self.at;
        if start >= self.bytes.len() {
            return Ok(None);
        }
        let (kind, end) = self.piece(start)?;
        self.line_begins = false;
        // At least one character, so that this ends.
        self.at = if end > start { end } else { start + self.rest(start).chars().next().map_or(1, char::len_utf8) };
        Ok(Some(Piece { kind, start, end: self.at }))
    }

    fn piece(&self, at: usize) -> Result<(Kind, usize), Trouble> {
        let (byte, next) = (self.byte(at), self.byte(at + 1));
        if byte == b'#' && self.line_begins && self.has_directive(at) {
            return Ok((Kind::Directive, self.directive(at)));
        }
        Ok(match byte {
            b'/' if next == b'/' => (Kind::Comment, self.line_comment(at)),
            b'/' if next == b'*' && self.code != Code::QSharp => (Kind::Comment, self.block_comment(at)?),
            b'\\' if self.is_c() => (Kind::Sign, self.splice(at)),
            b'0'..=b'9' => (Kind::Number, self.number(at)),
            b'.' if next.is_ascii_digit() && self.code != Code::Rust => (Kind::Number, self.number(at)),
            _ => match self.text_at(at)? {
                Some(end) => (Kind::Text, end),
                None => self.word_or_sign(at),
            },
        })
    }

    fn word_or_sign(&self, at: usize) -> (Kind, usize) {
        let rest = self.rest(at);
        let words =
            |from: usize| at + from + rest.get(from..).unwrap_or_default().find(|c| !is_word(c) && !self.is_dollar(c)).unwrap_or(rest.len() - from);
        let first = rest.chars().next().unwrap_or(' ');
        if self.code == Code::QSharp && ["w/", "and=", "or="].iter().any(|s| rest.starts_with(s)) {
            return (Kind::Sign, at + self.sign(at));
        }
        if is_word(first) || self.is_dollar(first) {
            // `r#type` in Rust.
            let raw = self.code == Code::Rust && rest.starts_with("r#") && rest.chars().nth(2).is_some_and(is_word);
            return (Kind::Word, words(if raw { 2 } else { 0 }));
        }
        let quoted = first == '\'' && matches!(self.code, Code::Rust | Code::QSharp) || first == '@' && self.code == Code::CSharp;
        if quoted && rest.chars().nth(1).is_some_and(is_word) {
            return (Kind::Word, words(1));
        }
        (Kind::Sign, at + self.sign(at))
    }

    fn is_dollar(&self, c: char) -> bool {
        c == '$' && matches!(self.code, Code::Java | Code::C | Code::Cpp)
    }

    /// The length of the sign at `at`.
    fn sign(&self, at: usize) -> usize {
        let rest = self.rest(at);
        let long = long_signs(self.code).iter().chain(COMMON).find(|s| rest.starts_with(**s));
        long.map_or_else(|| rest.chars().next().map_or(1, char::len_utf8), |s| s.len())
    }

    /// `\` at the end of a line joins it with the next one. With blanks behind it the meaning is another,
    /// so they belong to it.
    fn splice(&self, at: usize) -> usize {
        let blanks = self.bytes.get(at + 1..).unwrap_or_default().iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
        if self.byte(at + 1 + blanks) == b'\n' { at + 1 + blanks } else { at + 1 }
    }

    fn line_end(&self, at: usize) -> usize {
        memchr::memchr(b'\n', self.bytes.get(at..).unwrap_or_default()).map_or(self.bytes.len(), |i| at + i)
    }

    /// The end of the line at `at`, or of the last of the lines that `\` joins to it.
    fn joined_end(&self, at: usize) -> usize {
        let mut end = self.line_end(at);
        while end < self.bytes.len() && self.text.get(at..end).unwrap_or_default().trim_end_matches(['\r', ' ', '\t']).ends_with('\\') {
            end = self.line_end(end + 1);
        }
        end
    }

    fn line_comment(&self, at: usize) -> usize {
        self.without_blanks(at, if self.is_c() { self.joined_end(at) } else { self.line_end(at) })
    }

    /// `end`, or where the blanks before it begin. A `\` keeps them, see [`Self::splice`].
    fn without_blanks(&self, at: usize, end: usize) -> usize {
        let body = self.text.get(at..end).unwrap_or_default().trim_end_matches([' ', '\t', '\r']);
        if body.ends_with('\\') { end } else { at + body.len() }
    }

    fn block_comment(&self, at: usize) -> End {
        let nested = self.code == Code::Rust;
        let (mut i, mut depth) = (at + 2, 1usize);
        while let Some(found) = memchr::memchr2(b'*', b'/', self.bytes.get(i..).unwrap_or_default()) {
            i += found;
            match (self.byte(i), self.byte(i + 1)) {
                (b'*', b'/') => {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        return Ok(i);
                    }
                }
                (b'/', b'*') if nested => {
                    depth += 1;
                    i += 2;
                }
                _ => i += 1,
            }
        }
        Err(Trouble::at(at, OPEN_COMMENT))
    }

    fn has_directive(&self, at: usize) -> bool {
        match self.code {
            Code::C | Code::Cpp | Code::CSharp => true,
            // `#!/usr/bin/env` and not `#![allow]`.
            _ => at == 0 && self.rest(at).starts_with("#!") && !self.rest(at + 2).trim_start().starts_with('['),
        }
    }

    fn directive(&self, at: usize) -> usize {
        self.without_blanks(at, if self.is_c() { self.c_directive(at) } else { self.line_end(at) })
    }

    /// A directive with the comments it opens, and what `#if 0` leaves out with it.
    fn c_directive(&self, at: usize) -> usize {
        let end = self.directive_line(at);
        if condition(self.text.get(at..end).unwrap_or_default()) != Some(Condition::If(true)) {
            return end;
        }
        let (mut last, mut next, mut depth) = (end, end + 1, 0usize);
        while next < self.bytes.len() {
            let stop = self.line_end(next);
            match condition(self.text.get(next..stop).unwrap_or_default().trim_start()) {
                Some(Condition::If(_)) => depth += 1,
                Some(Condition::End) if depth > 0 => depth -= 1,
                Some(Condition::Else | Condition::End) if depth == 0 => return last,
                _ => {}
            }
            (last, next) = (stop, stop + 1);
        }
        end
    }

    fn directive_line(&self, at: usize) -> usize {
        let mut i = at;
        let mut end = self.joined_end(at);
        while i < end {
            match (self.byte(i), self.byte(i + 1)) {
                (b'/', b'/') => return end,
                (b'/', b'*') => match self.block_comment(i) {
                    Ok(stop) => {
                        i = stop;
                        end = end.max(self.joined_end(stop));
                    }
                    Err(_) => return end,
                },
                (b'R', b'"') if self.code == Code::Cpp => {
                    i = self.cpp_raw(i, i + 2).unwrap_or(i + 1);
                    end = end.max(self.joined_end(i));
                }
                (quote @ (b'"' | b'\''), _) => i = self.short_text(i, quote).unwrap_or(i + 1).min(end),
                _ => i += 1,
            }
        }
        end
    }

    fn number(&self, at: usize) -> usize {
        let letters = matches!(self.code, Code::C | Code::Cpp | Code::Java);
        let hex = matches!(self.byte(at + 1), b'x' | b'X');
        let (mut i, mut dot) = (at, false);
        loop {
            let next = self.byte(i + 1);
            match self.byte(i) {
                b'e' | b'E' if !hex && matches!(next, b'+' | b'-') && self.byte(i + 2).is_ascii_digit() => i += 2,
                b'p' | b'P' if hex && matches!(next, b'+' | b'-') => i += 2,
                b if b.is_ascii_alphanumeric() || b == b'_' => i += 1,
                b'\'' if self.is_c() && next.is_ascii_alphanumeric() => i += 2,
                b'.' if !dot && next != b'.' && (next.is_ascii_digit() || letters || !(next.is_ascii_alphabetic() || next == b'_')) => {
                    dot = true;
                    i += 1;
                }
                _ => return i,
            }
        }
    }

    /// The end of the text that begins at `at`, when one does.
    fn text_at(&self, at: usize) -> Result<Option<usize>, Trouble> {
        let rest = self.rest(at);
        let prefix = rest.find(|c: char| !c.is_ascii_alphanumeric()).filter(|n| *n <= 3).unwrap_or(0);
        let (before, quote) = (rest.get(..prefix).unwrap_or_default(), self.byte(at + prefix));
        match self.code {
            Code::CSharp => self.csharp_text(at),
            Code::Rust => self.rust_text(at, before, quote),
            Code::QSharp => match rest.as_bytes() {
                [b'"', ..] => self.long_text(at + 1).map(Some),
                [b'$', b'"', ..] => self.filled_text(at, at + 2, b'\\').map(Some),
                _ => Ok(None),
            },
            Code::Java if rest.starts_with("\"\"\"") => self.until(at, at + 3, "\"\"\"", true).map(Some),
            Code::Java => Ok(if matches!(quote, b'"' | b'\'') && prefix == 0 { Some(self.short_text(at, quote)?) } else { None }),
            _ if quote == b'"' && matches!(before, "R" | "LR" | "uR" | "UR" | "u8R") => self.cpp_raw(at, at + prefix + 1).map(Some),
            _ if matches!(quote, b'"' | b'\'') && matches!(before, "" | "L" | "u" | "U" | "u8") => self.short_text(at + prefix, quote).map(Some),
            _ => Ok(None),
        }
    }

    /// A text in one line. `\` takes the next character with it, a line break too.
    fn short_text(&self, at: usize, quote: u8) -> End {
        let mut i = at + 1;
        loop {
            match self.byte(i) {
                b'\\' => i += 2,
                b if b == quote && i < self.bytes.len() => return Ok(i + 1),
                b'\n' => return Err(Trouble::at(at, OPEN_TEXT)),
                _ if i >= self.bytes.len() => return Err(Trouble::at(at, OPEN_TEXT)),
                _ => i += 1,
            }
        }
    }

    /// A text that can go over several lines, from behind its first quote.
    fn long_text(&self, from: usize) -> End {
        self.until(from - 1, from, "\"", true)
    }

    /// The end of the `mark` after `from`. With `escapes` a `\` takes the next character with it.
    fn until(&self, at: usize, from: usize, mark: &str, escapes: bool) -> End {
        let mut i = from;
        while i < self.bytes.len() {
            if escapes && self.byte(i) == b'\\' {
                i += 2;
            } else if self.bytes.get(i..).is_some_and(|b| b.starts_with(mark.as_bytes())) {
                return Ok(i + mark.len());
            } else {
                i += 1;
            }
        }
        Err(Trouble::at(at, OPEN_TEXT))
    }

    /// `R"mark(...)mark"`
    fn cpp_raw(&self, at: usize, from: usize) -> End {
        let rest = self.rest(from);
        let Some(open) = rest.find('(').filter(|i| *i <= 16) else { return Err(Trouble::at(at, OPEN_TEXT)) };
        self.until(at, from + open, &format!("){}\"", rest.get(..open).unwrap_or_default()), false)
    }

    fn rust_text(&self, at: usize, before: &str, quote: u8) -> Result<Option<usize>, Trouble> {
        let from = at + before.len();
        match (before, quote) {
            ("" | "b" | "c", b'"') => self.long_text(from + 1).map(Some),
            ("r" | "br" | "cr", b'"' | b'#') => {
                let marks = self.bytes.get(from..).unwrap_or_default().iter().take_while(|b| **b == b'#').count();
                if self.byte(from + marks) != b'"' {
                    return Ok(None);
                }
                self.until(at, from + marks + 1, &format!("\"{}", "#".repeat(marks)), false).map(Some)
            }
            ("" | "b", b'\'') => {
                let mut chars = self.rest(from + 1).chars();
                match (chars.next(), chars.next()) {
                    (Some('\\'), _) => self.short_text(from, b'\'').map(Some),
                    (Some(c), Some('\'')) => Ok(Some(from + 2 + c.len_utf8())),
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// `"a"`, `@"a"`, `$"{a}"`, `$@"a"` and `"""a"""` with any number of `$` and quotes.
    fn csharp_text(&self, at: usize) -> Result<Option<usize>, Trouble> {
        if self.byte(at) == b'\'' {
            return self.short_text(at, b'\'').map(Some);
        }
        let signs = self.bytes.get(at..).unwrap_or_default().iter().take_while(|b| matches!(b, b'$' | b'@')).count();
        let count = |sign: u8| self.bytes.get(at..at + signs).unwrap_or_default().iter().filter(|b| **b == sign).count();
        let (filled, verbatim, from) = (count(b'$'), count(b'@') > 0, at + signs);
        let quotes = self.bytes.get(from..).unwrap_or_default().iter().take_while(|b| **b == b'"').count();
        match quotes {
            0 => Ok(None),
            // `@"""a"" b"` begins with two quotes that stand for one.
            3.. if !verbatim => self.until(at, from + quotes, &"\"".repeat(quotes), false).map(Some),
            _ if filled > 0 => self.filled_text(at, from + 1, if verbatim { b'"' } else { b'\\' }).map(Some),
            _ if verbatim => self.filled_end(at, from + 1, b'"', false).map(Some),
            _ => self.short_text(from, b'"').map(Some),
        }
    }

    /// A text with code in `{}`.
    fn filled_text(&self, at: usize, from: usize, escape: u8) -> End {
        self.filled_end(at, from, escape, true)
    }

    /// The end of a text in which `escape` takes a quote with it, from behind its first quote.
    fn filled_end(&self, at: usize, from: usize, escape: u8, filled: bool) -> End {
        let mut i = from;
        while i < self.bytes.len() {
            let next = self.byte(i + 1);
            match self.byte(i) {
                b'"' if escape == b'"' && next == b'"' => i += 2,
                b'"' => return Ok(i + 1),
                b'\\' if escape == b'\\' => i += 2,
                b'{' if filled && next == b'{' => i += 2,
                b'{' if filled => i = self.hole(at, i + 1)?,
                _ => i += 1,
            }
        }
        Err(Trouble::at(at, OPEN_TEXT))
    }

    /// Behind the bracket that closes the code from `from` on.
    fn hole(&self, at: usize, from: usize) -> End {
        let (mut i, mut depth) = (from, 1usize);
        while i < self.bytes.len() {
            match self.byte(i) {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b'"' | b'$' | b'@' | b'\'' => {
                    i = self.text_at(i)?.unwrap_or(i + 1);
                    continue;
                }
                _ => {}
            }
            i += 1;
            if depth == 0 {
                return Ok(i);
            }
        }
        Err(Trouble::at(at, OPEN_TEXT))
    }
}

/// What a directive does with the lines after it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Condition {
    /// Whether nothing after it counts, as in `#if 0`.
    If(bool),
    Else,
    End,
}

pub(super) fn condition(directive: &str) -> Option<Condition> {
    let words = directive.strip_prefix('#')?.trim_start();
    let end = words.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(words.len());
    let (word, rest) = words.split_at_checked(end)?;
    match word {
        "if" => Some(Condition::If(rest.trim() == "0")),
        "ifdef" | "ifndef" => Some(Condition::If(false)),
        "else" | "elif" | "elifdef" | "elifndef" => Some(Condition::Else),
        "endif" => Some(Condition::End),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(code: Code, text: &str) -> Vec<(Kind, &str)> {
        let mut last = 0;
        pieces(text, code)
            .unwrap()
            .into_iter()
            .map(|p| {
                assert!(text[last..p.start].trim().is_empty(), "{text}");
                last = p.end;
                (p.kind, &text[p.start..p.end])
            })
            .collect()
    }

    /// The texts and comments in `text`.
    fn quoted(code: Code, text: &str) -> Vec<&str> {
        cut(code, text).into_iter().filter(|(k, _)| matches!(k, Kind::Text | Kind::Comment)).map(|(_, t)| t).collect()
    }

    fn all(code: Code, text: &str) -> Vec<&str> {
        cut(code, text).into_iter().map(|(_, t)| t).collect()
    }

    #[test]
    fn texts_of_every_language_are_one_piece() {
        assert_eq!(
            quoted(Code::Rust, r####"a("x \" y", r#"a "b" c"#, b'\'', 'x', '"', 'a: 'static, br"\", c"z")"####),
            [r#""x \" y""#, r##"r#"a "b" c"#"##, r"b'\''", "'x'", "'\"'", r#"br"\""#, r#"c"z""#]
        );
        assert_eq!(quoted(Code::Rust, "/* a /* b */ c */ x // d"), ["/* a /* b */ c */", "// d"]);
        assert_eq!(
            quoted(Code::Cpp, "f(R\"x(a)\" b)x\", u8\"é\", L'\\'', 1'000'000, \"a\\\nb\");"),
            ["R\"x(a)\" b)x\"", "u8\"é\"", "L'\\''", "\"a\\\nb\""]
        );
        assert_eq!(quoted(Code::C, "// a \\\n still\nb /* ' */"), ["// a \\\n still", "/* ' */"]);
        // Blanks at the end of a comment are not part of it, unless they stand behind a `\`.
        assert_eq!(quoted(Code::Java, "// a  \n// b \\  \nc"), ["// a", "// b \\  "]);
        assert_eq!(quoted(Code::C, "a; // b \\  "), ["// b \\  "]);
        assert_eq!(
            quoted(Code::Java, "a(\"\"\"\n  \"x\" \\\"\"\" y\n  \"\"\", '\"', \"\\\"\")"),
            ["\"\"\"\n  \"x\" \\\"\"\" y\n  \"\"\"", "'\"'", "\"\\\"\""]
        );
        assert_eq!(
            quoted(Code::CSharp, r#"a(@"c:\", @"a""b", $"{x["k"]:N2}{{", $@"{a}\", '"')"#),
            [r#"@"c:\""#, r#"@"a""b""#, r#"$"{x["k"]:N2}{{""#, r#"$@"{a}\""#, "'\"'"]
        );
        assert_eq!(quoted(Code::CSharp, r#"@"""a"" b", @"""c""  ,d", $@"""{e}"" f""#), [r#"@"""a"" b""#, r#"@"""c""  ,d""#, r#"$@"""{e}"" f""#]);
        assert_eq!(quoted(Code::CSharp, "x = $$\"\"\"\n {{a}} \"\" b\n \"\"\";"), ["$$\"\"\"\n {{a}} \"\" b\n \"\"\""]);
        assert_eq!(quoted(Code::CSharp, "$\"{new { a }} b\" + c"), ["$\"{new { a }} b\""]);
        assert_eq!(quoted(Code::QSharp, "Message($\"{a + \"b\"}\"); // 'T"), ["$\"{a + \"b\"}\"", "// 'T"]);
    }

    #[test]
    fn numbers_and_long_signs_stay_whole() {
        assert_eq!(
            all(Code::Rust, "0..=9 1.0 1.max(2) 0x1F_u8 1e-5 x.0.1"),
            ["0", "..=", "9", "1.0", "1", ".", "max", "(", "2", ")", "0x1F_u8", "1e-5", "x", ".", "0.1"]
        );
        assert_eq!(all(Code::C, "1.f+.5e+3-0x1p-3 0xE+1"), ["1.f", "+", ".5e+3", "-", "0x1p-3", "0xE", "+", "1"]);
        assert_eq!(all(Code::QSharp, "a w/ 0 <- b and c ^^^ 'T"), ["a", "w/", "0", "<-", "b", "and", "c", "^^^", "'T"]);
        assert_eq!(all(Code::CSharp, "a?.b ?? @class"), ["a", "?.", "b", "??", "@class"]);
        assert_eq!(all(Code::Rust, "r#type.br#a"), ["r#type", ".", "br", "#", "a"]);
        // A `\` joins two lines, but not with blanks behind it, so these belong to it.
        assert_eq!(all(Code::C, "a \\\nb \\  \nc \\ d"), ["a", "\\", "b", "\\  ", "c", "\\", "d"]);
    }

    #[test]
    fn directives_take_their_lines_with_them() {
        let kinds = |text| cut(Code::C, text).into_iter().filter(|(k, _)| *k == Kind::Directive).map(|(_, t)| t).collect::<Vec<_>>();
        assert_eq!(kinds("#define A \\\n  b(\n  # include <x>\nc # d"), ["#define A \\\n  b(", "# include <x>"]);
        assert_eq!(kinds("#define A /* one\ntwo */ 1\nx"), ["#define A /* one\ntwo */ 1"]);
        assert_eq!(kinds("#define A \"/*\"\nx"), ["#define A \"/*\""]);
        assert_eq!(all(Code::Cpp, "#define A R\"(a \"b\n)\" c\nx"), ["#define A R\"(a \"b\n)\" c", "x"]);
        assert_eq!(kinds("#if 0\ndon't\n#if X\n#endif\n#else\na\n#endif"), ["#if 0\ndon't\n#if X\n#endif", "#else", "#endif"]);
        assert_eq!(kinds("#if 0\n#ifdef A\n#elif B\n#endif\na\n#endif\nb"), ["#if 0\n#ifdef A\n#elif B\n#endif\na", "#endif"]);
        // The end is missing: of what is left out, of a comment.
        assert_eq!(kinds("#if 0\na"), ["#if 0"]);
        assert_eq!(kinds("#define A // /* b\nc"), ["#define A // /* b"]);
        assert_eq!(kinds("#define A /* b\nc"), ["#define A /* b"]);
        assert!(cut(Code::Rust, "#!/bin/x\n#![a]").iter().filter(|(k, _)| *k == Kind::Directive).count() == 1);
    }

    #[test]
    fn what_never_ends_is_told_with_its_place() {
        for (code, text, at) in [
            (Code::C, "a = \"b\nc", 4),
            (Code::C, "a = 'b", 4),
            (Code::Cpp, "R\"a(b)\"", 0),
            (Code::Rust, "a /* /* */", 2),
            (Code::Java, "\"\"\" \"\"", 0),
            (Code::CSharp, "x $\"{a", 2),
            (Code::CSharp, "x $\"a{b}c", 2),
            (Code::CSharp, "@\"a\"\"", 0),
        ] {
            assert_eq!(pieces(text, code).unwrap_err().at, Some(at), "{text}");
        }
    }
}
