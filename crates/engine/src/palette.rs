//! The list at the top of the window: commands, files, symbols, places and choices, narrowed by
//! typing and previewed while moving through it.

use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path, PathBuf, is_separator};
use std::sync::Arc;

use notebrace_config::keys::KeyScheme;
use notebrace_search::by_name::{self, Target};
use notebrace_search::find::Finder;
use notebrace_search::fuzzy::{self, Match};
use notebrace_search::index::FileEntry;
use notebrace_syntax::{Symbol, registry};
use notebrace_text::{Buffer, Edit, OffsetMap, Point, Sel, Selections};
use serde_json::{Value, json};

use crate::bytes::Shown;
use crate::clipboard::first_line;
use crate::holes::Veiled;
use crate::layout::Group;
use crate::project::slashed;
use crate::request::{PaletteKind, Request};
use crate::seek::Seeker;
use crate::session::Session;
use crate::symbols::Place;
use crate::view::ViewId;

/// What choosing an entry does.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Command {
        id: String,
        args: Value,
    },
    File(PathBuf),
    Place(Place),
    /// A range in the text the list is about.
    Range(std::ops::Range<usize>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub label: String,
    /// Bytes of the label that match what was typed.
    pub positions: Vec<usize>,
    pub detail: String,
    pub detail_positions: Vec<usize>,
    /// Shown at the right: keys, or a line number.
    pub hint: String,
    /// The kind of a symbol.
    pub letter: Option<char>,
    /// Levels the label is set in.
    pub depth: usize,
    pub action: Action,
}

impl Item {
    fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            positions: Vec::new(),
            detail: String::new(),
            detail_positions: Vec::new(),
            hint: String::new(),
            letter: None,
            depth: 0,
            action,
        }
    }
    fn command(label: impl Into<String>, id: &str, args: Value) -> Self {
        Self::new(label, Action::Command { id: id.into(), args })
    }
    fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    fn matched(mut self, m: Match) -> Self {
        self.positions = m.positions;
        self
    }
    /// Takes `name` as it may be shown for the label.
    fn named(mut self, name: Veiled) -> Self {
        self.positions = self.positions.iter().filter_map(|at| name.place(*at)).collect();
        self.label = name.text;
        self
    }
}

/// What to go back to when the list is left without choosing.
#[derive(Clone, Debug)]
struct Origin {
    view: Option<ViewId>,
    sels: Selections,
    scroll: (f64, f32),
    folds: Vec<std::ops::Range<usize>>,
    bytes: Option<crate::bytes::BytesView>,
    scheme: Option<Value>,
    /// The tabs, with which are in front and in what order they were used: looking at an entry goes
    /// through them.
    groups: Vec<Group>,
    focused: usize,
}

/// How an entry is opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum How {
    #[default]
    Here,
    /// In a tab shown beside the active one.
    Beside,
    /// In the place of the active tab.
    Instead,
    /// In a tab, keeping the list open.
    Keep,
}

pub struct Palette {
    pub kind: PaletteKind,
    pub query: String,
    pub items: Vec<Item>,
    pub selected: usize,
    /// Start with the query selected, so typing replaces it.
    pub select_query: bool,
    /// A tab opened only to show what an entry leads to. The tab strip leaves it out.
    pub peek: Option<ViewId>,
    /// The text that `:`, `@` and `#` look in, when a file is named before them.
    about: Option<ViewId>,
    origin: Origin,
    /// Everything the list is made from, for the kinds that do not change while it is open.
    pool: Vec<Item>,
    /// Files used lately, the last one first, as of when the list opened, and the one in front then.
    near: Vec<PathBuf>,
    front: Option<PathBuf>,
    /// What the entries were made from, to tell when there is more.
    made_from: Option<[usize; 4]>,
}

/// Entries listed at most.
const LISTED: usize = 300;
/// Files above this are not opened just to look at them.
const PEEK_LIMIT: u64 = 8_000_000;

impl Palette {
    /// The text of the views `there` tells was changed: what the palette goes back to moves along.
    pub(crate) fn follow(&mut self, edits: &[Edit], there: &dyn Fn(ViewId) -> bool, buffer: &Buffer) {
        if self.origin.view.is_some_and(there) {
            let mut to = OffsetMap::new(edits);
            self.origin.sels = self.origin.sels.after(edits);
            self.origin.folds = crate::folding::follow(&self.origin.folds, &mut to, buffer);
        }
    }

