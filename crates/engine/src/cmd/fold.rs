use std::ops::Range;

use notebrace_text::{Sel, Selections};
use serde_json::json;

use super::{OK, here, touched};
use crate::folding;
use crate::view::Reveal;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    let m = CommandSpec::motion;
    vec![
        m("fold.fold", "Fold Here", "Folds", |s, _| {
            let (_, view, doc) = here(s)?;
            let (b, style, tab) = (&doc.buffer, doc.language().fold, doc.indent.width);
            let new: Vec<Range<usize>> = view
                .sels
                .iter()
                .filter_map(|x| {
                    if x.is_empty() { folding::enclosing(b, b.line_of(x.head), style, tab, &view.folds) } else { Some(folding::whole(b, x.range())) }
                })
                .collect();
            fold(s, new)
        }),
        m("fold.unfold", "Open Fold", "Folds", |s, _| {
            let (_, view, doc) = here(s)?;
            let b = &doc.buffer;
            let lines: Vec<(usize, usize)> = view.sels.iter().map(|x| touched(b, x)).collect();
            let keep = view.folds.iter().filter(|f| {
                let (a, z) = (b.line_of(f.start), b.line_of(f.end));
                !lines.iter().any(|(first, last)| a <= *last && z >= *first)
            });
            let keep = keep.cloned().collect();
            s.current_mut()?.0.folds = keep;
            OK
        }),
        m("fold.unfoldAll", "Open All Folds", "Folds", |s, _| {
            let view = s.current_mut()?.0;
            view.folds.clear();
            view.reveal = Some(Reveal::Nearest);
            OK
        }),
        m("fold.all", "Fold Everything", "Folds", |s, _| s.run("fold.level", &json!({"level": 1}))),
        m("fold.level", "Fold from a Depth", "Folds", |s, a| {
            let level = p::req_usize(a, "level")?.max(1);
            let (_, view, doc) = here(s)?;
            let found = folding::at_level(&doc.buffer, level, doc.language().fold, doc.indent.width);
            // A block someone is working in stays open, unless the caret is on its first line.
            let new = found.into_iter().filter(|f| !view.sels.iter().any(|x| f.start < x.head && x.head <= f.end)).collect();
            fold(s, new)?;
            s.current_mut()?.0.reveal = Some(Reveal::Nearest);
            OK
        })
        .params(r#"{"level": 1 to 9}"#)
        .hidden(),
        m("fold.toggleLine", "Fold or Open a Line", "Folds", |s, a| {
            let line = p::req_usize(a, "line")?;
            let (_, view, doc) = here(s)?;
            let b = &doc.buffer;
            if let Some(i) = view.folds.iter().position(|f| b.line_of(f.start) == line) {
                s.current_mut()?.0.folds.remove(i);
                return OK;
            }
            let region = folding::region(b, line, doc.language().fold, doc.indent.width);
            fold(s, region.into_iter().collect())
        })
        .params(r#"{"line": n from 0}"#)
        .hidden(),
        m("bookmark.toggle", "Bookmark On or Off", "Bookmarks", |s, a| {
            let (_, view, doc) = here(s)?;
            let b = &doc.buffer;
            let lines: Vec<usize> = match p::usize(a, "line") {
                Some(line) => vec![line.min(b.line_count() - 1)],
                None => view.sels.iter().map(|x| b.line_of(x.head)).collect(),
            };
            let mut marks = view.bookmarks.clone();
            let all = lines.iter().all(|l| marks.iter().any(|m| b.line_of(*m) == *l));
            marks.retain(|m| !lines.contains(&b.line_of(*m)));
            if !all {
                marks.extend(lines.iter().map(|l| b.line_start(*l)));
            }
            marks.sort_unstable();
            marks.dedup();
            s.current_mut()?.0.bookmarks = marks;
            OK
        })
        .params(r#"{"line": n from 0} or nothing for the carets"#),
        m("bookmark.next", "Next Bookmark", "Bookmarks", |s, _| step(s, true)),
        m("bookmark.previous", "Previous Bookmark", "Bookmarks", |s, _| step(s, false)),
        m("bookmark.clear", "Remove All Bookmarks", "Bookmarks", |s, _| {
            s.current_mut()?.0.bookmarks.clear();
            OK
        }),
        m("bookmark.selectAll", "Carets at All Bookmarks", "Bookmarks", |s, _| {
            let (id, view, _) = here(s)?;
            let sels = Selections::from_vec(view.bookmarks.iter().map(|m| Sel::caret(*m)).collect()).ok_or_else(no_mark)?;
            s.set_sels(id, sels, Some(Reveal::Nearest));
            OK
        }),
    ]
}

fn no_mark() -> CmdError {
    CmdError::Disabled("there is no bookmark in this text".into())
}

fn fold(s: &mut Session, new: Vec<Range<usize>>) -> CmdResult {
    let (view, _) = s.current_mut()?;
    // Carets inside go to the start of what is folded.
    view.sels = view.sels.map(|x| match new.iter().find(|f| f.start < x.head && x.head <= f.end) {
        Some(f) if x.is_empty() || x.range() == *f => Sel::caret(f.start),
        _ => *x,
    });
    view.folds = folding::merge(&view.folds, new);
    OK
}

fn step(s: &mut Session, forward: bool) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let line = doc.buffer.line_start(doc.buffer.line_of(view.sels.newest().head));
    let marks = &view.bookmarks;
    let to = if forward { marks.iter().find(|m| **m > line).or(marks.first()) } else { marks.iter().rev().find(|m| **m < line).or(marks.last()) };
    let to = *to.ok_or_else(no_mark)?;
    s.note_jump();
    s.jump_to(id, Selections::caret(to));
    OK
}
