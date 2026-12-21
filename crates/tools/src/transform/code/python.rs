//! Python, laid out by the formatter of Ruff.

use ruff_formatter::{IndentStyle, IndentWidth, LineWidth};
use ruff_python_ast::comparable::ComparableStmt;
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::visitor::transformer::{Transformer, walk_stmt};
use ruff_python_ast::{Expr, ModModule, PySourceType, Stmt, StringLiteral, StringLiteralFlags, StringLiteralValue};
use ruff_python_formatter::{PyFormatOptions, QuoteStyle, format_module_source};
use ruff_python_parser::{ParseError, Parsed, parse_module};
use ruff_text_size::{Ranged, TextSize};

use super::{CHANGED, Style, Trouble, same_comments, sentence, too_deep};

pub(super) fn checked(text: &str, style: &Style) -> Result<String, Trouble> {
    too_deep(text, usize::MAX)?;
    let before = read(text)?;
    let stub = style.path.as_ref().and_then(|p| p.extension()).is_some_and(|e| e.eq_ignore_ascii_case("pyi"));
    let options = PyFormatOptions::from_source_type(if stub { PySourceType::Stub } else { PySourceType::Python })
        .with_indent_style(if style.tabs { IndentStyle::Tab } else { IndentStyle::Space })
        .with_indent_width(IndentWidth::try_from(small(style.width)).unwrap_or_default())
        .with_line_width(LineWidth::try_from(u16::try_from(style.line).unwrap_or(u16::MAX).min(320)).unwrap_or_default())
        .with_quote_style(quotes(text, &before));
    // It has been read before, so this is no mistake of the text.
    let new = format_module_source(text, options).map_err(|error| Trouble::nowhere(sentence(&error.to_string())))?.into_code();
    compare(before, text, &new)?;
    Ok(new)
}

fn small(width: usize) -> u8 {
    u8::try_from(width).unwrap_or(u8::MAX)
}

fn read(text: &str) -> Result<Parsed<ModModule>, Trouble> {
    parse_module(text).map_err(|error| trouble(&error))
}

fn trouble(error: &ParseError) -> Trouble {
    Trouble::at(error.location.start().to_usize(), sentence(&error.error.to_string()))
}

/// The quotes that most strings have, of those that could have either.
fn quotes(text: &str, module: &Parsed<ModModule>) -> QuoteStyle {
    let mut single = 0isize;
    // Strings in the `{}` of another have the other quotes.
    let mut inside = 0usize;
    for token in module.tokens() {
        let outer = inside == 0;
        match token.kind() {
            TokenKind::String => {}
            TokenKind::FStringStart | TokenKind::TStringStart => inside += 1,
            TokenKind::FStringEnd | TokenKind::TStringEnd => inside = inside.saturating_sub(1),
            _ => continue,
        }
        if !outer || token.is_triple_quoted_string() {
            continue;
        }
        let word = text.get(token.start().to_usize()..token.end().to_usize()).unwrap_or_default();
        match (word.contains('\''), word.contains('"')) {
            (true, false) => single += 1,
            (false, true) => single -= 1,
            _ => {}
        }
    }
    if single > 0 { QuoteStyle::Single } else { QuoteStyle::Double }
}

pub(super) fn same(old: &str, new: &str) -> Result<(), Trouble> {
    compare(read(old)?, old, new)
}

/// The statements say the same in the same blocks, and the comments are the same.
fn compare(before: Parsed<ModModule>, old: &str, new: &str) -> Result<(), Trouble> {
    let after = read(new).map_err(|_| Trouble::nowhere(CHANGED))?;
    same_comments(&comments(&before, old), &comments(&after, new))?;
    let (mut before, mut after) = (before.into_syntax().body, after.into_syntax().body);
    Plain.visit_body(&mut before);
    Plain.visit_body(&mut after);
    for (a, b) in before.iter().zip(&after) {
        if ComparableStmt::from(a) != ComparableStmt::from(b) {
            return Err(Trouble::at(inner(std::slice::from_ref(a), std::slice::from_ref(b)).map_or(0, |at| at.to_usize()), CHANGED));
        }
    }
    if before.len() == after.len() { Ok(()) } else { Err(Trouble::at(0, CHANGED)) }
}

/// The place of the first statement that differs, in the innermost block that can be found.
fn inner(old: &[Stmt], new: &[Stmt]) -> Option<TextSize> {
    let (a, b) = old.iter().zip(new).find(|(a, b)| ComparableStmt::from(*a) != ComparableStmt::from(*b))?;
    let bodies = match (a, b) {
        (Stmt::FunctionDef(a), Stmt::FunctionDef(b)) => Some((&a.body, &b.body)),
        (Stmt::ClassDef(a), Stmt::ClassDef(b)) => Some((&a.body, &b.body)),
        _ => None,
    };
    bodies.and_then(|(a, b)| inner(a, b)).or(Some(a.start()))
}

/// The comments without the spaces behind the `#`, with their places.
fn comments(module: &Parsed<ModModule>, text: &str) -> Vec<(String, usize)> {
    let all = module.tokens().iter().filter(|t| t.kind() == TokenKind::Comment);
    all.map(|t| {
        let word = text.get(t.start().to_usize()..t.end().to_usize()).unwrap_or_default();
        let body = word.trim_start_matches('#');
        (format!("{} {}", word.len() - body.len(), body.trim()), t.start().to_usize())
    })
    .collect()
}

/// Takes away what may differ: how the lines of a text that explains something are indented, whether `del`
/// has brackets, and whether a string consists of several.
struct Plain;

impl Transformer for Plain {
    fn visit_stmt(&self, statement: &mut Stmt) {
        match statement {
            Stmt::Delete(delete) => {
                if let [Expr::Tuple(tuple)] = delete.targets.as_slice() {
                    delete.targets = tuple.elts.clone();
                }
            }
            Stmt::Expr(alone) => {
                if let Expr::StringLiteral(string) = alone.value.as_mut() {
                    let lines = string.value.to_str().lines().map(str::trim).collect::<Vec<_>>().join("\n");
                    string.value = one_string(lines.trim(), string.value.iter().next());
                }
            }
            _ => {}
        }
        walk_stmt(self, statement);
    }
}

fn one_string(value: &str, like: Option<&StringLiteral>) -> StringLiteralValue {
    let range = like.map(Ranged::range).unwrap_or_default();
    StringLiteralValue::single(StringLiteral { value: value.into(), range, flags: StringLiteralFlags::empty(), node_index: Default::default() })
}
