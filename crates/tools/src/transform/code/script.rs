//! JavaScript and TypeScript, laid out by the formatter of SWC.
//!
//! The comparison of before and after looks at two things. The pieces of the text have to be the same but
//! for the few that mean nothing: the `;` at the end of a statement, a comma before a closing bracket,
//! brackets around a whole expression, and the kind of quotes. And every part of the syntax, such as a call
//! or a sum, has to go over the same pieces as before: that finds a bracket or a `;` that meant something.

use std::borrow::Cow;

use swc_next_allocator::Allocator;
use swc_next_ecma_ast::ffi::ast::{buffer_size, serialize_into};
use swc_next_ecma_ast::{AstCtx, NodeKind, Severity, SourceType};
use swc_next_ecma_formatter::{ArrowParentheses, FormatOptions, IndentStyle, IndentWidth, QuoteProperties, QuoteStyle, Semicolons, TrailingCommas};
use swc_next_ecma_parser::{Lang, Options, Parser, TokenParserConfig, TokenTag};

use super::{CHANGED, Code, Style, Trouble, Votes, lines_without_margin, same_comments, sentence, too_deep, without_escaped_quotes};

/// More parts of one statement than this, such as the dots in `a.b.c`, are more than the parser can take.
const LONGEST_CHAIN: usize = 10_000;

pub(super) fn checked(text: &str, code: Code, style: &Style) -> Result<String, Trouble> {
    too_deep(text, LONGEST_CHAIN)?;
    let new = format(text, code, style)?;
    same(text, &new, code, style)?;
    Ok(new)
}

/// The lines that begin inside of a text, and so must not move.
pub(super) fn lines_in_texts(text: &str, code: Code, style: &Style) -> Vec<usize> {
    if !matches!(code, Code::JavaScript | Code::Jsx | Code::TypeScript | Code::Tsx) {
        return Vec::new();
    }
    let memory = Allocator::default();
    let options = Options { source_type: SourceType::Unambiguous, lang: language(code, style), ..Options::default() };
    let read = Parser::init(&memory, text, options, TokenParserConfig).parse();
    let mut out = Vec::new();
    let (mut line, mut at) = (0, 0);
    for token in &read.tokens {
        let (start, end) = (token.start() as usize, token.end() as usize);
        line += text.get(at..start).map_or(0, |t| t.matches('\n').count());
        let lines = text.get(start..end).map_or(0, |t| t.matches('\n').count());
        if token.tag() != TokenTag::JsxText {
            out.extend(line + 1..=line + lines);
        }
        line += lines;
        at = at.max(end);
    }
    out
}

pub(super) fn format(text: &str, code: Code, style: &Style) -> Result<String, Trouble> {
    let language = language(code, style);
    let script = read(text, language)?;
    let options = FormatOptions {
        line_width: u16::try_from(style.line).unwrap_or(u16::MAX),
        indent_style: if style.tabs { IndentStyle::Tab } else { IndentStyle::Space },
        indent_width: u8::try_from(style.width).ok().and_then(|w| IndentWidth::try_from(w).ok()).unwrap_or(IndentWidth::DEFAULT),
        quote_properties: QuoteProperties::Preserve,
        ..habits(&script.habits)
    };
    let options_to_read = Options { source_type: script.source, lang: language, ..Options::default() };
    // It has been read before, so this is no mistake of the text.
    swc_next_ecma_formatter::format(text, options_to_read, options).map_err(|error| Trouble::nowhere(sentence(&error.to_string())))
}

fn language(code: Code, style: &Style) -> Lang {
    match code {
        Code::TypeScript if style.path.as_deref().is_some_and(|p| p.to_string_lossy().ends_with(".d.ts")) => Lang::Dts,
        Code::TypeScript => Lang::Ts,
        Code::Tsx => Lang::Tsx,
        _ => Lang::Jsx,
    }
}

