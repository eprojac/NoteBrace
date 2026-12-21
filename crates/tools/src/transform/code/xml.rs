//! XML, laid out by our own means: every element that only holds other elements has them in lines of their
//! own. An element with text in it stays as it is, because white space belongs to the text there.

use super::markup::{Attribute, Kind, Piece, is_space, pieces, too_deep};
use super::{Style, Trouble, lines_without_margin};

pub(super) fn checked(text: &str, style: &Style) -> Result<String, Trouble> {
    too_deep(&pieces(text, true)?, true)?;
    let new = format(text, style)?;
    same(text, &new)?;
    Ok(new)
}

/// A piece, and what was found out about its place.
struct Part<'t> {
    piece: Piece<'t>,
    depth: usize,
    /// It is in an element with text, or is the end of one.
    fixed: bool,
}

/// Elements that stand in a line of text in pages and pictures. Where nothing is between them and what is
/// beside them, a space would show. Elsewhere these names can mean anything.
const IN_TEXT: &str = "a b big br em font i small span strike strong sub sup tspan tt u";

fn shows_text(pieces: &[Piece]) -> bool {
    let mut tags = pieces.iter().filter(|p| p.kind == Kind::Open).peekable();
    let root = tags.peek().map_or("", |p| p.name());
    let spaces = ["www.w3.org/1999/xhtml", "www.w3.org/2000/svg"];
    // The texts of an Android app are in `resources`.
    matches!(root, "html" | "svg" | "resources") || tags.any(|tag| spaces.iter().any(|s| tag.raw.contains(s)))
}

fn parts(text: &str) -> Result<Vec<Part<'_>>, Trouble> {
    let pieces = pieces(text, true)?;
    let fixed = fixed(&pieces)?;
    let mut depth = 0usize;
    let mut out = Vec::with_capacity(pieces.len());
    for (piece, fixed) in pieces.into_iter().zip(fixed) {
        if matches!(piece.kind, Kind::Open | Kind::Close) && !is_clean(&piece) {
            return Err(Trouble::at(piece.at, "there is something in this tag that is no attribute"));
        }
        if piece.kind == Kind::Close {
            depth -= 1;
        }
        out.push(Part { piece, depth, fixed });
        if piece.kind == Kind::Open && !piece.is_empty_element() {
            depth += 1;
        }
    }
    Ok(out)
}

/// A tag has nothing but a name and attributes in it.
fn is_clean(tag: &Piece) -> bool {
    let end = if tag.is_empty_element() { 2 } else { 1 };
    let mut rest = tag.raw.trim_start_matches(['<', '/']).get(tag.name().len()..).unwrap_or_default();
    rest = rest.get(..rest.len().saturating_sub(end)).unwrap_or_default();
    let attributes = if tag.kind == Kind::Open { tag.attributes() } else { Vec::new() };
    for attribute in attributes {
        let Some(value) = attribute.value.filter(|v| v.len() > 1 && v.starts_with(['"', '\''])) else { return false };
        let body = rest.trim_start_matches(is_space).strip_prefix(attribute.name).map(|r| r.trim_start_matches(is_space));
        let Some(behind) = body.and_then(|r| r.strip_prefix('=')?.trim_start_matches(is_space).strip_prefix(value)) else { return false };
        rest = behind;
    }
    rest.chars().all(is_space)
}

/// For every piece whether it stays just where it is behind the one before. Finds tags that do not match.
fn fixed(pieces: &[Piece]) -> Result<Vec<bool>, Trouble> {
    struct Element {
        open: usize,
        fixed: bool,
        children: bool,
    }
    let mut out = vec![false; pieces.len()];
    let mut open: Vec<Element> = Vec::new();
    let shows_text = shows_text(pieces);
    for (i, piece) in pieces.iter().enumerate() {
        let in_text = || shows_text && IN_TEXT.split(' ').any(|n| n == piece.name().rsplit(':').next().unwrap_or_default());
        let touches = |n: Option<usize>| n.and_then(|n| pieces.get(n)).is_some_and(|p| !p.is_blank()) && in_text();
        match piece.kind {
            Kind::Close => {
                let Some(element) = open.pop() else {
                    return Err(Trouble::at(piece.at, format!("there is no open {} element to close", piece.name())));
                };
                let Some(tag) = pieces.get(element.open) else { continue };
                if tag.name() != piece.name() {
                    return Err(Trouble::at(tag.at, format!("the {} element is never closed", tag.name())));
                }
                // White space alone can be what the element says.
                if element.fixed || !element.children {
                    out.get_mut(element.open + 1..=i).unwrap_or_default().fill(true);
                }
                open.last_mut().into_iter().for_each(|parent| parent.fixed |= touches(Some(i + 1)));
            }
            Kind::Open => {
                if let Some(parent) = open.last_mut() {
                    parent.children = true;
                    parent.fixed |= touches(i.checked_sub(1)) || piece.is_empty_element() && touches(Some(i + 1));
                }
                if !piece.is_empty_element() {
                    let keep = piece.attribute("xml:space").is_some_and(|v| v == "preserve");
                    open.push(Element { open: i, fixed: keep, children: false });
                }
            }
            Kind::Comment => open.last_mut().into_iter().for_each(|parent| parent.children = true),
            Kind::Other if !piece.raw.starts_with("<![CDATA[") => {}
            _ if piece.is_blank() => {}
            _ => match open.last_mut() {
                Some(parent) => parent.fixed = true,
                None if piece.raw == "\u{feff}" => {}
                None => return Err(Trouble::at(piece.at, "this text is outside of all elements")),
            },
        }
    }
    match open.last().and_then(|element| pieces.get(element.open)) {
        Some(tag) => Err(Trouble::at(tag.at, format!("the {} element is never closed", tag.name()))),
        None => Ok(out),
    }
}

