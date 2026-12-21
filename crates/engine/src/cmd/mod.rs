//! Every command, by area.

mod app;
mod bytes;
mod caret;
mod edit;
mod file;
mod find;
mod fold;
mod go;
mod lines;
mod select;
mod snippets;
mod text;
mod tools;
mod view;

pub(crate) use edit::indent_after;
pub use edit::insert_text;
pub(crate) use go::{offer, on_a_name};
pub(crate) use snippets::applies as snippet_applies;
pub use snippets::{snippet_at, trigger_at};
pub(crate) use tools::choices as builds;
pub(crate) use view::ending;

use std::ops::Range;

use notebrace_text::{Buffer, Sel};
use serde_json::Value;

use crate::{CmdError, CommandSpec, Session, View, ViewId, words};

pub(crate) const OK: Result<Value, CmdError> = Ok(Value::Null);

pub fn all() -> Vec<CommandSpec> {
    let mut all = [
        app::specs(),
        bytes::specs(),
        caret::specs(),
        edit::specs(),
        file::specs(),
        find::specs(),
        fold::specs(),
        go::specs(),
        lines::specs(),
        select::specs(),
        snippets::specs(),
        text::specs(),
        tools::specs(),
        view::specs(),
    ]
    .concat();
    for spec in &mut all {
        match spec.id {
            "file.reveal" => spec.label = words::REVEAL,
            "file.trash" => spec.label = words::MOVE_TO_TRASH,
            _ => {}
        }
    }
    all
}

/// First and last line a selection touches. One that ends at the start of a line leaves it alone.
pub(crate) fn touched(buffer: &Buffer, sel: &Sel) -> (usize, usize) {
    let (first, last) = (buffer.line_of(sel.start()), buffer.line_of(sel.end()));
    if last > first && buffer.line_start(last) == sel.end() { (first, last - 1) } else { (first, last) }
}

/// `lines` with all the lines that are folded into them: a folded block is handled as the one row
/// it is drawn as.
pub(crate) fn whole_rows(buffer: &Buffer, folds: &[Range<usize>], (mut first, mut last): (usize, usize)) -> (usize, usize) {
    // Folds are in order, so one pass each way finds those that start in the lines of another.
    for (a, z) in folds.iter().map(|f| (buffer.line_of(f.start), buffer.line_of(f.end))) {
        if a <= last && z > last && z >= first {
            last = z;
        }
    }
    for (a, z) in folds.iter().rev().map(|f| (buffer.line_of(f.start), buffer.line_of(f.end))) {
        if z >= first && a < first && a <= last {
            first = a;
        }
    }
    (first, last)
}

/// The runs of neighbouring lines the selections touch: first and last line of each.
pub(crate) fn blocks(buffer: &Buffer, view: &View) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for sel in view.sels.iter() {
        let (a, b) = whole_rows(buffer, &view.folds, touched(buffer, sel));
        match out.last_mut() {
            Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The text of lines `a` to `b` without the last line break.
pub(crate) fn lines_range(buffer: &Buffer, a: usize, b: usize) -> Range<usize> {
    buffer.line_start(a)..buffer.line_end(b)
}

/// Runs `f` with the active view and its text, and the id of the view.
pub(crate) fn here(s: &Session) -> Result<(ViewId, &crate::View, &crate::Document), CmdError> {
    let id = s.current_id()?;
    let (view, doc) = s.current()?;
    Ok((id, view, doc))
}