    pub fn open(s: &Session, kind: PaletteKind, view: Option<ViewId>) -> Self {
        let v = view.and_then(|v| s.view(v));
        let origin = Origin {
            view,
            sels: v.map(|v| v.sels.clone()).unwrap_or_default(),
            scroll: v.map_or((0.0, 0.0), |v| (v.scroll_row, v.scroll_x)),
            folds: v.map(|v| v.folds.clone()).unwrap_or_default(),
            bytes: v.and_then(|v| v.bytes),
            scheme: s.prefs.window.get("theme").cloned(),
            groups: s.groups.clone(),
            focused: s.focused,
        };
        let (query, select_query) = match &kind {
            PaletteKind::ByName(text) => (text.clone(), false),
            PaletteKind::Commands => (s.palette_query.clone(), true),
            _ => (String::new(), false),
        };
        let front = s.active_view().and_then(|v| s.doc_of(v)).and_then(|d| d.path.clone());
        let mut this = Self {
            kind,
            query,
            items: Vec::new(),
            selected: 0,
            select_query,
            peek: None,
            about: None,
            origin,
            pool: Vec::new(),
            near: Vec::new(),
            front,
            made_from: None,
        };
        this.pool = pool(s, &this.kind);
        if matches!(this.kind, PaletteKind::ByName(_)) {
            this.near = near(s, this.front.as_deref());
        }
        this.fill(s);
        this.selected = this.first_choice(s);
        this
    }

    /// What the empty field says.
    pub fn placeholder(&self) -> &str {
        match &self.kind {
            PaletteKind::Commands => "Run a command",
            PaletteKind::ByName(_) => "File name, then :line, @symbol or #text",
            PaletteKind::ProjectSymbols => "Symbol in the project",
            PaletteKind::Places { title, .. } => title,
            PaletteKind::Language => "Language",
            PaletteKind::Theme => "Colours",
            PaletteKind::KeyScheme => "Key scheme",
            PaletteKind::Encoding { save: true } => "Save with encoding",
            PaletteKind::Encoding { save: false } => "Open again with encoding",
            PaletteKind::Builds => "Build",
            PaletteKind::Snippets => "Snippet",
            PaletteKind::ClipboardHistory => "Earlier copies",
            PaletteKind::Recent => "Recent folder, project or file",
        }
    }

    /// Shown in place of the entries when there are none.
    pub fn empty_note(&self) -> &'static str {
        match &self.kind {
            PaletteKind::ByName(_) if is_colon(&self.query) => "Type a line number",
            PaletteKind::ByName(_) => match by_name::parse(&self.query) {
                q if !q.file.is_empty() => "Nothing matches",
                q => match q.target {
                    Target::Text(t) if t.is_empty() => "Type a word from this file",
                    Target::Symbol(t) if t.is_empty() => "No symbols in this file",
                    Target::None if self.query.trim().is_empty() => "Open a folder to find its files here",
                    _ => "Nothing matches",
                },
            },
            PaletteKind::ProjectSymbols if self.query.is_empty() => "Type the name of a function, type or heading",
            PaletteKind::ClipboardHistory if self.query.is_empty() => "Nothing was copied yet",
            PaletteKind::Recent if self.query.is_empty() => "Nothing was opened yet",
            PaletteKind::Builds if self.query.is_empty() => "No build fits this file",
            _ => "Nothing matches",
        }
    }

    pub fn current(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }

    /// While schemes are tried on: the one the window had of its own before, if it had one.
    pub(crate) fn scheme_before(&self) -> Option<Option<Value>> {
        matches!(self.kind, PaletteKind::Theme).then(|| self.origin.scheme.clone())
    }

    /// The entry the list starts at: what is set now, or the symbol around the caret.
    fn first_choice(&self, s: &Session) -> usize {
        if matches!(self.kind, PaletteKind::Theme) {
            let now = s.settings().theme.as_str();
            let now = s.prefs.scheme_called(now).map_or(now, |x| x.name.as_str());
            return self.items.iter().position(|i| i.label.eq_ignore_ascii_case(now)).unwrap_or(0);
        }
        if matches!(self.kind, PaletteKind::KeyScheme) {
            return KeyScheme::ALL.iter().position(|k| *k == s.prefs.key_scheme).unwrap_or(0);
        }
        let Some((view, doc)) = self.origin.view.and_then(|v| s.pair(v)) else { return 0 };
        match &self.kind {
            PaletteKind::ByName(q) if q == "@" => {
                let head = view.sels.newest().head;
                let before = |i: &Item| matches!(&i.action, Action::Range(r) if doc.buffer.line_of(r.start) <= doc.buffer.line_of(head));
                self.items.iter().rposition(before).unwrap_or(0)
            }
            PaletteKind::Language => self.items.iter().position(|i| i.label == doc.language().name).unwrap_or(0),
            PaletteKind::Encoding { .. } => self.items.iter().position(|i| i.label == doc.encoding.name()).unwrap_or(0),
            _ => 0,
        }
    }

    /// Makes the list for the query.
    fn fill(&mut self, s: &Session) {
        self.selected = 0;
        self.made_from = Some(self.sources(s));
        self.items = match &self.kind {
            PaletteKind::ByName(_) => by_name(s, self),
            PaletteKind::ProjectSymbols => project_symbols(s, self.query.trim()),
            _ => fuzzy::rank(self.query.trim(), &self.pool, |i| i.label.as_str(), LISTED)
                .into_iter()
                .filter_map(|(i, m)| Some(self.pool.get(i)?.clone().matched(m)))
                .collect(),
        };
    }
}

