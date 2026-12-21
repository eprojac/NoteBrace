//! HTML, laid out by markup_fmt, with the styles and the scripts in it laid out by the others.

use std::borrow::Cow;
use std::path::Path;

use markup_fmt::config::{FormatOptions, LanguageOptions, LayoutOptions, Quotes};
use markup_fmt::{FormatError, Hints, Language};

use super::markup::{Kind, Piece, is_space, is_void, pieces, too_deep, unquoted};
use super::templates::Page;
use super::{CHANGED, Code, Style, Trouble, Votes, css, ends, lines_without_margin, script, sentence};

pub(super) fn checked(text: &str, style: &Style) -> Result<String, Trouble> {
    let page = Page::of(text)?;
    let text = page.text.as_str();
    too_deep(&pieces(text, false)?, false)?;
    let new = format(text, style).and_then(|new| same_page(text, &new, style).map(|()| new));
    let fits = |new: &String| same_page(text, new, style).is_ok();
    let new = new.or_else(|trouble| with_all_ends(text, style).filter(fits).or_else(|| unclosed(text, style).filter(fits)).ok_or(trouble));
    new.map(|new| page.put_back(&new))
}

/// A page may leave out some of the closing tags, which markup_fmt cannot read.
fn with_all_ends(text: &str, style: &Style) -> Option<String> {
    let (full, new) = ends::put(text)?;
    ends::take_out(&format(&full, style).ok()?, &new)
}

/// Another library reads nearly everything, but it takes care of less.
fn unclosed(text: &str, style: &Style) -> Option<String> {
    let options = lax_markup::configuration::Configuration {
        line_width: u32::try_from(style.line).ok()?,
        use_tabs: style.tabs,
        indent_width: u8::try_from(style.width).ok()?,
        ..lax_markup::configuration::resolve_config(Default::default(), &Default::default()).config
    };
    let new = lax_markup::format_text(Path::new("a.html"), text, &options).ok()?;
    Some(new.unwrap_or_else(|| text.into()))
}

fn format(text: &str, style: &Style) -> Result<String, Trouble> {
    let parts = pieces(text, false)?;
    let options = FormatOptions {
        layout: LayoutOptions { print_width: style.line, use_tabs: style.tabs, indent_width: style.width, ..LayoutOptions::default() },
        language: habits(&parts),
    };
    // What the others have laid out is put in afterwards: the lines of a long text in a script must not
    // move, and what cannot be laid out stays as it is.
    let mark = (0..).map(|n| format!("inserted_{n}_")).find(|m| !text.contains(m)).unwrap_or_default();
    let mut inserted: Vec<Insert> = Vec::new();
    let new = markup_fmt::format_text(text, Language::Html, &options, |code, hints| {
        if hints.attr {
            // The value of an attribute stays. An error says so for those that hold a script.
            return if hints.ext == "css" { Ok(Cow::Borrowed(code)) } else { Err(std::fmt::Error.into()) };
        }
        let insert = Insert::of(code, &hints, style);
        inserted.push(insert);
        Ok(Cow::Owned(format!("{mark}{}", inserted.len() - 1)))
    });
    let new = new.map_err(|error| {
        // Our own errors are only about attributes, and those it leaves as they are then.
        let FormatError::Syntax(error) = error else { return Trouble::nowhere(CHANGED) };
        Trouble::at(error.pos, sentence(&error.kind.to_string()))
    })?;
    Ok(put_in(&new, &mark, &inserted, style))
}

fn habits(parts: &[Piece]) -> LanguageOptions {
    let mut single = Votes::default();
    for value in parts.iter().filter(|p| p.kind == Kind::Open).flat_map(Piece::attributes).filter_map(|a| a.value) {
        if value.starts_with(['"', '\'']) {
            single.add(value.starts_with('\''));
        }
    }
    // Whether what is in a script or a style stands one step further in than its tag.
    let indented = |name: &str| {
        let mut votes = Votes::default();
        for [open, inside] in parts.windows(2).filter_map(|w| <&[Piece; 2]>::try_from(w).ok()) {
            if inside.kind != Kind::Raw || !open.name().eq_ignore_ascii_case(name) {
                continue;
            }
            let Some(line) = inside.raw.lines().skip(1).find(|l| !l.trim().is_empty()) else { continue };
            let margin = |line: &str| line.len() - line.trim_start().len();
            votes.add(margin(line) > margin(inside.raw.lines().next_back().unwrap_or_default()));
        }
        votes.result(true)
    };
    LanguageOptions {
        quotes: if single.result(false) { Quotes::Single } else { Quotes::Double },
        script_indent: indented("script"),
        style_indent: indented("style"),
        ..LanguageOptions::default()
    }
}