/// What the formatter can do one way or the other is done as the file does it in most places.
fn habits(habits: &Habits) -> FormatOptions {
    FormatOptions {
        semicolons: pick(habits.open.result(false), Semicolons::AsNeeded, Semicolons::Always),
        quote_style: pick(habits.single.result(false), QuoteStyle::Single, QuoteStyle::Double),
        jsx_quote_style: pick(habits.single_attributes.result(false), QuoteStyle::Single, QuoteStyle::Double),
        // Commas at the end of a list are older than those at the end of what a function gets.
        trailing_commas: match (habits.round_comma.result(false), habits.square_comma.result(true)) {
            (true, _) => TrailingCommas::All,
            (false, true) => TrailingCommas::Es5,
            (false, false) => TrailingCommas::None,
        },
        arrow_parentheses: pick(habits.bare_arrow.result(false), ArrowParentheses::AsNeeded, ArrowParentheses::Always),
        bracket_spacing: !habits.tight.result(false),
        ..FormatOptions::prettier()
    }
}

/// What the file does in most places.
#[derive(Default)]
struct Habits {
    /// Statements without a `;`.
    open: Votes,
    single: Votes,
    single_attributes: Votes,
    /// A comma before the `]`, `}` or `)` in a line of its own.
    square_comma: Votes,
    round_comma: Votes,
    /// `a => b` without brackets around the `a`.
    bare_arrow: Votes,
    /// `{a}` without spaces.
    tight: Votes,
}

impl Habits {
    fn of(text: &str, raw: &[Raw], nodes: &[Node]) -> Self {
        use NodeKind::{
            ArrayExpression, ArrayPattern, BreakStatement, CallExpression, ContinueStatement, ExpressionStatement, FormalParameters,
            ImportDeclaration, JsxAttribute, NewExpression, ObjectExpression, ObjectPattern, ReturnStatement, ThrowStatement,
        };
        let mut out = Self::default();
        let word = |i: usize| raw.get(i).and_then(|t| text.get(t.start..t.end)).unwrap_or_default();
        // A string that needs one kind of quotes says nothing.
        let free = |word: &str| !word.contains('\\') && word.contains('"') != word.contains('\'');
        let mut attributes = vec![false; raw.len()];
        for node in nodes {
            let first = raw.partition_point(|t| t.start < node.start);
            let last = raw.partition_point(|t| t.start < node.end).saturating_sub(1);
            if node.is(&[ExpressionStatement, ReturnStatement, BreakStatement, ContinueStatement, ThrowStatement, ImportDeclaration]) {
                out.open.add(word(last) != ";");
            }
            if node.is(&[JsxAttribute]) && free(word(last)) {
                out.single_attributes.add(word(last).starts_with('\''));
                attributes.get_mut(last).into_iter().for_each(|a| *a = true);
            }
            let between = |i: usize| raw.get(i).zip(raw.get(i + 1)).and_then(|(a, b)| text.get(a.end..b.start)).unwrap_or_default();
            if node.is(&[ObjectExpression, ObjectPattern]) && last > first + 1 && !between(first).contains('\n') {
                out.tight.add(between(first).is_empty());
            }
            let Some(inner) = last.checked_sub(1).filter(|i| *i > first && between(*i).contains('\n')) else { continue };
            let comma = word(inner) == ",";
            match word(last) {
                "]" | "}" if node.is(&[ArrayExpression, ObjectExpression, ArrayPattern, ObjectPattern]) => out.square_comma.add(comma),
                ")" if node.is(&[CallExpression, NewExpression, FormalParameters]) => out.round_comma.add(comma),
                _ => {}
            }
        }
        for (i, token) in raw.iter().enumerate() {
            let word = word(i);
            if token.tag == TokenTag::StringLiteral && free(word) && attributes.get(i) == Some(&false) {
                out.single.add(word.starts_with('\''));
            }
            let name = |i: usize| raw.get(i).is_some_and(|t| t.tag.is_identifier_like());
            if word == "=>" && i > 0 && name(i - 1) {
                out.bare_arrow.add(true);
            } else if word == "=>" && is_bracketed_name(raw, text, i) {
                out.bare_arrow.add(false);
            }
        }
        out
    }
}

/// `(a)` comes before the arrow at `i`.
fn is_bracketed_name(raw: &[Raw], text: &str, i: usize) -> bool {
    let word = |i: usize| raw.get(i).and_then(|t| text.get(t.start..t.end)).unwrap_or_default();
    i >= 3 && word(i - 1) == ")" && word(i - 3) == "(" && raw.get(i - 2).is_some_and(|t| t.tag.is_identifier_like())
}