impl Palette {
    /// Numbers that change when the entries would.
    fn sources(&self, s: &Session) -> [usize; 4] {
        let files = s.bg.files();
        let text = subject(self, &by_name::parse(&self.query)).and_then(|v| s.doc_of(v)).map_or(0, |d| d.buffer.rev() as usize);
        [Arc::as_ptr(&files) as usize, files.len(), s.bg.symbols.version(), text]
    }
}

/// Commands with a set argument, as the list of commands lists them: what it says, the command, and the argument.
fn with_arguments(s: &Session) -> Vec<(String, &'static str, Value)> {
    let mut out = Vec::new();
    if s.active_view().is_some() {
        for l in registry().languages() {
            out.push((format!("Language: {}", l.name), "view.language", json!({"language": l.key})));
        }
        for (label, to) in [("Unix (LF)", "unix"), ("Windows (CRLF)", "windows"), ("Old Mac (CR)", "mac")] {
            out.push((format!("Line Endings: {label}"), "view.lineEnding", json!({"to": to})));
        }
        out.push(("Indentation: Turn Tabs into Spaces".to_owned(), "view.indentation", json!({"tabs": false, "convert": true})));
        out.push(("Indentation: Turn Spaces into Tabs".to_owned(), "view.indentation", json!({"tabs": true, "convert": true})));
        out.push(("Indentation: Work It Out from the Text".to_owned(), "view.indentation", json!({"detect": true})));
        out.extend([2, 4, 8].map(|n| (format!("Indentation: Width {n}"), "view.indentation", json!({"width": n}))));
        out.extend((1..=9).map(|n| (format!("Folds: From Depth {n}"), "fold.level", json!({"level": n}))));
        if s.active_view().is_some_and(|v| s.shows_bytes(v)) {
            let copies = crate::menu::BYTE_FORMS.map(|(label, form)| (format!("Bytes: {label}"), "bytes.copy", json!({"as": form})));
            let views = Shown::ALL.map(|v| (format!("Bytes: Show {}", v.label()), "bytes.show", json!({"as": v.name()})));
            out.extend(copies.into_iter().chain(views));
        }
        for (system, task) in crate::cmd::builds(s) {
            let task = task.and_then(|i| system.tasks.get(i)).map(|v| v.name.clone());
            let label = task.as_ref().map_or_else(|| format!("Build: {}", system.name), |v| format!("Build: {} - {v}", system.name));
            out.push((label, "tools.build", build_args(&system.name, task.as_deref())));
        }
        out.extend(s.prefs.macros.iter().map(|name| (format!("Macro: {name}"), "macro", json!({"name": name}))));
    }
    out.extend(s.prefs.entries.iter().filter_map(|(caption, id, args)| Some((caption.clone(), s.registry.get(id)?.id, args.clone()))));
    out.extend(KeyScheme::ALL.iter().map(|k| (format!("Key Scheme: {}", k.title()), "settings.keyScheme", json!({"scheme": k.word()}))));
    out.extend(crate::menu::PANES.map(|(label, kind)| (format!("Panes: {label}"), "view.panes", json!({"panes": kind}))));
    out
}

/// The entry that keeps the language in front for every file with the same ending.
pub(crate) fn always(s: &Session) -> Option<(String, &'static str)> {
    let (_, doc) = s.current().ok()?;
    let ending = crate::cmd::ending(doc)?;
    let built_in = registry().detect(doc.path.as_deref(), "");
    (doc.lang_chosen || doc.lang() != built_in).then(|| (format!("Open Every .{ending} File as {}", doc.language().name), "view.languageForEnding"))
}

fn build_args(name: &str, task: Option<&str>) -> Value {
    task.map_or_else(|| json!({"name": name}), |v| json!({"name": name, "task": v}))
}