/// Code in the page.
struct Insert {
    old: String,
    /// It stays as it is without this.
    new: Option<String>,
    code: Code,
}

impl Insert {
    fn of(old: &str, hints: &Hints, style: &Style) -> Self {
        let code = match hints.ext {
            "css" => Code::Css,
            "scss" => Code::Scss,
            "less" => Code::Less,
            "js" | "mjs" => Code::JavaScript,
            "jsx" => Code::Jsx,
            "ts" | "mts" => Code::TypeScript,
            "tsx" => Code::Tsx,
            _ => return Self { old: old.into(), new: None, code: Code::Html },
        };
        let style = Style { line: hints.print_width.max(40), path: None, ..style.clone() };
        let sheet = matches!(code, Code::Css | Code::Scss | Code::Less);
        // An old way to hide a script from a program that does not know it.
        let hidden = old.trim_start().starts_with("<!--");
        let new = if sheet { css::checked(old, code, &style) } else { script::checked(old, code, &style) };
        Self { old: old.into(), new: new.ok().filter(|_| !hidden), code }
    }
}

/// Puts the code where its mark is, with the margin of the mark.
fn put_in(page: &str, mark: &str, inserted: &[Insert], style: &Style) -> String {
    let mut out = String::with_capacity(page.len());
    let mut from = 0;
    for (at, _) in page.match_indices(mark) {
        let rest = page.get(at + mark.len()..).unwrap_or_default();
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let Some(insert) = rest.get(..digits).and_then(|n| n.parse().ok()).and_then(|n: usize| inserted.get(n)) else { continue };
        let before = page.get(from..at).unwrap_or_default();
        from = at + mark.len() + digits;
        match &insert.new {
            Some(new) => {
                let margin = before.rsplit('\n').next().unwrap_or_default();
                out.push_str(before);
                push_lines(&mut out, new.trim_end(), margin, script::lines_in_texts(new, insert.code, style));
            }
            None => {
                // Without the lines that were made around it.
                out.push_str(before.trim_end_matches(is_space));
                out.push_str(&insert.old);
                from += page.get(from..).map_or(0, |rest| rest.len() - rest.trim_start_matches(is_space).len());
            }
        }
    }
    out.push_str(page.get(from..).unwrap_or_default());
    out
}

/// Moves lines to the right, but for those that begin inside of a text.
fn push_lines(out: &mut String, code: &str, margin: &str, fixed: Vec<usize>) {
    for (i, line) in code.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            if !line.is_empty() && fixed.binary_search(&i).is_err() {
                out.push_str(margin);
            }
        }
        out.push_str(line);
    }
}

/// What of a page has to be the same before and after.
#[derive(PartialEq, Debug)]
struct Item {
    what: What,
    /// White space before it that can be seen.
    gap: bool,
    at: usize,
}

#[derive(PartialEq, Debug)]
enum What {
    Word(String),
    Tag(String, Vec<(String, Option<String>)>),
    Close(String),
    Comment(String),
    Script(String, Code),
}

pub(super) fn same(old: &str, new: &str, style: &Style) -> Result<(), Trouble> {
    let (before, after) = (Page::of(old)?, Page::of(new).map_err(|_| Trouble::nowhere(CHANGED))?);
    if before.codes == after.codes { same_page(&before.text, &after.text, style) } else { Err(Trouble::nowhere(CHANGED)) }
}

fn same_page(old: &str, new: &str, style: &Style) -> Result<(), Trouble> {
    let before = items(old)?;
    let after = items(new).map_err(|_| Trouble::nowhere(CHANGED))?;
    for (a, b) in before.iter().zip(&after) {
        let same = a.gap == b.gap
            && match (&a.what, &b.what) {
                (What::Script(a, code), What::Script(b, other)) if a != b => code == other && same_script(a, b, *code, style),
                (a, b) => a == b,
            };
        if !same {
            return Err(Trouble::at(a.at, "laying it out would change the page here"));
        }
    }
    if before.len() != after.len() {
        return Err(Trouble::at(before.get(after.len()).map_or(old.len(), |i| i.at), "laying it out would change the page here"));
    }
    Ok(())
}

fn same_script(old: &str, new: &str, code: Code, style: &Style) -> bool {
    match code {
        Code::Css | Code::Scss | Code::Less => css::same(old, new, code).is_ok(),
        _ => script::same(old, new, code, &Style { path: None, ..style.clone() }).is_ok(),
    }
}

