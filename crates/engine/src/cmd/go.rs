use std::ops::Range;
use std::path::PathBuf;

use notebrace_search::in_files::Jump;
use notebrace_servers::What;
use notebrace_syntax::Symbol;
use notebrace_text::{Selections, word_at};
use serde_json::Value;

use super::{OK, here};
use crate::holes::Veiled;
use crate::jobs::Source;
use crate::request::{PaletteKind, Request};
use crate::symbols::Place;
use crate::view::Reveal;
use crate::{CmdError, CmdResult, CommandSpec, DocKind, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    let m = CommandSpec::motion;
    vec![
        app("go.byName", "Open by Name…", "Go", |s, a| {
            let text = p::str(a, "text").unwrap_or_default().to_owned();
            s.show_palette(PaletteKind::ByName(text));
            OK
        })
        .params(r#"{"text": ":120"}"#),
        app("go.symbol", "Symbol in This File…", "Go", |s, _| {
            if s.current()?.1.is_large() {
                return Err(CmdError::Disabled("this text is too large to list what is in it".into()));
            }
            s.show_palette(PaletteKind::ByName("@".into()));
            OK
        })
        .when(crate::needs_view),
        app("go.text", "Text in This File…", "Go", |s, _| {
            s.show_palette(PaletteKind::ByName("#".into()));
            OK
        })
        .when(crate::needs_view),
        app("go.line", "Line…", "Go", |s, a| match p::usize(a, "line") {
            Some(line) => {
                s.note_jump();
                let id = s.current_id()?;
                s.go_to_line(id, line.saturating_sub(1), p::usize(a, "column").unwrap_or(1).saturating_sub(1));
                OK
            }
            None => {
                s.show_palette(PaletteKind::ByName(":".into()));
                OK
            }
        })
        .params(r#"{"line": n, "column": n} or nothing to ask"#)
        .when(crate::needs_view),
        app("go.symbolInProject", "Symbol in Project…", "Go", |s, _| {
            s.show_palette(PaletteKind::ProjectSymbols);
            OK
        }),
        m("go.definition", "Definition", "Go", definition)
            .params(r#"{"symbol": "name", "beside": bool} or nothing for the word at the caret"#)
            .offered(on_a_name),
        m("go.implementation", "Implementation", "Go", |s, a| {
            let (range, name) = name_at_caret(s)?;
            s.ask_server(What::Implementation, name, range.start, p::flag(a, "beside"), true).map_err(CmdError::Failed)?;
            OK
        })
        .params(r#"{"beside": bool}"#)
        .when(crate::servers::no_implementation),
        m("go.uses", "Where It Is Used", "Go", |s, a| {
            let name = symbol_name(s, a)?;
            let (mut places, all) = references(s, &name);
            if !all {
                s.say(format!("There are more uses of {name} than these"));
            }
            places.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
            offer(s, format!("References to {name}"), places, &name, p::flag(a, "beside"))
        })
        .params(r#"{"symbol": "name", "beside": bool}"#)
        .offered(on_a_name),
        app("go.back", "Back", "Go", |s, _| {
            s.go(false);
            OK
        })
        .when(|s| (!s.jumps.can_go(false)).then_some("no earlier place")),
        app("go.forward", "Forward", "Go", |s, _| {
            s.go(true);
            OK
        })
        .when(|s| (!s.jumps.can_go(true)).then_some("no later place")),
        m("go.problemAt", "Go to the Problem on a Line of the Output", "Go", |s, a| {
            let line = p::req_usize(a, "line")?;
            let at = s.bg.problems.iter().position(|q| q.output_line == line).ok_or_else(|| CmdError::Disabled("this line names no place".into()))?;
            s.bg.source = Source::Build;
            s.bg.result = at.checked_sub(1).or(Some(s.bg.problems.len() - 1));
            result(s, true)
        })
        .params(r#"{"line": n from 0}"#)
        .hidden(),
        app("go.nextFound", "Next Place Found", "Go", |s, _| result(s, true)),
        app("go.previousFound", "Previous Place Found", "Go", |s, _| result(s, false)),
        m("go.nextChange", "Next Change", "Go", |s, _| change(s, true)),
        m("go.previousChange", "Previous Change", "Go", |s, _| change(s, false)),
        m("go.centre", "Scroll to Caret", "Go", |s, _| {
            s.current_mut()?.0.reveal = Some(Reveal::ForceCentre);
            OK
        }),
        m("go.nextMisspelling", "Next Spelling Mistake", "Go", |s, _| misspelling(s, true)),
        m("go.previousMisspelling", "Previous Spelling Mistake", "Go", |s, _| misspelling(s, false)),
        app("go.place", "Go to a Place", "Go", |s, a| {
            let view = match p::str(a, "path") {
                Some(path) => {
                    s.note_jump();
                    s.open_file(std::path::Path::new(path), p::flag(a, "preview")).map_err(CmdError::Failed)?
                }
                None => s.current_id()?,
            };
            s.go_to_line(view, p::usize(a, "line").unwrap_or(1).saturating_sub(1), p::usize(a, "column").unwrap_or(1).saturating_sub(1));
            OK
        })
        .params(r#"{"path": "/…", "line": n, "column": n}"#)
        .hidden(),
    ]
}

fn symbol_name(s: &Session, a: &Value) -> Result<String, CmdError> {
    if let Some(name) = p::str(a, "symbol") {
        return Ok(name.to_owned());
    }
    name_at_caret(s).map(|(_, name)| name)
}

/// Nothing longer is a name.
const LONGEST_NAME: usize = 1000;

/// The selected name, or the word at the caret, and where it stands.
fn name_at_caret(s: &Session) -> Result<(Range<usize>, String), CmdError> {
    let (id, view, doc) = here(s)?;
    let sel = view.sels.newest();
    let range = if sel.is_empty() { word_at(&doc.buffer, sel.head, &doc.settings.word_breaks) } else { sel.range() };
    // Menus ask this all the time, and everything may be selected in a very long text.
    let name = if range.len() <= LONGEST_NAME { doc.buffer.slice(range.clone()) } else { String::new() };
    if name.trim().is_empty() || name.contains('\n') {
        return Err(CmdError::Disabled("there is no name at the caret".into()));
    }
    if s.is_hidden(id, &range) {
        return Err(CmdError::Disabled("this is hidden while Hide Secrets is on".into()));
    }
    Ok((range, name))
}

/// Whether the caret is on something that could be a name, not only on signs.
pub(crate) fn on_a_name(s: &Session) -> bool {
    name_at_caret(s).is_ok_and(|(_, name)| name.contains(|c: char| c.is_alphanumeric() || c == '_'))
}

impl Session {
    /// Where `name` is defined: in the text in front first, then in the project.
    pub fn definitions(&mut self, name: &str) -> Vec<Place> {
        let found = self.known_definitions(name);
        if !found.is_empty() {
            return found;
        }
        // It may be new, written by another program since the files were read.
        self.bg.symbols.look_again(&self.bg.files());
        self.known_definitions(name)
    }

    /// The same, without looking for files that are new.
    pub(crate) fn known_definitions(&mut self, name: &str) -> Vec<Place> {
        let own = self.active_view().and_then(|v| self.doc_of(v)).and_then(|d| d.path.clone());
        self.share_symbols();
        let mut found = self.bg.symbols.definitions(name);
        found.sort_by_key(|(path, _)| own.as_ref() != Some(path));
        let place = |(path, sym): &(PathBuf, Symbol)| Place {
            path: path.clone(),
            line: sym.line,
            column: sym.start,
            label: self.name_shown(Some(path), &sym.name).text,
            detail: format!("{}:{}", self.project.relative(path), sym.line + 1),
        };
        found.iter().map(place).collect()
    }

    /// Tells the table of symbols what the open texts define now, saved or not.
    pub(crate) fn share_symbols(&mut self) {
        for doc in self.docs.values_mut().filter(|d| d.kind == DocKind::File && !d.is_large()) {
            if let Some(path) = doc.path.clone() {
                let symbols = doc.symbols();
                self.bg.symbols.set(&path, symbols);
            }
        }
    }
}

fn definition(s: &mut Session, a: &Value) -> CmdResult {
    let name = symbol_name(s, a)?;
    let beside = p::flag(a, "beside");
    let server = if p::str(a, "symbol").is_some() { Ok(None) } else { s.server_is_ready() };
    let ready = server == Ok(Some(true));
    // One that is still reading the project would keep everybody waiting for what is known here.
    let places = if ready { Vec::new() } else { s.definitions(&name) };
    if places.is_empty() && matches!(server, Ok(Some(_))) {
        let at = name_at_caret(s)?.0.start;
        s.ask_server(What::Definition, name, at, beside, !ready).map_err(CmdError::Failed)?;
        return OK;
    }
    match server {
        Err(why) if places.is_empty() => return Err(CmdError::Failed(why)),
        Err(why) => s.complain(why),
        Ok(_) => {}
    }
    offer(s, format!("Definitions of {name}"), places, &name, beside)
}

/// Goes to the only place, or lets the user choose.
pub(crate) fn offer(s: &mut Session, title: String, places: Vec<Place>, name: &str, beside: bool) -> CmdResult {
    match places.as_slice() {
        [] => Err(CmdError::Failed(format!("{name} was not found"))),
        [one] => {
            s.note_jump();
            let from = s.active_view();
            let view = s.open_file(&one.path.clone(), false).map_err(CmdError::Failed)?;
            if let Some(from) = from.filter(|_| beside) {
                s.show_beside(from, view);
            }
            s.go_to_line(view, one.line, one.column);
            OK
        }
        _ => {
            s.show_palette(PaletteKind::Places { title, places });
            OK
        }
    }
}

/// Every use of `name` in the project's code as a whole word, read straight from the files, and
/// whether all files were read.
fn references(s: &Session, name: &str) -> (Vec<Place>, bool) {
    const MOST: usize = 2000;
    let options = notebrace_search::find::Options { case_sensitive: true, whole_word: true, ..Default::default() };
    let Ok(finder) = notebrace_search::find::Finder::new(name, &options) else { return (Vec::new(), true) };
    let mut open = s.open_texts();
    if let Ok((_, doc)) = s.current()
        && let Some(path) = &doc.path
        && !open.iter().any(|(p, _)| p == path)
    {
        open.push((path.clone(), doc.buffer.text()));
    }
    let find = |path: &std::path::Path, text: &str| -> Vec<Place> {
        let mut out = Vec::new();
        let (mut line, mut start, mut at) = (0, 0, 0);
        let found = finder.find_all(text);
        let secrets = if found.is_empty() { Vec::new() } else { s.secrets_in_file(path, text) };
        for m in found {
            let between = text.get(at..m.start).unwrap_or_default();
            if let Some(last) = between.rfind('\n') {
                line += between.bytes().filter(|b| *b == b'\n').count();
                start = at + last + 1;
            }
            at = m.start;
            let content = text.get(start..).and_then(|t| t.split('\n').next()).unwrap_or_default();
            out.push(Place {
                path: path.into(),
                line,
                column: m.start - start,
                label: Veiled::of_part(content, start, &secrets).excerpt(160).text,
                detail: format!("{}:{}", s.project.relative(path), line + 1),
            });
        }
        out
    };
    let mut places: Vec<Place> = open.iter().flat_map(|(p, t)| find(p, t)).collect();
    let files = s.bg.files();
    let deadline = web_time::Instant::now() + std::time::Duration::from_millis(1500);
    for f in files.iter().filter(|f| !open.iter().any(|(p, _)| *p == f.path)) {
        if places.len() > MOST || web_time::Instant::now() > deadline {
            return (places, false);
        }
        let languages = notebrace_syntax::registry();
        let is_code = !crate::spell::is_prose_language(&languages.get(languages.detect(Some(&f.path), "")).key);
        if is_code
            && notebrace_files::fs::len(&f.path).is_ok_and(|len| len <= 2_000_000)
            && let Ok(text) = notebrace_files::fs::read_to_string(&f.path)
        {
            places.extend(find(&f.path, &text));
        }
    }
    (places, true)
}

/// Steps through what the last build or search found.
fn result(s: &mut Session, forward: bool) -> CmdResult {
    let jumps: Vec<(Jump, usize)> = match s.bg.source {
        Source::None => return Err(CmdError::Disabled("nothing to step through: search or build first".into())),
        Source::Build => {
            s.bg.problems
                .iter()
                .map(|p| (Jump { path: p.path.clone(), line: p.line.saturating_sub(1), column: p.column.saturating_sub(1) }, p.output_line))
                .collect()
        }
        Source::Find(doc) => {
            let Some(d) = s.docs.get(&doc) else { return Err(CmdError::Disabled("the results are closed".into())) };
            // The tab keeps what earlier searches found; this is about the last one.
            let from = s.bg.search.as_ref().map_or(0, |x| x.from(doc));
            let mut lines: Vec<usize> = d.match_spans.iter().filter(|m| m.start >= from).map(|m| d.buffer.line_of(m.start)).collect();
            lines.dedup();
            lines.into_iter().filter_map(|l| Some((d.jumps.get(l).cloned().flatten()?, l))).collect()
        }
    };
    if jumps.is_empty() {
        return Err(CmdError::Failed("there are no results".into()));
    }
    let n = jumps.len();
    let at = match s.bg.result {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if forward => 0,
        None => n - 1,
    };
    s.bg.result = Some(at);
    let Some((jump, line)) = jumps.get(at).cloned() else { return OK };
    // The line in the list is marked too.
    let list = match s.bg.source {
        Source::Find(doc) => s.tab_of(doc),
        _ => s.output,
    };
    let Some((view, doc)) = list.and_then(|v| s.pair_mut(v)) else { return OK };
    let line = line.min(doc.buffer.line_count() - 1);
    view.sels = Selections::one(notebrace_text::Sel::new(doc.buffer.line_start(line), doc.buffer.line_end(line)));
    view.reveal = Some(Reveal::Centre);
    s.note_jump();
    let view = s.open_file(&jump.path, false).map_err(CmdError::Failed)?;
    s.go_to_line(view, jump.line, jump.column);
    s.say(format!("Result {} of {n}", at + 1));
    s.ask(Request::FocusEditor);
    OK
}

fn change(s: &mut Session, forward: bool) -> CmdResult {
    super::tools::fresh_hunks(s)?;
    let (id, view, doc) = here(s)?;
    let line = doc.buffer.line_of(view.sels.newest().head);
    let h = &doc.hunks;
    let to = if forward { h.iter().find(|h| h.new.start > line).or(h.first()) } else { h.iter().rev().find(|h| h.new.start < line).or(h.last()) };
    let to = to.ok_or_else(|| CmdError::Disabled("there are no changes".into()))?;
    let at = doc.buffer.line_start(to.new.start.min(doc.buffer.line_count() - 1));
    s.note_jump();
    s.jump_to(id, Selections::caret(at));
    OK
}

fn misspelling(s: &mut Session, forward: bool) -> CmdResult {
    let id = s.current_id()?;
    let (_, view, doc) = here(s)?;
    let (b, sel) = (&doc.buffer, view.sels.newest());
    let (count, from) = (b.line_count(), b.line_of(sel.head));
    let mut found = None;
    for i in 0..=count.min(20_000) {
        let line = if forward { (from + i) % count } else { (from + count - i % count) % count };
        let start = b.line_start(line);
        let words: Vec<_> = s.misspelt(doc, line).into_iter().filter(|r| view.display.shows(b, &(start + r.start..start + r.end))).collect();
        let hit = |r: &&std::ops::Range<usize>| match (i, forward) {
            (0, true) => start + r.start >= sel.end(),
            (0, false) => start + r.end <= sel.start(),
            _ => true,
        };
        let w = if forward { words.iter().find(hit) } else { words.iter().rev().find(hit) };
        if let Some(w) = w {
            found = Some(start + w.start..start + w.end);
            break;
        }
    }
    let range = found.ok_or_else(|| CmdError::Failed("no misspelt words".into()))?;
    s.note_jump();
    s.show_range(id, range);
    OK
}

impl Session {
    /// Misspelt words on a line of `doc`, as byte ranges in it, also where the view shows something else.
    pub fn misspelt(&self, doc: &crate::Document, line: usize) -> Vec<std::ops::Range<usize>> {
        let set = &doc.settings;
        let known = |w: &str| set.spelling_additions.iter().chain(&set.spelling_passes).any(|k| k.eq_ignore_ascii_case(w));
        let prose = crate::spell::is_prose_language(&doc.language().key);
        let text = doc.buffer.line(line);
        crate::spell::check_line(&text, doc.highlighter.tokens(line), doc.lang(), prose, &set.spelling_language, &known)
    }
}