fn pick<T>(yes: bool, a: T, b: T) -> T {
    if yes { a } else { b }
}

/// A piece of the text as it is compared.
struct Piece<'t> {
    word: Cow<'t, str>,
    at: usize,
}

/// A text that has been read: what has to be the same before and after.
struct Script<'t> {
    pieces: Vec<Piece<'t>>,
    /// The kind of every part of the syntax, and the pieces it goes over.
    parts: Vec<(u8, usize, usize)>,
    comments: Vec<(String, usize)>,
    source: SourceType,
    habits: Habits,
}

pub(super) fn same(old: &str, new: &str, code: Code, style: &Style) -> Result<(), Trouble> {
    let language = language(code, style);
    let before = read(old, language)?;
    let after = read(new, language).map_err(|_| Trouble::nowhere(CHANGED))?;
    let differs = before.pieces.iter().zip(&after.pieces).find(|(a, b)| a.word != b.word).map(|(a, _)| a.at);
    if let Some(at) = differs.or((before.pieces.len() != after.pieces.len()).then_some(old.len())) {
        return Err(Trouble::at(at, CHANGED));
    }
    if before.parts != after.parts {
        let part = before.parts.iter().zip(&after.parts).find(|(a, b)| a != b).map_or(0, |(a, b)| a.1.min(b.1));
        return Err(Trouble::at(before.pieces.get(part).map_or(0, |p| p.at), CHANGED));
    }
    same_comments(&before.comments, &after.comments)
}

fn read(text: &str, language: Lang) -> Result<Script<'_>, Trouble> {
    // What has `import` in it is a module, and other things are only allowed outside of one.
    let first = read_as(text, language, SourceType::Unambiguous);
    if first.is_ok() {
        return first;
    }
    [SourceType::Module, SourceType::CommonJs].into_iter().find_map(|source| read_as(text, language, source).ok()).map_or(first, Ok)
}

fn read_as(text: &str, language: Lang, source: SourceType) -> Result<Script<'_>, Trouble> {
    let memory = Allocator::default();
    let options = Options { source_type: source, lang: language, ..Options::default() };
    let read = Parser::init(&memory, text, options, TokenParserConfig).parse();
    if let Some(error) = read.diagnostics.iter().find(|d| d.severity == Severity::Error) {
        return Err(Trouble::at(error.span.start as usize, sentence(&error.message)));
    }
    let raw: Vec<Raw> =
        read.tokens.iter().map(|t| Raw { tag: t.tag(), start: t.start() as usize, end: t.end() as usize }).filter(|t| t.end > t.start).collect();
    let nodes = nodes(&read.ast, text).ok_or_else(|| Trouble::nowhere("this code cannot be compared"))?;
    let spans: Vec<(usize, usize)> = read.ast.comments().iter().map(|c| (c.span.start as usize, c.span.end as usize)).collect();
    nothing_left_out(text, &raw, &spans)?;
    // They can change places with each other around a bracket.
    let mut comments: Vec<(String, usize)> = spans.iter().map(|(a, b)| (lines_without_margin(text.get(*a..*b).unwrap_or_default()), *a)).collect();
    comments.sort();
    let pieces = pieces(text, &raw, &nodes);
    Ok(Script { parts: parts(text, &raw, &pieces, &nodes), pieces, comments, source, habits: Habits::of(text, &raw, &nodes) })
}

struct Raw {
    tag: TokenTag,
    start: usize,
    end: usize,
}

struct Node {
    kind: u8,
    start: usize,
    end: usize,
}

impl Node {
    fn is(&self, kinds: &[NodeKind]) -> bool {
        kinds.iter().any(|k| *k as u8 == self.kind)
    }
}

