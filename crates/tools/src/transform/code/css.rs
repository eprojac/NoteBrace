//! CSS, SCSS and Less, laid out by malva.

use std::borrow::Cow;
use std::ops::Range;

use malva::config::{AttrValueQuotes, BlockSelectorLineBreak, FormatOptions, HexCase, LanguageOptions, LayoutOptions, Quotes};

use super::{CHANGED, Code, Style, Trouble, Votes, lines_without_margin, same_comments, sentence, too_deep};

pub(super) fn checked(text: &str, code: Code, style: &Style) -> Result<String, Trouble> {
    too_deep(text, usize::MAX)?;
    let new = format(text, code, style)?;
    same(text, &new, code)?;
    Ok(new)
}

pub(super) fn format(text: &str, code: Code, style: &Style) -> Result<String, Trouble> {
    let sheet = read(text, code)?;
    let syntax = match code {
        Code::Scss => malva::Syntax::Scss,
        Code::Less => malva::Syntax::Less,
        _ => malva::Syntax::Css,
    };
    let options = FormatOptions {
        layout: LayoutOptions { print_width: style.line, use_tabs: style.tabs, indent_width: style.width, ..LayoutOptions::default() },
        language: habits(text, &sheet.pieces, style.line),
    };
    let new = malva::format_text(text, syntax, &options).map_err(|error| match error {
        malva::Error::Parser(error, ..) => Trouble::at(
            error.span.start,
            sentence(&error.kind.to_string()).replace("expect token ", "expected ").replace("expect one of", "expected one of"),
        ),
    })?;
    Ok(mend(&sheet.pieces, new, code))
}

/// Takes back what malva does though it can mean something, or though nobody asked for it: it writes the
/// name of every tag with small letters, which `linearGradient` is not, and `$a -$b`, which are two
/// numbers, as the one number `$a - $b`. From a `calc` it takes the brackets that are only for the reader.
fn mend(old: &[Piece], new: String, code: Code) -> String {
    let Ok(Sheet { pieces, .. }) = read(&new, code) else { return new };
    let mut edits: Vec<(Range<usize>, &str)> = Vec::new();
    let mut made = telling(&pieces, code).peekable();
    let mut end = 0;
    for before in telling(old, code) {
        let Some(after) = made.peek() else { break };
        if matches!(before.raw, "(" | ")") && before.raw != after.raw {
            let at = if before.raw == "(" { after.at } else { end };
            edits.push((at..at, before.raw));
            continue;
        }
        let place = after.at..after.at + before.raw.len();
        let raw = new.get(place.clone()).unwrap_or_default();
        end = after.at + after.raw.len();
        if matches!(raw, "+" | "-") && before.gap && !after.gap {
            let space = new.get(end..).map_or(0, |rest| rest.len() - rest.trim_start_matches(' ').len());
            edits.push((place.start..end + space, before.raw));
        } else if raw != before.raw && raw.eq_ignore_ascii_case(before.raw) {
            edits.push((place, before.raw));
        }
        made.next();
    }
    let mut out = String::with_capacity(new.len());
    let mut from = 0;
    for (place, word) in edits {
        out.push_str(new.get(from..place.start).unwrap_or_default());
        out.push_str(word);
        from = place.end;
    }
    out.push_str(new.get(from..).unwrap_or_default());
    out
}

/// What can be done one way or the other is done as the file does it in most places.
fn habits(text: &str, sheet: &[Piece], line: usize) -> LanguageOptions {
    let (mut single, mut own_line, mut short, mut shorter) = (Votes::default(), Votes::default(), Votes::default(), Votes::default());
    for piece in sheet.iter().filter(|p| p.kind == Kind::Text) {
        single.add(piece.raw.starts_with('\''));
    }
    for selector in sheet.chunk_by(|a, b| b.part == Part::Selector && a.raw != "{") {
        own_lines(text, selector, line, &mut own_line);
    }
    let mut open = None;
    for (i, piece) in sheet.iter().enumerate() {
        match piece.raw {
            "{" => open = Some(i),
            "}" => {
                let Some(inner) = open.take().and_then(|o: usize| sheet.get(o..i)) else { continue };
                let from = inner.first().map_or(0, |p| p.at);
                let before = text.get(..from).unwrap_or_default().rsplit('\n').next().unwrap_or_default();
                // A rule that has the line for itself. Where many are in one line, nobody has laid them out.
                let alone = !text.get(from..piece.at).unwrap_or_default().contains('\n') && ends_line(text, piece) && !before.contains('}');
                short.add(alone);
                if inner.iter().filter(|p| p.raw == ";").count() <= 1 {
                    shorter.add(alone);
                }
            }
            _ => {}
        }
    }
    LanguageOptions {
        hex_case: HexCase::Ignore,
        attr_value_quotes: AttrValueQuotes::Ignore,
        quotes: if single.result(false) { Quotes::PreferSingle } else { Quotes::PreferDouble },
        block_selector_linebreak: if own_line.result(true) { BlockSelectorLineBreak::Always } else { BlockSelectorLineBreak::Consistent },
        single_line_block_threshold: if short.result(false) { Some(usize::MAX) } else { shorter.result(false).then_some(1) },
        ..LanguageOptions::default()
    }
}

