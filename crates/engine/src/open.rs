//! Opening, saving and closing files.

use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use notebrace_config::settings::TrimOnSave;
use notebrace_files::{Encoding, FileError, Loaded, SaveOptions, canonical};
use notebrace_servers::Change;
use notebrace_syntax::LangId;
use notebrace_text::{Edit, EditKind, Point, Sel, Selections};

use crate::document::{Baseline, DocId, DocKind, Document};
use crate::request::{AfterClose, Request};
use crate::session::{After, Session};
use crate::view::{Reveal, View, ViewId};

const RECENT: usize = 30;

fn remember(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(RECENT);
}

/// `path` as documents are known by: absolute, and with links resolved in the folders above it. The
/// file itself has the name the disk gives it, so that `A.txt` and `a.txt` are one document where
/// they are one file. A link keeps its own name.
pub fn absolute(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let Some((parent, name)) = full.parent().and_then(|p| canonical(p).ok()).zip(full.file_name()) else { return full };
    parent.join(name_on_disk(&full).as_deref().unwrap_or(name))
}

/// Whether `path` is one of the user's own files, such as the settings. Their folder can be a link: the
/// watcher knows them by the link, documents by the place it leads to.
fn is_own(path: &Path) -> bool {
    let folder = notebrace_files::dirs::user();
    path.starts_with(&folder) || canonical(&folder).is_ok_and(|folder| path.starts_with(folder))
}

fn name_on_disk(path: &Path) -> Option<OsString> {
    if std::fs::symlink_metadata(path).ok()?.is_symlink() {
        return None;
    }
    let found = canonical(path).ok()?.file_name()?.to_owned();
    // Only the letter case may differ: a file can have a second name, and a Mac spells accents in two
    // ways. Windows has short names besides, such as `LETTER~1.TXT`.
    let lower = |name: &OsStr| name.to_string_lossy().to_lowercase();
    (cfg!(windows) || lower(&found) == lower(path.file_name()?)).then_some(found)
}

/// The edit that turns `old` into `new`, leaving out what is the same at both ends.
pub fn difference(old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    let mut start = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let most = old.len().min(new.len()) - start;
    let mut tail = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    Some(Edit::replace(start..old.len() - tail, new.get(start..new.len() - tail).unwrap_or_default()))
}

/// The edits that turn `old` into `new`, one for each run of changed lines, so that carets and
/// bookmarks between them keep their places.
pub fn differences(old: &str, new: &str) -> Vec<Edit> {
    /// Comparing the lines of more text than this takes too long.
    const MOST: usize = 20_000_000;
    let Some(whole) = difference(old, new) else { return Vec::new() };
    if old.len().max(new.len()) > MOST {
        return vec![whole];
    }
    let starts = |text: &str| -> Vec<usize> {
        std::iter::once(0)
            .chain(text.split_inclusive('\n').scan(0, |at, line| {
                *at += line.len();
                Some(*at)
            }))
            .collect()
    };
    let (from, to) = (starts(old), starts(new));
    let range = |starts: &[usize], lines: &Range<usize>| {
        let last = starts.last().copied().unwrap_or(0);
        let at = |i: usize| starts.get(i).copied().unwrap_or(last);
        at(lines.start)..at(lines.end)
    };
    let edits: Vec<Edit> = notebrace_tools::diff::hunks(old, new)
        .iter()
        .filter_map(|h| {
            let (a, b) = (range(&from, &h.old), range(&to, &h.new));
            let mut edit = difference(old.get(a.clone())?, new.get(b)?)?;
            edit.range = edit.range.start + a.start..edit.range.end + a.start;
            Some(edit)
        })
        .collect();
    let mut made = String::with_capacity(new.len());
    let mut at = 0;
    for e in &edits {
        made.push_str(old.get(at..e.range.start).unwrap_or_default());
        made.push_str(&e.text);
        at = e.range.end;
    }
    made.push_str(old.get(at..).unwrap_or_default());
    if made == new { edits } else { vec![whole] }
}