fn pool(s: &Session, kind: &PaletteKind) -> Vec<Item> {
    match kind {
        PaletteKind::ByName(_) | PaletteKind::ProjectSymbols => Vec::new(),
        PaletteKind::Commands => {
            let mut all: Vec<Item> = s
                .registry
                .all()
                .iter()
                .filter(|c| c.palette && c.id != "tools.commands" && s.refusal(c).is_none())
                .map(|c| (format!("{}: {}", c.area, c.label.trim_end_matches('…')), c.id, json!({})))
                .chain(with_arguments(s))
                .map(|(label, id, args)| {
                    let keys = s.prefs.shortcut(id, &args).unwrap_or_default();
                    Item::command(label, id, args).hint(keys)
                })
                .collect();
            let rank = |i: &Item| s.palette_used.iter().position(|u| *u == i.label).unwrap_or(usize::MAX);
            all.sort_by(|a, b| (rank(a), &a.label).cmp(&(rank(b), &b.label)));
            all
        }
        PaletteKind::Places { places, .. } => {
            places.iter().map(|p| Item::new(p.label.clone(), Action::Place(p.clone())).detail(p.detail.clone())).collect()
        }
        PaletteKind::Language => {
            let mut all: Vec<Item> = registry()
                .languages()
                .iter()
                .map(|l| {
                    Item::command(l.name.clone(), "view.language", json!({"language": l.key}))
                        .hint(l.extensions.iter().take(3).map(|e| format!(".{e}")).collect::<Vec<_>>().join(" "))
                })
                .collect();
            all.sort_by_key(|i| i.label.to_lowercase());
            all.extend(always(s).map(|(label, id)| Item::command(label, id, json!({}))));
            all
        }
        PaletteKind::Theme => {
            let system = Item::command("Auto", "view.theme", json!({"id": "auto"})).detail("Follows the light or dark look of the system");
            std::iter::once(system)
                .chain(s.prefs.schemes.iter().map(|c| {
                    Item::command(c.name.clone(), "view.theme", json!({"id": c.name})).detail(c.about.clone()).hint(if c.dark {
                        "dark"
                    } else {
                        "light"
                    })
                }))
                .collect()
        }
        PaletteKind::KeyScheme => {
            let one = |k: &KeyScheme| Item::command(k.title(), "settings.keyScheme", json!({"scheme": k.word()})).detail(k.about());
            KeyScheme::ALL.iter().map(one).collect()
        }
        PaletteKind::Encoding { save } => {
            let id = if *save { "view.encoding" } else { "file.reopenWithEncoding" };
            notebrace_files::Encoding::all().iter().map(|e| Item::command(e.name(), id, json!({"encoding": e.name()}))).collect()
        }
        PaletteKind::Builds => crate::cmd::builds(s)
            .into_iter()
            .map(|(system, task)| {
                let task = task.and_then(|i| system.tasks.get(i)).cloned();
                let label = task.as_ref().map_or_else(|| system.name.clone(), |v| format!("{} - {}", system.name, v.name));
                let (cmd, shell) =
                    task.as_ref().filter(|v| !v.run.is_empty() || !v.shell.is_empty()).map_or((&system.run, &system.shell), |v| (&v.run, &v.shell));
                let line = if cmd.is_empty() { shell.clone() } else { cmd.join(" ") };
                Item::command(label, "tools.build", build_args(&system.name, task.as_ref().map(|v| v.name.as_str()))).detail(s.veiled(&line))
            })
            .collect(),
        PaletteKind::Snippets => {
            let lang = s.current().map(|(v, d)| d.language_at(v.sels.newest().head).key.clone()).unwrap_or_default();
            let fits = s.prefs.snippets.iter().filter(|d| crate::cmd::snippet_applies(d, &lang));
            fits.map(|d| {
                Item::command(if d.label.is_empty() { d.trigger.clone() } else { d.label.clone() }, "text.insertSnippet", json!({"contents": d.body}))
                    .hint(d.trigger.clone())
            })
            .collect()
        }
        PaletteKind::ClipboardHistory => {
            let entry = |(i, c): (usize, &crate::clipboard::Copied)| {
                let first = if s.hides_secrets(s.settings()) { s.veiled(&c.shown) } else { first_line(&c.text).trim().to_owned() };
                let first: String = if first.is_empty() { "(white space)".into() } else { first.chars().take(120).collect() };
                let lines = c.text.lines().count();
                Item::command(first, "edit.pasteFromHistory", json!({"index": i})).hint(if lines > 1 {
                    format!("{lines} lines")
                } else {
                    String::new()
                })
            };
            s.clipboard.history().iter().enumerate().map(entry).collect()
        }
        PaletteKind::Recent => {
            let name = |p: &PathBuf| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
            let one = |p: &PathBuf, hint: &str| Item::command(name(p), "file.open", json!({"path": p.to_string_lossy()})).detail(home(p)).hint(hint);
            let folders = s
                .recent_folders
                .iter()
                .map(|p| one(p, if p.extension().is_some_and(|e| e == crate::project::EXTENSION) { "project" } else { "folder" }));
            folders.chain(s.recent_files.iter().map(|p| one(p, "file"))).collect()
        }
    }
}

