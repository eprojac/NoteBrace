use std::ops::Range;

use notebrace_text::{
    Edit, EditKind, Sel, Selections, indent_columns, indent_len, is_word_char, next_subword, next_word_end, prev_subword, prev_word_start,
};
use serde_json::{Value, json};

use super::{OK, here, lines_range, touched, whole_rows};
use crate::clipboard::Copied;
use crate::indent;
use crate::request::{PaletteKind, Request};
use crate::session::After;
use crate::view::{MovedOut, Step};
use crate::{CmdError, CmdResult, CommandSpec, Document, Session, View, ViewId, p};

pub fn specs() -> Vec<CommandSpec> {
    let typing = |id, label, run| CommandSpec::edit(id, label, "Edit", run).hidden();
    vec![
        typing("text.insert", "Type Text", |s, a| {
            let text = p::req_str(a, "characters")?.to_owned();
            let id = s.current_id()?;
            insert_text(s, id, &text);
            OK
        })
        .params(r#"{"characters": "text"}"#),
        typing("text.replaceRange", "Replace a Range", |s, a| {
            let (id, _, doc) = here(s)?;
            let range = doc.buffer.clamp(p::req_usize(a, "start")?)..doc.buffer.clamp(p::req_usize(a, "end")?);
            let text = p::req_str(a, "text")?.to_owned();
            if range.start > range.end {
                return Err(CmdError::Params("`start` is after `end`".into()));
            }
            let end = range.start + text.len();
            s.edit(id, vec![Edit::replace(range, text)], After::To(Selections::caret(end)), EditKind::Other);
            OK
        })
        .params(r#"{"start": byte, "end": byte, "text": "…"}"#),
        typing("text.insertPair", "Type a Pair", insert_pair).params(r#"{"open": "(", "close": ")"}"#),
        typing("text.stepOver", "Step over a Closing Character", step_over).params(r#"{"character": ")"}"#),
        typing("text.deletePair", "Delete an Empty Pair", delete_pair),
        typing("text.openBraces", "New Line between Brackets", open_braces),
        typing("edit.newline", "New Line", newline),
        typing("edit.tab", "Tab", tab).params(r#"{"literal": bool}"#),
        typing("edit.untab", "Unindent or Tab", untab),
        typing("edit.delete", "Delete", delete).params(r#"{"by": "characters|words|subwords|line", "forward": bool}"#),
        CommandSpec::edit("edit.undo", "Undo", "Edit", |s, _| {
            let id = s.current_id()?;
            if !s.undo(id) {
                s.say("Nothing to undo");
            }
            OK
        }),
        CommandSpec::edit("edit.redo", "Redo", "Edit", |s, a| {
            let id = s.current_id()?;
            if s.redo(id) {
                return OK;
            }
            match s.last_edit.clone().filter(|_| p::flag(a, "orRepeat")) {
                Some((command, args)) => s.run(&command, &args),
                None => {
                    s.say("Nothing to redo");
                    OK
                }
            }
        })
        .params(r#"{"orRepeat": bool}"#),
        CommandSpec::motion("select.earlier", "Earlier Selection", "Select", |s, _| step_selection(s, false)),
        CommandSpec::motion("select.later", "Later Selection", "Select", |s, _| step_selection(s, true)),
        CommandSpec::edit("edit.cut", "Cut", "Edit", |s, _| {
            let removed = copy(s)?;
            let id = s.current_id()?;
            s.edit(id, removed.into_iter().map(Edit::delete).collect(), After::Follow, EditKind::Other);
            OK
        }),
        CommandSpec::motion("edit.copy", "Copy", "Edit", |s, _| copy(s).and(OK)),
        CommandSpec::edit("edit.paste", "Paste", "Edit", |s, a| paste(s, a, false)).params(r#"{"text": "…"} or nothing for the clipboard"#),
        CommandSpec::edit("edit.pasteAndIndent", "Paste at This Indentation", "Edit", |s, a| paste(s, a, true)),
        CommandSpec::edit("edit.pasteFromHistory", "Paste an Earlier Copy…", "Edit", |s, a| match p::usize(a, "index") {
            Some(i) => {
                let copied = s.clipboard.history().get(i).cloned().ok_or_else(|| CmdError::Params("no such entry".into()))?;
                put(s, &copied, false)
            }
            None => {
                s.show_palette(PaletteKind::ClipboardHistory);
                OK
            }
        })
        .params(r#"{"index": n} or nothing to choose"#),
        CommandSpec::edit("edit.putBack", "Put Deleted Text Back", "Edit", |s, _| {
            let (id, text) = (s.current_id()?, s.killed.clone());
            replace_each(s, id, |_, _| text.clone(), EditKind::Other);
            OK
        }),
        CommandSpec::edit("edit.swapNeighbours", "Swap Neighbours", "Edit", transpose),
        CommandSpec::motion("edit.setMark", "Drop Mark Here", "Mark", |s, _| {
            let (view, _) = s.current_mut()?;
            view.mark = Some(view.sels.newest().head);
            OK
        }),
        CommandSpec::motion("edit.clearMark", "Take Mark Away", "Mark", |s, _| {
            s.current_mut()?.0.mark = None;
            OK
        }),
        CommandSpec::motion("edit.selectToMark", "Select up to Mark", "Mark", |s, _| {
            let (id, view, _) = here(s)?;
            let mark = mark(view)?;
            let sels = Selections::one(Sel::new(mark, view.sels.newest().head));
            s.set_sels(id, sels, Some(crate::view::Reveal::Nearest));
            OK
        }),
        CommandSpec::motion("edit.swapWithMark", "Change Places with Mark", "Mark", |s, _| {
            let (id, view, _) = here(s)?;
            let (mark, head) = (mark(view)?, view.sels.newest().head);
            s.jump_to(id, Selections::caret(mark));
            s.current_mut()?.0.mark = Some(head);
            OK
        }),
        CommandSpec::edit("edit.deleteToMark", "Delete up to Mark", "Mark", |s, _| {
            let (id, view, doc) = here(s)?;
            let (mark, head) = (mark(view)?, view.sels.newest().head);
            let range = mark.min(head)..mark.max(head);
            let text = doc.buffer.slice(range.clone());
            s.killed = text;
            s.edit(id, vec![Edit::delete(range)], After::Follow, EditKind::Other);
            OK
        }),
        CommandSpec::app("edit.setClipboard", "Set Clipboard", "Edit", |s, a| {
            let text = p::req_str(a, "text")?.to_owned();
            s.clipboard.resolve(&text);
            s.ask(Request::SetClipboard(text));
            OK
        })
        .params(r#"{"text": "…"}"#)
        .hidden(),
    ]
}

fn mark(view: &View) -> Result<usize, CmdError> {
    view.mark.ok_or_else(|| CmdError::Disabled("no mark is set".into()))
}

/// Replaces each selection with what `f` gives for it. Carets end up after the new text.
fn replace_each(s: &mut Session, id: ViewId, f: impl Fn(usize, &Sel) -> String, kind: EditKind) {
    let Some(view) = s.view(id) else { return };
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
    for (i, x) in view.sels.iter().enumerate() {
        let text = f(i, x);
        let at = (x.start() as isize + shift) as usize + text.len();
        shift += text.len() as isize - x.range().len() as isize;
        after.push(Sel::caret(at));
        edits.push(Edit::replace(x.range(), text));
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), kind);
}

/// Types `text` at every caret, with what follows from it: a closing bracket moving out a level,
/// `</` finishing the tag, the completion list.
pub fn insert_text(s: &mut Session, id: ViewId, text: &str) {
    let overwrite = s.view(id).is_some_and(|v| v.overwrite) && !text.contains('\n');
    if overwrite && let Some((view, doc)) = s.pair_mut(id) {
        let count = text.chars().count();
        view.sels = view.sels.map(|x| {
            let end =
                (0..count).fold(x.head, |at, _| if doc.buffer.char_at(at).is_some_and(|c| c != '\n') { doc.buffer.next_grapheme(at) } else { at });
            if x.is_empty() { Sel::new(x.head, end) } else { *x }
        });
    }
    replace_each(s, id, |_, _| text.to_owned(), if text.chars().count() == 1 { EditKind::Type } else { EditKind::Other });
    unfinish_word(s, id);
    match text {
        ")" | "]" | "}" => move_out(s, id),
        "/" => {
            close_tag(s, id);
            finish_word(s, id);
        }
        _ if text.chars().count() == 1 || (text.chars().all(is_word_char) && text.len() <= 8) => finish_word(s, id),
        _ => {}
    }
    s.typed(id, text);
}

/// Puts a line that now starts with a closing bracket where its block starts.
fn move_out(s: &mut Session, id: ViewId) {
    let Some((view, doc)) = s.pair(id) else { return };
    if !doc.settings.indent_after_brackets {
        return;
    }
    let b = &doc.buffer;
    let mut edits = Vec::new();
    for x in view.sels.iter() {
        let line = b.line_of(x.head);
        let text = b.line_head(line);
        let close = x.head - b.line_start(line) - 1;
        if text.get(..close).is_none_or(|t| !t.trim().is_empty()) {
            continue;
        }
        // The bracket is new, so its scope is not known yet: look from the line above.
        let Some(pair) = doc.brackets_at(x.head).touching(x.head) else { continue };
        let open = b.line_head(b.line_of(pair.open));
        let want = open.get(..indent_len(&open)).unwrap_or_default();
        if text.get(..close) != Some(want) && b.line_of(pair.open) != line {
            edits.push(Edit::replace(b.line_start(line)..b.line_start(line) + close, want));
        }
    }
    if !edits.is_empty() {
        s.edit(id, edits, After::Follow, EditKind::Type);
    }
}

/// Moves a line out a level when what was typed makes it one that closes a block, such as `end`,
/// `else:` or `</div>`.
fn finish_word(s: &mut Session, id: ViewId) {
    let Some((view, doc)) = s.pair(id) else { return };
    let rules = &doc.language_at(view.sels.newest().head).indent;
    let Some(decrease) = rules.decrease.as_ref().filter(|_| doc.settings.indent_after_brackets) else { return };
    let b = &doc.buffer;
    let mut edits = Vec::new();
    let mut out = Vec::new();
    for x in view.sels.iter() {
        let line = b.line_of(x.head);
        let (text, start) = (b.line(line), b.line_start(line));
        let column = x.head - start;
        let before = text.get(..b.prev_grapheme(x.head).saturating_sub(start)).unwrap_or_default();
        // Only at the moment the word becomes the closing one.
        if column == 0 || x.head != b.line_end(line) || decrease.is_match(before) || !decrease.is_match(text.get(..column).unwrap_or_default()) {
            continue;
        }
        let have = indent_columns(&text, doc.indent.width);
        let want = indent::expected(b, line, |i| doc.highlighter.tokens(i), rules, doc.indent);
        if want < have {
            edits.push(Edit::replace(start..start + indent_len(&text), doc.indent.text(want)));
            let space = text.get(..indent_len(&text)).unwrap_or_default().to_owned();
            out.push(MovedOut { line, space, word: text.trim().to_owned(), of: b.line_count() });
        }
    }
    if !edits.is_empty() {
        s.edit(id, edits, After::Follow, EditKind::Type);
        s.change_view(id, |v| v.moved_out.extend(out));
    }
}

/// Looks at the line again after a suggestion took the place of what was typed.
pub fn suggestion_taken(s: &mut Session, id: ViewId) {
    unfinish_word(s, id);
    finish_word(s, id);
}

/// Puts a line back that [`finish_word`] moved out when the word goes on after all, as from `fi` to
/// `find`. What comes after the word, as in `else: return` or `done < list`, changes nothing.
fn unfinish_word(s: &mut Session, id: ViewId) {
    let Some((view, doc)) = s.pair_mut(id) else { return };
    if view.moved_out.is_empty() {
        return;
    }
    let rules = &doc.language_at(view.sels.newest().head).indent;
    let Some(decrease) = &rules.decrease else { return };
    let mut edits = Vec::new();
    for moved in std::mem::take(&mut view.moved_out) {
        let text = doc.buffer.line(moved.line);
        let here = view.sels.iter().any(|x| doc.buffer.line_of(x.head) == moved.line);
        if moved.of != doc.buffer.line_count() || !here {
            continue;
        }
        let another = !decrease.is_match(&text)
            && !text.trim().is_empty()
            && text.trim_start().strip_prefix(&moved.word).is_none_or(|rest| {
                // `done=1` sets a variable, and `end: 1` names an argument.
                moved.word.ends_with(is_word_char) && rest.starts_with(|c| is_word_char(c) || matches!(c, '=' | ':'))
            });
        if another {
            let start = doc.buffer.line_start(moved.line);
            edits.push(Edit::replace(start..start + indent_len(&text), moved.space));
        } else {
            view.moved_out.push(moved);
        }
    }
    if !edits.is_empty() {
        s.edit(id, edits, After::Follow, EditKind::Type);
    }
}

/// After `</` in markup: the name of the innermost open element.
fn close_tag(s: &mut Session, id: ViewId) {
    let Some((view, doc)) = s.pair(id) else { return };
    let head = view.sels.newest().head;
    if !doc.settings.close_tags || view.sels.len() > 1 || doc.buffer.slice(doc.buffer.clamp(head.saturating_sub(2))..head) != "</" {
        return;
    }
    if !matches!(doc.language_at(head).key.as_str(), "html" | "xml" | "markdown" | "vue" | "svelte" | "jsx" | "tsx") {
        return;
    }
    let before = doc.buffer.slice(0..head - 2);
    if let Some(tag) = notebrace_tools::tag::close_tag(&before) {
        let rest = tag.strip_prefix("</").unwrap_or(&tag).to_owned();
        replace_each(s, id, |_, _| rest.clone(), EditKind::Type);
    }
}

fn insert_pair(s: &mut Session, a: &Value) -> CmdResult {
    let (open, close) = (p::req_str(a, "open")?.to_owned(), p::req_str(a, "close")?.to_owned());
    let id = s.current_id()?;
    let (_, view, _) = here(s)?;
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0);
    let alone = view.sels.all_empty();
    for x in view.sels.iter() {
        edits.push(Edit::insert(x.start(), open.clone()));
        edits.push(Edit::insert(x.end(), close.clone()));
        after.push(x.with_range(x.start() + shift + open.len()..x.end() + shift + open.len()));
        shift += open.len() + close.len();
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), if alone { EditKind::Type } else { EditKind::Other });
    s.typed(id, &open);
    OK
}

fn step_over(s: &mut Session, a: &Value) -> CmdResult {
    let c = p::req_str(a, "character")?.to_owned();
    let (id, view, doc) = here(s)?;
    if !view.sels.iter().all(|x| x.is_empty() && doc.buffer.slice(x.head..doc.buffer.next_grapheme(x.head)) == c) {
        insert_text(s, id, &c);
        return OK;
    }
    let sels = view.sels.map(|x| Sel::caret(x.head + c.len()));
    s.set_sels(id, sels, Some(crate::view::Reveal::Nearest));
    OK
}

fn delete_pair(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let edits = view.sels.iter().map(|x| Edit::delete(doc.buffer.prev_grapheme(x.start())..doc.buffer.next_grapheme(x.end()))).collect();
    s.edit(id, edits, After::Follow, EditKind::Other);
    OK
}

/// What goes before the text of a line opened at `at`.
pub(crate) fn indent_after(doc: &Document, at: usize) -> String {
    let b = &doc.buffer;
    let line = b.line_of(at);
    if !doc.settings.indent_new_lines {
        return String::new();
    }
    let (text, column) = (b.line_head(line), at - b.line_start(line));
    let base = text.get(..indent_len(&text).min(column)).unwrap_or_default();
    let have = indent_columns(base, doc.indent.width);
    let rules = &doc.language_at(at).indent;
    let want = indent::after_line(b, line, column, doc.highlighter.tokens(line), rules, doc.indent, doc.settings.indent_after_brackets);
    // Keep the line's own mixture of tabs and spaces when the depth stays the same.
    if want == have { base.to_owned() } else { doc.indent.text(want) }
}

fn newline(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (mut edits, mut after, mut shift, mut blank) = (Vec::new(), Vec::new(), 0isize, Vec::new());
    // How far the edits reach: the next caret may stand in white space that one took away.
    let mut done = 0;
    for x in view.sels.iter() {
        let line = b.line_of(x.start());
        let text = b.line_head(line);
        let column = x.start() - b.line_start(line);
        let indent = indent_after(doc, x.start());
        // White space in front of the caret on a line with nothing else goes, and what follows
        // the caret loses its own.
        let before = text.get(..column).unwrap_or_default();
        let only_space = !before.is_empty() && before.trim().is_empty() && b.indent(line, 1).is_none() && doc.settings.clear_unused_indent;
        let start = if only_space { b.line_start(line) } else { x.start() }.max(done);
        let end_line = b.line_of(x.end());
        let rest = b.slice_cow(x.end()..b.line_end(end_line).min(x.end() + 4096));
        let end = (x.end() + if indent.is_empty() { 0 } else { indent_len(&rest) }).max(start);
        done = end;
        let new = format!("\n{indent}");
        let at = (start as isize + shift) as usize + new.len();
        shift += new.len() as isize - (end - start) as isize;
        if !indent.is_empty() && rest.trim().is_empty() {
            blank.push(at);
        }
        after.push(Sel::caret(at));
        edits.push(Edit::replace(start..end, new));
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    s.change_view(id, |v| v.auto_blank.extend(blank));
    OK
}

/// Enter between `{` and `}`: the closer goes to its own line and the caret between them.
fn open_braces(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
    for x in view.sels.iter() {
        let line = b.line_head(b.line_of(x.start()));
        let base = line.get(..indent_len(&line)).unwrap_or_default();
        let inner = format!("\n{base}{}", doc.indent.unit());
        after.push(Sel::caret((x.start() as isize + shift) as usize + inner.len()));
        let text = format!("{inner}\n{base}");
        shift += text.len() as isize - x.range().len() as isize;
        edits.push(Edit::replace(x.range(), text));
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn tab(s: &mut Session, a: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    if view.sels.iter().any(|x| b.line_of(x.start()) != b.line_of(x.end())) {
        return s.run("lines.indent", &json!({}));
    }
    let literal = p::flag(a, "literal");
    let texts: Vec<String> = view
        .sels
        .iter()
        .map(|x| {
            if doc.indent.tabs || literal {
                return "\t".into();
            }
            let column = b.column(x.start(), doc.indent.width);
            " ".repeat(doc.indent.width - column % doc.indent.width)
        })
        .collect();
    replace_each(s, id, |i, _| texts.get(i).cloned().unwrap_or_default(), EditKind::Other);
    OK
}

fn untab(s: &mut Session, _: &Value) -> CmdResult {
    let (_, view, doc) = here(s)?;
    let b = &doc.buffer;
    let in_indent = |x: &Sel| b.before(x.start()).trim().is_empty();
    let several = view.sels.iter().any(|x| b.line_of(x.start()) != b.line_of(x.end()));
    if doc.settings.shift_tab_outdents || several || view.sels.iter().all(in_indent) {
        return s.run("lines.unindent", &json!({}));
    }
    tab(s, &json!({"literal": true}))
}

fn delete(s: &mut Session, a: &Value) -> CmdResult {
    let (by, forward) = (p::str(a, "by").unwrap_or("characters"), p::flag(a, "forward"));
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let sep = doc.settings.word_breaks.as_str();
    let range = |x: &Sel| -> Range<usize> {
        if !x.is_empty() {
            return x.range();
        }
        let at = x.head;
        let line = b.line_of(at);
        let to = match (by, forward) {
            ("words", true) => next_word_end(b, at, sep),
            ("words", false) => prev_word_start(b, at, sep),
            ("subwords", true) => next_subword(b, at, sep),
            ("subwords", false) => prev_subword(b, at, sep),
            // At the line's end its break goes, and at its start the one before it.
            ("line", true) => {
                if at == b.line_end(line) {
                    b.next_grapheme(at)
                } else {
                    b.line_end(line)
                }
            }
            ("line", false) => {
                if at == b.line_start(line) {
                    b.prev_grapheme(at)
                } else {
                    b.line_start(line)
                }
            }
            (_, true) => {
                let before = b.slice_cow(b.line_start(line)..at);
                let spaces = b.slice_cow(at..b.line_end(line)).bytes().take_while(|c| *c == b' ').count();
                if spaces > 0 && before.bytes().all(|c| c == b' ') && !doc.indent.tabs {
                    at + spaces.min(doc.indent.width - before.len() % doc.indent.width)
                } else {
                    view.folds.iter().find(|f| f.start == at).map_or_else(|| b.next_grapheme(at), |f| f.end)
                }
            }
            (_, false) => {
                let before = b.slice_cow(b.line_start(line)..at);
                if !before.is_empty() && before.bytes().all(|c| c == b' ') && !doc.indent.tabs {
                    let extra = match before.len() % doc.indent.width {
                        0 => doc.indent.width,
                        n => n,
                    };
                    at - extra.min(before.len())
                } else {
                    view.folds.iter().find(|f| f.end == at).map_or_else(|| b.prev_grapheme(at), |f| f.start)
                }
            }
        };
        at.min(to)..at.max(to)
    };
    let ranges: Vec<Range<usize>> = view.sels.iter().map(range).collect();
    let single = view.sels.all_empty() && by == "characters";
    let killed = (by == "line" && forward).then(|| ranges.iter().map(|r| b.slice(r.clone())).collect::<Vec<_>>().join("\n"));
    let kind = match (single, forward) {
        (false, _) => EditKind::Other,
        (true, true) => EditKind::DeleteRight,
        (true, false) => EditKind::DeleteLeft,
    };
    s.edit(id, ranges.into_iter().map(Edit::delete).collect(), After::Follow, kind);
    if let Some(text) = killed.filter(|t| !t.is_empty()) {
        s.killed = text;
    }
    unfinish_word(s, id);
    s.refilter_completion(id);
    OK
}

fn step_selection(s: &mut Session, forward: bool) -> CmdResult {
    let id = s.current_id()?;
    loop {
        let (view, doc) = s.current_mut()?;
        let (from, to) = if forward { (&mut view.future, &mut view.past) } else { (&mut view.past, &mut view.future) };
        let now = doc.history.undo_depth();
        match from.pop() {
            None => return OK,
            Some(Step::Moved(sels, depth)) => {
                let sels = sels.clamp(&doc.buffer);
                // Places in a text that was changed from elsewhere since mean nothing any more.
                if depth != now || sels == view.sels {
                    continue;
                }
                to.push(Step::Moved(view.sels.clone(), now));
                view.sels = sels;
                view.reveal = Some(crate::view::Reveal::Nearest);
                return OK;
            }
            // One that was undone or redone since is passed over.
            Some(Step::Edited(depth)) if now + usize::from(forward) != depth => {}
            Some(Step::Edited(depth)) => {
                to.push(Step::Edited(depth));
                _ = if forward { s.redo(id) } else { s.undo(id) };
                return OK;
            }
        }
    }
}

/// Puts the selections on the clipboard, or whole lines when nothing is selected. Returns what a
/// cut removes.
fn copy(s: &mut Session) -> Result<Vec<Range<usize>>, CmdError> {
    let (_, view, doc) = here(s)?;
    let b = &doc.buffer;
    if view.sels.all_empty() {
        if !doc.settings.copy_whole_line {
            return Ok(Vec::new());
        }
        let mut rows: Vec<(usize, usize)> = view.sels.iter().map(|x| whole_rows(b, &view.folds, touched(b, x))).collect();
        rows.dedup();
        let parts: Vec<String> = rows.iter().map(|(a, z)| b.slice(lines_range(b, *a, *z)) + "\n").collect();
        let ranges = rows
            .iter()
            .map(|(a, z)| {
                // The last line takes the break before it.
                let start = if *a > 0 && b.line_end(*z) == b.line_end_full(*z) { b.line_start(*a) - 1 } else { b.line_start(*a) };
                start..b.line_end_full(*z)
            })
            .collect();
        let first = rows.first().map_or(0..0, |(a, z)| lines_range(b, *a, *z));
        let shown = s.shown_when_copied(doc, first);
        let copied = Copied { text: parts.concat(), parts: if parts.len() > 1 { parts } else { Vec::new() }, lines: true, shown };
        s.ask(Request::SetClipboard(copied.text.clone()));
        s.clipboard.push(copied);
        return Ok(ranges);
    }
    let ranges: Vec<Range<usize>> = view.sels.iter().filter(|x| !x.is_empty()).map(Sel::range).collect();
    let parts: Vec<String> = ranges.iter().map(|r| b.slice(r.clone())).collect();
    let shown = s.shown_when_copied(doc, ranges.first().cloned().unwrap_or_default());
    let copied = Copied { text: parts.join("\n"), parts: if parts.len() > 1 { parts } else { Vec::new() }, lines: false, shown };
    s.ask(Request::SetClipboard(copied.text.clone()));
    s.clipboard.push(copied);
    Ok(ranges)
}

fn paste(s: &mut Session, a: &Value, indent: bool) -> CmdResult {
    let copied = match p::str(a, "text") {
        Some(text) => s.clipboard.resolve(text),
        None => match s.arrived.take().or_else(|| s.system_clipboard.clone().and_then(|read| read())).filter(|t| !t.is_empty()) {
            Some(text) => s.clipboard.resolve(&text),
            None => s.clipboard.latest().cloned().ok_or_else(|| CmdError::Disabled("the clipboard is empty".into()))?,
        },
    };
    let (id, view, doc) = here(s)?;
    let single = (view.sels.len() == 1).then(|| doc.buffer.len() - view.sels.newest().range().len());
    put(s, &copied, indent)?;
    // What is there now and was not before ends at the caret.
    if let Some((view, doc)) = s.pair(id).filter(|_| !copied.lines)
        && let Some(len) = single.and_then(|rest| doc.buffer.len().checked_sub(rest))
    {
        let end = view.sels.newest().head;
        s.offer_to_beautify(id, end.saturating_sub(len)..end);
    }
    OK
}

fn put(s: &mut Session, copied: &Copied, indent: bool) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let (b, n) = (&doc.buffer, view.sels.len());
    if copied.lines && view.sels.all_empty() {
        // Whole lines go above the caret's line, and the caret keeps its place in the text.
        let edits = view
            .sels
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let text = copied.parts.get(i).filter(|_| copied.parts.len() == n).unwrap_or(&copied.text);
                let line = b.line_of(x.head);
                Edit::insert(b.line_start(line), if indent { shift_to(doc, text, &b.line(line)) } else { text.clone() })
            })
            .collect();
        s.edit(id, edits, After::Follow, EditKind::Other);
        return OK;
    }
    let lines: Vec<&str> = copied.text.strip_suffix('\n').unwrap_or(&copied.text).split('\n').collect();
    let spread: Option<Vec<String>> = if n > 1 && copied.parts.len() == n {
        Some(copied.parts.iter().map(|t| t.strip_suffix('\n').filter(|_| copied.lines).unwrap_or(t).to_owned()).collect())
    } else if n > 1 && lines.len() == n {
        Some(lines.iter().map(|l| (*l).to_owned()).collect())
    } else {
        None
    };
    let texts: Vec<String> = view
        .sels
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let text = spread.as_ref().and_then(|t| t.get(i)).unwrap_or(&copied.text);
            if !indent {
                return text.clone();
            }
            let line = b.line(b.line_of(x.start()));
            let before = line.get(..x.start() - b.line_start(b.line_of(x.start()))).unwrap_or_default();
            let shifted = shift_to(doc, text, &line);
            // The white space in front of the caret stays, so the first line brings none.
            if before.trim().is_empty() {
                shifted.get(indent_len(&shifted).min(before.len())..).unwrap_or_default().to_owned()
            } else {
                shifted.trim_start_matches([' ', '\t']).to_owned()
            }
        })
        .collect();
    replace_each(s, id, |i, _| texts.get(i).cloned().unwrap_or_default(), EditKind::Other);
    OK
}

/// `text` moved so that its first line is as deep as `target`, written the way the document is
/// indented. Lines keep their depth against each other.
fn shift_to(doc: &Document, text: &str, target: &str) -> String {
    let width = doc.indent.width;
    let first = text.split('\n').find(|l| !l.trim().is_empty()).unwrap_or_default();
    let by = indent_columns(target, width) as isize - indent_columns(first, width) as isize;
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| {
            if l.trim().is_empty() {
                return String::new();
            }
            let depth = (indent_columns(l, width) as isize + by).max(0) as usize;
            format!("{}{}", doc.indent.text(depth), l.get(indent_len(l)..).unwrap_or_default())
        })
        .collect();
    lines.join("\n")
}

fn transpose(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let full: Vec<Sel> = view.sels.iter().copied().filter(|x| !x.is_empty()).collect();
    if full.len() > 1 {
        let texts: Vec<String> = full.iter().map(|x| b.slice(x.range())).collect();
        let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
        for (i, x) in full.iter().enumerate() {
            let text = texts.get((i + texts.len() - 1) % texts.len()).cloned().unwrap_or_default();
            let start = (x.start() as isize + shift) as usize;
            shift += text.len() as isize - x.range().len() as isize;
            after.push(x.with_range(start..start + text.len()));
            edits.push(Edit::replace(x.range(), text));
        }
        let sels = Selections::from_vec(after).unwrap_or_default();
        s.edit(id, edits, After::To(sels), EditKind::Other);
        return OK;
    }
    let (mut edits, mut after, mut done) = (Vec::new(), Vec::new(), 0);
    for x in view.sels.iter() {
        let line = b.line_of(x.head);
        // At the end of a line the two characters before the caret change places.
        let middle = if x.head == b.line_end(line) { b.prev_grapheme(x.head) } else { x.head };
        let (a, z) = (b.prev_grapheme(middle), b.next_grapheme(middle));
        // A character goes one way only, whatever stands beside it.
        if !x.is_empty() || middle <= b.line_start(line) || a < b.line_start(line).max(done) {
            after.push(*x);
            continue;
        }
        done = z;
        edits.push(Edit::replace(a..z, b.slice(middle..z) + &b.slice(a..middle)));
        after.push(Sel::caret(z));
    }
    let sels = Selections::with_newest(after, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}