impl Session {
    pub fn doc_with_path(&self, path: &Path) -> Option<DocId> {
        self.docs.values().find(|d| d.path.as_deref() == Some(path)).map(|d| d.id)
    }

    /// The tab that shows `doc`, in the focused group when there is one.
    pub fn tab_of(&self, doc: DocId) -> Option<ViewId> {
        let shows = |v: &ViewId| self.view(*v).is_some_and(|v| v.doc == doc);
        self.groups.get(self.focused).and_then(|g| g.tabs.iter().copied().find(shows)).or_else(|| self.tabs().find(shows))
    }

    /// Opens `path` in a tab, or goes to the tab that has it. A preview is replaced by the next one.
    /// A path that does not exist opens as a new file with that name.
    pub fn open_file(&mut self, path: &Path, preview: bool) -> Result<ViewId, String> {
        let path = absolute(path);
        if let Some(view) = self.doc_with_path(&path).and_then(|d| self.tab_of(d)) {
            if !preview && let Some(v) = self.view_mut(view) {
                v.preview = false;
            }
            self.activate(view);
            return Ok(view);
        }
        let doc = self.load_doc(&path, None)?;
        let passing = |v: &ViewId| self.view(*v).is_some_and(|v| v.preview) && self.doc_of(*v).is_some_and(|d| !d.is_dirty());
        let old = self.groups.get(self.focused).and_then(|g| g.tabs.iter().copied().find(passing));
        let unused = || self.groups.get(self.focused).filter(|g| g.tabs.len() == 1).and_then(|g| g.active).filter(|v| self.is_blank(*v));
        let old = old.or_else(unused);
        let view = self.add_view(doc, self.focused);
        self.change_view(view, |v| v.preview = preview);
        if let Some(old) = old {
            self.place_at(view, old);
            self.close_view(old);
        }
        self.activate(view);
        if !preview {
            remember(&mut self.recent_files, &path);
            self.offer_for_file(view);
        }
        self.watch();
        Ok(view)
    }

    /// A new tab nobody has typed in.
    fn is_blank(&self, view: ViewId) -> bool {
        self.doc_of(view)
            .is_some_and(|d| d.kind == DocKind::File && d.path.is_none() && d.name.is_none() && d.buffer.is_empty() && !d.history.can_undo())
    }

    /// Moves the tab `id` to where `other` is in the same group.
    fn place_at(&mut self, id: ViewId, other: ViewId) {
        for tabs in self.groups.iter_mut().map(|g| &mut g.tabs).filter(|tabs| tabs.contains(&id) && tabs.contains(&other)) {
            tabs.retain(|v| *v != id);
            let at = tabs.iter().position(|v| *v == other).unwrap_or(tabs.len());
            tabs.insert(at, id);
        }
    }

    /// Reads `path` into a document without showing it.
    pub fn load_doc(&mut self, path: &Path, encoding: Option<&Encoding>) -> Result<DocId, String> {
        if encoding.is_none() && notebrace_files::looks_binary(path) == Ok(true) {
            return self.load_bytes(path);
        }
        self.load_by(path, |s| s.read_text(path, encoding))
    }