/// Whether the commas of a selector have the next part in a line of its own, if it could be in one line.
fn own_lines(text: &str, selector: &[Piece], line: usize, votes: &mut Votes) {
    let commas = || selector.iter().filter(|p| p.raw == "," && p.part == Part::Selector);
    let length: usize = selector.iter().map(|p| p.raw.len() + usize::from(p.gap)).sum::<usize>() + commas().count();
    if length < line {
        commas().for_each(|p| votes.add(ends_line(text, p)));
    }
}

fn ends_line(text: &str, piece: &Piece) -> bool {
    let rest = text.get(piece.at + piece.raw.len()..).unwrap_or_default().trim_start_matches([' ', '\t']);
    rest.is_empty() || rest.starts_with('\n')
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Word,
    Text,
    Sign,
    /// What is between the brackets of `url(...)` without quotes.
    Address,
}

/// In what kind of statement a piece is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    /// A space in it stands for "inside of".
    Selector,
    /// `@media ...`, and everything like it.
    Rule,
    /// The name before the colon.
    Name,
    Value,
}

struct Piece<'t> {
    kind: Kind,
    part: Part,
    /// As it stands in the text, and as it is compared.
    raw: &'t str,
    word: Cow<'t, str>,
    /// White space before it that means something.
    gap: bool,
    at: usize,
}

/// A style sheet that has been read.
struct Sheet<'t> {
    pieces: Vec<Piece<'t>>,
    comments: Vec<(String, usize)>,
}

pub(super) fn same(old: &str, new: &str, code: Code) -> Result<(), Trouble> {
    let changed = |at| Trouble::at(at, CHANGED);
    let before = read(old, code)?;
    let after = read(new, code).map_err(|_| Trouble::nowhere(CHANGED))?;
    let (mut left, mut right) = (telling(&before.pieces, code), telling(&after.pieces, code));
    loop {
        match (left.next(), right.next()) {
            (None, None) => break,
            (Some(a), Some(b)) if a.word == b.word && a.gap == b.gap => {}
            (Some(a), _) => return Err(changed(a.at)),
            (None, Some(_)) => return Err(changed(old.len())),
        }
    }
    same_comments(&before.comments, &after.comments)
}

/// The pieces without the `;` that only end something that has ended already. In CSS a `;` behind a `}`
/// belongs to what follows, and makes it unreadable.
fn telling<'p, 't>(pieces: &'p [Piece<'t>], code: Code) -> impl Iterator<Item = &'p Piece<'t>> {
    let word = |i: usize| pieces.get(i).map_or("}", |p| p.word.as_ref());
    let ended = move |i: usize| matches!(word(i + 1), "}" | ";") || code != Code::Css && i > 0 && word(i - 1) == "}";
    pieces.iter().enumerate().filter(move |(i, p)| p.word != ";" || !ended(*i)).map(|(_, p)| p)
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    Space,
    Comment,
    /// A comment or a text without an end.
    Endless,
    Piece(Kind),
}

