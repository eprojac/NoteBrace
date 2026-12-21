use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use notebrace_syntax::SymbolKind;
use notebrace_text::{Buffer, Edit, EditKind, Sel, Selections, indent_len, is_word_char};
use notebrace_tools::snippet::{self, SnippetDef};

use super::{OK, here};
use crate::completion::{Completion, Item, ItemKind, SHORTEST, words_near};
use crate::request::PaletteKind;
use crate::session::After;
use crate::view::{Reveal, SnippetFields};
use crate::{CmdError, CmdResult, CommandSpec, Document, Session, View, ViewId, p};

pub fn specs() -> Vec<CommandSpec> {
    let hidden = |id, label, run| CommandSpec::motion(id, label, "Snippets", run).hidden();
    vec![
        CommandSpec::edit("text.insertSnippet", "Insert Snippet", "Snippets", |s, a| {
            let body = match (p::str(a, "contents"), p::str(a, "name")) {
                (Some(body), _) => body.to_owned(),
                (None, Some(name)) => {
                    find_snippet(s, name).map(|d| d.body.clone()).ok_or_else(|| CmdError::Params(format!("there is no snippet `{name}`")))?
                }
                (None, None) => return Err(CmdError::Params("`contents` or `name` is required".into())),
            };
            let id = s.current_id()?;
            let vars = a.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect();
            insert(s, id, &body, 0, vars)
        })
        .params(r#"{"contents": "($0)"} or {"name": "trigger"}"#)
        .hidden(),
        CommandSpec::edit("snippet.expand", "Expand Snippet", "Snippets", |s, _| {
            let (id, view, doc) = here(s)?;
            let (body, len) = snippet_at(s, view, doc).ok_or_else(|| CmdError::Disabled("no snippet is called that".into()))?;
            insert(s, id, &body, len, BTreeMap::new())
        }),
        hidden("snippet.nextField", "Next Field", |s, _| field(s, true)),
        hidden("snippet.previousField", "Previous Field", |s, _| field(s, false)),
        hidden("snippet.leave", "Leave the Snippet", |s, _| {
            s.current_mut()?.0.snippet = None;
            OK
        }),
        CommandSpec::app("tools.snippets", "Snippets…", "Tools", |s, _| {
            s.show_palette(PaletteKind::Snippets);
            OK
        })
        .when(crate::needs_view),
        CommandSpec::motion("tools.suggest", "Suggest Now", "Edit", |s, _| {
            s.open_completion(true);
            if s.completion.is_none() {
                s.say("No completions here");
            }
            OK
        }),
        hidden("suggestion.next", "Next Completion", |s, a| {
            if let Some(c) = &mut s.completion {
                if p::flag(a, "page") { c.page(true) } else { c.step(1) }
            }
            OK
        })
        .params(r#"{"page": bool}"#),
        hidden("suggestion.previous", "Previous Completion", |s, a| {
            if let Some(c) = &mut s.completion {
                if p::flag(a, "page") { c.page(false) } else { c.step(-1) }
            }
            OK
        })
        .params(r#"{"page": bool}"#),
        hidden("suggestion.cancel", "Close Completions", |s, _| {
            s.completion = None;
            OK
        }),
        CommandSpec::edit("suggestion.accept", "Take the Suggestion", "Snippets", |s, a| {
            let Some(mut c) = s.completion.take() else { return OK };
            if let Some(i) = p::usize(a, "index") {
                c.selected = i;
            }
            let Some(item) = c.current().cloned() else { return OK };
            if let Some(body) = &item.snippet {
                return insert(s, c.view, body, c.typed.len(), BTreeMap::new());
            }
            let Some((view, doc)) = s.pair(c.view) else { return OK };
            if item.label == c.typed && view.sels.all_empty() {
                // It stands there already.
                return OK;
            }
            let edits = view.sels.iter().map(|x| Edit::replace(start_of(&doc.buffer, x, &c.typed)..x.end(), item.label.clone())).collect();
            s.edit(c.view, edits, After::Follow, EditKind::Other);
            super::edit::suggestion_taken(s, c.view);
            OK
        })
        .params(r#"{"index": n}"#)
        .hidden(),
        CommandSpec::edit("tools.expandAbbreviation", "Expand Abbreviation", "Tools", |s, _| {
            let (id, view, doc) = here(s)?;
            let found = abbreviation_at(view, doc).filter(|(_, typed)| everywhere(view, doc, *typed));
            let (body, len) = found.ok_or_else(|| CmdError::Disabled("there is no abbreviation at the caret".into()))?;
            insert(s, id, &body, len, BTreeMap::new())
        }),
    ]
}

fn find_snippet<'a>(s: &'a Session, name: &str) -> Option<&'a SnippetDef> {
    let lang = s.current().ok().map(|(_, d)| d.language().key.as_str()).unwrap_or_default();
    let named = || s.prefs.snippets.iter().filter(|d| d.trigger == name || d.label == name);
    named().find(|d| applies(d, lang)).or_else(|| named().next())
}

pub(crate) fn applies(def: &SnippetDef, lang: &str) -> bool {
    def.languages.is_empty() || def.languages.iter().any(|l| l == lang)
}

/// The text between the last space and the caret.
fn before(view: &View, doc: &Document) -> String {
    doc.buffer.before(view.sels.newest().head).into_owned()
}

/// The snippet whose trigger stands before the caret, and the trigger's length.
pub fn trigger_at(s: &Session, view: &View, doc: &Document) -> Option<(String, usize)> {
    if !view.sels.all_empty() || !doc.settings.tab_expands_snippets {
        return None;
    }
    let text = before(view, doc);
    let lang = &doc.language_at(view.sels.newest().head).key;
    let fits = |d: &&SnippetDef| {
        !d.trigger.is_empty()
            && applies(d, lang)
            && text.strip_suffix(d.trigger.as_str()).is_some_and(|rest| {
                // A trigger is a word of its own, not the end of a longer one.
                !d.trigger.starts_with(is_word_char) || !rest.ends_with(|c: char| is_word_char(c) || c == '.')
            })
    };
    s.prefs.snippets.iter().filter(fits).max_by_key(|d| (d.trigger.len(), !d.languages.is_empty())).map(|d| (d.body.clone(), d.trigger.len()))
}

fn abbreviation_at(view: &View, doc: &Document) -> Option<(String, usize)> {
    let text = before(view, doc);
    let start = text.rfind(|c: char| c.is_whitespace() || (c == '>' && text.ends_with('>'))).map_or(0, |i| i + 1);
    let mut abbr = text.get(start..)?;
    // After a tag, the abbreviation starts behind it.
    if let Some(i) = abbr.rfind('<').and_then(|lt| abbr.get(lt..)?.find('>').map(|gt| lt + gt + 1)) {
        abbr = abbr.get(i..)?;
    }
    let lang = &doc.language_at(view.sels.newest().head).key;
    let body = notebrace_tools::abbreviation::expand(abbr, lang)?;
    Some((body, abbr.len()))
}

/// What Tab expands at the caret: a snippet, or an abbreviation in markup and style sheets. With
/// several carets, all of them have to stand behind it.
pub fn snippet_at(s: &Session, view: &View, doc: &Document) -> Option<(String, usize)> {
    trigger_at(s, view, doc)
        .or_else(|| if view.sels.all_empty() && doc.settings.tab_expands_snippets { abbreviation_at(view, doc) } else { None })
        .filter(|(_, typed)| everywhere(view, doc, *typed))
}

/// Whether the `typed` bytes before the newest caret stand before every other one too.
fn everywhere(view: &View, doc: &Document, typed: usize) -> bool {
    let typed = typed_at(view, doc, typed);
    view.sels.iter().all(|x| typed.is_empty() || start_of(&doc.buffer, x, &typed) < x.start())
}

/// The `typed` bytes before the newest caret.
fn typed_at(view: &View, doc: &Document, typed: usize) -> String {
    let at = view.sels.newest().start();
    doc.buffer.slice(doc.buffer.clamp(at.saturating_sub(typed))..at)
}

/// Where `x` starts together with `typed` in front of it, if that stands there.
fn start_of(b: &Buffer, x: &Sel, typed: &str) -> usize {
    let from = b.clamp(x.start().saturating_sub(typed.len()));
    if b.slice_cow(from..x.start()) == typed { from } else { x.start() }
}

fn variables(s: &Session, doc: &Document, sel: &Sel, extra: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let b = &doc.buffer;
    let line = b.line_of(sel.start());
    let word = b.slice(notebrace_text::word_at(b, sel.head, &doc.settings.word_breaks));
    let name = |p: Option<&std::ffi::OsStr>| p.map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let path = doc.path.as_deref();
    let selected = b.slice(sel.range());
    let mut vars: BTreeMap<String, String> = [
        ("TM_SELECTED_TEXT", selected),
        ("TM_CURRENT_LINE", b.line(line).into_owned()),
        ("TM_CURRENT_WORD", word),
        ("TM_LINE_INDEX", line.to_string()),
        ("TM_LINE_NUMBER", (line + 1).to_string()),
        ("TM_FILENAME", path.map_or_else(|| doc.title(), |p| name(p.file_name()))),
        ("TM_FILENAME_BASE", name(path.and_then(|p| p.file_stem()))),
        ("TM_FILEPATH", path.map(|p| p.display().to_string()).unwrap_or_default()),
        ("TM_DIRECTORY", doc.folder().map(|p| p.display().to_string()).unwrap_or_default()),
        ("AUTHOR", std::env::var("USER").unwrap_or_default()),
        ("CLIPBOARD", s.clipboard.latest().map(|c| c.text.clone()).unwrap_or_default()),
        ("PROJECT_NAME", s.project.name().unwrap_or_default()),
    ]
    .map(|(k, v)| (k.to_owned(), v))
    .into();
    let now = chrono::Local::now();
    for (k, f) in [("CURRENT_YEAR", "%Y"), ("CURRENT_MONTH", "%m"), ("CURRENT_DATE", "%d"), ("CURRENT_HOUR", "%H"), ("CURRENT_MINUTE", "%M")] {
        vars.insert(k.into(), now.format(f).to_string());
    }
    vars.extend(extra.clone());
    vars
}

/// Puts a snippet at every caret in place of the selection and the `typed` bytes before it, where the
/// same stands as before the newest caret.
pub(crate) fn insert(s: &mut Session, id: ViewId, body: &str, typed: usize, extra: BTreeMap<String, String>) -> CmdResult {
    let snippet = snippet::parse(body).map_err(CmdError::Failed)?;
    let Some((view, doc)) = s.pair(id) else { return OK };
    let b = &doc.buffer;
    let typed = typed_at(view, doc, typed);
    let mut mirrors = Vec::new();
    let (mut edits, mut shift, mut fields) = (Vec::new(), 0isize, Vec::<(u32, Vec<Range<usize>>, Vec<String>)>::new());
    for x in view.sels.iter() {
        let range = start_of(b, x, &typed)..x.end();
        let line = b.line(b.line_of(range.start));
        let lead = line.get(..indent_len(&line).min(range.start - b.line_start(b.line_of(range.start)))).unwrap_or_default().to_owned();
        let cx = snippet::Context { vars: variables(s, doc, x, &extra), indent: lead, tab: doc.indent.unit() };
        let (made, transforms) = snippet.expand_with_transforms(&cx);
        let base = (range.start as isize + shift) as usize;
        for stop in made.stops {
            let ranges = stop.ranges.iter().map(|r| r.start + base..r.end + base);
            match fields.iter_mut().find(|f| f.0 == stop.number) {
                Some(f) => f.1.extend(ranges),
                None => fields.push((stop.number, ranges.collect(), stop.choices)),
            }
        }
        mirrors.extend(transforms.into_iter().map(|mut m| {
            m.range = m.range.start + base..m.range.end + base;
            m
        }));
        shift += made.text.len() as isize - range.len() as isize;
        edits.push(Edit::replace(range, made.text));
    }
    let mirrors: Vec<_> = mirrors.into_iter().filter_map(|m| Some((fields.iter().position(|f| f.0 == m.number)?, m))).collect();
    let first = fields.first().map(|f| f.1.clone()).unwrap_or_default();
    let sels = Selections::from_vec(first.iter().map(|r| Sel::new(r.start, r.end)).collect()).unwrap_or_default();
    s.edit(id, edits, After::To(sels), EditKind::Other);
    let (stops, choices): (Vec<_>, Vec<_>) = fields.into_iter().map(|f| (f.1, f.2)).unzip();
    s.change_view(id, |v| v.snippet = (stops.len() > 1).then_some(SnippetFields { stops, choices, current: 0, mirrors }));
    s.offer_choices(id);
    OK
}

fn field(s: &mut Session, forward: bool) -> CmdResult {
    let (id, view, _) = here(s)?;
    let Some(snippet) = &view.snippet else { return OK };
    let to = if forward { Some(snippet.current + 1) } else { snippet.current.checked_sub(1) };
    let Some((to, stop)) = to.and_then(|i| Some((i, snippet.stops.get(i)?))) else { return OK };
    let last = to + 1 == snippet.stops.len();
    let sels = Selections::from_vec(stop.iter().map(|r| Sel::new(r.start, r.end)).collect()).unwrap_or_default();
    s.set_sels(id, sels, Some(Reveal::Nearest));
    s.change_view(id, |v| match &mut v.snippet {
        Some(f) if !last => f.current = to,
        // The last one is where the snippet ends.
        _ => v.snippet = None,
    });
    s.offer_choices(id);
    OK
}

impl Session {
    /// Writes the field being typed in to the places that show it changed.
    pub(crate) fn update_mirrors(&mut self, id: ViewId) {
        let Some((view, doc)) = self.pair(id) else { return };
        let Some(fields) = view.snippet.as_ref().filter(|f| !f.mirrors.is_empty()) else { return };
        let Some(field) = fields.stops.get(fields.current).and_then(|s| s.first()) else { return };
        let (value, doc_id) = (doc.buffer.slice(field.clone()), view.doc);
        let edits: Vec<Edit> = fields
            .mirrors
            .iter()
            .filter(|(i, _)| *i == fields.current)
            .map(|(_, m)| (m.range.clone(), m.apply(&value)))
            .filter(|(range, text)| doc.buffer.slice(range.clone()) != *text)
            .map(|(range, text)| Edit::replace(range, text))
            .collect();
        if edits.is_empty() {
            return;
        }
        let edits = notebrace_text::normalise(edits);
        // What replaces a place grows out of it, so its new end is known only from here.
        let after: Vec<(Range<usize>, Range<usize>)> = {
            let mut shift = 0isize;
            edits
                .iter()
                .map(|e| {
                    let start = (e.range.start as isize + shift) as usize;
                    shift += e.text.len() as isize - e.range.len() as isize;
                    (e.range.clone(), start..start + e.text.len())
                })
                .collect()
        };
        let old: Vec<Range<usize>> = fields.mirrors.iter().map(|(_, m)| m.range.clone()).collect();
        let Some(inverse) = self.apply_everywhere(doc_id, &edits) else { return };
        let Some((view, doc)) = self.pair_mut(id) else { return };
        for ((_, m), old) in view.snippet.iter_mut().flat_map(|f| &mut f.mirrors).zip(&old) {
            m.range = after.iter().find(|(was, _)| was == old).map_or_else(|| m.range.clone(), |(_, new)| new.clone());
        }
        doc.history.extend_last(edits, inverse, view.sels.clone());
    }

    /// Opens the list with the choices of the field the caret is in, if it has any.
    fn offer_choices(&mut self, id: ViewId) {
        let Some(view) = self.view(id) else { return };
        let Some(choices) = view.snippet.as_ref().and_then(|f| f.choices.get(f.current)).filter(|c| !c.is_empty()) else { return };
        let pool = choices.iter().map(|c| Item { label: c.clone(), kind: ItemKind::Word, detail: String::new(), snippet: None }).collect();
        let start = view.sels.newest().start();
        self.completion = Completion::new(id, start, String::new(), pool, true);
    }

    /// Called after typing: narrows the open list, or sees to it that one opens soon.
    pub(crate) fn typed(&mut self, id: ViewId, text: &str) {
        let wordy = text.chars().all(|c| is_word_char(c) || c == '$');
        if self.completion.is_some() {
            if wordy {
                self.refilter_completion(id)
            } else {
                self.completion = None
            }
            if self.completion.is_some() {
                return;
            }
        }
        self.complete_at = None;
        self.know_scopes(id);
        let Some((view, doc)) = self.pair(id) else { return };
        let set = &doc.settings;
        let lang = doc.language_at(view.sels.newest().head).key.as_str();
        let tag = text == "<" && lang == "html";
        if !set.suggestions || !(wordy || tag) || text.chars().count() != 1 || doc.buffer.len() as u64 > set.suggestion_file_limit {
            return;
        }
        let at = view.sels.newest().head;
        let scope = doc.scope_at(doc.buffer.clamp(at.saturating_sub(1)));
        if scope.is_comment() || scope.is_string() || crate::spell::is_prose_language(lang) {
            return;
        }
        // What stands between tags is prose.
        if !tag && scope == notebrace_syntax::Scope::Text && matches!(lang, "html" | "xml" | "vue" | "svelte") {
            return;
        }
        self.complete_at = Some(Instant::now() + Duration::from_millis(set.suggestion_delay));
    }

    /// Fits the open list to the text now before the caret.
    pub(crate) fn refilter_completion(&mut self, id: ViewId) {
        let Some(c) = &self.completion else { return };
        let (start, manual) = (c.start, c.manual);
        let order = self.settings().suggestion_order;
        let typed = self.pair(id).and_then(|(view, doc)| {
            let head = view.sels.newest().head;
            (c.view == id && head >= start).then(|| doc.buffer.slice(start..head)).filter(|t| t.chars().all(|c| is_word_char(c) || c == '$'))
        });
        self.completion.take_if(|c| !typed.is_some_and(|t| (manual || !t.is_empty()) && c.narrow(t, order)));
        self.know_words(id);
    }

    /// The language's own words count as whole: Enter after `pass` or `int` starts a line even when
    /// the text has a `password` and an `interval`.
    fn know_words(&mut self, id: ViewId) {
        self.know_scopes(id);
        let Some(c) = &self.completion else { return };
        let start = c.start;
        let own = self.doc_of(id).is_some_and(|d| {
            notebrace_syntax::registry().knows(d.language_at(start).id, &c.typed)
                || matches!(d.scope_at(start).name().split('.').next(), Some("keyword" | "storage" | "constant"))
                || matches!(d.scope_at(start), notebrace_syntax::Scope::VariableLanguage)
        });
        self.completion.iter_mut().for_each(|c| c.whole |= own);
    }

    /// Gathers suggestions for the word at the caret and opens the list.
    pub fn open_completion(&mut self, manual: bool) {
        if let Some(c) = &mut self.completion {
            c.step(1);
            return;
        }
        let Some(id) = self.active_view() else { return };
        let Some(symbols) = self.doc_of_mut(id).map(|d| d.symbols_lately()) else { return };
        let Some((view, doc)) = self.pair(id) else { return };
        if doc.read_only {
            return;
        }
        let b = &doc.buffer;
        // Every caret must stand after the same part of a word.
        let part = |head: usize| {
            let line = b.before(head);
            let n = line.chars().rev().take_while(|c| is_word_char(*c) || *c == '$').map(char::len_utf8).sum::<usize>();
            line.get(line.len() - n..).unwrap_or_default().to_owned()
        };
        let head = view.sels.newest().head;
        let typed = part(head);
        if !view.sels.iter().all(|x| part(x.start()) == typed) || (!manual && (typed.is_empty() && b.char_before(head) != Some('<'))) {
            return;
        }
        if typed.starts_with(|c: char| c.is_ascii_digit()) {
            return;
        }
        let start = head - typed.len();
        let mut seen = HashSet::new();
        let mut pool: Vec<Item> = Vec::new();
        let mut add = |item: Item| {
            if item.snippet.is_some() || seen.insert(item.label.clone()) {
                pool.push(item);
            }
        };
        let lang = doc.language_at(head).key.clone();
        for d in self.prefs.snippets.iter().filter(|d| doc.settings.tab_expands_snippets && !d.trigger.is_empty() && applies(d, &lang)) {
            add(Item { label: d.trigger.clone(), kind: ItemKind::Snippet, detail: d.label.clone(), snippet: Some(d.body.clone()) });
        }
        for s in symbols.iter().filter(|s| !matches!(s.kind, SymbolKind::Heading)) {
            add(Item { label: s.name.clone(), kind: ItemKind::Symbol(s.kind), detail: String::new(), snippet: None });
        }
        let after_mark = matches!(b.char_before(start), Some('<')) || b.slice(b.clamp(start.saturating_sub(2))..start) == "</";
        if lang == "html" && after_mark {
            for tag in HTML_TAGS {
                add(Item { label: (*tag).into(), kind: ItemKind::Tag, detail: String::new(), snippet: None });
            }
        }
        let mut short = HashSet::new();
        let heads: Vec<usize> = view.sels.iter().map(|x| x.start()).collect();
        let hidden = |d: &Document| Some(self.look(d)).filter(|l| l.hide.is_some());
        for word in words_near(b, head, &heads, 4000, hidden(doc).as_ref()) {
            if word.len() < SHORTEST {
                short.insert(word);
                continue;
            }
            add(Item { label: word, kind: ItemKind::Word, detail: String::new(), snippet: None });
        }
        for other in self.docs.values().filter(|d| d.id != doc.id && d.lang() == doc.lang() && d.buffer.len() < 1_000_000).take(12) {
            for word in words_near(&other.buffer, 0, &[], 1500, hidden(other).as_ref()).into_iter().filter(|w| w.len() >= SHORTEST) {
                add(Item { label: word, kind: ItemKind::Word, detail: self.title_of(other), snippet: None });
            }
        }
        // The project's names are many: only those that can match are kept.
        let first = typed.chars().next().map(|c| c.to_ascii_lowercase());
        let mut budget = 3000;
        self.bg.symbols.each(|path, s| {
            let fits = first.is_none_or(|f| s.name.chars().any(|c| c.to_ascii_lowercase() == f));
            if budget > 0 && fits && !matches!(s.kind, SymbolKind::Heading | SymbolKind::Key | SymbolKind::Selector) {
                budget -= 1;
                add(Item {
                    label: s.name.clone(),
                    kind: ItemKind::Symbol(s.kind),
                    detail: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    snippet: None,
                });
            }
        });
        self.completion = Completion::with_short(id, start, typed, pool, short, manual);
        self.know_words(id);
    }
}

const HTML_TAGS: &[&str] = &[
    "a",
    "article",
    "aside",
    "audio",
    "body",
    "button",
    "canvas",
    "caption",
    "code",
    "details",
    "dialog",
    "div",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "head",
    "header",
    "html",
    "iframe",
    "img",
    "input",
    "label",
    "legend",
    "link",
    "main",
    "meta",
    "nav",
    "option",
    "output",
    "picture",
    "pre",
    "progress",
    "script",
    "section",
    "select",
    "source",
    "span",
    "strong",
    "style",
    "summary",
    "table",
    "tbody",
    "template",
    "textarea",
    "thead",
    "title",
    "video",
];