fn items(text: &str) -> Result<Vec<Item>, Trouble> {
    let mut out: Vec<Item> = Vec::new();
    let mut exact = 0usize;
    // White space shows between two things in a line, so not beside a paragraph and the like.
    let (mut space, mut visible) = (false, false);
    let mut inside: Option<Piece> = None;
    for piece in pieces(text, false)? {
        let name = || piece.name().to_ascii_lowercase();
        let mut push = |what, gap, at| out.push(Item { what, gap, at });
        match piece.kind {
            Kind::Text if exact > 0 => push(What::Word(piece.raw.into()), false, piece.at),
            Kind::Text => {
                for (i, word) in piece.raw.split(is_space).enumerate() {
                    if word.is_empty() {
                        space = true;
                        continue;
                    }
                    push(What::Word(word.into()), (space || i > 0) && visible, piece.at);
                    (space, visible) = (false, true);
                }
                space |= piece.raw.ends_with(is_space);
            }
            Kind::Comment => push(What::Comment(lines_without_margin(piece.raw)), false, piece.at),
            Kind::Other => push(
                What::Word(piece.raw.split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").to_ascii_lowercase()),
                false,
                piece.at,
            ),
            Kind::Raw => push(raw(inside, piece.raw), false, piece.at),
            Kind::Open | Kind::Close => {
                let name = name();
                let keeps = matches!(name.as_str(), "pre" | "textarea" | "listing");
                let beside = !is_block(&name);
                // What begins and ends a button stands at its edge, with white space or without.
                let within = beside && !matches!(name.as_str(), "button" | "select" | "meter" | "progress" | "video" | "audio");
                let hidden = matches!(name.as_str(), "script" | "style" | "template" | "link" | "meta" | "title");
                let opens = piece.kind == Kind::Open && !piece.is_empty_element() && !is_void(&name);
                let gap = space && visible && !hidden && if piece.kind == Kind::Close { within } else { beside };
                if piece.kind == Kind::Close {
                    push(What::Close(name.clone()), gap, piece.at);
                    exact -= usize::from(keeps && exact > 0);
                } else {
                    push(What::Tag(name.clone(), attributes(&piece, &name)), gap, piece.at);
                    if piece.is_empty_element() && !is_void(&name) {
                        push(What::Close(name.clone()), false, piece.at);
                    } else {
                        exact += usize::from(keeps);
                    }
                }
                if !hidden {
                    (space, visible) = (false, if opens { within } else { beside });
                }
            }
        }
        inside = Some(piece);
    }
    Ok(out)
}

/// The inside of a script, a style or a text field.
fn raw(tag: Option<Piece>, inside: &str) -> What {
    let Some(tag) = tag else { return What::Word(inside.into()) };
    let kind = tag.attribute("type").unwrap_or_default().to_ascii_lowercase();
    let code = match (tag.name().to_ascii_lowercase().as_str(), tag.attribute("lang").unwrap_or_default()) {
        ("style", "scss") => Code::Scss,
        ("style", "less") => Code::Less,
        ("style", _) => Code::Css,
        ("script", "ts") => Code::TypeScript,
        ("script", "tsx") => Code::Tsx,
        ("script", _) if kind.is_empty() || kind == "module" || kind.ends_with("script") => Code::JavaScript,
        ("title", _) => return What::Word(inside.split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")),
        ("script", _) => return What::Word(lines_without_margin(inside.trim())),
        _ => return What::Word(inside.into()),
    };
    What::Script(inside.trim().into(), code)
}

fn attributes(piece: &Piece, tag: &str) -> Vec<(String, Option<String>)> {
    let value = |name: &str, value: &str| {
        let plain = unquoted(value).replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&apos;", "'");
        let words = |plain: &str| plain.split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        match name.to_ascii_lowercase().as_str() {
            // Words between which any white space is the same.
            "class" | "rel" | "style" | "sizes" | "srcset" | "media" => words(&plain),
            "accept" if tag == "input" => words(&plain.replace(',', " , ")),
            _ => plain,
        }
    };
    piece.attributes().into_iter().map(|a| (a.name.into(), a.value.map(|v| value(a.name, v)))).collect()
}

/// Beside its tags white space is not shown.
fn is_block(name: &str) -> bool {
    const BLOCK: &str = " html head body base link meta script style title template noscript \
        address article aside blockquote center dd details dialog dir div dl dt fieldset figcaption figure footer form frameset frame \
        h1 h2 h3 h4 h5 h6 header hgroup hr li legend main menu nav ol optgroup option p pre search section summary ul \
        table caption colgroup col tbody td tfoot th thead tr br datalist source track param area map \
        defs desc g path rect circle ellipse line polygon polyline use symbol lineargradient radialgradient stop clippath mask \
        filter marker pattern metadata text image animate animatetransform animatemotion fegaussianblur feoffset feblend feflood fecomposite \
        fecolormatrix femerge femergenode foreignobject ";
    BLOCK.split_ascii_whitespace().any(|b| b == name)
}