    /// [`Self::load_doc`], with the file read by `read`.
    pub(crate) fn load_by(&mut self, path: &Path, read: impl FnOnce(&Self) -> Result<Loaded, FileError>) -> Result<DocId, String> {
        let loaded = match read(self) {
            Ok(loaded) if loaded.binary => return self.load_bytes(path),
            Ok(loaded) => Some(loaded),
            Err(FileError::TooLarge { .. }) => {
                let id = self.load_bytes(path)?;
                self.say(format!("{} is too large to open as text, so its bytes show", path.file_name().unwrap_or_default().to_string_lossy()));
                return Ok(id);
            }
            Err(FileError::NotFound) if path.parent().is_some_and(Path::is_dir) => None,
            Err(e) => return Err(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        };
        let text = loaded.as_ref().map_or("", |l| l.text.as_str());
        let lang = match &loaded {
            Some(l) if l.text.len() as u64 > self.settings().large_file_limit => LangId::PLAIN,
            _ => self.prefs.detect(Some(path), text.lines().next().unwrap_or_default()),
        };
        let id = self.new_doc(DocKind::File, text, lang);
        let hides = self.hides_secrets(self.settings());
        let mut remark = None;
        self.change_doc(id, |doc| {
            doc.path = Some(path.to_path_buf());
            let Some(Loaded { encoding, line_ending, lossy, stamp, mixed_endings, .. }) = loaded else {
                doc.missing = true;
                return;
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            remark = if lossy {
                Some(format!("{name} has bytes that are no {} text: they show as \u{fffd}", encoding.name()))
            } else if mixed_endings {
                Some(format!("{name} has mixed line endings; saving writes {} everywhere", line_ending.label()))
            } else if doc.is_large() {
                let more = if hides { ". Secrets that go on for more than 16 KB may show" } else { "" };
                Some(format!("{name} is large, so it opens without colours and suggestions{more}"))
            } else {
                None
            };
            doc.encoding = encoding;
            doc.line_ending = line_ending;
            doc.stamp = Some(stamp);
            doc.lossy = lossy || would_change(path, mixed_endings);
        });
        if let Some(remark) = remark {
            self.say(remark);
        }
        Ok(id)
    }

    /// The encoding the settings name for text that is not Unicode, when it is another than the one
    /// that is taken anyway.
    pub(crate) fn older_encoding(&self) -> Option<Encoding> {
        Encoding::by_name(&self.settings().older_file_encoding).filter(|e| *e != Encoding::WINDOWS_1252)
    }

    fn read_text(&self, path: &Path, encoding: Option<&Encoding>) -> Result<Loaded, FileError> {
        read_text(path, encoding, self.older_encoding().as_ref())
    }

    /// Reads a file again that was open in the encoding `was`. What the file says about itself counts
    /// first: another program may have turned it into Unicode, and an older encoding would read that
    /// without noticing. `kept`: the text had unreadable parts before, or is bytes shown as text.
    pub(crate) fn read_again(&self, path: &Path, was: &Encoding, kept: Kept) -> Result<Loaded, FileError> {
        let found = self.read_text(path, None)?;
        let unicode = |e: &Encoding| e.name().starts_with("UTF");
        let plain = found.encoding == Encoding::UTF8 && found.text.is_ascii();
        let trusted = if found.binary {
            !kept.as_text
        } else {
            found.encoding == *was || (unicode(was) && !kept.lossy) || (unicode(&found.encoding) && !plain)
        };
        if trusted {
            return Ok(found);
        }
        let again = notebrace_files::load(path, Some(was))?;
        Ok(if again.lossy && !kept.lossy { found } else { again })
    }

    /// Opens a folder in the side bar.
    pub fn open_folder(&mut self, path: &Path, add: bool) -> Result<(), String> {
        let path = canonical(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if !notebrace_files::fs::is_dir(&path) {
            return Err(format!("{} is not a folder", path.display()));
        }
        if !add {
            self.project = crate::project::Project::default();
        }
        if !self.project.folders.iter().any(|f| f.path == path) {
            self.project.folders.push(crate::project::Folder::new(path.clone()));
            self.open_folders.insert(path.clone());
        }
        remember(&mut self.recent_folders, &path);
        self.folders_changed();
        self.project.save_again()
    }

    pub fn open_project(&mut self, path: &Path) -> Result<(), String> {
        let path = absolute(path);
        let project = crate::project::Project::load(&path)?;
        // When the same project is read again, a folder someone closed stays closed.
        let before = if self.project.file.as_deref() == Some(&path) { self.project.roots() } else { Vec::new() };
        self.open_folders.extend(project.roots().into_iter().filter(|f| !before.contains(f)));
        self.project = project;
        remember(&mut self.recent_folders, &path);
        self.folders_changed();
        match self.project.problem() {
            Some(problem) => Err(problem),
            None => Ok(()),
        }
    }

    /// The list of project folders, or what is left out of them, is different.
    pub fn folders_changed(&mut self) {
        self.apply_prefs();
        self.servers_follow_project();
        self.bg.rescan(&self.project, &self.prefs.settings);
        self.watch();
        self.changes += 1;
    }

    /// Opens a file, folder or project, as dropped on the window or given to `notebrace`.
    pub fn open_any(&mut self, path: &Path, add: bool) -> Result<(), String> {
        if notebrace_files::fs::is_dir(path) {
            self.open_folder(path, add || !self.project.folders.is_empty())
        } else if path.extension().is_some_and(|e| e == crate::project::EXTENSION) {
            self.open_project(path)
        } else {
            self.open_file(path, false).map(drop)
        }
    }

    /// Puts the caret of `view` at a line and column counted from zero.
    pub fn go_to_line(&mut self, view: ViewId, line: usize, column: usize) {
        let Some(doc) = self.doc_of(view) else { return };
        let at = doc.buffer.snap(doc.buffer.offset(Point { line: line.min(doc.buffer.line_count().saturating_sub(1)), column }));
        self.jump_to(view, Selections::caret(at));
    }

    /// What saving changes first: spaces at line ends, and a last line break.
    fn tidy_before_save(&mut self, view: ViewId) {
        let Some((v, doc)) = self.pair(view) else { return };
        let s = &doc.settings;
        let mut edits = Vec::new();
        if s.trim_lines_on_save != TrimOnSave::Never {
            let spare = s.trim_lines_on_save == TrimOnSave::ExceptCaret;
            for i in 0..doc.buffer.line_count() {
                let line = doc.buffer.line(i);
                let kept = line.trim_end_matches([' ', '\t']).len();
                let (start, end) = (doc.buffer.line_start(i), doc.buffer.line_end(i));
                if kept < line.len() && !(spare && v.sels.iter().any(|c| c.head > start + kept && c.head <= end)) {
                    edits.push(Edit::delete(start + kept..end));
                }
            }
        }
        if s.end_with_newline_on_save && !doc.buffer.is_empty() && doc.buffer.char_before(doc.buffer.len()) != Some('\n') {
            edits.push(Edit::insert(doc.buffer.len(), "\n"));
        }
        if !edits.is_empty() {
            let sels = v.sels.after(&notebrace_text::normalise(edits.clone()));
            self.edit(view, edits, After::To(sels), EditKind::Other);
        }
    }

    /// Writes the text of `view` to its file, or asks where to when it has none. False when it is not
    /// written yet, because of a question that has to be answered first.
    pub fn save(&mut self, view: ViewId, overwrite: bool) -> Result<bool, String> {
        let path = self.doc_of(view).ok_or("no file is open")?.path.clone();
        match path {
            Some(path) => self.write_to(view, &path, overwrite),
            None => {
                self.ask(Request::SaveAs(view));
                Ok(false)
            }
        }
    }

    /// Writes the text of `view` to `path`, which becomes its file.
    pub fn save_to(&mut self, view: ViewId, path: &Path, overwrite: bool) -> Result<(), String> {
        self.write_to(view, path, overwrite).map(drop)
    }

    /// [`Self::save_to`]; false when there is a question first.
    fn write_to(&mut self, view: ViewId, path: &Path, overwrite: bool) -> Result<bool, String> {
        let path = absolute(path);
        let doc = self.doc_of(view).ok_or("no file is open")?;
        if doc.binary {
            return Err(format!("{} is not text. Its bytes are only shown and cannot be saved", doc.title()));
        }
        let same = doc.path.as_deref() == Some(&path);
        if same && doc.lossy && !overwrite {
            self.ask(Request::ConfirmLossy(view));
            return Ok(false);
        }
        self.tidy_before_save(view);
        let id = self.view(view).ok_or("no file is open")?.doc;
        let doc = self.docs.get_mut(&id).ok_or("no file is open")?;
        let expect = if same && !overwrite { doc.stamp.clone() } else { None };
        let change = if same && !doc.missing { Change::Changed } else { Change::Created };
        let options = SaveOptions { encoding: doc.encoding.clone(), line_ending: doc.line_ending, expect };
        let stamp = match notebrace_files::save(&path, &doc.buffer.to_text(), &options) {
            Ok(stamp) => stamp,
            Err(FileError::ChangedOnDisk) => {
                self.ask(Request::ConfirmOverwrite(view));
                return Ok(false);
            }
            Err(e) => return Err(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        };
        doc.stamp = Some(stamp);
        doc.saved = doc.buffer.clone();
        doc.history.mark_saved();
        (doc.missing, doc.changed_on_disk, doc.lossy) = (false, false, false);
        doc.hunks_rev = None;
        doc.name = None;
        let id = doc.id;
        if !same {
            doc.path = Some(path.clone());
            doc.baseline = Baseline::Saved;
            self.language_by_name(id);
            remember(&mut self.recent_files, &path);
            self.watch();
            // Another tab may have had this file: its text is not what the file holds any more.
            let others: Vec<DocId> = self.docs.values().filter(|d| d.id != id && d.path.as_deref() == Some(&path)).map(|d| d.id).collect();
            for other in others {
                if self.docs.get(&other).is_some_and(|d| !d.is_dirty()) {
                    let views: Vec<ViewId> = self.views.values().filter(|v| v.doc == other).map(|v| v.id).collect();
                    views.into_iter().for_each(|v| self.close_view(v));
                } else {
                    self.change_doc(other, |d| d.changed_on_disk = true);
                }
            }
        }
        self.change_view(view, |v| v.preview = false);
        self.servers.file_changed(&path, change);
        self.bg.git_changed();
        self.want_baseline(id);
        if let Some(symbols) = self.docs.get_mut(&id).and_then(|d| d.symbols_at_once()) {
            self.bg.symbols.set(&path, symbols);
        }
        if is_own(&path) {
            self.reload_prefs();
        }
        self.changes += 1;
        if self.project.file.as_deref() == Some(&path) {
            let opened = self.open_project(&path);
            self.tell_failure(opened);
        }
        Ok(true)
    }

    /// Takes the text of the file again, as one change that can be undone.
    pub fn revert(&mut self, doc: DocId, encoding: Option<&Encoding>) -> Result<(), String> {
        let d = self.docs.get(&doc).ok_or("the file is closed")?;
        let path = d.path.clone().ok_or("this text has no file to go back to")?;
        if d.binary && encoding.is_none() && stays_bytes(&path) {
            self.follow_bytes(doc);
            return Ok(());
        }
        let loaded = match encoding {
            Some(_) => notebrace_files::load(&path, encoding),
            None => self.read_again(&path, &d.encoding, Kept { lossy: d.lossy, as_text: d.as_text }),
        };
        let loaded = loaded.map_err(|e| e.to_string())?;
        let as_text = match encoding {
            Some(_) => notebrace_files::looks_binary(&path) == Ok(true),
            None => d.as_text && !loaded.binary,
        };
        self.fill(doc, &path, loaded, as_text)?;
        if encoding.is_some() {
            self.all_to_text(doc);
        }
        Ok(())
    }

    /// Puts what was read from the file of `id` in the place of what it has now, as one change that can
    /// be undone.
    pub(crate) fn fill(&mut self, id: DocId, path: &Path, loaded: Loaded, as_text: bool) -> Result<(), String> {
        let d = self.docs.get(&id).ok_or("the file is closed")?;
        let was_bytes = d.binary;
        let text = if loaded.binary { String::new() } else { loaded.text };
        let edits = differences(&d.buffer.text(), &text);
        let other = !edits.is_empty();
        let view = self.views.values().find(|v| v.doc == id).map(|v| v.id);
        if let Some(view) = view.filter(|_| other) {
            let sels = self.view(view).map(|v| v.sels.clone()).unwrap_or_default();
            let sels = sels.after(&edits);
            self.edit(view, edits, After::To(sels), EditKind::Other);
            self.change_view(view, |v| v.reveal = None);
        }
        let doc = self.docs.get_mut(&id).ok_or("the file is closed")?;
        if was_bytes && other {
            doc.forget_emptiness();
        }
        doc.encoding = loaded.encoding;
        doc.line_ending = loaded.line_ending;
        doc.stamp = Some(loaded.stamp);
        (doc.read_only, doc.binary, doc.as_text) = (false, false, as_text);
        doc.lossy = loaded.lossy || would_change(path, loaded.mixed_endings);
        doc.saved = doc.buffer.clone();
        doc.history.mark_saved();
        (doc.missing, doc.changed_on_disk) = (false, false);
        doc.hunks_rev = None;
        if loaded.binary {
            self.turn_into_bytes(id, path)?;
        } else if was_bytes {
            self.all_to_text(id);
            if !self.docs.get(&id).is_some_and(Document::is_large) {
                self.language_by_name(id);
            }
        } else {
            self.follow_bytes(id);
        }
        Ok(())
    }

    /// Another program wrote to, or removed, a file that is open.
    pub(crate) fn file_changed(&mut self, path: &Path) {
        if is_own(path) {
            self.reload_prefs();
        }
        if self.project.file.as_deref() == Some(path) {
            let opened = self.open_project(path);
            self.tell_failure(opened);
        }
        let Some(id) = self.doc_with_path(path) else { return };
        self.follow_bytes(id);
        if self.docs.get(&id).is_some_and(|d| d.binary) {
            if !stays_bytes(path) {
                let read = self.revert(id, None);
                self.tell_failure(read);
            }
            return self.bg.git_changed();
        }
        let now = notebrace_files::stamp(path).ok();
        let Some(doc) = self.docs.get_mut(&id) else { return };
        if let (Some(now), Some(known)) = (&now, &doc.stamp)
            && now.same_content(known)
        {
            // Only touched, or our own save.
            doc.stamp = Some(now.clone());
            (doc.missing, doc.changed_on_disk) = (false, false);
            self.changes += 1;
            return;
        }
        // It may be back with another text.
        doc.missing = now.is_none();
        self.servers.file_changed(path, if now.is_some() { Change::Changed } else { Change::Deleted });
        match now {
            None => {
                for v in self.views.values_mut().filter(|v| v.doc == id) {
                    v.preview = false;
                }
            }
            Some(_) if doc.is_dirty() => {
                doc.changed_on_disk = true;
                let text = format!("{} has changed on the disk. Your text stays; saving asks first.", doc.title());
                self.say(text);
            }
            Some(_) if doc.settings.follow_changes_on_disk => {
                let read = self.revert(id, None);
                self.tell_failure(read);
            }
            Some(_) => doc.changed_on_disk = true,
        }
        self.bg.git_changed();
        self.want_baseline(id);
    }

    /// Closes `views`, asking first about text that would be lost.
    pub fn close(&mut self, views: &[ViewId], force: bool, then: AfterClose) {
        let risky: Vec<ViewId> = views
            .iter()
            .copied()
            .filter(|v| {
                let Some(doc) = self.doc_of(*v).filter(|d| d.is_dirty()) else { return false };
                !self.views.values().any(|o| o.doc == doc.id && !views.contains(&o.id))
            })
            .collect();
        if let Some(first) = risky.first().filter(|_| !force) {
            self.activate(*first);
            self.ask(Request::ConfirmClose { views: views.to_vec(), then });
            return;
        }
        let group = self.focused;
        // The next start brings back the tabs that are there when the app or the window goes.
        let stays = then != AfterClose::Nothing && self.settings().reopen_last_files;
        for v in views {
            if stays && let Some(doc) = self.doc_of(*v).filter(|d| d.path.is_some() && !d.missing) {
                let (id, dirty) = (doc.id, doc.is_dirty());
                if !dirty || self.revert(id, None).is_ok() {
                    continue;
                }
            }
            self.close_view(*v);
        }
        self.focused = group.min(self.groups.len().saturating_sub(1));
        match then {
            AfterClose::Nothing if self.settings().last_tab_closes_window => self.close_when_empty(),
            AfterClose::Nothing => {}
            AfterClose::CloseWindow => self.ask(Request::CloseWindow),
            AfterClose::Quit => self.ask(Request::Quit),
        }
    }

    /// The window goes when nothing is open in it, neither a tab in any pane nor a folder.
    fn close_when_empty(&mut self) {
        if self.tabs().next().is_none() && self.project.folders.is_empty() {
            self.ask(Request::CloseWindow);
        }
    }

    /// Opens the file closed last where it was.
    pub fn reopen_closed(&mut self) -> Result<(), String> {
        while let Some(closed) = self.closed.pop() {
            if self.doc_with_path(&closed.path).is_some() || !notebrace_files::fs::exists(&closed.path) {
                continue;
            }
            self.focused = closed.group.min(self.groups.len().saturating_sub(1));
            let view = self.open_file(&closed.path, false)?;
            self.set_sels(view, closed.sels, None);
            if let Some(bytes) = closed.bytes {
                self.show_bytes_again(view, bytes);
            }
            self.change_view(view, |v| (v.scroll_row, v.reveal) = (closed.scroll_row, None));
            return Ok(());
        }
        Err("no closed file to open again".into())
    }

    /// A text that is not a file, in a tab of its own. An open one with the same name is used again.
    pub fn show_text(&mut self, name: &str, text: &str, lang: LangId, read_only: bool) -> ViewId {
        let open = self.docs.values().find(|d| d.name.as_deref() == Some(name) && d.path.is_none() && d.read_only == read_only).map(|d| d.id);
        if let Some(view) = open.and_then(|d| self.tab_of(d)) {
            let new = self.doc_of(view).map(|d| (d.id, differences(&d.buffer.text(), text)));
            if let Some((doc, edits)) = new.filter(|(_, edits)| !edits.is_empty()) {
                self.write_over(doc, &edits);
            }
            self.activate(view);
            return view;
        }
        let doc = self.new_doc(DocKind::File, text, lang);
        self.change_doc(doc, |d| (d.name, d.read_only) = (Some(name.into()), read_only));
        let view = self.add_view(doc, self.focused);
        self.activate(view);
        view
    }

    /// The file of `id` has another name: the language goes by it, unless the user chose one.
    fn language_by_name(&mut self, id: DocId) {
        let Some(doc) = self.docs.get_mut(&id).filter(|d| !d.lang_chosen && !d.binary) else { return };
        let lang = self.prefs.detect(doc.path.as_deref(), &doc.buffer.line(0));
        if lang != doc.lang() {
            // The settings first: they say how the language is indented.
            doc.settings = self.prefs.for_language(lang, &self.project);
            doc.set_lang(lang);
        }
    }

    /// A file that moved: open texts follow it.
    pub fn path_moved(&mut self, from: &Path, to: &Path) {
        let mut moved = Vec::new();
        for doc in self.docs.values_mut() {
            let Some(rest) = doc.path.as_deref().and_then(|p| p.strip_prefix(from).ok()) else { continue };
            let new = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
            doc.path = Some(new);
            moved.push(doc.id);
        }
        for id in moved {
            self.follow_bytes(id);
            self.language_by_name(id);
            self.want_baseline(id);
        }
        self.watch();
        self.bg.git_changed();
        self.changes += 1;
    }

    /// A file or folder that was taken away: its tabs close, except those with text that is not saved.
    pub fn path_gone(&mut self, path: &Path) {
        self.bg.names_changed();
        let gone = |d: &Document| !d.is_dirty() && d.path.as_ref().is_some_and(|p| p.starts_with(path));
        let views: Vec<ViewId> = self.tabs().filter(|v| self.doc_of(*v).is_some_and(gone)).collect();
        self.close(&views, false, AfterClose::Nothing);
    }

    /// Shows one range of the active view, flashing nothing, centred.
    pub fn show_range(&mut self, view: ViewId, range: std::ops::Range<usize>) {
        if !self.leave_bytes(view) {
            return;
        }
        self.set_sels(view, Selections::one(Sel::new(range.start, range.end)), Some(Reveal::Centre));
        self.change_view(view, View::open_folds_at_carets);
    }

    /// Texts with unsaved changes, for searches that should see them.
    pub fn open_texts(&self) -> Vec<(PathBuf, Arc<str>)> {
        self.docs.values().filter(|d| d.is_dirty()).filter_map(|d| Some((d.path.clone()?, d.buffer.text()))).collect()
    }
}

/// What is known about the text of a file that is read again.
#[derive(Clone, Copy)]
pub(crate) struct Kept {
    pub lossy: bool,
    pub as_text: bool,
}

/// Reads a file. Text that is not Unicode is tried in the encoding `older`.
pub(crate) fn read_text(path: &Path, encoding: Option<&Encoding>, older: Option<&Encoding>) -> Result<Loaded, FileError> {
    let loaded = notebrace_files::load(path, encoding)?;
    match older {
        Some(older) if encoding.is_none() && !loaded.binary && *older != loaded.encoding && !loaded.encoding.name().starts_with("UTF") => {
            let again = notebrace_files::load(path, Some(older))?;
            Ok(if again.lossy { loaded } else { again })
        }
        _ => Ok(loaded),
    }
}

/// Whether saving a file that is no text, but is shown as text, changes more than was typed: its line
/// endings become all the same.
fn would_change(path: &Path, mixed_endings: bool) -> bool {
    mixed_endings && notebrace_files::looks_binary(path) == Ok(true)
}

/// Whether a file that shows as bytes goes on doing so. One that is empty or cannot be read may be
/// about to be written, and one that is too large cannot be a text here.
fn stays_bytes(path: &Path) -> bool {
    let len = notebrace_files::fs::len(path).unwrap_or(0);
    len == 0 || len > notebrace_files::MAX_FILE_SIZE || notebrace_files::looks_binary(path).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Language servers name files like this, and documents are looked up by what comes out.
    #[test]
    fn every_way_to_write_a_path_leads_to_the_same_document() {
        let dir = tempfile::tempdir().unwrap();
        let full = canonical(dir.path()).unwrap().join("x.rs");
        std::fs::write(&full, "").unwrap();
        // On Windows this one begins with `\\?\`, which other programs leave out.
        let long = full.canonicalize().unwrap();
        for path in [dir.path().join("x.rs"), long, full.clone()] {
            assert_eq!(absolute(&path), full, "{}", path.display());
        }
    }

    #[test]
    fn the_difference_is_the_middle_that_changed() {
        assert_eq!(difference("abc", "abc"), None);
        assert_eq!(difference("one two three", "one 2 three"), Some(Edit::replace(4..7, "2")));
        assert_eq!(difference("aaa", "aa"), Some(Edit::delete(2..3)));
        // Both start with the same first byte of a two-byte letter.
        assert_eq!(difference("é", "è"), Some(Edit::replace(0..2, "è")));
    }
}