/// `path` with the home folder written as `~`.
pub fn home(path: &Path) -> String {
    match std::env::home_dir().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The text that `:`, `@` and `#` look in: the file found for the part before them, or the one in
/// front.
fn subject(p: &Palette, query: &by_name::Query) -> Option<ViewId> {
    if query.file.is_empty() { p.origin.view } else { p.about }
}

/// Only a colon yet: a line number is to follow.
fn is_colon(query: &str) -> bool {
    !query.trim().is_empty() && query.trim().chars().all(|c| c == ':')
}

fn by_name(s: &Session, p: &Palette) -> Vec<Item> {
    if is_colon(&p.query) {
        return Vec::new();
    }
    let query = by_name::parse(&p.query);
    match (query.target.clone(), subject(p, &query).and_then(|v| s.doc_of(v))) {
        (Target::None, _) => files(s, p, query.file.trim()),
        (_, None) => Vec::new(),
        (Target::Line { line, column }, Some(doc)) => {
            let b = &doc.buffer;
            let l = line.clamp(1, b.line_count()) - 1;
            let at = b.offset(Point { line: l, column: column.unwrap_or(1).saturating_sub(1) });
            let label = column.map_or_else(|| format!("Line {}", l + 1), |c| format!("Line {}, column {c}", l + 1));
            let head = b.line_start(l)..b.line_start(l) + b.line_head(l).len();
            vec![Item::new(label, Action::Range(at..at)).detail(s.reader(doc).shown(head).excerpt(160).text).hint(format!("of {}", b.line_count()))]
        }
        (Target::Symbol(name), Some(doc)) => {
            let symbols = doc.known_symbols();
            let item = |sym: &Symbol, positions: Vec<usize>| {
                let start = doc.buffer.line_start(sym.line);
                let item = Item::new(String::new(), Action::Range(start + sym.start..start + sym.end)).hint((sym.line + 1).to_string());
                Item { letter: Some(sym.kind.letter()), positions, ..item }.named(s.name_shown(doc.path.as_deref(), &sym.name))
            };
            if name.trim().is_empty() {
                let in_order = |sym| Item { depth: Symbol::clone(sym).depth, ..item(sym, Vec::new()) };
                return symbols.iter().map(in_order).collect();
            }
            fuzzy::rank(name.trim(), &symbols, |sym| sym.name.as_str(), LISTED)
                .into_iter()
                .filter_map(|(i, m)| Some(item(symbols.get(i)?, m.positions)))
                .collect()
        }
        (Target::Text(text), Some(doc)) => {
            let b = &doc.buffer;
            let Some(finder) = Finder::new(&text, &Default::default()).ok().filter(|_| !text.is_empty()) else { return Vec::new() };
            let mut reader = s.reader(doc);
            let mut out: Vec<Item> = Vec::new();
            let mut last = None;
            Seeker::new(b, &finder).each(0..b.len(), usize::MAX, |m| {
                let line = b.line_of(m.start);
                if last == Some(line) {
                    return true;
                }
                last = Some(line);
                // Of a very long line the part with the match.
                let start = if b.is_long(line) { b.clamp(m.start.saturating_sub(40)).max(b.line_start(line)) } else { b.line_start(line) };
                let end = if b.is_long(line) { b.clamp(m.start + 400).min(b.line_end(line)) } else { b.line_end(line) };
                let shown = reader.shown(start..end).excerpt(200);
                let positions = m.clone().take(end - start).filter_map(|at| shown.place(at)).collect();
                out.push(Item { positions, ..Item::new(shown.text, Action::Range(m.clone())).hint((line + 1).to_string()) });
                out.len() < LISTED
            });
            // The match after the caret comes first.
            let head = p.origin.sels.newest().start();
            let after = out.iter().position(|i| matches!(&i.action, Action::Range(r) if r.end >= head)).unwrap_or(0);
            out.rotate_left(after);
            out
        }
    }
}

/// Open files and those used lately, the last one first. The one in front comes at the end: it is the
/// last one anyone looks for.
fn near(s: &Session, front: Option<&Path>) -> Vec<PathBuf> {
    let mut near: Vec<PathBuf> = Vec::new();
    for g in &s.groups {
        near.extend(g.recent.iter().filter_map(|v| s.doc_of(*v)?.path.clone()));
    }
    near.extend(s.recent_files.iter().filter(|p| notebrace_files::fs::exists(p)).cloned());
    let mut seen = HashSet::new();
    near.retain(|p| seen.insert(p.clone()));
    if let Some(i) = near.iter().position(|p| Some(p.as_path()) == front) {
        let own = near.remove(i);
        near.push(own);
    }
    near
}

/// The file that `query` names in full: from the root, from home, or from a folder of the project.
fn named(s: &Session, query: &str) -> Option<PathBuf> {
    let path = match query.strip_prefix('~').and_then(|rest| rest.strip_prefix(is_separator)) {
        Some(rest) => std::env::home_dir()?.join(rest),
        None => PathBuf::from(query),
    };
    if path.is_absolute() {
        return notebrace_files::fs::is_file(&path).then(|| crate::open::absolute(&path));
    }
    let below = query.contains(is_separator).then(|| s.project.roots().into_iter().map(|r| r.join(&path)).find(|p| notebrace_files::fs::is_file(p)));
    below.flatten().map(|p| crate::open::absolute(&p))
}

/// Files of the project and open ones. Ones used lately come first while little is typed.
fn files(s: &Session, p: &Palette, query: &str) -> Vec<Item> {
    let item = |path: &Path, rel: &str| {
        let name = rel.rsplit(is_separator).next().unwrap_or(rel).to_owned();
        Item::new(name, Action::File(path.into())).detail(rel)
    };
    if let Some(path) = named(s, query) {
        let rest = files(s, p, query.rsplit(is_separator).next().unwrap_or_default()).into_iter().filter(|i| i.action != Action::File(path.clone()));
        return std::iter::once(item(&path, &shown_path(s, &path))).chain(rest).take(LISTED).collect();
    }
    // The names that are looked through have `/`, also where people type `\`.
    let query = &slashed(Path::new(query));
    let (near, active) = (&p.near, p.front.as_ref());
    let seen: HashSet<&Path> = near.iter().map(PathBuf::as_path).collect();
    let index = s.bg.files();
    if query.is_empty() {
        let first = near.iter().map(|p| item(p, &shown_path(s, p)));
        let rest = index.iter().filter(|f| !seen.contains(f.path.as_path())).map(|f| item(&f.path, &f.rel));
        return first.chain(rest).take(LISTED).collect();
    }
    let mut found: Vec<(i32, usize, Match, PathBuf, String)> = Vec::new();
    for (i, path) in near.iter().enumerate() {
        let rel = shown_path(s, path);
        if let Some(m) = fuzzy::score_path(query, &rel) {
            // A little ahead of files as good that were not used.
            let bonus = if Some(path) == active { 0 } else { 12 - (i as i32).min(10) };
            found.push((m.score + bonus, i, m, path.clone(), rel));
        }
    }
    let score = |from: usize, part: &[FileEntry]| -> Vec<(i32, usize, Match, PathBuf, String)> {
        let unseen = part.iter().enumerate().filter(|(_, f)| !seen.contains(f.path.as_path()));
        unseen
            .filter_map(|(i, f)| {
                let m = fuzzy::score_path(query, &f.rel)?;
                Some((m.score, near.len() + from + i, m, f.path.clone(), f.rel.clone()))
            })
            .collect()
    };
    // Tens of thousands of names are looked through on several threads, between two keys.
    #[cfg(not(target_family = "wasm"))]
    const PART: usize = 4000;
    // A web page has one thread.
    #[cfg(target_family = "wasm")]
    found.extend(score(0, &index));
    #[cfg(not(target_family = "wasm"))]
    std::thread::scope(|scope| {
        let parts: Vec<_> = index.chunks(PART).enumerate().skip(1).map(|(i, part)| scope.spawn(move || score(i * PART, part))).collect();
        found.extend(score(0, index.get(..PART.min(index.len())).unwrap_or_default()));
        found.extend(parts.into_iter().flat_map(|part| part.join().unwrap_or_default()));
    });
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.4.len().cmp(&b.4.len())).then(a.1.cmp(&b.1)));
    found.truncate(LISTED);
    let matched = |(_, _, m, path, rel): (i32, usize, Match, PathBuf, String)| {
        let mut i = item(&path, &rel);
        let name = rel.len() - i.label.len();
        i.positions = m.positions.iter().filter_map(|p| p.checked_sub(name)).collect();
        i.detail_positions = m.positions;
        i
    };
    found.into_iter().map(matched).collect()
}

