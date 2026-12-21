//! One window's worth of editing: its documents, views, groups and everything commands act on.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use notebrace_config::Settings;
use notebrace_config::settings::{DefaultLineEnding, WrapLines};
use notebrace_search::Wake;
use notebrace_text::{Bias, Edit, EditKind, History, Selections, map_offset};
use serde_json::Value;

use crate::beautify::Offer;
use crate::bytes::{BytesView, Columns};
use crate::clipboard::Clipboard;
use crate::completion::Completion;
use crate::document::{DocId, DocKind, Document, LineSpan};
use crate::file_types::FileTypes;
use crate::find::FindState;
use crate::jobs::{Background, Done};
use crate::jumps::Jumps;
use crate::layout::{Group, Layout};
use crate::palette::Palette;
use crate::prefs::Prefs;
use crate::project::Project;
use crate::request::{PaletteKind, Panel, Request};
use crate::secrets::Secrets;
use crate::servers::Servers;
use crate::settings_window::SettingsWindow;
use crate::view::{Reveal, Step, View, ViewId};
use crate::vim::VimKeys;
use crate::{CmdError, CmdResult, Registry, p};

/// Where the selections of the edited view go.
pub enum After {
    /// They move with the text around them.
    Follow,
    To(Selections),
}

/// The recorded macro.
#[derive(Default)]
pub struct Macro {
    pub recording: bool,
    pub steps: Vec<(String, Value)>,
    fresh: Vec<(String, Value)>,
}

/// A tab that was closed, for Reopen Closed File.
#[derive(Clone, Debug)]
pub struct Closed {
    pub path: PathBuf,
    pub sels: Selections,
    pub scroll_row: f64,
    pub group: usize,
    pub bytes: Option<BytesView>,
}

pub struct Session {
    pub docs: BTreeMap<DocId, Document>,
    pub views: BTreeMap<ViewId, View>,
    pub groups: Vec<Group>,
    pub layout: Layout,
    /// The group with the focus.
    pub focused: usize,
    pub registry: Arc<Registry>,
    pub project: Project,
    pub prefs: Prefs,
    pub clipboard: Clipboard,
    /// Reads the system's clipboard. Without it only what was copied here can be pasted.
    pub system_clipboard: Option<Arc<dyn Fn() -> Option<String> + Send + Sync>>,
    /// The text the window system brought along with the key that is pressed now. Reading the
    /// clipboard again could take long, and is not possible everywhere.
    pub arrived: Option<String>,
    /// Text removed by Delete to End and Delete to Mark, for Put Back.
    pub killed: String,
    pub find: FindState,
    pub panel: Option<Panel>,
    pub palette: Option<Palette>,
    /// The settings window, while it is open.
    pub settings_window: Option<SettingsWindow>,
    pub completion: Option<Completion>,
    /// Data that came on one line and could be laid out: see [`Self::offer`].
    pub offered: Option<Offer>,
    /// When the completion list should open by itself.
    pub complete_at: Option<Instant>,
    pub macros: Macro,
    /// Vim, while its keys are the ones in use.
    pub(crate) vim: Option<Box<VimKeys>>,
    pub jumps: Jumps,
    pub closed: Vec<Closed>,
    pub recent_files: Vec<PathBuf>,
    pub recent_folders: Vec<PathBuf>,
    pub output: Option<ViewId>,
    pub bg: Background,
    pub(crate) secrets: Secrets,
    pub file_types: FileTypes,
    pub servers: Servers,
    pub wake: Wake,
    /// Commands the front end carries out, oldest first.
    pub requests: VecDeque<Request>,
    /// The build picked in the menu; `None` takes the one that fits best.
    pub build_choice: Option<String>,
    /// How a new tab sets bytes in rows.
    pub columns: Columns,
    /// Only the text, filling the screen.
    pub focus_mode: bool,
    /// Folders open in the side bar.
    pub open_folders: BTreeSet<PathBuf>,
    /// What was typed into the list of commands last, and the entries run from it, latest first.
    pub palette_query: String,
    pub palette_used: Vec<String>,
    /// A popup over the text is open, told by the front end.
    pub popup: bool,
    pub last_command: String,
    /// The last command that changed text, for Redo or Repeat.
    pub last_edit: Option<(String, Value)>,
    /// Goes up with every change worth saving for the next start.
    pub changes: u64,
    /// A panel or field outside the text has the keyboard, told by the front end.
    pub panel_focused: bool,
    /// The side bar has the keyboard, told by the front end.
    pub side_focused: bool,
    /// The window asks something that has to be answered first, told by the front end.
    pub questioned: bool,
    /// The keyboard is in the output panel.
    pub output_focused: bool,
    /// It is the first window there ever was, told by the front end.
    pub first_start: bool,
    pub(crate) done: (Sender<Done>, Receiver<Done>),
    next_id: u64,
    depth: usize,
}