fn format(text: &str, style: &Style) -> Result<String, Trouble> {
    let parts = parts(text)?;
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut lines = 0;
    for part in &parts {
        let piece = &part.piece;
        if part.fixed {
            out.push_str(piece.raw);
            lines = 0;
            continue;
        }
        if piece.is_blank() {
            lines = piece.raw.matches('\n').count();
            continue;
        }
        let margin = style.margin(part.depth * style.width);
        // A comment behind something stays in its line.
        let behind = piece.kind == Kind::Comment && lines == 0 && !out.is_empty();
        if behind {
            out.push_str(if text.get(..piece.at).is_some_and(|t| t.ends_with(is_space)) { " " } else { "" });
        } else if !out.is_empty() {
            out.push_str(if lines > 1 { "\n\n" } else { "\n" });
            out.push_str(&margin);
        }
        lines = 0;
        match piece.kind {
            Kind::Open => push_tag(&mut out, piece, &margin, style),
            Kind::Comment if !behind => push_comment(&mut out, text, piece, &margin, style),
            _ => out.push_str(piece.raw),
        }
    }
    Ok(out)
}

/// The lines of a long comment go to the side as far as its first, which begins a line: one behind something
/// else is not given here.
fn push_comment(out: &mut String, text: &str, piece: &Piece, margin: &str, style: &Style) {
    let before = text.get(..piece.at).unwrap_or_default().rsplit('\n').next().unwrap_or_default();
    let (old, new) = (style.columns(before), style.columns(margin));
    for (i, line) in piece.raw.split('\n').enumerate() {
        if i == 0 {
            out.push_str(line);
            continue;
        }
        out.push('\n');
        let body = line.trim_start_matches([' ', '\t']);
        if !body.trim().is_empty() {
            let columns = style.columns(line.get(..line.len() - body.len()).unwrap_or_default());
            out.push_str(&style.margin((columns + new).saturating_sub(old)));
            out.push_str(body);
        }
    }
}

/// A tag with one space between its attributes, or each group of them in the line it has.
fn push_tag(out: &mut String, piece: &Piece, margin: &str, style: &Style) {
    let attributes = piece.attributes();
    let end = if piece.is_empty_element() { "/>" } else { ">" };
    let space = if piece.is_empty_element() && piece.raw.trim_end_matches("/>").ends_with(is_space) { " " } else { "" };
    let write = |a: &Attribute| a.value.map_or_else(|| a.name.to_string(), |v| format!("{}={v}", a.name));
    let one_line = format!("<{}{}{space}{end}", piece.name(), attributes.iter().map(|a| format!(" {}", write(a))).collect::<String>());
    // Whether the attribute begins a line.
    let begins = |a: &Attribute| {
        let before = piece.raw.get(..a.at).unwrap_or_default();
        before.get(before.trim_end_matches(is_space).len()..).is_some_and(|gap| gap.contains('\n'))
    };
    let broken = attributes.iter().any(begins);
    let long = !broken && attributes.len() > 1 && style.columns(margin) + one_line.chars().count() > style.line && !one_line.contains('\n');
    if !broken && !long {
        return out.push_str(&one_line);
    }
    // The other lines begin below the first attribute, if it stands behind the name.
    let below = if long || attributes.first().is_some_and(begins) {
        format!("{margin}{}", style.margin(style.width))
    } else {
        format!("{margin}{}", " ".repeat(piece.name().chars().count() + 2))
    };
    out.push('<');
    out.push_str(piece.name());
    for attribute in &attributes {
        if long || begins(attribute) {
            out.push('\n');
            out.push_str(&below);
        } else {
            out.push(' ');
        }
        out.push_str(&write(attribute));
    }
    let closing = piece.raw.get(..piece.raw.len() - end.len()).unwrap_or_default();
    if closing.get(closing.trim_end_matches(is_space).len()..).is_some_and(|gap| gap.contains('\n')) {
        out.push('\n');
        out.push_str(margin);
    } else {
        out.push_str(space);
    }
    out.push_str(end);
}

/// Tags, attributes and texts are the same, and white space only differs where it means nothing.
pub(super) fn same(old: &str, new: &str) -> Result<(), Trouble> {
    let telling = |text| -> Result<Vec<(usize, String)>, Trouble> {
        let parts = parts(text)?;
        let mut out = Vec::with_capacity(parts.len());
        for part in parts.iter().filter(|p| p.fixed || !p.piece.is_blank()) {
            out.push((
                part.piece.at,
                match part.piece.kind {
                    Kind::Open => {
                        let attributes: Vec<_> = part.piece.attributes().into_iter().map(|a| (a.name, a.value)).collect();
                        format!("<{} {attributes:?} {}", part.piece.name(), part.piece.is_empty_element())
                    }
                    Kind::Close => format!("</{}", part.piece.name()),
                    Kind::Comment if !part.fixed => lines_without_margin(part.piece.raw),
                    _ => part.piece.raw.into(),
                },
            ));
        }
        Ok(out)
    };
    let (before, after) = (telling(old)?, telling(new)?);
    let differs = before.iter().zip(&after).find(|(a, b)| a.1 != b.1).map(|(a, _)| a.0);
    match differs.or((before.len() != after.len()).then_some(0)) {
        Some(at) => Err(Trouble::at(at, super::CHANGED)),
        None => Ok(()),
    }
}
