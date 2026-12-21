//! Compares code in the languages with braces before and after it was laid out, whoever did it.

use std::borrow::Cow;

use super::scan::{self, Kind, Piece};
use super::{Code, Trouble};

const MORE_THAN_SPACE: &str = "laying it out would change more than white space here";

/// Nothing but white space between the pieces may differ, and every line break has to be where it was.
/// The stars at the begin of the lines of a comment may move.
pub(super) fn only_space(old: &str, new: &str, code: Code) -> Result<(), Trouble> {
    let (before, after) = (scan::pieces(old, code)?, scan::pieces(new, code).map_err(|_| Trouble::at(0, MORE_THAN_SPACE))?);
    let mut ends = (0, 0);
    for (n, a) in before.iter().enumerate() {
        let Some(b) = after.get(n) else { return Err(Trouble::at(a.start, MORE_THAN_SPACE)) };
        let (x, y) = (word(old, a), word(new, b));
        let breaks = |text: &str, from: usize, to: usize| text.get(from..to).is_some_and(|s| s.contains('\n'));
        let same = x == y || a.kind == Kind::Comment && same_lines(x, y);
        if a.kind != b.kind || !same || n > 0 && breaks(old, ends.0, a.start) != breaks(new, ends.1, b.start) {
            return Err(Trouble::at(a.start, MORE_THAN_SPACE));
        }
        ends = (a.end, b.end);
    }
    if after.len() > before.len() { Err(Trouble::at(old.len(), MORE_THAN_SPACE)) } else { Ok(()) }
}

fn word<'t>(text: &'t str, piece: &Piece) -> &'t str {
    text.get(piece.start..piece.end).unwrap_or_default()
}

/// The same lines but for the blanks around them.
fn same_lines(a: &str, b: &str) -> bool {
    a.lines().count() == b.lines().count() && a.lines().zip(b.lines()).all(|(a, b)| a.trim() == b.trim())
}

/// A piece of code without what a program may change, and its place in the text.
#[derive(Clone)]
struct Token<'t> {
    word: Cow<'t, str>,
    at: usize,
}

impl Token<'_> {
    fn is(&self, word: &str) -> bool {
        self.word == word
    }
}

/// What `by` made of the text has the same pieces in the same order, but for the few things the program is
/// known to change: the order of lines that only bring names in, commas before a closing bracket and others,
/// see [`rust`] and [`c`]. With `own_settings` the project can ask for a little more.
pub(super) fn by_program(old: &str, new: &str, code: Code, by: &str, own_settings: bool) -> Result<(), Trouble> {
    let why = || format!("{by} would change more than the layout here");
    let before = plain(old, code, own_settings)?;
    let after = plain(new, code, own_settings).map_err(|_| Trouble::nowhere(why()))?;
    let differs = before.code.iter().zip(&after.code).find(|(a, b)| a.word != b.word).map(|(a, _)| a.at);
    let longer = || before.code.get(after.code.len()).map(|t| t.at).or((after.code.len() > before.code.len()).then_some(old.len()));
    let comment = || before.comments.iter().zip(&after.comments).find(|(a, b)| a.word != b.word).map(|(a, _)| a.at);
    let comments = || (before.comments.len() != after.comments.len()).then(|| before.comments.last().map_or(0, |c| c.at));
    match differs.or_else(longer).or_else(comment).or_else(comments) {
        Some(at) => Err(Trouble::at(at, why())),
        None => Ok(()),
    }
}

/// The code and the comments of a text, each without what may differ.
struct Plain<'t> {
    code: Vec<Token<'t>>,
    comments: Vec<Token<'t>>,
}

