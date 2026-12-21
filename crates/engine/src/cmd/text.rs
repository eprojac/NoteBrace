use notebrace_text::{Edit, EditKind, Sel, Selections, word_at};
use notebrace_tools::{tag, transform};

use super::{OK, here};
use crate::session::After;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    let case = |id, label, run| CommandSpec::edit(id, label, "Text", run);
    vec![
        case("text.upper", "Upper Case", |s, _| words(s, &|t| Ok(transform::upper(t)))),
        case("text.lower", "Lower Case", |s, _| words(s, &|t| Ok(transform::lower(t)))),
        case("text.title", "Title Case", |s, _| words(s, &|t| Ok(transform::title(t)))),
        case("text.swapCase", "Invert Case", |s, _| words(s, &|t| Ok(transform::swap(t)))),
        case("text.snake", "Change to snake_case", |s, _| words(s, &|t| Ok(transform::snake(t)))),
        case("text.upperSnake", "Change to UPPER_SNAKE_CASE", |s, _| words(s, &|t| Ok(transform::snake(t).to_uppercase()))),
        case("text.camel", "Change to camelCase", |s, _| words(s, &|t| Ok(transform::camel(t)))),
        case("text.kebab", "Change to kebab-case", |s, _| words(s, &|t| Ok(transform::kebab(t)))),
        case("text.pascal", "Change to PascalCase", |s, _| words(s, &|t| Ok(transform::pascal(t)))),
        case("text.encodeBase64", "Encode as Base64", |s, _| words(s, &transform::encode_base64)),
        case("text.decodeBase64", "Decode Base64", |s, _| words(s, &transform::decode_base64)),
        case("text.encodeUrl", "Encode for URLs", |s, _| words(s, &transform::url_encode)),
        case("text.decodeUrl", "Decode from URLs", |s, _| words(s, &transform::url_decode)),
        case("text.encodeHtml", "Encode for HTML", |s, _| words(s, &transform::html_encode)),
        case("text.decodeHtml", "Decode from HTML", |s, _| words(s, &transform::html_decode)),
        case("text.beautify", "Beautify", |s, _| {
            let id = s.current_id()?;
            s.beautify(id, false)
        }),
        case("text.minify", "Minify JSON", |s, _| {
            let id = s.current_id()?;
            s.beautify(id, true)
        }),
        case("text.tabsToSpaces", "Turn Tabs into Spaces", |s, _| indentation(s, false)),
        case("text.spacesToTabs", "Turn Spaces into Tabs", |s, _| indentation(s, true)),
        case("text.insertDate", "Insert Date and Time", |s, a| {
            let format = p::str(a, "format").unwrap_or("%Y-%m-%d %H:%M");
            let mut text = String::new();
            let now = chrono::Local::now();
            if std::fmt::Write::write_fmt(&mut text, format_args!("{}", now.format(format))).is_err() {
                return Err(CmdError::Params("that date format is not understood".into()));
            }
            let id = s.current_id()?;
            super::insert_text(s, id, &text);
            OK
        })
        .params(r#"{"format": "%Y-%m-%d"}"#),
        case("text.closeTag", "Close Tag", |s, _| {
            let (id, view, doc) = here(s)?;
            let before = doc.buffer.slice(0..view.sels.newest().head);
            let tag = tag::close_tag(&before).ok_or_else(|| CmdError::Disabled("no element is open here".into()))?;
            super::insert_text(s, id, &tag);
            OK
        }),
        case("text.wrapWithTag", "Put Tags Around Selection", |s, a| {
            let name = p::str(a, "tag").unwrap_or("p").to_owned();
            let (id, view, doc) = here(s)?;
            let (mut edits, mut carets, mut shift) = (Vec::new(), Vec::new(), 0);
            for x in view.sels.iter() {
                let (text, names) = tag::wrap(&doc.buffer.slice(x.range()), &name);
                let start = x.start() + shift;
                carets.extend(names.into_iter().map(|n| Sel::new(start + n.start, start + n.end)));
                shift += text.len() - x.range().len();
                edits.push(Edit::replace(x.range(), text));
            }
            let sels = Selections::from_vec(carets).unwrap_or_default();
            s.edit(id, edits, After::To(sels), EditKind::Other);
            OK
        })
        .params(r#"{"tag": "p"}"#),
    ]
}

type Change<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// Changes each selection, or the word at each caret.
fn words(s: &mut Session, f: Change) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
    // The last word changed, and where its new text is.
    let (mut word, mut made) = (0..0, 0..0);
    for x in view.sels.iter() {
        let range = if x.is_empty() { word_at(b, x.head, &doc.settings.word_breaks) } else { x.range() };
        // Another caret in a word that is done already.
        if range.start < word.end {
            let to = |o: usize| if o <= word.end { made.start + (o - word.start).min(made.len()) } else { (o as isize + shift) as usize };
            after.push(Sel::new(to(x.anchor), to(x.head)));
            continue;
        }
        let old = b.slice(range.clone());
        let new = f(&old).map_err(CmdError::Failed)?;
        // A text has line breaks of one kind, as pasting gives: what was decoded may have others.
        let new = if new.contains('\r') { new.replace("\r\n", "\n").replace('\r', "\n") } else { new };
        let start = (range.start as isize + shift) as usize;
        (word, made) = (range.clone(), start..start + new.len());
        after.push(if x.is_empty() { Sel::caret(start + (x.head - range.start).min(new.len())) } else { x.with_range(made.clone()) });
        shift += new.len() as isize - old.len() as isize;
        if new != old {
            edits.push(Edit::replace(range, new));
        }
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

/// Rewrites the indentation of the whole text and indents that way from now on.
pub(super) fn indentation(s: &mut Session, tabs: bool) -> CmdResult {
    let (id, _, doc) = here(s)?;
    let (b, width) = (&doc.buffer, doc.indent.width);
    let edits = (0..b.line_count())
        .filter_map(|i| {
            let line = b.line(i);
            let new = if tabs { transform::spaces_to_tabs(&line, width) } else { transform::tabs_to_spaces(&line, width) };
            let mut edit = crate::open::difference(&line, &new)?;
            edit.range = edit.range.start + b.line_start(i)..edit.range.end + b.line_start(i);
            Some(edit)
        })
        .collect();
    s.edit(id, edits, After::Follow, EditKind::Other);
    let (_, doc) = s.current_mut()?;
    doc.indent.tabs = tabs;
    doc.indent_chosen = true;
    OK
}