fn shown_path(s: &Session, path: &Path) -> String {
    let rel = s.project.relative(path);
    if Path::new(&rel).is_absolute() { home(path) } else { rel }
}

fn project_symbols(s: &Session, query: &str) -> Vec<Item> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(Match, PathBuf, Symbol)> = Vec::new();
    s.bg.symbols.each(|path, sym| {
        if let Some(m) = fuzzy::score(query, &sym.name) {
            found.push((m, path.into(), sym.clone()));
        }
    });
    found.sort_by(|a, b| {
        b.0.score.cmp(&a.0.score).then_with(|| (a.2.name.len(), &a.2.name, &a.1, a.2.line).cmp(&(b.2.name.len(), &b.2.name, &b.1, b.2.line)))
    });
    found.truncate(LISTED);
    found
        .into_iter()
        .map(|(m, path, sym)| {
            let detail = format!("{}:{}", shown_path(s, &path), sym.line + 1);
            let shown = s.name_shown(Some(&path), &sym.name);
            let place = Place { path, line: sym.line, column: sym.start, label: shown.text.clone(), detail: detail.clone() };
            let item = Item::new(String::new(), Action::Place(place)).detail(detail).matched(m);
            Item { letter: Some(sym.kind.letter()), ..item }.named(shown)
        })
        .collect()
}

