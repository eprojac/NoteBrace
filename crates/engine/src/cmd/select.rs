use std::ops::Range;

use notebrace_search::find::{Finder, Options};
use notebrace_text::{Sel, Selections, indent_columns, word_at};
use serde_json::Value;

use super::{OK, here, touched, whole_rows};
use crate::brackets::scope_in;
use crate::find::SELECTED;
use crate::seek::Seeker;
use crate::view::Reveal;
use crate::{CmdError, CmdResult, CommandSpec, Document, Session, View, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::motion("select.all", "Select All", "Select", |s, _| {
            let (id, _, doc) = here(s)?;
            let sels = Selections::one(Sel::new(0, doc.buffer.len()));
            s.set_sels(id, sels, None);
            OK
        }),
        CommandSpec::motion("select.line", "Select Line", "Select", |s, _| {
            let (_, view, _) = here(s)?;
            let folds = view.folds.clone();
            each(s, |doc, x| {
                let b = &doc.buffer;
                let (first, last) = whole_rows(b, &folds, (b.line_of(x.start()), b.line_of(x.end())));
                Some(b.line_start(first)..b.line_end_full(last))
            })
        }),
        CommandSpec::motion("select.word", "Select Word", "Select", |s, _| {
            each(s, |doc, x| Some(word_at(&doc.buffer, x.start(), &doc.settings.word_breaks)).filter(|w| w.end >= x.end()))
        }),
        CommandSpec::motion("select.brackets", "Select Inside Brackets", "Select", |s, _| {
            s.highlight_around()?;
            each(s, |doc, x| doc.brackets_at(x.head).expand(*x).map(|r| r.range()))
        }),
        CommandSpec::motion("select.scope", "Select Text of One Kind", "Select", |s, _| {
            s.highlight_around()?;
            each(s, |doc, x| scope_run(doc, x).or_else(|| doc.brackets_at(x.head).expand(*x).map(|r| r.range())))
        }),
        CommandSpec::motion("select.tag", "Select Element", "Select", |s, _| {
            let text = s.current()?.1.buffer.text();
            each(s, |_, x| {
                let (inner, outer) = notebrace_tools::tag::enclosing(&text, x.range())?;
                Some(if inner == x.range() || inner.is_empty() { outer } else { inner })
            })
        }),
        CommandSpec::motion("select.indentation", "Select Indented Block", "Select", |s, _| each(s, indentation)),
        CommandSpec::motion("select.paragraph", "Select Paragraph", "Select", |s, _| each(s, paragraph)),
        CommandSpec::motion("select.expand", "Grow Selection", "Select", |s, _| {
            s.highlight_around()?;
            let text = Some(s.current()?.1).filter(|d| is_markup(d)).map(|d| d.buffer.text());
            each(s, |doc, x| {
                let b = &doc.buffer;
                let line = b.line_start(b.line_of(x.start())) + b.indent_len(b.line_of(x.start()))..b.line_end(b.line_of(x.end()));
                let tag = text.as_ref().and_then(|text| notebrace_tools::tag::enclosing(text, x.range()));
                let around = doc.brackets_at(x.head).expand(*x).map(|r| r.range());
                let word = word_at(b, x.start(), &doc.settings.word_breaks);
                let (inner, outer) = tag.unzip();
                [Some(word), scope_run(doc, x), around, inner, outer, Some(line), indentation(doc, x), Some(0..b.len())]
                    .into_iter()
                    .flatten()
                    .filter(|r| r.start <= x.start() && r.end >= x.end() && r.len() > x.range().len())
                    .min_by_key(Range::len)
            })
        }),
        CommandSpec::motion("select.invert", "Swap Selected and Unselected", "Select", |s, _| {
            let (id, view, doc) = here(s)?;
            let mut at = 0;
            let mut out = Vec::new();
            for x in view.sels.iter() {
                if x.start() > at {
                    out.push(Sel::new(at, x.start()));
                }
                at = x.end();
            }
            if at < doc.buffer.len() {
                out.push(Sel::new(at, doc.buffer.len()));
            }
            let sels = Selections::from_vec(out).unwrap_or_else(|| Selections::caret(0));
            s.set_sels(id, sels, None);
            OK
        }),
        CommandSpec::motion("select.single", "Back to One Caret", "Select", |s, _| {
            // Escape with nothing open does nothing, and says nothing about it.
            let Ok((id, view, _)) = here(s) else { return OK };
            if view.sels.len() == 1 && view.sels.all_empty() {
                // Nothing left to drop but the errors of the last build between the lines.
                s.hide_problems();
            }
            let (_, view, _) = here(s)?;
            let sels = if view.sels.len() > 1 { Selections::one(view.sels.first()) } else { Selections::caret(view.sels.first().head) };
            s.set_sels(id, sels, Some(Reveal::Nearest));
            OK
        })
        .when(|_| None),
        CommandSpec::motion("select.splitIntoLines", "Caret on Each Line", "Select", split),
        CommandSpec::motion("select.addLine", "Add Caret on Another Line", "Select", add_line).params(r#"{"forward": bool}"#).hidden(),
        CommandSpec::motion("select.addNext", "Add Next Occurrence", "Select", |s, _| add_next(s, false)),
        CommandSpec::motion("select.skipNext", "Skip to Next Occurrence", "Select", |s, _| add_next(s, true)),
        CommandSpec::motion("select.allMatches", "All Occurrences", "Select", all_matches),
    ]
}