/// The token at a place, and where it ends.
fn token(text: &str, at: usize, code: Code, before: &str) -> Option<(Token, usize)> {
    let rest = text.get(at..)?;
    let mut letters = rest.chars();
    let (first, second) = (letters.next()?, letters.next());
    let end = |n: usize| at + n;
    let until = |test: &dyn Fn(char) -> bool| rest.find(test).map_or(text.len(), end);
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    Some(match first {
        ' ' | '\t' | '\n' | '\r' | '\u{c}' => (Token::Space, until(&|c| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}'))),
        '/' if second == Some('*') => match rest.get(2..).and_then(|r| r.find("*/")) {
            Some(n) => (Token::Comment, end(n + 4)),
            None => (Token::Endless, text.len()),
        },
        '/' if second == Some('/') && code != Code::Css => (Token::Comment, until(&|c| c == '\n')),
        '"' | '\'' => match string_end(rest, first) {
            Some(n) => (Token::Piece(Kind::Text), end(n)),
            None => (Token::Endless, text.len()),
        },
        '#' | '@' if second == Some('{') => (Token::Piece(Kind::Sign), end(2)),
        _ if before == "url(" && !matches!(first, '$' | '@' | ')') => (Token::Piece(Kind::Address), until(&|c| c == ')')),
        '.' if digit(second) => (Token::Piece(Kind::Word), end(word_end(rest))),
        '#' | '@' | '$' if second.is_some_and(is_in_word) => (Token::Piece(Kind::Word), end(1 + word_end(rest.get(1..)?))),
        c if is_in_word(c) => (Token::Piece(Kind::Word), end(word_end(rest))),
        c => (Token::Piece(Kind::Sign), end(c.len_utf8())),
    })
}

fn is_in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '\\') || !c.is_ascii()
}

fn word_end(text: &str) -> usize {
    let number = text.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit() || c == '.');
    let mut dot = false;
    let mut letters = text.char_indices().peekable();
    while let Some((i, c)) = letters.next() {
        let digit = letters.peek().is_some_and(|(_, c)| c.is_ascii_digit());
        match c {
            '\\' => _ = letters.next(),
            '.' if number && !dot && digit => dot = true,
            '%' if number => return i + 1,
            '+' if number
                && digit
                && text
                    .get(..i)
                    .is_some_and(|t| t.ends_with(['e', 'E']) && t.trim_end_matches(['e', 'E']).ends_with(|c: char| c.is_ascii_digit())) => {}
            _ if is_in_word(c) => {}
            _ => return i,
        }
    }
    text.len()
}