impl Session {
    /// The text in the palette's field is different.
    pub fn palette_type(&mut self, query: &str) {
        let Some(mut p) = self.palette.take() else { return };
        if p.query == query {
            self.palette = Some(p);
            return;
        }
        if matches!(p.kind, PaletteKind::ByName(_)) {
            // The file part decides which file `:`, `@` and `#` look in.
            let (old, new) = (by_name::parse(&p.query), by_name::parse(query));
            let targeted = !matches!(new.target, Target::None);
            if !new.file.is_empty() && targeted && (old.file != new.file || p.about.is_none()) {
                let best = files(self, &p, new.file.trim()).into_iter().next().map(|i| i.action);
                p.about = match best {
                    Some(Action::File(path)) => self.peek(&mut p, &path),
                    _ => None,
                };
            } else if !targeted || new.file.is_empty() {
                p.about = None;
            }
            let left = !matches!(old.target, Target::None) && !targeted && new.file.is_empty();
            if p.about.is_none() && (left || !old.file.is_empty()) && (targeted || new.file.is_empty()) {
                self.end_peek(&mut p);
                self.restore(&p.origin.clone());
            }
            if let Some(v) = subject(&p, &new).and_then(|v| self.view(v)).map(|v| v.doc).filter(|_| targeted) {
                self.change_doc(v, |d| _ = d.symbols());
            }
        }
        p.query = query.to_owned();
        p.fill(self);
        if query.is_empty() && matches!(p.kind, PaletteKind::Theme) {
            p.selected = p.first_choice(self);
        }
        self.palette = Some(p);
        if !query.is_empty() {
            self.palette_preview();
        }
    }

    /// Brings the list up to date with files and symbols found meanwhile.
    pub fn palette_refresh(&mut self) {
        let Some(mut p) = self.palette.take() else { return };
        if p.made_from.is_some_and(|m| m != p.sources(self)) && matches!(p.kind, PaletteKind::ByName(_) | PaletteKind::ProjectSymbols) {
            let action = p.current().map(|i| i.action.clone());
            p.fill(self);
            p.selected = action.and_then(|a| p.items.iter().position(|i| i.action == a)).unwrap_or(0);
        }
        self.palette = Some(p);
    }

    /// Moves in the list, around its ends.
    pub fn palette_move(&mut self, by: isize) {
        let Some(p) = &mut self.palette else { return };
        let n = p.items.len();
        if n > 0 {
            p.selected = (p.selected as isize + by).rem_euclid(n as isize) as usize;
        }
        self.palette_preview();
    }

    pub fn palette_select(&mut self, index: usize) {
        if let Some(p) = &mut self.palette {
            p.selected = index.min(p.items.len().saturating_sub(1));
        }
        self.palette_preview();
    }

    /// Shows what the chosen entry leads to, without going there for good.
    pub fn palette_preview(&mut self) {
        let Some(mut p) = self.palette.take() else { return };
        match p.current().map(|i| i.action.clone()) {
            Some(Action::File(path)) => {
                self.peek(&mut p, &path);
            }
            Some(Action::Place(place)) => {
                if let Some(view) = self.peek(&mut p, &place.path) {
                    self.go_to_line(view, place.line, place.column);
                }
            }
            Some(Action::Range(range)) => {
                subject(&p, &by_name::parse(&p.query)).into_iter().for_each(|view| self.show_range(view, range.clone()));
            }
            Some(Action::Command { id, args }) if id == "view.theme" => {
                let name = args.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
                let name = self.prefs.scheme_called(&name).map_or(name, |x| x.name.clone());
                self.set_for_window("theme", json!(name));
            }
            _ => {}
        }
        self.palette = Some(p);
    }

    /// Opens `path` to look at. Nothing when it cannot be shown.
    fn peek(&mut self, p: &mut Palette, path: &Path) -> Option<ViewId> {
        let path = crate::open::absolute(path);
        let front = self.active_view();
        if front.and_then(|v| self.doc_of(v)).is_some_and(|d| d.path.as_ref() == Some(&path)) {
            return front;
        }
        self.end_peek(p);
        if let Some(view) = self.doc_with_path(&path).and_then(|d| self.tab_of(d)) {
            self.activate(view);
            return Some(view);
        }
        notebrace_files::fs::len(&path).ok().filter(|len| *len <= PEEK_LIMIT)?;
        let doc = self.load_doc(&path, None).ok()?;
        let view = self.add_view(doc, self.focused);
        self.change_view(view, |v| v.preview = true);
        p.peek = Some(view);
        self.activate(view);
        p.peek
    }

    fn end_peek(&mut self, p: &mut Palette) {
        if let Some(view) = p.peek.take() {
            self.close_view(view);
            if let Some(origin) = p.origin.view.filter(|v| self.views.contains_key(v)) {
                self.activate(origin);
            }
        }
    }

