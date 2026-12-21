use std::collections::BTreeSet;
use std::ops::Range;

use notebrace_text::{Bias, Buffer, Edit, EditKind, OffsetMap, Sel, Selections, indent_columns, indent_len};
use notebrace_tools::transform::{self, SortOptions};
use serde_json::{Value, json};

use super::{OK, blocks, here, lines_range, touched, whole_rows};
use crate::session::After;
use crate::view::Reveal;
use crate::{CmdResult, CommandSpec, Document, Session, p};
use crate::{folding, indent};

pub fn specs() -> Vec<CommandSpec> {
    let line = |id, label, run| CommandSpec::edit(id, label, "Lines", run);
    vec![
        line("lines.indent", "Indent", |s, _| shift(s, true)),
        line("lines.unindent", "Unindent", |s, _| shift(s, false)),
        line("lines.moveUp", "Move Line Up", |s, _| swap(s, false)),
        line("lines.moveDown", "Move Line Down", |s, _| swap(s, true)),
        line("lines.duplicate", "Duplicate", duplicate),
        line("lines.delete", "Delete Line", delete),
        line("lines.join", "Join Lines", join),
        line("lines.insertAfter", "New Line Below", |s, _| open_line(s, true)),
        line("lines.insertBefore", "New Line Above", |s, _| open_line(s, false)),
        line("lines.comment", "Comment Lines On or Off", comment),
        line("lines.blockComment", "Comment Block On or Off", block_comment),
        line("lines.reindent", "Fix Indentation", reindent),
        line("lines.sort", "Sort Lines", sort).params(r#"{"caseSensitive": bool, "reverse": bool}"#),
        line("lines.sortNumeric", "Sort Lines as Numbers", |s, _| sort(s, &json!({"numeric": true}))),
        line("lines.reverse", "Reverse Lines", |s, _| permute(s, &|t| transform::reverse_lines(t), &|v| v.reverse())),
        line("lines.unique", "Remove Repeated Lines", |s, _| {
            permute(s, &|t| transform::unique_lines(t), &|v| {
                let mut seen = std::collections::HashSet::new();
                v.retain(|t| seen.insert(t.clone()));
            })
        }),
        line("lines.shuffle", "Shuffle Lines", |s, _| {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
            permute(s, &|t| transform::shuffle_lines(t, seed), &|v| {
                let joined = transform::shuffle_lines(&(0..v.len()).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"), seed);
                *v = joined.split('\n').filter_map(|i| v.get(i.parse::<usize>().ok()?).cloned()).collect();
            })
        }),
        line("lines.trimTrailing", "Trim Line Ends", |s, _| {
            let (id, _, doc) = here(s)?;
            let b = &doc.buffer;
            let edits = (0..b.line_count())
                .filter_map(|i| {
                    let kept = b.line(i).trim_end_matches([' ', '\t']).len();
                    (kept < b.line_len(i)).then(|| Edit::delete(b.line_start(i) + kept..b.line_end(i)))
                })
                .collect();
            s.edit(id, edits, After::Follow, EditKind::Other);
            OK
        }),
        line("lines.wrap", "Wrap Paragraph", wrap).params(r#"{"width": n}"#),
    ]
}

/// Indents or unindents the touched lines by a level.
fn shift(s: &mut Session, deeper: bool) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let (b, style) = (&doc.buffer, doc.indent);
    let blocks = blocks(b, view);
    let several = blocks.iter().any(|(a, z)| a != z);
    let mut edits = Vec::new();
    for line in blocks.iter().flat_map(|(a, z)| *a..=*z) {
        let text = b.line(line);
        let start = b.line_start(line);
        if deeper {
            if !(text.is_empty() && several) {
                edits.push(Edit::insert(start, style.unit()));
            }
            continue;
        }
        let have = indent_columns(&text, style.width);
        let over = match have % style.width {
            0 => style.width.min(have),
            n => n,
        };
        // Take characters off the front until the level is gone.
        let mut cut = 0;
        while cut < indent_len(&text) && indent_columns(text.get(..cut).unwrap_or_default(), style.width) < over {
            cut += 1;
        }
        if cut > 0 {
            edits.push(Edit::delete(start..start + cut));
        }
    }
    let edits = notebrace_text::normalise(edits);
    // A selection that starts at the start of its line keeps the new indentation inside.
    let mut to = OffsetMap::new(&edits);
    let sels = view.sels.map(|x| {
        let at_start = deeper && !x.is_empty() && x.start() == b.line_start(b.line_of(x.start()));
        let start = at_start.then(|| to.map(x.start(), Bias::Before));
        let moved = to.sel(x);
        start.map_or(moved, |start| moved.with_range(start..moved.end()))
    });
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn swap(s: &mut Session, down: bool) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let blocks = blocks(b, view);
    let count = b.line_count();
    // An empty last line is only the end of the line before it.
    let last = if count > 1 && b.line_len(count - 1) == 0 { count - 2 } else { count - 1 };
    if blocks.iter().any(|(a, z)| if down { *z >= last } else { *a == 0 || *a > last }) {
        return OK;
    }
    let (mut edits, mut moves) = (Vec::new(), Vec::new());
    // The row gone past is put down again on the other side, with its folds.
    let mut folds: Vec<Range<usize>> = Vec::new();
    for (a, z) in &blocks {
        let beside = if down { z + 1 } else { a - 1 };
        let (first, end) = whole_rows(b, &view.folds, (beside, beside));
        let range = lines_range(b, first, end);
        let text = b.slice(range.clone());
        let own = lines_range(b, *a, *z);
        let by = if down {
            edits.push(Edit::insert(own.start, format!("{text}\n")));
            edits.push(Edit::delete(own.end..range.end));
            text.len() as isize + 1
        } else {
            edits.push(Edit::delete(range.start..own.start));
            edits.push(Edit::insert(own.end, format!("\n{text}")));
            -(text.len() as isize + 1)
        };
        let lands = if down { own.start } else { range.start + own.len() + 1 };
        let inside = view.folds.iter().filter(|f| f.start >= range.start && f.end <= range.end);
        folds.extend(inside.map(|f| f.start - range.start + lands..f.end - range.start + lands));
        moves.push((own.start, own.end + 1, by));
    }
    let sels = view.sels.map(|x| {
        let by = moves.iter().find(|(a, z, _)| *a <= x.start() && x.start() < *z).map_or(0, |m| m.2);
        let to = |at: usize| (at as isize + by) as usize;
        Sel { anchor: to(x.anchor), head: to(x.head), goal: x.goal }
    });
    s.edit(id, edits, After::To(sels), EditKind::Other);
    s.change_view(id, |view| view.folds = folding::merge(&view.folds, folds));
    OK
}

fn duplicate(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let edits: Vec<Edit> = view
        .sels
        .iter()
        .map(|x| {
            if x.is_empty() {
                let (first, last) = whole_rows(b, &view.folds, touched(b, x));
                Edit::insert(b.line_start(first), b.slice(lines_range(b, first, last)) + "\n")
            } else {
                Edit::insert(x.end(), b.slice(x.range()))
            }
        })
        .collect();
    // Where each copy ends in the new text, in the order they go in: a copy of a line goes in above
    // it, so before one of a selection further left in it.
    let mut order: Vec<(usize, &Edit)> = edits.iter().enumerate().collect();
    order.sort_by_key(|(_, e)| e.range.start);
    let (mut own, mut added, mut total) = (Vec::new(), Vec::new(), 0);
    for (i, edit) in order {
        total += edit.text.len();
        added.push((edit.range.start, total));
        own.push((i, total));
    }
    own.sort_unstable();
    // A selection goes to its copy, a caret stays in the lower of the two lines.
    let before = |at: usize| added.partition_point(|(start, _)| *start <= at).checked_sub(1).and_then(|i| added.get(i)).map_or(0, |a| a.1);
    let copies = view.sels.iter().zip(own).map(|(x, (_, own))| {
        let by = if x.is_empty() { before(x.head) } else { own };
        Sel::new(x.anchor + by, x.head + by)
    });
    let sels = Selections::with_newest(copies.collect(), view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn delete(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (mut edits, mut after, mut removed) = (Vec::new(), Vec::new(), 0);
    for (a, z) in blocks(b, view) {
        let caret = view.sels.iter().find(|x| touched(b, x).1 >= a).map_or(0, |x| x.head);
        let column = caret.saturating_sub(b.line_start(b.line_of(caret)));
        let last = z + 1 >= b.line_count();
        let range = if last { b.line_start(a).saturating_sub(1)..b.line_end(z) } else { b.line_start(a)..b.line_end_full(z) };
        // The caret lands in the same column of the line that moves up.
        let lands = if last { a.saturating_sub(1) } else { z + 1 };
        let in_line = b.clamp(b.line_start(lands) + column.min(b.line_len(lands))) - b.line_start(lands);
        let start = if last { b.line_start(lands) } else { b.line_start(a) };
        after.push(Sel::caret(start - removed + if last && a == 0 { 0 } else { in_line }));
        removed += range.len();
        edits.push(Edit::delete(range));
    }
    let sels = Selections::from_vec(after).unwrap_or_default();
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn join(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let mut edits = Vec::new();
    // The lines that take the next one.
    let mut joined = BTreeSet::new();
    for x in view.sels.iter() {
        let (a, z) = whole_rows(b, &view.folds, touched(b, x));
        // A row on its own, folded or not, takes the one below.
        if touched(b, x).0 == touched(b, x).1 { joined.extend([z]) } else { joined.extend(a..z) }
    }
    joined.remove(&(b.line_count() - 1));
    // Whether there is a word to the left yet; a blank line between two leaves one space.
    let (mut blank, mut last) = (true, None);
    for line in joined {
        let (text, next) = (b.line(line), b.line(line + 1));
        if last.is_none_or(|last| last + 1 != line) {
            blank = text.trim().is_empty();
        }
        last = Some(line);
        let kept = text.trim_end_matches([' ', '\t']).len();
        let gap = if blank || next.trim().is_empty() { "" } else { " " };
        blank &= next.trim().is_empty();
        edits.push(Edit::replace(b.line_start(line) + kept.max(indent_len(&text))..b.line_start(line + 1) + indent_len(&next), gap));
    }
    s.edit(id, edits, After::Follow, EditKind::Other);
    OK
}

fn open_line(s: &mut Session, below: bool) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0);
    for (a, z) in blocks(b, view) {
        let line = if below { z } else { a };
        let text = b.line(line);
        let same = text.get(..indent_len(&text)).unwrap_or_default().to_owned();
        let rules = &doc.language_at(b.line_end(line)).indent;
        let columns = indent::after_line(b, line, text.len(), doc.highlighter.tokens(line), rules, doc.indent, doc.settings.indent_after_brackets);
        let lead = if !doc.settings.indent_new_lines {
            String::new()
        } else if below && columns != indent_columns(&text, doc.indent.width) {
            doc.indent.text(columns)
        } else {
            same
        };
        if below {
            after.push(Sel::caret(b.line_end(line) + shift + 1 + lead.len()));
            shift += 1 + lead.len();
            edits.push(Edit::insert(b.line_end(line), format!("\n{lead}")));
        } else {
            after.push(Sel::caret(b.line_start(line) + shift + lead.len()));
            shift += 1 + lead.len();
            edits.push(Edit::insert(b.line_start(line), format!("{lead}\n")));
        }
    }
    let blank: Vec<usize> = after.iter().map(|x| x.head).collect();
    let sels = Selections::from_vec(after).unwrap_or_default();
    s.edit(id, edits, After::To(sels), EditKind::Other);
    s.change_view(id, |v| v.auto_blank.extend(blank));
    OK
}

fn comment(s: &mut Session, a: &Value) -> CmdResult {
    s.highlight_around()?;
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let mut edits = Vec::new();
    for (first, last) in blocks(b, view) {
        let language = doc.language_at(b.line_start(first) + indent_len(&b.line(first)));
        let Some(mark) = language.line_comment.as_deref() else {
            if language.block_comment.is_some() {
                return block_comment(s, a);
            }
            return Err(crate::CmdError::Disabled(format!("{} has no comments", language.name)));
        };
        let lines: Vec<usize> = (first..=last).filter(|i| !b.line(*i).trim().is_empty()).collect();
        let commented = |i: &usize| b.line(*i).trim_start().starts_with(mark);
        if !lines.is_empty() && lines.iter().all(commented) {
            for i in &lines {
                let text = b.line(*i);
                let at = b.line_start(*i) + indent_len(&text);
                let space = text.get(indent_len(&text) + mark.len()..).is_some_and(|r| r.starts_with(' '));
                edits.push(Edit::delete(at..at + mark.len() + usize::from(space)));
            }
            continue;
        }
        // Marks line up at the shallowest line. A single blank line gets one too.
        let blank = [first];
        let lines: &[usize] = if lines.is_empty() && first == last { &blank } else { &lines };
        let depth = lines.iter().map(|i| indent_len(&b.line(*i))).min().unwrap_or(0);
        edits.extend(lines.iter().map(|i| Edit::insert(b.line_start(*i) + depth, format!("{mark} "))));
    }
    let edits = notebrace_text::normalise(edits);
    s.edit(id, edits, After::Follow, EditKind::Other);
    OK
}

/// The block comment around `x`: from the start of its opening mark to the end of its closing one.
/// `real` tells a comment from a mark inside a string.
fn comment_around(text: &str, x: &Sel, open: &str, close: &str, real: &dyn Fn(usize) -> bool) -> Option<Range<usize>> {
    let head = x.start().min(text.len());
    // The caret may stand inside the marks themselves.
    let from = text.get(..)?.len().min(head + open.len());
    let from = (head..=from).rev().find(|i| text.is_char_boundary(*i))?;
    let start = text.get(..from)?.rmatch_indices(open).map(|(i, _)| i).find(|i| real(*i))?;
    let end = text.get(start + open.len()..)?.find(close)? + start + open.len() + close.len();
    (start <= x.start() && end >= x.end()).then_some(start..end)
}

fn block_comment(s: &mut Session, _: &Value) -> CmdResult {
    s.highlight_around()?;
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let language = doc.language_at(view.sels.newest().start());
    let Some((open, close)) = language.block_comment.clone() else {
        return Err(crate::CmdError::Disabled(format!("{} has no block comments", language.name)));
    };
    let text = b.text();
    // What gets marks or, with `true`, loses them; and for each selection, which of these it is in.
    // Several carets in one line or one comment share it.
    let (mut parts, mut parts_of): (Vec<(Range<usize>, bool)>, Vec<usize>) = (Vec::new(), Vec::new());
    for x in view.sels.iter() {
        let mut add = |range: Range<usize>, marked: bool| {
            match parts.last_mut() {
                Some((last, was)) if range == *last || (range.start < last.end && last.start < range.end) => {
                    if !*was && !marked {
                        *last = last.start.min(range.start)..last.end.max(range.end);
                    }
                }
                _ => parts.push((range, marked)),
            }
            parts_of.push(parts.len() - 1);
        };
        if let Some(range) = comment_around(&text, x, &open, &close, &|at| doc.scope_at(at).is_comment()) {
            add(range, true);
            continue;
        }
        // Nothing selected: the line's text, or an empty comment with the caret inside. Whole lines
        // selected: from the first one's text on, and not into the line after them.
        let (first, last) = touched(b, x);
        let whole = b.line_start(first) + indent_len(&b.line(first))..b.line_end(last);
        let range = match x.range() {
            r if r.is_empty() && !whole.is_empty() => whole,
            r if !r.is_empty() && r.start == b.line_start(first) && whole.start < r.end => whole.start..r.end.min(whole.end),
            r => r.start..r.end.min(whole.end).max(r.start),
        };
        add(range, false);
    }
    let (mut edits, mut kept, mut shift) = (Vec::new(), Vec::new(), 0isize);
    for (range, marked) in parts {
        if marked {
            let inner = range.start + open.len()..range.end - close.len();
            let body = text.get(inner.clone()).unwrap_or_default();
            let (lead, tail) = (usize::from(body.starts_with(' ')), usize::from(body.len() > 1 && body.ends_with(' ')));
            let (from, to) = (inner.start + lead, inner.end - tail);
            shift -= (from - range.start) as isize;
            kept.push((from..to.max(from), shift));
            shift -= (range.end - to) as isize;
            edits.extend([Edit::delete(range.start..from), Edit::delete(to..range.end)]);
        } else {
            shift += open.len() as isize + 1;
            kept.push((range.clone(), shift));
            shift += close.len() as isize + 1;
            edits.extend([Edit::insert(range.start, format!("{open} ")), Edit::insert(range.end, format!(" {close}"))]);
        }
    }
    let carets = view.sels.iter().zip(parts_of).map(|(x, i)| {
        let to = |o: usize| kept.get(i).map_or(o, |(text, by)| (o.clamp(text.start, text.end) as isize + by) as usize);
        Sel::new(to(x.anchor), to(x.head))
    });
    let carets = carets.collect();
    let sels = Selections::with_newest(carets, view.sels.newest_index());
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn reindent(s: &mut Session, _: &Value) -> CmdResult {
    let (_, doc) = s.current_mut()?;
    while !doc.highlight_to(usize::MAX) {}
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let (a, z) = if view.sels.all_empty() { (0, b.line_count() - 1) } else { (touched(b, &view.sels.first()).0, touched(b, &view.sels.last()).1) };
    // Each line builds on the one above as it is after reindenting, so this goes over a copy.
    let mut copy = Buffer::new(&b.text());
    let mut edits = Vec::new();
    for line in a..=z {
        let text = copy.line(line).into_owned();
        let want = if text.trim().is_empty() {
            String::new()
        } else {
            let rules = &doc.language_at(b.line_start(line)).indent;
            doc.indent.text(indent::expected(&copy, line, |i| doc.highlighter.tokens(i), rules, doc.indent))
        };
        let have = indent_len(&text);
        if text.get(..have) != Some(want.as_str()) {
            let start = copy.line_start(line);
            copy.apply(&[Edit::replace(start..start + have, want.clone())]);
            let start = b.line_start(line);
            edits.push(Edit::replace(start..start + have, want));
        }
    }
    s.edit(id, edits, After::Follow, EditKind::Other);
    OK
}

/// Rearranges texts: several selections change places with each other, one selection its lines,
/// and without any the whole file.
fn permute(s: &mut Session, lines: &dyn Fn(&str) -> String, texts: &dyn Fn(&mut Vec<String>)) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let full: Vec<&Sel> = view.sels.iter().filter(|x| !x.is_empty()).collect();
    if full.len() > 1 && full.iter().all(|x| b.line_of(x.start()) == b.line_of(x.end())) {
        let mut parts: Vec<String> = full.iter().map(|x| b.slice(x.range())).collect();
        texts(&mut parts);
        let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
        for (i, x) in full.iter().enumerate() {
            let text = parts.get(i).cloned().unwrap_or_default();
            let start = (x.start() as isize + shift) as usize;
            shift += text.len() as isize - x.range().len() as isize;
            after.push(x.with_range(start..start + text.len()));
            edits.push(Edit::replace(x.range(), text));
        }
        let sels = Selections::from_vec(after).unwrap_or_default();
        s.edit(id, edits, After::To(sels), EditKind::Other);
        return OK;
    }
    if full.is_empty() {
        let all = 0..b.len();
        let new = lines(&b.text());
        s.edit(id, vec![Edit::replace(all, new)], After::To(Selections::caret(0)), EditKind::Other);
        return OK;
    }
    let (mut edits, mut after, mut shift) = (Vec::new(), Vec::new(), 0isize);
    for (a, z) in blocks(b, view) {
        let range = lines_range(b, a, z);
        let text = lines(&b.slice(range.clone()));
        let start = (range.start as isize + shift) as usize;
        shift += text.len() as isize - range.len() as isize;
        after.push(Sel::new(start, start + text.len()));
        edits.push(Edit::replace(range, text));
    }
    let sels = Selections::from_vec(after).unwrap_or_default();
    s.edit(id, edits, After::To(sels), EditKind::Other);
    OK
}

fn sort(s: &mut Session, a: &Value) -> CmdResult {
    let o = SortOptions {
        case_sensitive: p::flag(a, "caseSensitive"),
        reverse: p::flag(a, "reverse"),
        unique: p::flag(a, "unique"),
        numeric: p::flag(a, "numeric"),
    };
    permute(s, &|t| transform::sort_lines(t, &o), &|v| {
        // Sorted as lines, then put back; texts on one line hold no break.
        *v = transform::sort_lines(&v.join("\n"), &o).split('\n').map(str::to_owned).collect();
    })
}

/// The lines around `lines` up to the next blank one. A comment or a long string ends where the code
/// around it starts.
fn paragraph_around(doc: &mut Document, (a, z): (usize, usize)) -> (usize, usize) {
    let b = &doc.buffer;
    let blank = |i: usize| b.line(i).trim().is_empty();
    let first = (0..=a).rev().take_while(|i| !blank(*i)).last().unwrap_or(a);
    let last = (z..b.line_count()).take_while(|i| !blank(*i)).last().unwrap_or(z);
    doc.highlight_to(last + 1);
    let b = &doc.buffer;
    let kind = |i: usize| {
        let scope = doc.scope_at(b.line_start(i) + indent_len(&b.line(i)));
        (scope.is_comment(), scope.is_string())
    };
    let own = kind(a);
    let first = (first..=a).rev().take_while(|i| kind(*i) == own).last().unwrap_or(a);
    (first, (z..=last).take_while(|i| kind(*i) == own).last().unwrap_or(z))
}

/// Where the letter before byte `at` of `old` is in `new`, the same text with other line breaks and the
/// marks of a comment in front of its lines.
fn same_letter(old: &str, at: usize, new: &str) -> usize {
    // White space and what starts a line do not count.
    let letters = |text: &str| -> Vec<usize> {
        let mut front = true;
        let mut ends = Vec::new();
        for (i, c) in text.char_indices() {
            front = c == '\n' || (front && (c.is_whitespace() || "/*#!-;%>".contains(c)));
            if !front && !c.is_whitespace() {
                ends.push(i + c.len_utf8());
            }
        }
        ends
    };
    let count = letters(old).partition_point(|end| *end <= at);
    count.checked_sub(1).and_then(|i| letters(new).get(i).copied()).unwrap_or(at.min(new.len()))
}

fn wrap(s: &mut Session, a: &Value) -> CmdResult {
    let (_, view, doc) = here(s)?;
    let mut blocks = blocks(&doc.buffer, view);
    if view.sels.all_empty() {
        let doc = s.current_mut()?.1;
        for block in &mut blocks {
            if !doc.buffer.line(block.0).trim().is_empty() {
                *block = paragraph_around(doc, *block);
            }
        }
        // Carets in the same paragraph.
        blocks.dedup_by(|next, last| next.0 <= last.1);
    }
    let (id, view, doc) = here(s)?;
    let set = &doc.settings;
    let width =
        p::usize(a, "width").filter(|w| *w > 0).or(Some(set.wrap_column).filter(|w| *w > 0)).or(set.column_guides.first().copied()).unwrap_or(80);
    let b = &doc.buffer;
    let mut edits = Vec::new();
    for (a, z) in blocks {
        let range = lines_range(b, a, z);
        edits.push(Edit::replace(range.clone(), transform::wrap_paragraph(&b.slice(range), width, doc.indent.width)));
    }
    // A caret stays at its letter, wherever that went.
    let mut shift = 0isize;
    let moves: Vec<(Range<usize>, String, isize)> = edits
        .iter()
        .map(|e| {
            let by = shift;
            shift += e.text.len() as isize - e.range.len() as isize;
            (e.range.clone(), b.slice(e.range.clone()), by)
        })
        .collect();
    let to = |at: usize| {
        let Some(i) = moves.iter().rposition(|(range, ..)| range.start <= at) else { return at };
        let (Some((range, old, by)), Some(edit)) = (moves.get(i), edits.get(i)) else { return at };
        let by = if at > range.end { by + edit.text.len() as isize - range.len() as isize } else { *by };
        let start = if at > range.end { at } else { range.start + same_letter(old, at - range.start, &edit.text) };
        (start as isize + by) as usize
    };
    let sels = view.sels.map(|x| Sel::new(to(x.anchor), to(x.head)));
    let edits: Vec<Edit> = edits.iter().filter(|e| b.slice_cow(e.range.clone()) != e.text).cloned().collect();
    s.edit(id, edits, After::To(sels), EditKind::Other);
    s.current_mut()?.0.reveal = Some(Reveal::Nearest);
    OK
}

/// Where the old text of a hunk and its new lines are, for Revert Hunk.
pub(super) fn revert_edit(doc: &Document, hunk: &notebrace_tools::diff::Hunk) -> Edit {
    let old = Buffer::new(&doc.baseline_text());
    let part = |b: &Buffer, lines: &Range<usize>| line_edge(b, lines.start)..line_edge(b, lines.end);
    // A last line without a break is another one than the same with it, so the ends always fit.
    Edit::replace(part(&doc.buffer, &hunk.new), old.slice(part(&old, &hunk.old)))
}

/// The offset where line `line` starts, or the end of the text.
fn line_edge(b: &Buffer, line: usize) -> usize {
    if line >= b.line_count() { b.len() } else { b.line_start(line) }
}