impl Session {
    /// A window with nothing open, using the preferences in the user folder.
    pub fn new(wake: Wake) -> Self {
        let prefs = Prefs::load();
        let problem = prefs.problems.first().cloned();
        let find = FindState::default();
        let mut this = Self {
            docs: BTreeMap::new(),
            views: BTreeMap::new(),
            groups: vec![Group::default()],
            layout: Layout::default(),
            focused: 0,
            registry: Arc::new(Registry::new(crate::cmd::all())),
            project: Project::default(),
            prefs,
            clipboard: Clipboard::default(),
            system_clipboard: None,
            arrived: None,
            killed: String::new(),
            find,
            panel: None,
            palette: None,
            settings_window: None,
            completion: None,
            offered: None,
            complete_at: None,
            macros: Macro::default(),
            vim: None,
            jumps: Jumps::default(),
            closed: Vec::new(),
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
            output: None,
            bg: Background::new(wake.clone()),
            secrets: Secrets::default(),
            file_types: FileTypes::default(),
            servers: Servers::default(),
            wake,
            requests: VecDeque::new(),
            build_choice: None,
            columns: Columns::default(),
            focus_mode: false,
            open_folders: BTreeSet::new(),
            palette_query: String::new(),
            palette_used: Vec::new(),
            popup: false,
            last_command: String::new(),
            last_edit: None,
            changes: 0,
            panel_focused: false,
            side_focused: false,
            questioned: false,
            output_focused: false,
            first_start: false,
            done: channel(),
            next_id: 1,
            depth: 0,
        };
        this.watch();
        this.follow_key_scheme();
        if let Some(problem) = problem {
            this.complain(problem);
        }
        this
    }

    pub(crate) fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ---- Asking ----

    pub fn settings(&self) -> &Arc<Settings> {
        &self.prefs.settings
    }

    /// The view commands work on: the tab in front, or the output panel while it has the keyboard.
    pub fn active_view(&self) -> Option<ViewId> {
        if self.output_focused && self.panel == Some(Panel::Output) && self.output.is_some() {
            return self.output;
        }
        self.groups.get(self.focused).and_then(|g| g.active)
    }

    pub fn view(&self, id: ViewId) -> Option<&View> {
        self.views.get(&id)
    }

    pub fn view_mut(&mut self, id: ViewId) -> Option<&mut View> {
        self.views.get_mut(&id)
    }

    pub fn doc_of(&self, id: ViewId) -> Option<&Document> {
        self.docs.get(&self.views.get(&id)?.doc)
    }

    pub fn doc_of_mut(&mut self, id: ViewId) -> Option<&mut Document> {
        self.docs.get_mut(&self.views.get(&id)?.doc)
    }

    /// A view together with its text.
    pub fn pair(&self, id: ViewId) -> Option<(&View, &Document)> {
        let view = self.views.get(&id)?;
        Some((view, self.docs.get(&view.doc)?))
    }

    pub fn pair_mut(&mut self, id: ViewId) -> Option<(&mut View, &mut Document)> {
        let view = self.views.get_mut(&id)?;
        let doc = self.docs.get_mut(&view.doc)?;
        Some((view, doc))
    }

    /// Changes the view `id`. Nothing happens when it is closed.
    pub(crate) fn change_view(&mut self, id: ViewId, change: impl FnOnce(&mut View)) {
        if let Some(view) = self.views.get_mut(&id) {
            change(view);
        }
    }