    /// Everything as it was before the list opened.
    fn restore(&mut self, origin: &Origin) {
        // Only when no tab was opened or closed for good meanwhile.
        let tabs = |groups: &[Group]| groups.iter().map(|g| g.tabs.clone()).collect::<Vec<_>>();
        if tabs(&origin.groups) == tabs(&self.groups) {
            self.groups.clone_from(&origin.groups);
            self.focused = origin.focused;
        }
        let Some(view) = origin.view.filter(|v| self.views.contains_key(v)) else { return };
        if self.active_view() != Some(view) {
            self.activate(view);
        }
        self.change_view(view, |v| {
            v.sels = origin.sels.clone();
            (v.scroll_row, v.scroll_x) = origin.scroll;
            v.folds = origin.folds.clone();
            v.bytes = origin.bytes;
            v.reveal = None;
        });
    }

    fn leave_palette(&mut self) -> Option<Palette> {
        let mut p = self.palette.take()?;
        if matches!(p.kind, PaletteKind::Commands) {
            self.palette_query.clone_from(&p.query);
        }
        self.end_peek(&mut p);
        self.restore(&p.origin.clone());
        if matches!(p.kind, PaletteKind::Theme) {
            match p.origin.scheme.clone() {
                Some(scheme) => self.set_for_window("theme", scheme),
                None => {
                    self.prefs.window.remove("theme");
                    self.apply_prefs();
                }
            }
        }
        Some(p)
    }

    /// Closes the list without choosing.
    pub fn palette_cancel(&mut self) {
        self.leave_palette();
        self.ask(Request::FocusBack);
    }

    /// Does what the chosen entry stands for.
    pub fn palette_accept(&mut self, how: How) {
        let Some(item) = self.palette.as_ref().and_then(|p| p.current().cloned()) else {
            if how != How::Keep {
                self.palette_cancel();
            }
            return;
        };
        let query = self.palette.as_ref().map(|p| by_name::parse(&p.query));
        let peeked = self
            .active_view()
            .filter(|_| query.as_ref().is_some_and(|q| !q.file.is_empty()))
            .and_then(|v| self.doc_of(v))
            .and_then(|d| d.path.clone());
        let Some(p) = self.leave_palette() else { return };
        self.ask(Request::FocusEditor);
        match item.action {
            Action::Command { id, args } => {
                if matches!(p.kind, PaletteKind::Commands) {
                    self.palette_used.retain(|u| *u != item.label);
                    self.palette_used.insert(0, item.label);
                    self.palette_used.truncate(40);
                }
                if id == "view.theme" {
                    // The choice for good replaces one made for the window only.
                    self.prefs.window.remove("theme");
                }
                self.run_shown(&id, &args);
            }
            Action::File(path) => {
                self.note_jump();
                self.open_chosen(&path, how);
            }
            Action::Place(place) => {
                self.note_jump();
                if let Some(view) = self.open_chosen(&place.path, how) {
                    self.go_to_line(view, place.line, place.column);
                }
            }
            Action::Range(range) => {
                self.note_jump();
                let view = match peeked {
                    Some(path) => self.open_chosen(&path, how),
                    None => p.origin.view,
                };
                if let Some(view) = view {
                    // A symbol or line gets the caret; text that was looked for is selected.
                    let found = matches!(query.map(|q| q.target), Some(Target::Text(_)));
                    if found { self.show_range(view, range) } else { self.jump_to(view, Selections::one(Sel::caret(range.start))) }
                }
            }
        }
        if how == How::Keep {
            let (kind, text) = (p.kind, p.query);
            let mut again = Palette::open(self, kind, self.active_view());
            again.query = text;
            // The file that was opened is the one a name before `:`, `@` or `#` stands for.
            let named = matches!(again.kind, PaletteKind::ByName(_)) && {
                let query = by_name::parse(&again.query);
                !query.file.is_empty() && !matches!(query.target, Target::None)
            };
            again.about = again.origin.view.filter(|_| named);
            again.fill(self);
            again.selected = p.selected.min(again.items.len().saturating_sub(1));
            self.palette = Some(again);
        }
    }

    fn open_chosen(&mut self, path: &Path, how: How) -> Option<ViewId> {
        let before = self.active_view();
        if !notebrace_files::fs::exists(path) && self.doc_with_path(path).is_none() {
            self.complain(format!("{} is not there any more", shown_path(self, path)));
            self.bg.names_changed();
            return None;
        }
        let view = match self.open_file(path, false) {
            Ok(view) => view,
            Err(e) => {
                self.complain(e);
                return None;
            }
        };
        if how == How::Beside
            && let Some(before) = before
        {
            self.show_beside(before, view);
        }
        if how == How::Instead
            && let Some(before) = before.filter(|b| *b != view && self.doc_of(*b).is_some_and(|d| !d.is_dirty()))
        {
            self.close_view(before);
        }
        Some(view)
    }
}

impl crate::Document {
    /// The symbols worked out last, without bringing them up to date.
    pub fn known_symbols(&self) -> Arc<Vec<Symbol>> {
        if self.is_large() {
            return Arc::default();
        }
        self.symbol_cache().unwrap_or_else(|| Arc::new(notebrace_syntax::symbols(self.lang(), &crate::document::BufferLines(&self.buffer))))
    }
}
