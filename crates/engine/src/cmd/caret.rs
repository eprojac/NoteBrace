use notebrace_text::{Sel, Selections, next_subword, next_word_end, prev_subword, prev_word_start};
use serde_json::Value;

use super::{OK, here};
use crate::view::Reveal;
use crate::{CmdError, CmdResult, CommandSpec, Document, Session, View, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::motion("caret.move", "Move Caret", "Caret", move_by)
            .params(r#"{"by": "characters|words|subwords|lines|pages", "forward": bool, "extend": bool}"#)
            .hidden(),
        CommandSpec::motion("caret.moveTo", "Move Caret To", "Caret", move_to)
            .params(r#"{"to": "lineStart|lineEnd|hardLineStart|hardLineEnd|fileStart|fileEnd|bracket", "extend": bool}"#)
            .hidden(),
        CommandSpec::motion("caret.set", "Put Caret", "Caret", set)
            .params(r#"{"line": n, "column": n} from 1, or {"offset": n, "anchor": n}"#)
            .hidden(),
    ]
}

/// `at` moved out of a fold it stepped into: the caret passes hidden text in one go.
fn past_fold(view: &View, at: usize, forward: bool) -> usize {
    match view.folds.iter().find(|f| f.start < at && at < f.end) {
        Some(f) if forward => f.end,
        Some(f) => f.start,
        None => at,
    }
}

/// Where one step from `at` leads.
fn step(view: &View, doc: &Document, at: usize, by: &str, forward: bool) -> usize {
    let (b, sep) = (&doc.buffer, doc.settings.word_breaks.as_str());
    let to = match (by, forward) {
        ("words", true) => next_word_end(b, at, sep),
        ("words", false) => prev_word_start(b, at, sep),
        ("subwords", true) => next_subword(b, at, sep),
        ("subwords", false) => prev_subword(b, at, sep),
        (_, true) => b.next_grapheme(at),
        (_, false) => b.prev_grapheme(at),
    };
    past_fold(view, to, forward)
}

/// `sel` moved `rows` rows up or down, keeping the column it aims for.
fn vertical(view: &View, doc: &Document, sel: &Sel, rows: isize, extend: bool) -> Sel {
    let (b, map) = (&doc.buffer, &view.display);
    let from = if extend || sel.is_empty() {
        sel.head
    } else if rows > 0 {
        sel.end()
    } else {
        sel.start()
    };
    let index = map.row_of(b, from);
    let row = map.row(b, index);
    let goal = sel.goal.unwrap_or_else(|| map.column(b, &row, from));
    let last = map.row_count() - 1;
    let target = index as isize + rows;
    let to = if target < 0 {
        0
    } else if target as usize > last {
        b.len()
    } else {
        let row = map.row(b, target as usize);
        map.offset_at(b, &row, goal)
    };
    Sel { anchor: if extend { sel.anchor } else { to }, head: to, goal: Some(goal) }
}

fn move_by(s: &mut Session, a: &Value) -> CmdResult {
    let (by, forward, extend) = (p::str(a, "by").unwrap_or("characters"), p::flag(a, "forward"), p::flag(a, "extend"));
    let id = s.current_id()?;
    let sels = match by {
        "lines" | "pages" => {
            s.sync_view(id);
            let (_, view, doc) = here(s)?;
            let page = view.rows.saturating_sub(1).max(1);
            let rows = if by == "pages" { page } else { p::usize(a, "amount").unwrap_or(1) } as isize * if forward { 1 } else { -1 };
            let sels = view.sels.map(|x| vertical(view, doc, x, rows, extend));
            if by == "pages" {
                let past_end = doc.settings.scroll_beyond_end;
                let max = view.max_scroll(past_end);
                s.change_view(id, |v| v.scroll_row = (v.scroll_row + rows as f64).clamp(0.0, max));
            }
            sels
        }
        "characters" | "words" | "subwords" => {
            let (_, view, doc) = here(s)?;
            view.sels.map(|x| {
                if !extend && !x.is_empty() && by == "characters" {
                    return Sel::caret(if forward { x.end() } else { x.start() });
                }
                let to = step(view, doc, x.head, by, forward);
                Sel::new(if extend { x.anchor } else { to }, to)
            })
        }
        other => return Err(CmdError::Params(format!("cannot move by `{other}`"))),
    };
    s.set_sels(id, sels, Some(Reveal::Nearest));
    OK
}

/// Where `to` is for a caret at `at`. Nothing when no place is called that.
fn place(view: &View, doc: &Document, to: &str, at: usize) -> Option<usize> {
    let b = &doc.buffer;
    let line = b.line_of(at);
    let (start, end) = (b.line_start(line), b.line_end(line));
    Some(match to {
        "hardLineStart" => start,
        "hardLineEnd" => end,
        "fileStart" => 0,
        "fileEnd" => b.len(),
        "lineStart" => {
            let row = view.display.row(b, view.display.row_of(b, at));
            let text = start + b.indent_len(line);
            if !row.first && at != row.start {
                row.start
            } else if at == text {
                start
            } else {
                text
            }
        }
        "lineEnd" => {
            let row = view.display.row(b, view.display.row_of(b, at));
            let last = if row.end < b.line_end(b.line_of(row.end)) { b.prev_grapheme(row.end) } else { row.end };
            if at < last { last } else { row.end.max(end) }
        }
        "bracket" => {
            let finder = doc.brackets_at(at);
            match finder.touching(at).or_else(|| finder.around(at..at)) {
                // From the closing one back to the opening one, from anywhere else to the closing one.
                Some(pair) if at == pair.close || at == pair.close + 1 => pair.open,
                Some(pair) => pair.close,
                None => at,
            }
        }
        _ => return None,
    })
}

fn move_to(s: &mut Session, a: &Value) -> CmdResult {
    let (to, extend) = (p::req_str(a, "to")?, p::flag(a, "extend"));
    let id = s.current_id()?;
    s.sync_view(id);
    match to {
        "fileStart" | "fileEnd" => s.note_jump(),
        // One in a text or a comment is no bracket.
        "bracket" => s.highlight_around()?,
        _ => {}
    }
    let (_, view, doc) = here(s)?;
    place(view, doc, to, 0).ok_or_else(|| CmdError::Params(format!("cannot move to `{to}`")))?;
    let sels = view.sels.map(|x| {
        let at = place(view, doc, to, x.head).unwrap_or(x.head);
        Sel::new(if extend { x.anchor } else { at }, at)
    });
    s.set_sels(id, sels, Some(Reveal::Nearest));
    OK
}

fn set(s: &mut Session, a: &Value) -> CmdResult {
    let id = s.current_id()?;
    if let Some(line) = p::usize(a, "line") {
        s.go_to_line(id, line.saturating_sub(1), p::usize(a, "column").unwrap_or(1).saturating_sub(1));
        return OK;
    }
    let head = p::req_usize(a, "offset")?;
    let (_, _, doc) = here(s)?;
    let (head, anchor) = (doc.buffer.snap(head), doc.buffer.snap(p::usize(a, "anchor").unwrap_or(head)));
    s.jump_to(id, Selections::one(Sel::new(anchor, head)));
    OK
}
