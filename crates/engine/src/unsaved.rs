//! What a window remembers between runs: its folders, tabs, and text that was never saved.

use std::path::{Path, PathBuf};

use notebrace_files::{Encoding, LineEnding, Stamp, dirs, store};
use notebrace_text::{History, KeptHistory, Selections};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::bytes::BytesView;
use crate::document::{DocId, DocKind, Document};
use crate::folding;
use crate::indent::IndentStyle;
use crate::layout::Layout;
use crate::open::Kept;
use crate::palette::Palette;
use crate::project::{Folder, Project};
use crate::session::Session;
use crate::view::ViewId;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub folders: Vec<Folder>,
    pub project: Option<PathBuf>,
    pub layout: Option<Layout>,
    pub focused: usize,
    pub groups: Vec<SavedGroup>,
    #[serde(deserialize_with = "one_by_one")]
    pub docs: Vec<SavedDoc>,
    pub window_settings: Map<String, Value>,
    pub recent_files: Vec<PathBuf>,
    pub recent_folders: Vec<PathBuf>,
    pub open_side_bar_folders: Vec<PathBuf>,
    pub find_history: Vec<String>,
    pub build_system: Option<String>,
    pub macro_steps: Vec<(String, Value)>,
    /// What was kept could not be understood and lies in this file now.
    #[serde(skip)]
    pub damaged: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedGroup {
    pub tabs: Vec<SavedTab>,
    pub active: Option<usize>,
    pub shown: Vec<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    /// Index into [`Saved::docs`].
    pub doc: usize,
    pub sels: Option<Selections>,
    pub scroll_row: f64,
    pub folds: Vec<(usize, usize)>,
    pub bookmarks: Vec<usize>,
    pub wrap: Option<bool>,
    pub preview: bool,
    pub bytes: Option<BytesView>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedDoc {
    pub path: Option<PathBuf>,
    pub name: Option<String>,
    /// The text, when the file does not hold it.
    pub unsaved: Option<String>,
    /// The file `unsaved` was made from.
    pub stamp: Option<Stamp>,
    pub language: Option<String>,
    pub encoding: Option<Encoding>,
    /// See [`Document::lossy`] and [`Document::as_text`].
    pub lossy: bool,
    pub as_text: bool,
    pub line_ending: Option<LineEnding>,
    pub indent: Option<IndentStyle>,
    pub history: Option<KeptHistory>,
}

/// Every document by itself: something wrong about one costs neither the others nor its text.
fn one_by_one<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<SavedDoc>, D::Error> {
    let list = Vec::<Value>::deserialize(from)?;
    Ok(list
        .into_iter()
        .map(|mut doc| {
            if let Ok(doc) = SavedDoc::deserialize(&doc) {
                return doc;
            }
            if let Some(doc) = doc.as_object_mut() {
                doc.retain(|name, _| ["path", "name", "unsaved"].contains(&name.as_str()));
            }
            SavedDoc::deserialize(doc).unwrap_or_default()
        })
        .collect())
}

/// Where the window called `slot` keeps its state.
pub fn file(slot: &str) -> PathBuf {
    dirs::session().join(format!("{slot}.json"))
}

pub fn read(slot: &str) -> Option<Saved> {
    match store::read_or_aside(&file(slot)) {
        Ok(saved) => saved,
        // The window tells where the rest went.
        Err(aside) => Some(Saved { damaged: Some(aside), ..Saved::default() }),
    }
}

pub fn write(path: &Path, saved: &Saved) -> Result<(), String> {
    store::write(path, saved).map_err(|e| e.to_string())
}

/// Text above this is not kept between runs unless it is the only copy.
const KEEP_LIMIT: usize = 64_000_000;
/// Room for the undo steps of one text.
const HISTORY_LIMIT: usize = 256 << 10;

/// Whether the unsaved text of `d` is kept between runs.
pub fn keeps(d: &Document) -> bool {
    d.path.is_none() || d.buffer.len() <= KEEP_LIMIT
}

/// Whether a session file can hold this path.
fn written(path: &Path) -> bool {
    path.to_str().is_some()
}

/// `with_text`: the text itself is kept, as no file has it.
fn saved_doc(d: &Document, with_text: bool) -> SavedDoc {
    // A path that is no text cannot be written down; what was typed still can.
    let path = d.path.clone().filter(|p| written(p));
    SavedDoc {
        name: if path.is_none() && d.path.is_some() { Some(d.title()) } else { d.name.clone() },
        path,
        unsaved: with_text.then(|| d.buffer.text().to_string()),
        stamp: d.stamp.clone(),
        language: d.lang_chosen.then(|| d.language().key.clone()),
        encoding: (!d.binary).then(|| d.encoding.clone()),
        lossy: d.lossy,
        as_text: d.as_text,
        line_ending: Some(d.line_ending),
        indent: d.indent_chosen.then_some(d.indent),
        history: ((with_text || !d.is_dirty()) && (d.history.can_undo() || d.history.can_redo())).then(|| d.history.keep(HISTORY_LIMIT)),
    }
}

fn saved_tab(view: &crate::View, doc: usize) -> SavedTab {
    SavedTab {
        doc,
        sels: Some(view.sels.clone()),
        scroll_row: view.scroll_row,
        folds: view.folds.iter().map(|f| (f.start, f.end)).collect(),
        bookmarks: view.bookmarks.clone(),
        wrap: view.wrap,
        preview: view.preview,
        bytes: view.bytes,
    }
}

impl Session {
    /// The window's own settings, without a colour scheme that is only being tried on.
    fn chosen_settings(&self) -> Map<String, Value> {
        let mut chosen = self.prefs.window.clone();
        if let Some(before) = self.palette.as_ref().and_then(Palette::scheme_before) {
            chosen.remove("theme");
            chosen.extend(before.map(|scheme| ("theme".to_owned(), scheme)));
        }
        chosen
    }

    /// Everything worth having again after a restart.
    pub fn snapshot(&self) -> Saved {
        let set = self.settings();
        let peek = self.palette.as_ref().and_then(|p| p.peek);
        let kept = |d: &&Document| d.kind == DocKind::File && !(d.read_only && d.path.is_none()) && (set.reopen_last_files || d.is_dirty());
        let docs: Vec<&Document> = self.docs.values().filter(kept).collect();
        let index = |v: &ViewId| self.view(*v).and_then(|v| docs.iter().position(|d| d.id == v.doc));
        let tab = |v: &ViewId| {
            let view = self.view(*v)?;
            Some(saved_tab(view, index(v)?))
        };
        let groups = self.groups.iter().map(|g| {
            let tabs: Vec<ViewId> = g.tabs.iter().copied().filter(|v| Some(*v) != peek && index(v).is_some()).collect();
            let at = |v: &ViewId| tabs.iter().position(|t| t == v);
            SavedGroup {
                active: g.active.as_ref().and_then(at),
                shown: g.shown.iter().filter_map(at).collect(),
                tabs: tabs.iter().filter_map(tab).collect(),
            }
        });
        let doc = |d: &&Document| saved_doc(d, set.keep_unsaved_text && d.is_dirty() && keeps(d));
        Saved {
            folders: self.project.folders.iter().filter(|f| written(&f.path)).cloned().collect(),
            project: self.project.file.clone().filter(|p| written(p)),
            layout: Some(self.layout.clone()),
            focused: self.focused,
            groups: groups.collect(),
            docs: docs.iter().map(doc).collect(),
            window_settings: self.chosen_settings(),
            recent_files: self.recent_files.iter().filter(|p| written(p)).cloned().collect(),
            recent_folders: self.recent_folders.iter().filter(|p| written(p)).cloned().collect(),
            open_side_bar_folders: self.open_folders.iter().filter(|p| written(p)).cloned().collect(),
            find_history: self.find.patterns.clone(),
            build_system: self.build_choice.clone(),
            macro_steps: self.macros.steps.clone(),
            damaged: None,
        }
    }

    /// One tab with all its text, for a window of its own.
    pub fn tab_alone(&self, id: ViewId) -> Option<Saved> {
        let (view, doc) = self.pair(id).filter(|(_, d)| d.kind == DocKind::File)?;
        Some(Saved {
            groups: vec![SavedGroup { tabs: vec![SavedTab { preview: false, ..saved_tab(view, 0) }], active: Some(0), shown: Vec::new() }],
            docs: vec![saved_doc(doc, doc.is_dirty())],
            window_settings: self.chosen_settings(),
            recent_files: self.recent_files.clone(),
            recent_folders: self.recent_folders.clone(),
            ..Saved::default()
        })
    }

    /// Puts back what [`Self::snapshot`] kept. Files that are gone are left out, unless their text
    /// was never saved.
    pub fn restore_saved(&mut self, saved: Saved) {
        self.prefs.window = saved.window_settings;
        self.recent_files = saved.recent_files;
        self.recent_folders = saved.recent_folders;
        self.open_folders = saved.open_side_bar_folders.into_iter().collect();
        self.find.patterns = saved.find_history;
        self.build_choice = saved.build_system;
        self.macros.steps = saved.macro_steps;
        let mut problem = None;
        match saved.project.filter(|p| p.is_file()) {
            Some(file) => {
                self.project = Project::load(&file).unwrap_or_else(|e| {
                    self.complain(e);
                    let folders = saved.folders.into_iter().filter(|f| f.path.is_dir()).collect();
                    Project { file: Some(file), folders, broken: true, ..Project::default() }
                });
                problem = self.project.problem();
            }
            None => self.project.folders = saved.folders.into_iter().filter(|f| f.path.is_dir()).collect(),
        }
        self.apply_prefs();
        if let Some(layout) = saved.layout.and_then(Layout::checked) {
            self.set_layout(layout);
        }
        let only_here: Vec<bool> = saved.docs.iter().map(|d| d.unsaved.is_some()).collect();
        let ids: Vec<Option<DocId>> = saved.docs.into_iter().map(|d| self.restore_doc(d)).collect();
        for (i, group) in saved.groups.into_iter().enumerate().take(self.groups.len()) {
            let views: Vec<Option<ViewId>> = group.tabs.into_iter().map(|t| self.restore_tab(t, &ids, i)).collect();
            let pick = |at: Option<&usize>| at.and_then(|a| views.get(*a).copied().flatten());
            let active = pick(group.active.as_ref()).or_else(|| views.iter().rev().copied().flatten().next());
            let shown: Vec<ViewId> = group.shown.iter().filter_map(|a| pick(Some(a))).collect();
            if let (Some(g), Some(active)) = (self.groups.get_mut(i), active) {
                g.activate(active);
                if shown.len() > 1 && shown.contains(&active) {
                    g.shown = shown;
                }
            }
        }
        // A text whose tab did not come back would be there without being seen. One that is nowhere
        // else gets a tab.
        let mut seen: Vec<DocId> = self.views.values().map(|v| v.doc).collect();
        for id in ids.iter().zip(&only_here).filter(|(_, only)| **only).filter_map(|(id, _)| *id) {
            if !seen.contains(&id) {
                self.add_view(id, 0);
                seen.push(id);
            }
        }
        self.docs.retain(|id, _| seen.contains(id));
        self.focused = saved.focused.min(self.groups.len().saturating_sub(1));
        if let Some(v) = self.active_view() {
            self.activate(v);
        }
        self.folders_changed();
        if let Some(problem) = problem {
            self.complain(problem);
        }
        if let Some(aside) = saved.damaged {
            self.complain(format!("What was open could not be read again. It is kept in {}", aside.display()));
        }
        self.changes = 0;
    }

    fn restore_doc(&mut self, d: SavedDoc) -> Option<DocId> {
        let lang = d.language.as_deref().and_then(|l| notebrace_syntax::registry().by_key(l));
        let file = match &d.path {
            Some(path) if path.exists() => match self.load_saved(path, &d) {
                Ok(id) => Some(id),
                Err(e) => {
                    self.complain(if d.unsaved.is_some() { format!("{}. Its unsaved text is still here", e.trim_end_matches('.')) } else { e });
                    None
                }
            },
            _ => None,
        };
        let unread = file.is_none() && d.path.as_ref().is_some_and(|p| p.exists());
        let id = match file {
            Some(id) => id,
            // Nothing was in it that the file does not have.
            None if d.path.is_some() && d.unsaved.is_none() => return None,
            None => {
                let first = d.unsaved.as_deref().unwrap_or_default().lines().next().unwrap_or_default().to_owned();
                let found = self.prefs.detect(d.path.as_deref(), if d.path.is_some() { &first } else { "" });
                let id = self.new_doc(DocKind::File, "", found);
                let doc = self.docs.get_mut(&id)?;
                doc.path = d.path.clone();
                doc.missing = d.path.is_some() && !unread;
                doc.stamp = d.stamp.clone();
                doc.changed_on_disk = unread;
                id
            }
        };
        let doc = self.docs.get_mut(&id)?;
        doc.name = d.name;
        // The file may have gone on without us.
        let same_file = match (&d.stamp, &doc.stamp) {
            (Some(old), Some(now)) => now.same_content(old),
            (old, now) => old.is_none() && now.is_none(),
        };
        let unsaved = d.unsaved.is_some();
        if let Some(text) = d.unsaved {
            if let Some(edit) = crate::open::difference(&doc.buffer.text(), &text) {
                doc.apply(std::slice::from_ref(&edit));
            }
            // Whatever the file is now, this is text that was typed.
            (doc.read_only, doc.binary, doc.lossy, doc.as_text) = (false, false, d.lossy, d.as_text);
            doc.bytes = None;
            if !same_file {
                // Saving asks before writing over the new version.
                doc.stamp = d.stamp;
                doc.changed_on_disk = true;
            }
            if let Some(e) = d.encoding {
                doc.encoding = e;
            }
            if let Some(e) = d.line_ending {
                doc.line_ending = e;
            }
        }
        if (unsaved || same_file)
            && let Some(history) = d.history.and_then(|h| History::back(h, &doc.buffer))
        {
            doc.history = history;
        }
        if unsaved && (!same_file || doc.history.is_saved()) {
            doc.history.forget_saved();
        } else if !unsaved {
            doc.history.mark_saved();
        }
        if let Some(lang) = lang {
            doc.lang_chosen = true;
            doc.set_lang(lang);
        }
        if let Some(indent) = d.indent {
            (doc.indent, doc.indent_chosen) = (indent, true);
        }
        Some(id)
    }

    /// Reads the file of `d` again, in the encoding it was open in when that still fits.
    fn load_saved(&mut self, path: &Path, d: &SavedDoc) -> Result<DocId, String> {
        let Some(was) = d.encoding.as_ref().filter(|_| d.as_text || notebrace_files::looks_binary(path) != Ok(true)) else {
            return self.load_doc(path, None);
        };
        let id = self.load_by(path, |s| {
            let found = s.read_again(path, was, Kept { lossy: d.lossy, as_text: d.as_text })?;
            // The same file as before is read as before, whatever it looks like.
            let same = d.stamp.as_ref().is_some_and(|old| found.stamp.same_content(old));
            if same && !found.binary && found.encoding != *was { notebrace_files::load(path, Some(was)) } else { Ok(found) }
        })?;
        self.change_doc(id, |doc| doc.as_text = d.as_text && !doc.binary);
        Ok(id)
    }

    fn restore_tab(&mut self, t: SavedTab, docs: &[Option<DocId>], group: usize) -> Option<ViewId> {
        let doc = docs.get(t.doc).copied().flatten()?;
        let id = self.add_view(doc, group);
        let (view, doc) = self.pair_mut(id)?;
        let b = &doc.buffer;
        view.sels = t.sels.unwrap_or_default().clamp(b);
        view.folds = folding::merge(&[], t.folds.into_iter().filter(|(_, z)| *z <= b.len()).map(|(a, z)| b.clamp(a)..b.clamp(z)));
        view.bookmarks = t.bookmarks.into_iter().filter(|m| *m <= b.len()).map(|m| b.clamp(m)).collect();
        view.scroll_row = if t.scroll_row.is_finite() { t.scroll_row.max(0.0) } else { 0.0 };
        (view.wrap, view.preview) = (t.wrap, t.preview);
        if let Some(bytes) = t.bytes {
            self.show_bytes_again(id, bytes);
        }
        Some(id)
    }
}