fn is_markup(doc: &Document) -> bool {
    matches!(doc.language().key.as_str(), "html" | "xml" | "jsx" | "tsx" | "vue" | "svelte")
}

/// Grows every selection to what `f` gives, keeping the ones it has nothing for.
fn each(s: &mut Session, f: impl Fn(&Document, &Sel) -> Option<Range<usize>>) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let sels = view.sels.map(|x| f(doc, x).map_or(*x, |r| Sel::new(r.start, r.end)));
    s.set_sels(id, sels, Some(Reveal::Nearest));
    OK
}

/// The smallest run of text around `x` whose tokens are alike: first of one kind, then of one
/// family (a string with its escapes).
fn scope_run(doc: &Document, x: &Sel) -> Option<Range<usize>> {
    let b = &doc.buffer;
    let line = b.line_of(x.head);
    if b.line_of(x.start()) != b.line_of(x.end()) {
        return None;
    }
    let start = b.line_start(line);
    let tokens = doc.highlighter.tokens(line);
    let column = x.start() - start;
    let here = scope_in(tokens, column);
    let family = here.name().split('.').next().unwrap_or_default();
    let same: [&dyn Fn(&str) -> bool; 2] = [&|name| name == here.name(), &|name| name.split('.').next() == Some(family)];
    same.iter().find_map(|same| {
        let i = tokens.iter().position(|t| t.start as usize <= column && column < t.end as usize)?;
        let (mut a, mut z) = (i, i);
        while a > 0 && tokens.get(a - 1).zip(tokens.get(a)).is_some_and(|(l, r)| l.end == r.start && same(l.scope.name())) {
            a -= 1;
        }
        while tokens.get(z + 1).zip(tokens.get(z)).is_some_and(|(r, l)| l.end == r.start && same(r.scope.name())) {
            z += 1;
        }
        let range = start + tokens.get(a)?.start as usize..start + tokens.get(z)?.end as usize;
        (range.start <= x.start() && range.end >= x.end() && range.len() > x.range().len()).then_some(range)
    })
}

/// The run of lines at least as deep as the selection's; one level out when that is selected.
fn indentation(doc: &Document, x: &Sel) -> Option<Range<usize>> {
    let (b, tab) = (&doc.buffer, doc.indent.width);
    let depth = |i: usize| Some(b.line(i)).filter(|l| !l.trim().is_empty()).map(|l| indent_columns(&l, tab));
    let (first, last) = touched(b, x);
    let mut want = (first..=last).filter_map(depth).min()?;
    loop {
        let reach = |range: &mut dyn Iterator<Item = usize>, from: usize| {
            let mut end = from;
            for i in range {
                match depth(i) {
                    Some(d) if d < want => break,
                    Some(_) => end = i,
                    None => {}
                }
            }
            end
        };
        let (a, z) = (reach(&mut (0..first).rev(), first), reach(&mut (last + 1..b.line_count()), last));
        let range = b.line_start(a)..b.line_end_full(z);
        if range != x.range() || want == 0 {
            return Some(range);
        }
        let outer = [a.checked_sub(1).and_then(depth), depth(z + 1)].into_iter().flatten().max();
        want = outer.filter(|d| *d < want)?;
    }
}

fn paragraph(doc: &Document, x: &Sel) -> Option<Range<usize>> {
    let b = &doc.buffer;
    let blank = |i: usize| b.line(i).trim().is_empty();
    let (first, last) = touched(b, x);
    let a = (0..=first).rev().take_while(|i| !blank(*i)).last().unwrap_or(first);
    let z = (last..b.line_count()).take_while(|i| !blank(*i)).last().unwrap_or(last);
    Some(b.line_start(a)..b.line_end_full(z))
}

fn split(s: &mut Session, _: &Value) -> CmdResult {
    let (id, view, doc) = here(s)?;
    let b = &doc.buffer;
    let mut out = Vec::new();
    for x in view.sels.iter() {
        let (first, last) = touched(b, x);
        if first == last && !x.is_empty() && x.end() <= b.line_end(first) {
            // Within one line: its words.
            let (mut at, sep) = (x.start(), doc.settings.word_breaks.as_str());
            while at < x.end() {
                let end = notebrace_text::next_word_end(b, at, sep).min(x.end());
                let start = notebrace_text::prev_word_start(b, end, sep).max(at);
                if start < end && b.slice_cow(start..end).chars().any(|c| !c.is_whitespace()) {
                    out.push(Sel::new(start, end));
                }
                at = end.max(at + 1);
            }
            continue;
        }
        out.extend((first..=last).map(|i| Sel::new(b.line_start(i).max(x.start()), b.line_end(i).min(x.end()))));
    }
    let sels = Selections::from_vec(out).unwrap_or_else(|| view.sels.clone());
    s.set_sels(id, sels, None);
    OK
}