fn plain(text: &str, code: Code, own_settings: bool) -> Result<Plain<'_>, Trouble> {
    let mut out = Plain { code: Vec::new(), comments: Vec::new() };
    for piece in scan::pieces(text, code)? {
        let word = word(text, &piece);
        match piece.kind {
            // The name of a `namespace` behind its end, which a program writes itself.
            Kind::Comment if own_settings && out.code.last().is_some_and(|t| t.is("}")) => {}
            Kind::Comment => out.comments.push(Token { word: plain_comment(word).into(), at: piece.start }),
            Kind::Directive => directive(&mut out, word, piece.start, code),
            _ => out.code.push(Token { word: word.into(), at: piece.start }),
        }
    }
    out.code = single_angles(out.code);
    if code == Code::Rust {
        out.code = rust(out.code);
        // They go along with the lines they belong to.
        out.comments.sort_by(|a, b| a.word.cmp(&b.word));
    } else {
        c(&mut out.code, own_settings);
        if own_settings {
            out.comments = comment_letters(&out.comments);
        }
    }
    Ok(out)
}

/// A comment without the white space at both ends of its lines and behind its `//`.
fn plain_comment(comment: &str) -> String {
    let text = comment.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    match text.strip_prefix("//") {
        Some(rest) => {
            let body = rest.trim_start_matches(['/', '!', '<']);
            format!("//{}{}", rest.strip_suffix(body).unwrap_or_default(), body.trim_start())
        }
        None => text,
    }
}

/// The letters and digits of all comments, for a program that fills their lines anew and sorts the lines
/// they stand in.
fn comment_letters<'t>(comments: &[Token]) -> Vec<Token<'t>> {
    let mut letters: Vec<char> = comments.iter().flat_map(|c| c.word.chars()).filter(|c| c.is_alphanumeric()).collect();
    letters.sort_unstable();
    vec![Token { word: letters.into_iter().collect::<String>().into(), at: comments.first().map_or(0, |c| c.at) }]
}

/// The pieces of a directive. `#define A (b)` is not `#define A(b)`.
fn directive(out: &mut Plain, line: &str, at: usize, code: Code) {
    let token = |word: String| Token { word: word.into(), at };
    if line.lines().next().and_then(scan::condition) == Some(scan::Condition::If(true)) {
        // With all that it leaves out.
        out.code.push(token(line.split_whitespace().collect()));
        return;
    }
    let joined = line.replace("\\\r\n", " ").replace("\\\n", " ");
    let body = joined.strip_prefix('#').unwrap_or(&joined).trim_start();
    let bracket = body.strip_prefix("define").is_some_and(|rest| {
        let name = rest.trim_start();
        name.find(|c: char| !c.is_alphanumeric() && c != '_').and_then(|end| name.get(end..)).is_some_and(|rest| rest.starts_with('('))
    });
    out.code.push(token(if bracket { "#(".into() } else { "#".into() }));
    match scan::pieces(body, code).ok().filter(|_| !body.starts_with("include")) {
        Some(pieces) => {
            for piece in &pieces {
                let text = word(body, piece);
                if piece.kind == Kind::Comment { out.comments.push(token(plain_comment(text))) } else { out.code.push(token(text.into())) }
            }
        }
        None => out.code.push(token(body.split_whitespace().collect())),
    }
    out.code.push(token("#end".into()));
}

/// `>>` at the end of types is the same as `> >`, `Vec<u8>=` as `Vec<u8> =`, and `a.0.1` as `a.0 .1`.
fn single_angles(code: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(code.len());
    for token in code {
        let at = token.at;
        let mut push = |word: &str| out.push(Token { word: word.to_string().into(), at });
        match &*token.word {
            word @ (">>" | ">>>" | ">=" | ">>=" | ">>>=") => word.chars().for_each(|c| push(if c == '=' { "=" } else { ">" })),
            word => match word.split_once('.') {
                Some((a, b)) if [a, b].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => {
                    [a, ".", b].into_iter().for_each(push)
                }
                _ => out.push(token),
            },
        }
    }
    out
}