fn string_end(text: &str, quote: char) -> Option<usize> {
    let mut letters = text.char_indices().skip(1);
    while let Some((i, c)) = letters.next() {
        match c {
            '\\' => _ = letters.next(),
            '\n' => return None,
            _ if c == quote => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// All pieces of a style sheet. Brackets have to be closed, and texts and comments have to end.
fn read(text: &str, code: Code) -> Result<Sheet<'_>, Trouble> {
    let mut comments = Vec::new();
    let mut out: Vec<Piece> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut start = 0;
    let (mut at, mut gap) = (0, false);
    let mut before = "";
    while let Some((token, end)) = token(text, at, code, before) {
        let word = text.get(at..end).unwrap_or_default();
        match token {
            Token::Space => gap = true,
            Token::Comment => {
                gap = true;
                comments.push((lines_without_margin(word), at));
            }
            Token::Endless => return Err(Trouble::at(at, if word.starts_with('/') { "this comment never ends" } else { "this text never ends" })),
            Token::Piece(kind) => {
                before = if word == "(" && before.eq_ignore_ascii_case("url") { "url(" } else { word };
                out.push(Piece { kind, part: Part::Value, raw: word.trim_end(), word: word.trim_end().into(), gap: std::mem::take(&mut gap), at });
                let last = out.len() - 1;
                let ends = kind == Kind::Sign && brackets(&out, &mut open, last)? && matches!(word, "{" | "}" | ";");
                if ends {
                    statement(out.get_mut(start..).unwrap_or_default());
                    start = out.len();
                }
            }
        }
        at = end;
    }
    if let Some(piece) = open.first().and_then(|o| out.get(*o)) {
        return Err(Trouble::at(piece.at, "this bracket is never closed"));
    }
    statement(out.get_mut(start..).unwrap_or_default());
    Ok(Sheet { pieces: out, comments })
}

/// Keeps the open brackets. Says whether a statement can end here, so whether only `{` are open.
fn brackets(pieces: &[Piece], open: &mut Vec<usize>, last: usize) -> Result<bool, Trouble> {
    let word = |i: &usize| pieces.get(*i).map_or("", |p| p.word.as_ref());
    let Some(piece) = pieces.get(last) else { return Ok(false) };
    let closes = match piece.word.as_ref() {
        "(" | "[" | "{" | "#{" | "@{" => None,
        ")" => Some("("),
        "]" => Some("["),
        "}" => Some("{"),
        _ => return Ok(open.iter().all(|o| word(o) == "{")),
    };
    let Some(closes) = closes else {
        let plain = open.iter().all(|o| word(o) == "{");
        open.push(last);
        return Ok(plain);
    };
    let Some(opened) = open.pop() else { return Err(Trouble::at(piece.at, "this bracket was never opened")) };
    if !word(&opened).ends_with(closes) {
        return Err(Trouble::at(pieces.get(opened).map_or(0, |p| p.at), "this bracket is closed by another kind of bracket"));
    }
    Ok(word(&opened) == closes && open.iter().all(|o| word(o) == "{"))
}

/// Finds out what kind of statement this is, and so which white space and which letters count.
fn statement(pieces: &mut [Piece]) {
    let first = pieces.first().map_or("", |p| p.word.as_ref());
    // `@a: 1` is a variable.
    let rule = first.starts_with('@') && first != "@{" && pieces.get(1).is_none_or(|p| p.word != ":");
    let charset = first.eq_ignore_ascii_case("@charset");
    let block = pieces.last().is_some_and(|p| p.word == "{");
    let mut part = match pieces.iter().any(|p| p.word == ":") {
        _ if rule => Part::Rule,
        true if !block => Part::Name,
        _ => Part::Selector,
    };
    let (mut before, mut variable) = (String::new(), false);
    let mut closes_insert = false;
    let mut inserts = 0usize;
    for i in 0..pieces.len() {
        let after_gap = pieces.get(i + 1).is_some_and(|p| p.gap);
        // The first sign of `*=`.
        let compares = pieces.get(i + 1).is_some_and(|p| p.word == "=");
        let Some(piece) = pieces.get_mut(i) else { break };
        if part == Part::Name && piece.word == ":" {
            part = Part::Value;
        }
        piece.part = part;
        let word = piece.word.to_string();
        let insert = matches!(word.as_str(), "#{" | "@{");
        // `a#{$b}c` is one word, and `a #{$b} c` are three.
        let beside_insert = insert || closes_insert;
        closes_insert = inserts > 0 && word == "}";
        inserts = (inserts + usize::from(insert)).saturating_sub(usize::from(closes_insert));
        let joins = |w: &str| matches!(w, "" | "," | ">" | "~" | "{" | "}" | ";" | "(" | "=" | ")" | "[" | "]" | "+");
        piece.gap &= match part {
            _ if i == 0 || matches!(word.as_str(), "{" | ")" | "," | ";") => false,
            _ if beside_insert => true,
            Part::Selector if variable && before == ":" => false,
            Part::Selector => {
                (!joins(&word) || word == "[" || word == "(")
                    && !compares
                    && !matches!(before.as_str(), "" | "," | ">" | "~" | "{" | "}" | ";" | "(" | "=" | "[" | "+")
            }
            _ if word == "(" => piece_is_word(&before) && i > 1,
            // `1 +2` can be two numbers.
            Part::Value | Part::Rule if matches!(word.as_str(), "+" | "-") => {
                !after_gap && !matches!(before.as_str(), ":" | "," | "(" | "*" | "/" | "+" | "-")
            }
            _ => false,
        };
        if !charset {
            let word = plain(piece);
            piece.word = word;
        }
        variable = word == ":" && before.starts_with(['@', '$']);
        before = word;
    }
}

fn piece_is_word(word: &str) -> bool {
    word.ends_with(is_in_word) || word.ends_with('%')
}

/// The word as it is compared: strings with quotes of one kind, and numbers in their shortest form.
fn plain<'t>(piece: &Piece<'t>) -> Cow<'t, str> {
    let word = piece.word.as_ref();
    match piece.kind {
        Kind::Text => Cow::Owned(format!("\"{}\"", super::without_escaped_quotes(word.get(1..word.len().saturating_sub(1)).unwrap_or_default()))),
        Kind::Word if word.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit() || c == '.') => {
            Cow::Owned(number(&word.to_ascii_lowercase()))
        }
        _ => piece.word.clone(),
    }
}

/// `-0.50px` as `-.5px`.
fn number(word: &str) -> String {
    let body = word.trim_start_matches('-');
    let minus = word.len() - body.len();
    let digits = body.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(body.len());
    let (number, unit) = body.split_at(digits);
    let number = if number.contains('.') { number.trim_end_matches('0').trim_end_matches('.') } else { number };
    let number = Some(number.trim_start_matches('0')).filter(|rest| rest.starts_with('.')).unwrap_or(number);
    format!("{}{}{unit}", "-".repeat(minus), if number.is_empty() { "0" } else { number })
}