/// The kind and the place of every part of the syntax. SWC gives them away in the form its JavaScript side
/// reads: ten numbers, then the places in units of UTF-16, then a byte for each kind.
fn nodes(ast: &AstCtx, text: &str) -> Option<Vec<Node>> {
    let units = text.encode_utf16().count();
    let mut bytes = vec![0u8; buffer_size(ast, &[])];
    serialize_into(ast, &[], &mut bytes, units);
    let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    let count = number(0)?;
    let mut places = Vec::new();
    if units != text.len() {
        places.reserve(units + 1);
        for (at, c) in text.char_indices() {
            (0..c.len_utf16()).for_each(|_| places.push(at));
        }
        places.push(text.len());
    }
    let place = |at: usize| if places.is_empty() { Some(at) } else { places.get(at).copied() };
    const HEAD: usize = 40;
    (0..count)
        .map(|i| {
            let (start, end) = (place(number(HEAD + 8 * i)?)?, place(number(HEAD + 8 * i + 4)?)?);
            Some(Node { kind: *bytes.get(HEAD + 8 * count + i)?, start, end })
        })
        .collect()
}

/// Between the pieces and the comments is only white space.
fn nothing_left_out(text: &str, raw: &[Raw], comments: &[(usize, usize)]) -> Result<(), Trouble> {
    let mut spans: Vec<(usize, usize)> = raw.iter().map(|t| (t.start, t.end)).chain(comments.iter().copied()).collect();
    spans.sort_unstable();
    let mut at = if text.starts_with("#!") { text.find('\n').unwrap_or(text.len()) } else { 0 };
    for (start, end) in spans.into_iter().chain([(text.len(), text.len())]) {
        let blank = text.get(at..start.max(at)).is_some_and(|t| t.chars().all(|c| c.is_whitespace() || c == '\u{feff}'));
        if !blank {
            return Err(Trouble::at(at, "this code cannot be read"));
        }
        at = at.max(end);
    }
    Ok(())
}

/// The pieces without those that mean nothing.
fn pieces<'t>(text: &'t str, raw: &[Raw], nodes: &[Node]) -> Vec<Piece<'t>> {
    let word = |i: usize| raw.get(i).and_then(|t| text.get(t.start..t.end)).unwrap_or_default();
    let mut role = roles(text, raw, nodes);
    let mut open: Vec<usize> = Vec::new();
    for i in 0..raw.len() {
        let before = i.checked_sub(1).map_or("", word);
        let inside = open.last().copied();
        match word(i) {
            "(" | "[" | "{" | "${" => open.push(i),
            ")" | "]" | "}" => _ = open.pop(),
            // The two in the head of a `for` have a meaning.
            ";" if inside.is_none_or(|o| word(o) != "(" || o == 0 || word(o - 1) != "for" && word(o - 1) != "await") => {
                set(&mut role, i, Role::Nothing)
            }
            "," if inside.is_some_and(|o| role.get(o) == Some(&Role::Members)) => set(&mut role, i, Role::Nothing),
            "," if matches!(word(i + 1), ")" | "]" | "}" | ">") && !matches!(before, "," | "[") => set(&mut role, i, Role::Nothing),
            "|" | "&" if !ends_type(before) => set(&mut role, i, Role::Nothing),
            _ => {}
        }
    }
    let mut out = Vec::with_capacity(raw.len());
    if text.starts_with("#!") {
        let line = text.lines().next().unwrap_or_default();
        out.push(Piece { word: line.trim_end().into(), at: 0 });
    }
    for (token, (i, role)) in raw.iter().zip(role.into_iter().enumerate()) {
        let (old, at) = (word(i), token.start);
        match role {
            Role::Nothing => {}
            Role::Space => space(&mut out, at),
            _ if token.tag == TokenTag::JsxText => jsx_text(&mut out, old, at),
            _ => out.push(Piece { word: plain(token.tag, old), at }),
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Plain,
    /// It can be there or not.
    Nothing,
    /// The space that `{" "}` stands for.
    Space,
    /// The `{` around the members of a type, between which commas are as good as semicolons.
    Members,
}

fn set(roles: &mut [Role], i: usize, role: Role) {
    roles.get_mut(i).into_iter().for_each(|r| *r = role);
}

fn roles(text: &str, raw: &[Raw], nodes: &[Node]) -> Vec<Role> {
    let word = |i: usize| raw.get(i).and_then(|t| text.get(t.start..t.end)).unwrap_or_default();
    use NodeKind::{JsxExpressionContainer, NewExpression, ParenthesizedExpression, TsInterfaceBody, TsParenthesizedType, TsTypeLiteral};
    let mut out = vec![Role::Plain; raw.len()];
    for node in nodes.iter().filter(|n| n.end > n.start) {
        let first = raw.partition_point(|t| t.start < node.start);
        let last = raw.partition_point(|t| t.start < node.end).saturating_sub(1);
        if node.is(&[ParenthesizedExpression, TsParenthesizedType]) && word(first) == "(" && word(last) == ")" {
            set(&mut out, first, Role::Nothing);
            set(&mut out, last, Role::Nothing);
        } else if node.is(&[NewExpression]) && last > first + 1 && word(last) == ")" && word(last - 1) == "(" {
            // `new A` is `new A()`.
            set(&mut out, last - 1, Role::Nothing);
            set(&mut out, last, Role::Nothing);
        } else if node.is(&[TsTypeLiteral, TsInterfaceBody]) {
            set(&mut out, first, Role::Members);
        } else if node.is(&[JsxExpressionContainer]) && last == first + 2 && raw.get(first + 1).is_some_and(|t| t.tag == TokenTag::StringLiteral) {
            let blank = word(first + 1).trim_matches(['"', '\'']).chars().all(|c| c == ' ');
            let attribute = first > 0 && word(first - 1) == "=";
            // `{" "}` is a space, and `a={"b"}` is `a="b"`.
            for i in [first, last] {
                if attribute || blank {
                    set(&mut out, i, Role::Nothing);
                }
            }
            if blank && !attribute && word(first + 1).len() > 2 {
                set(&mut out, first + 1, Role::Space);
            }
        }
    }
    // `(a) => b` is `a => b`.
    for i in 3..raw.len() {
        if word(i) == "=>" && is_bracketed_name(raw, text, i) {
            set(&mut out, i - 1, Role::Nothing);
            set(&mut out, i - 3, Role::Nothing);
        }
    }
    out
}

/// A type can end with this word, so that a `|` behind it stands between two.
fn ends_type(word: &str) -> bool {
    let keyword =
        matches!(word, "extends" | "as" | "satisfies" | "keyof" | "typeof" | "is" | "in" | "return" | "readonly" | "infer" | "unique" | "=>" | "");
    !keyword
        && word.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | ')' | ']' | '}' | '>' | '"' | '\'' | '`' | '!' | '/' | '+' | '-'))
}