fn add_line(s: &mut Session, a: &Value) -> CmdResult {
    let forward = p::flag(a, "forward");
    let id = s.current_id()?;
    s.sync_view(id);
    let (_, view, doc) = here(s)?;
    let (b, tab) = (&doc.buffer, doc.indent.width);
    let edge = if forward { view.sels.last() } else { view.sels.first() };
    let line = b.line_of(edge.head);
    let goal = edge.goal.unwrap_or_else(|| b.column(edge.head, tab));
    let mut next = line;
    let next = loop {
        next = match if forward { Some(next + 1).filter(|n| *n < b.line_count()) } else { next.checked_sub(1) } {
            Some(n) => n,
            None => return OK,
        };
        if view.display.visible_line(b, next) == next {
            break next;
        }
    };
    let at = b.at_column(next, goal, tab);
    let sels = view.sels.add(Sel { anchor: at, head: at, goal: Some(goal) });
    s.set_sels(id, sels, Some(Reveal::Nearest));
    OK
}

/// Finds exactly the text of a selection, as whole words when the run started from a word.
fn same_text(s: &Session, text: &str, whole_word: bool) -> Result<Finder, CmdError> {
    let options = Options { regex: false, case_sensitive: s.find.options.case_sensitive, whole_word, preserve_case: false };
    Finder::new(text, &options).map_err(CmdError::Failed)
}

/// Turns carets into the words they are at. True when there were any.
fn words_first(s: &mut Session) -> Result<bool, CmdError> {
    let (id, view, doc) = here(s)?;
    if view.sels.iter().all(|x| !x.is_empty()) {
        return Ok(false);
    }
    let sels = view.sels.map(|x| {
        let w = word_at(&doc.buffer, x.head, &doc.settings.word_breaks);
        if x.is_empty() { Sel::new(w.start, w.end) } else { *x }
    });
    s.set_sels(id, sels, Some(Reveal::Nearest));
    s.change_view(id, |v| v.whole_word_run = true);
    Ok(true)
}

fn add_next(s: &mut Session, skip: bool) -> CmdResult {
    if words_first(s)? {
        return OK;
    }
    let running = matches!(s.last_command.as_str(), "select.addNext" | "select.skipNext" | "select.earlier");
    let id = s.current_id()?;
    if !running {
        s.change_view(id, |v| v.whole_word_run = false);
    }
    let (_, view, doc) = here(s)?;
    let newest = view.sels.newest();
    let text = doc.buffer.slice(newest.range());
    let finder = same_text(s, &text, view.whole_word_run)?;
    let seek = Seeker::new(&doc.buffer, &finder);
    let mut from = newest.end();
    let mut found = None;
    for _ in 0..=view.sels.len() {
        let Some(m) = seek.next(from, true) else { break };
        if !view.sels.iter().any(|x| x.range() == m) {
            found = Some(m);
            break;
        }
        from = m.end;
    }
    let Some(m) = found else {
        s.say("Every occurrence is selected");
        return OK;
    };
    let mut sels: Vec<Sel> = view.sels.iter().copied().filter(|x| !(skip && x.range() == newest.range())).collect();
    sels.push(newest.with_range(m));
    let newest = sels.len() - 1;
    s.set_sels(id, Selections::with_newest(sels, newest), Some(Reveal::Centre));
    s.change_view(id, View::open_folds_at_carets);
    OK
}

fn all_matches(s: &mut Session, _: &Value) -> CmdResult {
    let word = words_first(s)?;
    let (id, view, doc) = here(s)?;
    let newest = view.sels.newest();
    let text = doc.buffer.slice(newest.range());
    if text.is_empty() {
        return Err(CmdError::Disabled("there is no word at the caret".into()));
    }
    let finder = same_text(s, &text, word)?;
    let (found, _) = Seeker::new(&doc.buffer, &finder).all(0..doc.buffer.len(), SELECTED + 1);
    if found.len() > SELECTED {
        return Err(CmdError::Failed("it is there over a million times, too often to select".into()));
    }
    let found: Vec<Sel> = found.into_iter().map(|m| newest.with_range(m)).collect();
    let at = found.iter().position(|x| x.range() == newest.range()).unwrap_or(0);
    let n = found.len();
    s.set_sels(id, Selections::with_newest(found, at), None);
    s.say(crate::jobs::count(n, "selection", "selections"));
    OK
}

impl Session {
    /// Makes sure the lines commands look at have tokens.
    pub(crate) fn highlight_around(&mut self) -> Result<(), CmdError> {
        let (view, doc) = self.current_mut()?;
        let last = doc.buffer.line_of(view.sels.last().end()) + 200;
        // Each time as much as keeps typing smooth.
        _ = (0..20).any(|_| doc.highlight_to(last));
        Ok(())
    }
}
