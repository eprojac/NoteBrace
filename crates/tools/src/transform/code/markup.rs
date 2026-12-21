//! Takes HTML and XML apart into tags, comments and what is between them.

use super::{TOO_DEEP, Trouble};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Kind {
    Text,
    Comment,
    /// `<a href="b">`, and also `<a/>`.
    Open,
    Close,
    /// The inside of an element in which a `<` means nothing, such as a script.
    Raw,
    /// `<!DOCTYPE ...>`, `<?xml ... ?>` and `<![CDATA[ ... ]]>`.
    Other,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Piece<'t> {
    pub kind: Kind,
    pub raw: &'t str,
    pub at: usize,
}

impl<'t> Piece<'t> {
    /// The name of the tag.
    pub fn name(&self) -> &'t str {
        let name = self.raw.trim_start_matches(['<', '/']);
        name.get(..name.find(|c: char| c.is_whitespace() || matches!(c, '/' | '>')).unwrap_or(name.len())).unwrap_or_default()
    }

    /// It is an element without an inside.
    pub fn is_empty_element(&self) -> bool {
        self.raw.ends_with("/>")
    }

    pub fn is_blank(&self) -> bool {
        self.kind == Kind::Text && self.raw.chars().all(is_space)
    }

    pub fn attributes(&self) -> Vec<Attribute<'t>> {
        let mut out = Vec::new();
        let mut at = 1 + self.name().len();
        loop {
            let rest = self.raw.get(at..).unwrap_or_default();
            let body = rest.trim_start_matches(|c| is_space(c) || c == '/');
            if body.is_empty() || body == ">" {
                return out;
            }
            at += rest.len() - body.len();
            let ends = |(i, c): &(usize, char)| is_space(*c) || matches!(c, '/' | '>') || *c == '=' && *i > 0;
            let (name, tail) = body.split_at(body.char_indices().find(ends).map_or(body.len(), |(i, _)| i));
            let value = tail.trim_start_matches(is_space).strip_prefix('=').map(|t| t.trim_start_matches(is_space));
            let value = value.map(|value| {
                let end = match value.chars().next() {
                    Some(quote @ ('"' | '\'')) => value.get(1..).and_then(|v| v.find(quote)).map_or(value.len(), |n| n + 2),
                    _ => value.find(|c| is_space(c) || c == '>').unwrap_or(value.len()),
                };
                (value.get(..end).unwrap_or_default(), value.len() - end)
            });
            out.push(Attribute { name, value: value.map(|(v, _)| v), at });
            // A name of no letters would never come to an end.
            at = value.map_or(at + name.len().max(1), |(_, left)| self.raw.len() - left);
        }
    }

    pub fn attribute(&self, name: &str) -> Option<&'t str> {
        self.attributes().into_iter().find(|a| a.name.eq_ignore_ascii_case(name)).map(|a| unquoted(a.value.unwrap_or_default()))
    }
}

#[derive(Debug)]
pub(super) struct Attribute<'t> {
    pub name: &'t str,
    /// As it is written, with quotes and all.
    pub value: Option<&'t str>,
    /// The place of the name in the tag.
    pub at: usize,
}

pub(super) fn unquoted(value: &str) -> &str {
    ['"', '\''].into_iter().find_map(|q| value.strip_prefix(q)?.strip_suffix(q)).unwrap_or(value)
}

pub(super) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// Elements of HTML that have no inside.
pub(super) fn is_void(name: &str) -> bool {
    let void = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
    void.iter().any(|v| name.eq_ignore_ascii_case(v))
}

/// All pieces, one behind the other without a gap.
pub(super) fn pieces(text: &str, xml: bool) -> Result<Vec<Piece<'_>>, Trouble> {
    let mut out: Vec<Piece> = Vec::new();
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|r| !r.is_empty()) {
        let raw_inside = out.last().filter(|p| !xml && p.kind == Kind::Open && is_raw(p.name())).map(Piece::name);
        let (kind, length) = match raw_inside {
            Some(name) => (Kind::Raw, raw_end(rest, name).ok_or_else(|| Trouble::at(at, format!("the {name} element is never closed")))?),
            None => piece(rest, xml).map_err(|why| Trouble::at(at, why))?,
        };
        // A piece of text can have a `<` in it that begins nothing.
        match out.last_mut().filter(|p| p.kind == Kind::Text && kind == Kind::Text) {
            Some(last) => last.raw = text.get(last.at..at + length).unwrap_or_default(),
            None => out.push(Piece { kind, raw: rest.get(..length).unwrap_or_default(), at }),
        }
        at += length;
    }
    Ok(out)
}