fn space(out: &mut Vec<Piece>, at: usize) {
    if out.last().is_none_or(|p| p.word != " ") {
        out.push(Piece { word: " ".into(), at });
    }
}

/// The words of the text between tags. White space with a line break in it means nothing at its ends.
fn jsx_text<'t>(out: &mut Vec<Piece<'t>>, text: &'t str, at: usize) {
    let blank = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    let body = text.trim_matches(blank);
    let counts = |space: &str| !space.is_empty() && !space.contains('\n');
    if body.is_empty() {
        if counts(text) {
            space(out, at);
        }
        return;
    }
    let before = text.len() - text.trim_start_matches(blank).len();
    if counts(text.get(..before).unwrap_or_default()) {
        space(out, at);
    }
    for (i, word) in body.split(blank).filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            space(out, at);
        }
        out.push(Piece { word: word.into(), at });
    }
    if counts(text.get(before + body.len()..).unwrap_or_default()) {
        space(out, at);
    }
}

/// A string with quotes of one kind, a number in its shortest form, and anything else as it is.
fn plain(tag: TokenTag, word: &str) -> Cow<'_, str> {
    match tag {
        TokenTag::StringLiteral => {
            let body = word.get(1..word.len().saturating_sub(1)).unwrap_or_default();
            Cow::Owned(format!("\"{}\"", without_escaped_quotes(body).replace("&quot;", "\"").replace("&apos;", "'")))
        }
        _ if tag.is_numeric_literal() => {
            let word = word.to_ascii_lowercase().replace("e+", "e");
            if word.starts_with("0x") || !word.contains('.') {
                return Cow::Owned(word);
            }
            let (body, power) = word.split_once('e').map_or((word.as_str(), None), |(a, b)| (a, Some(b)));
            let body = body.trim_end_matches('0').trim_end_matches('.');
            let zero = if body.starts_with('.') || body.is_empty() { "0" } else { "" };
            Cow::Owned(format!("{zero}{body}{}", power.map(|p| format!("e{p}")).unwrap_or_default()))
        }
        TokenTag::RegexLiteral => {
            // The letters behind it can stand in any order.
            let Some((body, flags)) = word.rsplit_once('/') else { return Cow::Borrowed(word) };
            let mut flags: Vec<char> = flags.chars().collect();
            flags.sort_unstable();
            Cow::Owned(format!("{body}/{}", flags.into_iter().collect::<String>()))
        }
        _ => Cow::Borrowed(word),
    }
}