    /// Changes the document `id`. Nothing happens when it is closed.
    pub(crate) fn change_doc(&mut self, id: DocId, change: impl FnOnce(&mut Document)) {
        if let Some(doc) = self.docs.get_mut(&id) {
            change(doc);
        }
    }

    /// The active view with its text, for commands.
    pub fn current(&self) -> Result<(&View, &Document), CmdError> {
        self.active_view().and_then(|v| self.pair(v)).ok_or_else(|| CmdError::Disabled("no file is open".into()))
    }

    pub fn current_mut(&mut self) -> Result<(&mut View, &mut Document), CmdError> {
        self.active_view().and_then(|v| self.pair_mut(v)).ok_or_else(|| CmdError::Disabled("no file is open".into()))
    }

    pub fn current_id(&self) -> Result<ViewId, CmdError> {
        self.active_view().filter(|v| self.views.contains_key(v)).ok_or_else(|| CmdError::Disabled("no file is open".into()))
    }

    pub fn group_of(&self, id: ViewId) -> Option<usize> {
        self.groups.iter().position(|g| g.tabs.contains(&id))
    }

    /// Every open file or new text, in tab order.
    pub fn tabs(&self) -> impl Iterator<Item = ViewId> + '_ {
        self.groups.iter().flat_map(|g| g.tabs.iter().copied())
    }

    /// Documents that would lose text if they were dropped.
    pub fn dirty_docs(&self) -> Vec<DocId> {
        self.docs.values().filter(|d| d.is_dirty()).map(|d| d.id).collect()
    }

    /// The tabs whose unsaved text the next start would not bring back.
    pub fn at_risk(&self) -> Vec<ViewId> {
        let lost = |d: &Document| d.is_dirty() && !(self.settings().keep_unsaved_text && crate::unsaved::keeps(d));
        self.tabs().filter(|v| self.doc_of(*v).is_some_and(lost)).collect()
    }

    /// The text in front is left, for another tab or another app.
    pub fn left(&mut self) {
        let Some(view) = self.active_view() else { return };
        // A file that is gone, or that another program wrote to, waits for a decision.
        if self
            .doc_of(view)
            .is_some_and(|d| d.settings.save_when_leaving && d.is_dirty() && d.path.is_some() && !d.missing && !d.changed_on_disk && !d.lossy)
        {
            let saved = self.save(view, false);
            self.tell_failure(saved);
        }
    }

    /// Whether to ask for the keys one knows from elsewhere. Once a file is open, something is written or
    /// a scheme is chosen, that is over for good.
    pub fn asks_for_keys(&mut self) -> bool {
        self.first_start =
            self.first_start && self.prefs.user.get("key_scheme").is_none() && self.docs.values().all(|d| d.path.is_none() && !d.is_dirty());
        self.first_start
    }

    /// What the window is called.
    pub fn title(&self) -> String {
        let file = self.active_view().and_then(|v| self.doc_of(v)).map(|d| self.title_of(d));
        match (file, self.project.name()) {
            (Some(f), Some(p)) => format!("{f} — {p}"),
            (Some(f), None) => f,
            (None, Some(p)) => p,
            (None, None) => "NoteBrace".into(),
        }
    }

    // ---- Telling ----

    pub fn ask(&mut self, request: Request) {
        self.requests.push_back(request);
    }

    pub fn say(&mut self, text: impl Into<String>) {
        let text = self.veiled(&text.into());
        self.requests.push_back(Request::Message { text, bad: false });
    }

    pub fn complain(&mut self, text: impl Into<String>) {
        let text = self.veiled(&text.into());
        self.requests.push_back(Request::Message { text, bad: true });
    }

    /// Tells the user what went wrong, if something did.
    pub(crate) fn tell_failure<T>(&mut self, done: Result<T, String>) {
        if let Err(e) = done {
            self.complain(e);
        }
    }

    pub fn show_palette(&mut self, kind: PaletteKind) {
        self.completion = None;
        self.bg.freshen();
        if kind == PaletteKind::ProjectSymbols {
            self.share_symbols();
        }
        let origin = self.active_view();
        self.palette = Some(Palette::open(self, kind, origin));
    }

    /// The key that goes through the recent tabs was let go.
    pub fn end_walk(&mut self) {
        self.groups.iter_mut().for_each(Group::end_walk);
    }

    // ---- Running commands ----

    /// Runs the command `id`. This is the one way anything happens.
    pub fn run(&mut self, id: &str, args: &Value) -> CmdResult {
        let registry = self.registry.clone();
        let spec = registry.get(id).ok_or_else(|| CmdError::Unknown(id.to_owned()))?;
        if self.depth == 0 && self.leave_settings_for(id) {
            return Ok(Value::Null);
        }
        // Only moving, selecting and copying make sense in the output panel; the rest is about the
        // file.
        if self.output_focused && !["caret.", "select.", "edit.copy", "go.problemAt", "view.scroll"].iter().any(|a| id.starts_with(a)) {
            self.output_focused = false;
        }
        if let Some(why) = self.refusal(spec) {
            return Err(CmdError::Disabled(why.into()));
        }
        if self.depth == 0 && id != "tab.recent" {
            self.end_walk();
        }
        if let Some(result) = self.run_on_bytes(id, args) {
            self.last_command = id.to_owned();
            self.changes += 1;
            return result;
        }
        let view = self.active_view();
        if spec.edits && view.and_then(|v| self.doc_of(v)).is_some_and(|d| d.read_only) {
            return Err(CmdError::Disabled("this text cannot be changed".into()));
        }
        if self.depth == 0 && spec.recorded && self.macros.recording {
            self.macros.fresh.push((id.to_owned(), args.clone()));
        }
        if self.depth == 0 && !matches!(id, "text.insert" | "edit.delete" | "tools.suggest") && !id.starts_with("suggestion.") {
            self.completion = None;
            self.complete_at = None;
            if let Some(v) = view.and_then(|v| self.view_mut(v)) {
                v.moved_out.clear();
            }
        }
        let before = view.and_then(|v| self.view(v)).map(|v| v.sels.clone());
        let steps = view.and_then(|v| self.doc_of(v)).map(|d| (d.id, d.history.undo_depth()));
        let rev = view.and_then(|v| self.doc_of(v)).map(|d| d.buffer.rev());
        self.depth += 1;
        let result = catch_unwind(AssertUnwindSafe(|| (spec.run)(self, args)));
        self.depth -= 1;
        let result = result.unwrap_or_else(|_| {
            log::error!("the command {id} stopped with a panic");
            Err(CmdError::Failed(format!("{} could not finish", spec.label)))
        });
        if self.depth == 0
            && spec.edits
            && let Some(view) = view
        {
            self.update_mirrors(view);
        }
        if spec.edits
            && let Some((doc, depth)) = steps
            && let Some(doc) = self.docs.get_mut(&doc)
            && doc.history.undo_depth() > depth + 1
        {
            doc.history.join_since(depth);
        }
        if self.depth == 0 {
            if let (Some(view), Some(before)) = (view, before) {
                self.after_command(id, view, before, rev, steps.map_or(0, |(_, depth)| depth));
            }
            if spec.edits && spec.recorded && result.is_ok() && !matches!(id, "edit.undo" | "edit.redo") {
                self.note_edit(id, args);
            }
            self.last_command = id.to_owned();
            self.changes += 1;
            // Carets are moved with Shift, or to a place: either way what is selected then is meant.
            self.vim_follows(id.starts_with("select.") || id.starts_with("caret."));
        }
        result
    }

    /// Runs a command and shows what went wrong in the status bar.
    pub fn run_shown(&mut self, id: &str, args: &Value) -> bool {
        match self.run(id, args) {
            Ok(_) => true,
            Err(e) => {
                self.complain(sentence(&e.to_string()));
                false
            }
        }
    }

    /// Whether menus offer `id` now. Unknown commands are not.
    pub fn is_enabled(&self, id: &str) -> bool {
        self.registry.get(id).is_some_and(|s| self.refusal(s).is_none() && (s.offered)(self))
    }

    /// Keeps the command for Repeat. A run of typing is one.
    fn note_edit(&mut self, id: &str, args: &Value) {
        if id == "text.insert"
            && self.last_command == id
            && let Some(Value::String(text)) = self.last_edit.as_mut().and_then(|(_, args)| args.get_mut("characters"))
        {
            text.push_str(p::str(args, "characters").unwrap_or_default());
            return;
        }
        self.last_edit = Some((id.to_owned(), args.clone()));
    }

    /// What follows every command. `before`, `rev` and `steps` are the selections, the revision of the
    /// text and the number of undo steps from before it.
    pub(crate) fn after_command(&mut self, id: &str, view: ViewId, before: Selections, rev: Option<u64>, steps: usize) {
        if rev.is_some() && rev == self.doc_of(view).map(|d| d.buffer.rev()) {
            self.leave_stars(view, &before);
        }
        if !matches!(id, "select.earlier" | "select.later")
            && let Some((v, doc)) = self.pair_mut(view)
        {
            let depth = doc.history.undo_depth();
            if rev == Some(doc.buffer.rev()) { v.remember(before, depth) } else { v.remember_edit(depth, steps) }
        }
        self.change_view(view, View::leave_snippet);
        self.drop_blank_indents(view, false);
    }

    /// Takes out white space that New Line put on lines the carets have left blank, and with `all` on
    /// the ones they stand on.
    pub(crate) fn drop_blank_indents(&mut self, id: ViewId, all: bool) {
        let Some((view, doc)) = self.pair_mut(id) else { return };
        if view.auto_blank.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        let mut edits = Vec::new();
        for at in std::mem::take(&mut view.auto_blank) {
            let line = doc.buffer.line_of(at);
            let range = doc.buffer.line_start(line)..doc.buffer.line_end(line);
            if range.is_empty() || !doc.buffer.slice_cow(range.clone()).chars().all(|c| c == ' ' || c == '\t') {
                continue;
            }
            if !all && view.sels.iter().any(|s| s.end() >= range.start && s.start() <= range.end) {
                keep.push(at);
            } else {
                edits.push(Edit::delete(range));
            }
        }
        view.auto_blank = keep;
        if !edits.is_empty() && doc.settings.clear_unused_indent {
            let (doc_id, depth) = (doc.id, doc.history.undo_depth());
            self.edit(id, edits, After::Follow, EditKind::Other);
            self.change_doc(doc_id, |doc| doc.history.join_since(depth.saturating_sub(1)));
        }
    }

    // ---- Changing text ----

    /// Makes `edits` (any order) in the text of `view`, as one undoable change. Every view of the
    /// text keeps its place. False when there was nothing to do.
    pub fn edit(&mut self, id: ViewId, edits: Vec<Edit>, after: After, kind: EditKind) -> bool {
        let mut edits = notebrace_text::normalise(edits);
        let Some((view, doc)) = self.pair_mut(id) else { return false };
        // Half a character cannot be changed. What undoes an edit is made from its range, so an edge
        // inside one would lose it for good.
        for e in &mut edits {
            e.range = doc.buffer.clamp(e.range.start)..doc.buffer.clamp(e.range.end);
        }
        if edits.is_empty() {
            if let After::To(sels) = after {
                view.sels = sels.clamp(&doc.buffer);
                view.reveal = Some(Reveal::Nearest);
            }
            return false;
        }
        let before = view.sels.clone();
        let doc_id = view.doc;
        let after = match after {
            After::Follow => before.after(&edits),
            After::To(sels) => sels,
        };
        view.preview = false;
        let Some(inverse) = self.apply_everywhere(doc_id, &edits) else { return false };
        let Some((view, doc)) = self.pair_mut(id) else { return false };
        view.sels = after.clamp(&doc.buffer);
        view.reveal = Some(Reveal::Nearest);
        doc.history.record(edits, inverse, before, view.sels.clone(), kind);
        true
    }

    /// Changes a text the app writes itself: results, output. That cannot be undone, nor what was typed
    /// into it before, which may stand elsewhere now.
    pub(crate) fn write_over(&mut self, doc: DocId, edits: &[Edit]) {
        self.apply_everywhere(doc, edits);
        self.change_doc(doc, |d| d.history = History::new());
    }

    /// Applies edits to a text and moves everything that points into it. Not recorded.
    pub(crate) fn apply_everywhere(&mut self, doc: DocId, edits: &[Edit]) -> Option<Vec<Edit>> {
        let before = self.vim.as_ref().and(self.docs.get(&doc)).map(|d| d.buffer.clone());
        let (inverse, spans): (_, Vec<LineSpan>) = self.docs.get_mut(&doc)?.apply(edits);
        if let (Some(vim), Some(doc), Some(before)) = (&mut self.vim, self.docs.get(&doc), before) {
            vim.edited(doc, &before, edits);
        }
        let buffer = &self.docs.get(&doc)?.buffer;
        for view in self.views.values_mut().filter(|v| v.doc == doc) {
            view.follow(edits, buffer);
            view.sels = view.sels.after(edits);
            for s in &spans {
                view.display.edited(s);
            }
        }
        self.jumps.follow(doc, edits);
        // Where Find and the palette go back to.
        let views = &self.views;
        let here = |v: ViewId| views.get(&v).is_some_and(|v| v.doc == doc);
        for (_, sels, _) in self.find.origin.iter_mut().chain(&mut self.find.back).filter(|o| here(o.0)) {
            *sels = sels.after(edits);
        }
        if let (Some(p), Some(d)) = (&mut self.palette, self.docs.get(&doc)) {
            p.follow(edits, &here, &d.buffer);
        }
        if let Some(c) = &mut self.completion
            && self.views.get(&c.view).is_some_and(|v| v.doc == doc)
        {
            c.start = map_offset(edits, c.start, Bias::Before);
        }
        if let (Some(search), Some(d)) = (&mut self.bg.search, self.docs.get(&doc))
            && d.kind == DocKind::FindResults
        {
            search.follow(edits, &d.buffer);
        }
        self.changes += 1;
        Some(inverse)
    }

    /// Takes back the last step. False when there is none.
    pub fn undo(&mut self, id: ViewId) -> bool {
        self.step_back(id).is_some()
    }

    /// Makes the step again that was taken back last.
    pub fn redo(&mut self, id: ViewId) -> bool {
        self.step_again(id).is_some()
    }

    /// [`Self::undo`] that tells what is different now, from the first change to the last.
    pub(crate) fn step_back(&mut self, id: ViewId) -> Option<Range<usize>> {
        let (doc, step) = self.doc_of_mut(id).and_then(|d| Some((d.id, d.history.undo()?)))?;
        let changed = self.walk(doc, step.changes.iter().rev().map(|(_, inverse)| inverse));
        self.settle(id, step.before);
        Some(changed)
    }

    pub(crate) fn step_again(&mut self, id: ViewId) -> Option<Range<usize>> {
        let (doc, step) = self.doc_of_mut(id).and_then(|d| Some((d.id, d.history.redo()?)))?;
        let changed = self.walk(doc, step.changes.iter().map(|(edits, _)| edits));
        self.settle(id, step.after);
        Some(changed)
    }

    /// Applies the changes of a step. Returns the part of the text they reach over.
    fn walk<'e>(&mut self, doc: DocId, changes: impl Iterator<Item = &'e Vec<Edit>>) -> Range<usize> {
        let len = |s: &Self| s.docs.get(&doc).map_or(0, |d| d.buffer.len());
        let (mut start, mut tail) = (usize::MAX, usize::MAX);
        for edits in changes {
            let before = len(self);
            start = edits.iter().map(|e| e.range.start).fold(start, usize::min);
            tail = edits.iter().map(|e| before - e.range.end).fold(tail, usize::min);
            self.apply_everywhere(doc, edits);
        }
        let end = len(self).saturating_sub(tail);
        start.min(end)..end
    }

    fn settle(&mut self, id: ViewId, sels: Selections) {
        let Some((view, doc)) = self.pair_mut(id) else { return };
        view.sels = sels.clamp(&doc.buffer);
        view.snippet = None;
        view.open_folds_at_carets();
        view.reveal = Some(Reveal::Centre);
    }

    /// Moves the carets of `view`.
    pub fn set_sels(&mut self, id: ViewId, sels: Selections, reveal: Option<Reveal>) {
        if let Some((view, doc)) = self.pair_mut(id) {
            if view.sels != sels {
                doc.history.seal();
            }
            view.sels = sels.clamp(&doc.buffer);
            if reveal.is_some() {
                view.reveal = reveal;
            }
        }
    }

    /// Selects with the mouse. `first` is true at the press, false while it drags on.
    pub fn select_by_mouse(&mut self, id: ViewId, sels: Selections, first: bool) {
        if first {
            self.vim_drops_command();
        }
        let Some((v, doc)) = self.pair_mut(id) else { return };
        let before = v.sels.clone();
        if first {
            let line = |sels: &Selections| doc.buffer.line_of(sels.newest().head);
            let far = line(&v.sels).abs_diff(line(&sels)) > 10;
            v.snippet = None;
            v.past.push(Step::Moved(v.sels.clone(), doc.history.undo_depth()));
            v.future.clear();
            self.completion = None;
            self.complete_at = None;
            if far {
                self.note_jump();
            }
        }
        self.set_sels(id, sels, (!first).then_some(Reveal::Nearest));
        self.leave_stars(id, &before);
        self.drop_blank_indents(id, false);
        self.changes += 1;
        self.vim_pointed(id);
    }

    /// Goes to `sels` from elsewhere: opens folds on the way and centres.
    pub fn jump_to(&mut self, id: ViewId, sels: Selections) {
        if !self.leave_bytes(id) {
            return;
        }
        self.set_sels(id, sels, Some(Reveal::Centre));
        self.change_view(id, |view| {
            view.open_folds_at_carets();
            view.snippet = None;
        });
    }

    // ---- Showing text ----

    /// Columns lines of `view` wrap at, if they do.
    pub fn wrap_columns(&self, id: ViewId) -> Option<usize> {
        let (view, doc) = self.pair(id)?;
        let s = &doc.settings;
        let on = view.wrap.unwrap_or_else(|| match s.wrap_lines {
            WrapLines::On => true,
            WrapLines::Off => false,
            WrapLines::Auto => crate::spell::is_prose_language(&doc.language().key) || doc.kind == DocKind::Output,
        });
        if !on || doc.is_large() {
            return None;
        }
        Some(if s.wrap_column > 0 { s.wrap_column.min(view.columns.max(20)) } else { view.columns })
    }

    /// Highlights `view` down to its last caret, so that what depends on being in a string or a
    /// comment is decided on the text as it is now.
    pub(crate) fn know_scopes(&mut self, id: ViewId) {
        let Some((view, doc)) = self.pair_mut(id) else { return };
        let line = doc.buffer.line_of(view.sels.last().end());
        doc.highlight_to(line + 1);
    }

    /// Brings the rows of `view` up to date. Cheap when nothing changed.
    pub fn sync_view(&mut self, id: ViewId) {
        let wrap = self.wrap_columns(id);
        let look = self.pair(id).map(|(_, doc)| self.look(doc)).unwrap_or_default();
        if let Some((view, doc)) = self.pair_mut(id) {
            view.sync(&doc.buffer, wrap, doc.indent.width, doc.settings.wrap_keeps_indent, &look);
        }
    }

    // ---- Tabs ----

    /// A new view of `doc` that is in no group.
    pub(crate) fn lone_view(&mut self, doc: DocId) -> ViewId {
        let id = ViewId(self.new_id());
        self.views.insert(id, View { bytes: self.new_bytes_view(doc), ..View::new(id, doc) });
        id
    }

    /// Puts a new view of `doc` in group `group`, right of the active tab.
    pub fn add_view(&mut self, doc: DocId, group: usize) -> ViewId {
        let id = self.lone_view(doc);
        let group = group.min(self.groups.len().saturating_sub(1));
        let Some(g) = self.groups.get_mut(group) else { return id };
        g.tabs.push(id);
        id
    }

    pub fn activate(&mut self, id: ViewId) {
        let Some((group, doc)) = self.group_of(id).zip(self.view(id).map(|v| v.doc)) else { return };
        self.completion = None;
        if self.active_view() != Some(id) {
            self.vim_gives_up();
            self.left();
            // The area Find is limited to belongs to the tab it was set in.
            self.find.in_selection = false;
        }
        self.focused = group;
        self.groups.iter_mut().filter(|g| g.tabs.contains(&id)).for_each(|g| g.activate(id));
        let root = self.bg.git.root.clone();
        let path = self.docs.get(&doc).and_then(|d| d.path.as_deref());
        self.bg.ask_git(path);
        if self.bg.git.root != root {
            self.watch();
        }
        self.want_baseline(doc);
        self.changes += 1;
    }

    /// Shows `view` next to `with`, when they are tabs of one group, and goes to it.
    pub fn show_beside(&mut self, with: ViewId, view: ViewId) {
        let shared = self.groups.iter_mut().find(|g| g.tabs.contains(&with) && g.tabs.contains(&view));
        if let Some(g) = shared.filter(|_| with != view) {
            g.activate(with);
            if !g.shown.contains(&view) {
                g.toggle_shown(view);
            }
            g.activate(view);
        }
    }

    /// A new text in the focused group.
    pub fn new_doc(&mut self, kind: DocKind, text: &str, lang: notebrace_syntax::LangId) -> DocId {
        let id = DocId(self.new_id());
        let settings = self.prefs.for_language(lang, &self.project);
        let mut doc = Document::new(id, kind, text, lang, settings);
        let s = &doc.settings;
        doc.encoding = notebrace_files::Encoding::by_name(&s.new_file_encoding).unwrap_or(notebrace_files::Encoding::UTF8);
        doc.line_ending = match s.new_file_line_ending {
            DefaultLineEnding::Windows => notebrace_files::LineEnding::Windows,
            DefaultLineEnding::Unix => notebrace_files::LineEnding::Unix,
            DefaultLineEnding::System => notebrace_files::LineEnding::native(),
        };
        self.docs.insert(id, doc);
        id
    }

    /// Takes a view away. Its text goes too when no other view shows it.
    pub fn close_view(&mut self, id: ViewId) {
        let Some((view, doc)) = self.pair(id) else { return };
        let doc_id = view.doc;
        if let (Some(path), Some(group), false) = (&doc.path, self.group_of(id), view.preview) {
            let closed = Closed { path: path.clone(), sels: view.sels.clone(), scroll_row: view.scroll_row, group, bytes: view.bytes };
            self.closed.retain(|c| c.path != closed.path);
            self.closed.push(closed);
        }
        for g in &mut self.groups {
            g.remove(id);
        }
        self.views.remove(&id);
        self.completion = None;
        if !self.views.values().any(|v| v.doc == doc_id) {
            if let Some(path) = self.docs.remove(&doc_id).and_then(|d| d.path) {
                self.bg.symbols.closed(&path);
                self.servers_follow_tabs();
            }
            self.watch();
        }
        self.drop_unused_bytes();
        self.changes += 1;
    }

    /// Changes the number of groups to fit `layout`. Tabs of groups that go join the last one left.
    pub fn set_layout(&mut self, layout: Layout) {
        let n = layout.len().max(1);
        let mut moved = Vec::new();
        while self.groups.len() > n {
            moved.splice(0..0, self.groups.pop().map(|g| g.tabs).unwrap_or_default());
        }
        while self.groups.len() < n {
            self.groups.push(Group::default());
        }
        self.focused = self.focused.min(n - 1);
        self.layout = layout;
        self.changes += 1;
        let Some(last) = self.groups.last_mut() else { return };
        last.tabs.extend(&moved);
        if let (None, Some(first)) = (last.active, moved.first()) {
            last.activate(*first);
        }
    }

    // ---- Macros ----

    pub fn record_macro(&mut self, on: bool) {
        if on {
            self.macros.fresh.clear();
        } else {
            // The command that stops the recording is not part of it.
            let fresh = std::mem::take(&mut self.macros.fresh);
            if !fresh.is_empty() {
                self.macros.steps = join_typing(fresh);
            }
        }
        self.macros.recording = on;
    }
}

/// Runs of typed characters become one step.
fn join_typing(steps: Vec<(String, Value)>) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    for (id, args) in steps {
        if id == "text.insert"
            && let Some((last, was)) = out.last_mut()
            && last == "text.insert"
            && let (Some(a), Some(b)) = (was.get("characters").and_then(Value::as_str), args.get("characters").and_then(Value::as_str))
        {
            *was = serde_json::json!({"characters": format!("{a}{b}")});
            continue;
        }
        out.push((id, args));
    }
    out
}

/// `text` with a capital at the start.
pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