fn is_raw(name: &str) -> bool {
    ["script", "style", "textarea", "title", "xmp", "plaintext"].iter().any(|r| name.eq_ignore_ascii_case(r))
}

fn raw_end(text: &str, name: &str) -> Option<usize> {
    text.match_indices("</").map(|(i, _)| i).find(|i| text.get(i + 2..i + 2 + name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

fn piece(rest: &str, xml: bool) -> Result<(Kind, usize), &'static str> {
    let until = |end: &str, from: usize| rest.get(from..).and_then(|r| r.find(end)).map(|n| from + n + end.len());
    if rest.starts_with("<!--") {
        return until("-->", 4).map(|n| (Kind::Comment, n)).ok_or("this comment never ends");
    }
    if rest.starts_with("<![CDATA[") && xml {
        return until("]]>", 9).map(|n| (Kind::Other, n)).ok_or("this CDATA section never ends");
    }
    if rest.starts_with("<?") {
        return until("?>", 2).map(|n| (Kind::Other, n)).ok_or("this instruction never ends");
    }
    let named = |from: usize| rest.get(from..).is_some_and(|r| r.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | ':')));
    if rest.starts_with("<!") && named(2) {
        return declaration_end(rest).map(|n| (Kind::Other, n)).ok_or("this declaration never ends");
    }
    if rest.starts_with("</") && named(2) {
        // Nothing but the name is in it, else the `>` belongs to another tag.
        let clean =
            |n: &usize| rest.get(2..*n - 1).is_some_and(|tag| !tag.trim_end_matches(is_space).contains(|c| is_space(c) || matches!(c, '/' | '<')));
        let end = until(">", 2).filter(clean);
        return end.map(|n| (Kind::Close, n)).ok_or("this tag never ends");
    }
    if rest.starts_with('<') && named(1) {
        return tag_end(rest).map(|n| (Kind::Open, n)).ok_or("this tag never ends");
    }
    if xml && rest.starts_with('<') {
        return Err("a tag cannot begin like this");
    }
    Ok((Kind::Text, if rest.starts_with('<') { 1 } else { rest.find('<').unwrap_or(rest.len()) }))
}

/// A `>` in a value does not end the tag.
fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in rest.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') && before == '=' => quote = Some(c),
            None if c == '>' => return Some(i + 1),
            None => {}
        }
        if !is_space(c) {
            before = c;
        }
    }
    None
}

/// `<!DOCTYPE a [ <!ENTITY b "c>"> ]>` has others in it.
fn declaration_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    let mut depth = 0usize;
    let mut skip = 0;
    for (i, c) in rest.char_indices() {
        if i < skip {
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if rest.get(i..).is_some_and(|r| r.starts_with("<!--")) => skip = i + rest.get(i..)?.find("-->")? + 3,
            None => match c {
                '"' | '\'' => quote = Some(c),
                '<' | '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                '>' if depth <= 1 => return Some(i + 1),
                '>' => depth -= 1,
                _ => {}
            },
        }
    }
    None
}

/// Finds an element that is in more others than the program can take.
pub(super) fn too_deep(pieces: &[Piece], xml: bool) -> Result<(), Trouble> {
    const DEEPEST: usize = 250;
    let mut open: Vec<&str> = Vec::new();
    for piece in pieces {
        let name = piece.name();
        // The end of a paragraph or of a row may be left out, so the next one is not in it.
        while !xml && piece.kind == Kind::Open && open.last().is_some_and(|last| super::ends::is_closed_by(last, name)) {
            open.pop();
        }
        match piece.kind {
            Kind::Open if piece.is_empty_element() || !xml && is_void(name) => {}
            Kind::Open if open.len() == DEEPEST => return Err(Trouble::at(piece.at, TOO_DEEP)),
            Kind::Open => open.push(name),
            Kind::Close => {
                if let Some(n) = open.iter().rposition(|n| n.eq_ignore_ascii_case(name)) {
                    open.truncate(n);
                }
            }
            _ => {}
        }
    }
    Ok(())
}