/// With the settings of a project clang-format can sort `#include` and `using`,
/// and break long texts.
fn c(code: &mut Vec<Token>, own_settings: bool) {
    let mut out: Vec<Token> = Vec::with_capacity(code.len());
    for token in code.drain(..) {
        let part = text_part(&token.word).filter(|_| own_settings);
        // Java and C# need a `+` between the parts.
        if let [.., text, plus] = out.as_slice()
            && part.is_some()
            && plus.is("+")
            && text_part(&text.word).is_some()
        {
            out.pop();
        }
        let part = part.filter(|_| out.last().is_some_and(|l| text_part(&l.word).is_some()));
        match (out.last_mut(), part) {
            (Some(last), Some(part)) => {
                let joined = format!("{}{part}\"", last.word.strip_suffix('"').unwrap_or(&last.word));
                last.word = joined.into();
            }
            _ => out.push(token),
        }
    }
    if own_settings {
        out = sort_runs(out, |words| match words {
            [a, b, ..] if a.is("#") && b.word.starts_with("include") => Some("#end"),
            // `using (a) b;` and `using var a = b();` do something, so they stay where they are.
            [a, ..] if a.is("using") && words.iter().find(|t| t.is(";") || t.is("(")).is_some_and(|t| t.is("(")) => None,
            [a, ..] if a.is("using") || a.is("import") => Some(";"),
            _ => None,
        });
    }
    *code = out;
}

/// What is between the quotes of `"a"` or `L"a"`.
fn text_part(word: &str) -> Option<&str> {
    let body = word.trim_start_matches(['L', 'u', 'U', '8']);
    body.strip_prefix('"')?.strip_suffix('"')
}

/// Puts the pieces of statements that stand together into an order of their own, when `kind` knows them by
/// their first words and gives the word they end with.
fn sort_runs<'t>(code: Vec<Token<'t>>, kind: impl Fn(&[Token]) -> Option<&'static str>) -> Vec<Token<'t>> {
    let mut out = Vec::with_capacity(code.len());
    let mut run: Vec<Vec<Token<'t>>> = Vec::new();
    let mut rest = code.as_slice();
    let mut begins = true;
    while let Some(first) = rest.first() {
        let length = kind(rest).filter(|_| begins).and_then(|end| rest.iter().position(|t| t.is(end))).map(|end| end + 1);
        if let Some((statement, after)) = length.and_then(|n| rest.split_at_checked(n)) {
            run.push(statement.to_vec());
            rest = after;
            continue;
        }
        flush(&mut out, &mut run);
        begins = matches!(&*first.word, ";" | "{" | "}" | "]" | "#end");
        out.push(first.clone());
        rest = rest.get(1..).unwrap_or_default();
    }
    flush(&mut out, &mut run);
    out
}

/// Equal lines become one.
fn flush<'t>(out: &mut Vec<Token<'t>>, run: &mut Vec<Vec<Token<'t>>>) {
    let text = |statement: &[Token]| statement.iter().map(|t| t.word.to_string()).collect::<Vec<_>>().join(" ");
    run.sort_by_cached_key(|s| text(s));
    run.dedup_by_key(|s| text(s));
    out.extend(run.drain(..).flatten());
}