/// The parts of the syntax with the pieces they go over, in an order of their own.
fn parts(text: &str, raw: &[Raw], pieces: &[Piece], nodes: &[Node]) -> Vec<(u8, usize, usize)> {
    use NodeKind::{
        EmptyStatement, FormalParameters, JsxEmptyExpression, JsxExpressionContainer, JsxText, LogicalExpression, ParenthesizedExpression, Program,
        StringLiteral, TemplateElement, TsIntersectionType, TsParenthesizedType, TsUnionType,
    };
    let silent = [
        EmptyStatement,
        FormalParameters,
        JsxEmptyExpression,
        JsxExpressionContainer,
        JsxText,
        ParenthesizedExpression,
        Program,
        StringLiteral,
        TemplateElement,
        TsParenthesizedType,
    ];
    let place = |at: usize| pieces.partition_point(|p| p.at < at);
    let mut found: Vec<(&Node, usize, usize)> =
        nodes.iter().filter(|n| !n.is(&silent)).map(|n| (n, place(n.start), place(n.end))).filter(|n| n.2 > n.1).collect();
    // What is around something comes first, so a statement before the chain it consists of.
    found.sort_unstable_by_key(|(n, start, end)| (*start, usize::MAX - end, n.is(&[LogicalExpression])));
    let mut out = Vec::with_capacity(found.len());
    let mut around: Vec<(usize, &str)> = Vec::new();
    for (node, start, end) in found {
        while around.last().is_some_and(|(stop, _)| *stop < end || *stop <= start) {
            around.pop();
        }
        let alone = || !pieces.get(start..end).unwrap_or_default().iter().any(|p| p.word == "|" || p.word == "&");
        if node.is(&[TsUnionType, TsIntersectionType]) && alone() {
            continue;
        }
        let operator = if node.is(&[LogicalExpression]) { logical_operator(text, raw, node) } else { "" };
        // `a && (b && c)` is `a && b && c`.
        let goes_on = !operator.is_empty() && around.last().is_some_and(|(_, o)| *o == operator);
        around.push((end, operator));
        if !goes_on {
            out.push((node.kind, start, end));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The operator that a chain of `&&`, `||` or `??` is made with.
fn logical_operator<'t>(text: &'t str, raw: &[Raw], node: &Node) -> &'t str {
    let first = raw.partition_point(|t| t.start < node.start);
    let mut depth = 0usize;
    let mut found = "";
    for token in raw.iter().skip(first).take_while(|t| t.start < node.end) {
        match text.get(token.start..token.end).unwrap_or_default() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            word @ ("||" | "??") if depth == 0 => return word,
            word @ "&&" if depth == 0 => found = word,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader with a fault could pass over a part of the text without a word, and then that part would not
    /// be compared.
    #[test]
    fn what_the_reader_passes_over_is_refused() {
        let text = "a = 'b' /* c */ d";
        let tokens =
            |spans: &[(usize, usize)]| spans.iter().map(|&(start, end)| Raw { tag: TokenTag::StringLiteral, start, end }).collect::<Vec<_>>();
        let all = tokens(&[(0, 1), (2, 3), (4, 7), (16, 17)]);
        assert_eq!(nothing_left_out(text, &all, &[(8, 15)]), Ok(()));
        assert_eq!(nothing_left_out(text, &all, &[]), Err(Trouble::at(7, "this code cannot be read")), "the comment");
        let without_d = tokens(&[(0, 1), (2, 3), (4, 7)]);
        assert_eq!(nothing_left_out(text, &without_d, &[(8, 15)]), Err(Trouble::at(15, "this code cannot be read")));
    }
}