/// What rustfmt is known to change: commas before a closing bracket and after a `}`, the order of `use` and
/// `mod`, brackets around the one expression of an arm or of a closure, `#[derive]` in several parts,
/// `extern` for `extern "C"`, `-> ()`, a `;` after a last `return`, and a `|` before the first pattern.
fn rust(code: Vec<Token>) -> Vec<Token> {
    let code = rust_uses(code);
    let pairs = pairs(&code);
    let mut dropped = vec![false; code.len()];
    let mut ends = vec![false; code.len()];
    let mut tuples = Vec::new();
    let word = |i: usize| code.get(i).map_or("", |t| &t.word);
    let mut drop = |i: usize| dropped.get_mut(i).into_iter().for_each(|d| *d = true);
    let mut open: Vec<&str> = Vec::new();
    for i in 0..code.len() {
        let before = i.checked_sub(1).map_or("", word);
        let pair = pairs.get(i).copied().flatten();
        match word(i) {
            word @ ("(" | "[" | "{") => open.push(word),
            ")" | "]" | "}" => _ = open.pop(),
            _ => {}
        }
        match word(i) {
            "," if word(i + 1) == "{" && !matches!(open.last(), Some(&("(" | "["))) => drop(i),
            ";" if before == ";" => drop(i),
            "," if is_tuple_of_one(&code, &pairs, i) => tuples.push(i),
            "," if matches!(word(i + 1), ")" | "]" | "}" | ">" | "|") || before == "}" => drop(i),
            ";" if word(i + 1) == "}" && is_last_jump(&code, &pairs, i) => drop(i),
            "{" if matches!(before, "=>" | "|" | "||") => {
                drop(i);
                if let Some(pair) = pair {
                    drop(pair);
                    ends.get_mut(pair).into_iter().for_each(|e| *e = true);
                }
            }
            "(" if word(i + 1) == "(" && pair.is_some_and(|p| pairs.get(i + 1) == Some(&p.checked_sub(1))) && !is_call(before) => {
                drop(i);
                pair.into_iter().for_each(&mut drop);
            }
            "->" if word(i + 1) == "(" && word(i + 2) == ")" && matches!(word(i + 3), "{" | ";" | "where") => (i..i + 3).for_each(&mut drop),
            "|" if matches!(before, "{" | "," | "}") && open.last() == Some(&"{") && word(i + 1) != "|" && !has_closing_bar(&code, i) => drop(i),
            "\"C\"" if before == "extern" => drop(i),
            ")" if word(i + 1) == "]" && word(i + 2) == "#" && word(i + 3) == "[" && word(i + 4) == "derive" && is_derive(&code, &pairs, i) => {
                (i..i + 6).for_each(&mut drop);
                ends.get_mut(i).into_iter().for_each(|e| *e = true);
            }
            _ => {}
        }
    }
    let mut out: Vec<Token> = Vec::with_capacity(code.len());
    for (i, mut token) in code.into_iter().enumerate() {
        if tuples.binary_search(&i).is_ok() {
            token.word = "(,)".into();
        }
        if ends.get(i) == Some(&true) && !out.last().is_some_and(|t| t.is(",") || t.is("}")) {
            out.push(Token { word: ",".into(), at: token.at });
        }
        if dropped.get(i) != Some(&true) {
            // The comma that stands for a bracket is not needed at the end either.
            let closes = matches!(&*token.word, ")" | "]" | "}" | "," | ";" | ".") && out.last().is_some_and(|t| t.is(","));
            if closes {
                out.pop();
            }
            out.push(token);
        }
    }
    out
}

fn is_call(before: &str) -> bool {
    before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '>' | ')' | ']' | '!'))
        && !matches!(before, "if" | "while" | "match" | "return" | "in")
}

/// The comma at `i` makes `(a,)` something else than `(a)`.
fn is_tuple_of_one(code: &[Token], pairs: &[Option<usize>], i: usize) -> bool {
    let word = |i: usize| code.get(i).map_or("", |t| &t.word);
    let Some(open) = pairs.get(i + 1).copied().flatten().filter(|open| word(i + 1) == ")" && *open < i) else { return false };
    let mut inside = open + 1;
    while inside < i && word(inside) != "," {
        inside = pairs.get(inside).copied().flatten().filter(|p| *p > inside).unwrap_or(inside) + 1;
    }
    inside == i && !open.checked_sub(1).is_some_and(|before| is_call(word(before)))
}

/// The statement that the `;` at `i` ends is a `return`, `break` or `continue`.
fn is_last_jump(code: &[Token], pairs: &[Option<usize>], i: usize) -> bool {
    let pair = |i: usize| pairs.get(i).copied().flatten();
    // What is in brackets is one step.
    let before = |at: &usize| at.checked_sub(1).map(|b| pair(b).filter(|open| *open < b).unwrap_or(b));
    let first = std::iter::successors(before(&i), before).find_map(|b| match code.get(b).map_or("", |t| &t.word) {
        "return" | "break" | "continue" => Some(true),
        ";" | "," | "=>" => Some(false),
        // The bracket that `i` is in.
        _ => pair(b).filter(|end| *end > i).map(|_| false),
    });
    first == Some(true)
}

/// A closure and not a pattern begins with the `|` at `i`.
fn has_closing_bar(code: &[Token], i: usize) -> bool {
    let after = code.get(i + 1..).unwrap_or_default().iter().take(200).find(|t| matches!(&*t.word, "=>" | ";" | "{"));
    !after.is_some_and(|t| t.is("=>"))
}

fn is_derive(code: &[Token], pairs: &[Option<usize>], close: usize) -> bool {
    let open = pairs.get(close).copied().flatten();
    open.and_then(|o| o.checked_sub(1)).and_then(|o| code.get(o)).is_some_and(|t| t.is("derive"))
}

/// For every bracket the place of the other one.
fn pairs(code: &[Token]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; code.len()];
    let mut open = Vec::new();
    for (i, token) in code.iter().enumerate() {
        match &*token.word {
            "(" | "[" | "{" => open.push(i),
            ")" | "]" | "}" => {
                let Some(from) = open.pop() else { continue };
                for (a, b) in [(from, i), (i, from)] {
                    pairs.get_mut(a).into_iter().for_each(|p| *p = Some(b));
                }
            }
            _ => {}
        }
    }
    pairs
}

fn behind_attributes<'a, 't>(mut words: &'a [Token<'t>]) -> &'a [Token<'t>] {
    while let [a, b, ..] = words
        && a.is("#")
        && b.is("[")
    {
        let mut depth = 0usize;
        let end = words.iter().position(|t| {
            depth += usize::from(t.is("["));
            depth -= usize::from(t.is("]") && depth > 0);
            t.is("]") && depth == 0
        });
        let Some(rest) = end.and_then(|end| words.get(end + 1..)) else { return words };
        words = rest;
    }
    words
}

/// `use`, `mod` and `extern crate` in an order of their own, the names in the brackets of a `use` too.
fn rust_uses(code: Vec<Token>) -> Vec<Token> {
    sort_runs(whole_names(&code), |words| {
        let words = behind_attributes(words);
        let shown = words.first().is_some_and(|t| t.is("pub"));
        let closing = words.iter().take(12).position(|t| t.is(")")).filter(|_| words.get(1).is_some_and(|t| t.is("(")));
        let rest = words.get(if shown { closing.map_or(1, |c| c + 1) } else { 0 }..)?;
        match rest {
            [a, ..] if a.is("use") => Some(";"),
            [a, _, b, ..] if a.is("mod") && b.is(";") => Some(";"),
            [a, b, ..] if a.is("extern") && b.is("crate") => Some(";"),
            _ => None,
        }
    })
}

/// Every name that a `use` brings in with the whole path to it: `use a::{c, b::d};` as `use a::b::d a::c;`.
fn whole_names<'t>(code: &[Token<'t>]) -> Vec<Token<'t>> {
    let mut out: Vec<Token> = Vec::with_capacity(code.len());
    let mut rest = code;
    while let Some((token, behind)) = rest.split_first() {
        let begins = token.is("use") && out.last().is_none_or(|t| matches!(&*t.word, ";" | "{" | "}" | "]" | "pub" | ")"));
        out.push(token.clone());
        let end = if begins { behind.iter().position(|t| t.is(";")).unwrap_or(behind.len()) } else { 0 };
        let (names, behind) = behind.split_at(end);
        out.extend(paths(names));
        rest = behind;
    }
    out
}

/// The paths in `a::{c, b::{d, e}}`, sorted.
fn paths<'t>(words: &[Token]) -> Vec<Token<'t>> {
    let mut out: Vec<Token> = Vec::new();
    // What stands before the brackets that are open, and the path that has begun behind it.
    let (mut open, mut path) = (Vec::new(), String::new());
    for token in words {
        match &*token.word {
            "{" => open.push(std::mem::take(&mut path)),
            word @ ("," | "}") => {
                if !path.is_empty() {
                    out.push(Token { word: (open.concat() + &path).into(), at: token.at });
                    path.clear();
                }
                if word == "}" {
                    open.pop();
                }
            }
            word => path = format!("{path} {word}"),
        }
    }
    let end = words.last().filter(|_| !path.is_empty());
    out.extend(end.map(|last| Token { word: path.into(), at: last.at }));
    out.sort_by(|a, b| a.word.cmp(&b.word));
    out
}
