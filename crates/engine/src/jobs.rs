//! Work in the background, and picking up its results: file index, symbols, Git, diffs, builds,
//! Find in Files and files that change on disk.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use web_time::{Duration, Instant};

use notebrace_config::Settings;
use notebrace_files::Encoding;
use notebrace_files::watch::{Change, Watcher};
use notebrace_kinds::Outcome;
use notebrace_search::Wake;
use notebrace_search::find::Finder;
use notebrace_search::in_files::{self, FileHits, Summary};
use notebrace_search::index::{FileEntry, FileIndex, ScanOptions};
use notebrace_syntax::{LangId, Symbol};
use notebrace_text::{Bias, Buffer, Edit, Selections, map_offset};
use notebrace_tools::build::{self, Problem, Recipe};
use notebrace_tools::diff::{self, Hunk};
use notebrace_tools::git::{self, FileStatus};

use crate::beautify::Made;
use crate::document::{Baseline, BufferLines, DocId, DocKind};
use crate::file_types::Answers;
use crate::project::Project;
use crate::request::{Panel, Request};
use crate::secrets::{self, Known};
use crate::seek::Seeker;
use crate::session::Session;
use crate::symbols::ProjectSymbols;
use crate::view::ViewId;

/// What a thread sends back.
pub enum Done {
    Hunks { doc: DocId, rev: u64, hunks: Vec<Hunk> },
    Baseline { doc: DocId, path: PathBuf, text: Option<String> },
    Beautified { view: ViewId, doc: DocId, rev: u64, sels: Selections, made: Result<Vec<Made>, String> },
    Symbols { doc: DocId, rev: u64, lang: LangId, symbols: Arc<Vec<Symbol>> },
    Git { root: PathBuf, branch: Option<String>, status: BTreeMap<PathBuf, FileStatus> },
    Secrets { values: BTreeSet<String>, files: Vec<PathBuf> },
    FileTypes(Answers),
    TookFileTypes { row: String, result: Result<Outcome, String>, on: bool },
    Servers { projects: Vec<PathBuf>, installed: notebrace_servers::Installed },
}

/// The repository of the file in front.
#[derive(Default, Debug)]
pub struct GitInfo {
    pub root: Option<PathBuf>,
    pub branch: Option<String>,
    pub status: BTreeMap<PathBuf, FileStatus>,
    due: Option<Instant>,
    busy: bool,
    /// Files in the repository's own folder that another program writes when it commits, switches
    /// branches or adds files.
    signs: Vec<PathBuf>,
}

impl GitInfo {
    pub fn changed(&self) -> usize {
        self.status.values().filter(|s| **s != FileStatus::Ignored).count()
    }
}

/// One Find in Files.
pub struct Search {
    job: in_files::Job,
    request: in_files::Request,
    files: Vec<FileHits>,
    summary: Option<Summary>,
    doc: DocId,
    /// Where its results start in the text.
    base: usize,
    base_line: usize,
    shown: Instant,
    stale: bool,
    /// Replace every match with this once everything is found.
    replace: Option<String>,
}

pub struct Build {
    pub job: build::Job,
    pub system: Recipe,
    pub started: Instant,
    /// Where its output starts, after the line with the command.
    pub from: usize,
}

impl Search {
    /// Where what it found starts in the text of `doc`.
    pub(crate) fn from(&self, doc: DocId) -> usize {
        if self.doc == doc { self.base } else { 0 }
    }

    /// The text of the results was changed.
    pub(crate) fn follow(&mut self, edits: &[Edit], text: &Buffer) {
        self.base = map_offset(edits, self.base, Bias::Before);
        self.base_line = text.line_of(text.clamp(self.base));
    }

    /// Matches found so far.
    pub fn matches(&self) -> usize {
        self.files.iter().map(|f| f.hits.len()).sum()
    }

    /// Which files were left out and why, once the search is done.
    pub fn left_out(&self) -> Option<String> {
        self.summary.as_ref()?.left_out.text(self.request.max_file_size)
    }
}

/// Which list Next Result steps through.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Source {
    #[default]
    None,
    Find(DocId),
    Build,
}

pub struct Background {
    wake: Wake,
    pub index: Option<FileIndex>,
    indexed: bool,
    /// The folders being read once more. `index` serves until that is done.
    next: Option<FileIndex>,
    scanned_at: Instant,
    pub symbols: ProjectSymbols,
    pub watcher: Watcher,
    pub git: GitInfo,
    pub search: Option<Search>,
    pub build: Option<Build>,
    pub problems: Vec<Problem>,
    pub source: Source,
    /// The result shown last.
    pub result: Option<usize>,
    /// A long text is being laid out.
    pub beautifying: bool,
    /// Goes up when folders changed on disk, so the side bar reads them again.
    pub folders_rev: u64,
    rescan_at: Option<Instant>,
}

/// Typing has paused this long before changes are compared.
const DIFF_IDLE: Duration = Duration::from_millis(120);
/// Typing has paused this long before the symbols of a long text are listed again.
const LIST_IDLE: Duration = Duration::from_millis(400);
/// Texts above this are not compared while editing.
const DIFF_LIMIT: usize = 8_000_000;
/// How often the results of a running search are laid out again.
const RESULTS_EVERY: Duration = Duration::from_millis(200);
/// Output kept in the panel.
const OUTPUT_LIMIT: usize = 4_000_000;
/// Folders watched at most.
const WATCHED: usize = 2_000;

impl Background {
    pub fn new(wake: Wake) -> Self {
        Self {
            index: None,
            indexed: false,
            next: None,
            scanned_at: Instant::now(),
            symbols: ProjectSymbols::default(),
            watcher: Watcher::new(wake.clone()),
            git: GitInfo::default(),
            search: None,
            build: None,
            problems: Vec::new(),
            beautifying: false,
            source: Source::None,
            result: None,
            folders_rev: 0,
            rescan_at: None,
            wake,
        }
    }

    pub fn files(&self) -> Arc<Vec<FileEntry>> {
        self.index.as_ref().map(FileIndex::files).unwrap_or_default()
    }

    /// Files were made, renamed or removed in the app: what lists them looks again soon.
    pub fn names_changed(&mut self) {
        self.folders_rev += 1;
        self.rescan_at = Some(Instant::now() + Duration::from_millis(50));
    }

    /// Somebody is about to look for a file. Folders below the top ones are not watched, so the list
    /// may be old.
    pub fn freshen(&mut self) {
        if self.indexed && self.next.is_none() && self.scanned_at.elapsed() > Duration::from_secs(2) {
            self.rescan_at = Some(Instant::now());
        }
    }

    /// Reads the project's folders once more, behind the list there is.
    fn look_again(&mut self, project: &Project, settings: &Settings) {
        if !self.indexed || project.folders.is_empty() {
            return self.rescan(project, settings);
        }
        self.rescan_at = None;
        self.next = Some(FileIndex::scan(project.roots(), scan_options(project, settings), self.wake.clone()));
    }

    /// Reads the project's folders from nothing.
    pub fn rescan(&mut self, project: &Project, settings: &Settings) {
        (self.rescan_at, self.next) = (None, None);
        self.folders_rev += 1;
        self.indexed = false;
        self.index = (!project.folders.is_empty()).then(|| FileIndex::scan(project.roots(), scan_options(project, settings), self.wake.clone()));
        if project.folders.is_empty() || !settings.index_project {
            self.symbols = ProjectSymbols::default();
        }
    }

    /// Looks up the repository `path` is in when it is another one than before.
    pub fn ask_git(&mut self, path: Option<&Path>) {
        let Some(path) = path else { return };
        if self.git.root.as_deref().is_some_and(|r| path.starts_with(r)) {
            return;
        }
        let root = git::repo_root(path);
        if root != self.git.root {
            let signs = root.as_deref().map(git::signs).unwrap_or_default();
            self.git = GitInfo { root, signs, due: Some(Instant::now()), busy: self.git.busy, ..GitInfo::default() };
        }
    }

    /// Something that Git tracks may have changed.
    pub fn git_changed(&mut self) {
        if self.git.root.is_some() {
            self.git.due = Some(Instant::now() + Duration::from_millis(250));
        }
    }

    /// Starts or stops telling about the repository.
    pub(crate) fn show_git(&mut self, on: bool) {
        if on {
            self.git_changed();
        } else {
            self.git.status.clear();
            self.git.branch = None;
        }
    }

    pub fn is_searching(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.summary.is_none())
    }
}

/// What the side bar, the index and searches leave out.
/// Runs `work` on a thread of its own. A web page has none: there it runs at once, and what it sends
/// is taken at the next tick, as from a thread.
pub(crate) fn background(name: &str, work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(target_family = "wasm")]
    return {
        let _ = name;
        work();
        Ok(())
    };
    #[cfg(not(target_family = "wasm"))]
    std::thread::Builder::new().name(name.into()).spawn(work).map(drop)
}

pub fn scan_options(project: &Project, s: &Settings) -> ScanOptions {
    let mut file_exclude = s.hidden_files.clone();
    let mut folder_exclude = s.hidden_folders.clone();
    for f in &project.folders {
        file_exclude.extend(f.hidden_files.iter().cloned());
        folder_exclude.extend(f.hidden_folders.iter().cloned());
    }
    file_exclude.extend(s.unsearched_files.iter().cloned());
    ScanOptions { file_exclude, folder_exclude, use_gitignore: s.use_gitignore, max_files: 300_000 }
}

/// Takes one of the words that stand for a place, such as `@tabs`, out of a list with commas.
fn take_word(filter: &mut String, word: &str) -> bool {
    let is_word = |part: &&str| part.trim() == word;
    let found = filter.split(',').any(|part| is_word(&part));
    if found {
        *filter = filter.split(',').filter(|part| !is_word(part)).collect::<Vec<_>>().join(",");
    }
    found
}

impl Session {
    /// Tells the watcher which files and folders matter now.
    pub fn watch(&mut self) {
        let mut files: Vec<PathBuf> = self.docs.values().filter_map(|d| d.path.clone()).collect();
        files.extend([crate::prefs::settings_file(), crate::prefs::keys_file(self.prefs.platform)]);
        files.extend(self.project.file.clone());
        files.extend(self.bg.git.signs.iter().cloned());
        files.extend(self.secrets.files.iter().cloned());
        self.bg.watcher.set_files(files);
        // What the side bar shows comes first, then as many folders as can be looked at twice a second
        // without anyone noticing. The rest is read again when somebody looks for a file.
        let mut seen = HashSet::new();
        let roots = self.project.roots();
        let mut folders = roots.clone();
        folders.extend(self.open_folders.iter().cloned());
        let index = self.bg.files();
        let mut last = None;
        for parent in index.iter().filter_map(|f| f.path.parent()) {
            // Files of one folder stand together.
            if last != Some(parent) {
                folders.extend(parent.ancestors().take_while(|a| roots.iter().any(|r| a.starts_with(r))).map(Path::to_path_buf));
                last = Some(parent);
            }
        }
        folders.retain(|f| seen.len() < WATCHED && seen.insert(f.clone()));
        self.bg.watcher.set_folders(folders);
    }

    /// The window is in front again: much may have happened elsewhere.
    pub fn came_back(&mut self) {
        self.bg.freshen();
        self.secrets.look_again();
        self.servers.look_again();
        self.bg.git_changed();
    }

    /// Finds out what the change marks of `doc` compare with.
    pub(crate) fn want_baseline(&mut self, id: DocId) {
        let Some(doc) = self.docs.get(&id).filter(|d| d.kind == DocKind::File && d.settings.change_marks && !d.is_large() && !d.binary) else {
            return;
        };
        let Some(path) = doc.path.clone() else { return };
        let (tx, wake, encoding) = (self.done.0.clone(), self.wake.clone(), doc.encoding.clone());
        let _ = crate::jobs::background("baseline", move || {
            let text = git::repo_root(&path)
                .and_then(|root| git::head_text(&root, &path).ok().flatten())
                .map(|bytes| notebrace_files::decode(bytes, Some(&encoding)).text);
            let _ = tx.send(Done::Baseline { doc: id, path, text });
            wake();
        });
    }

    /// Picks up what finished in the background and starts what is due. True when something on
    /// screen may look different.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        self.vim_follows(false);
        while let Ok(done) = self.done.1.try_recv() {
            changed = true;
            self.take(done);
        }
        for change in self.bg.watcher.poll() {
            changed = true;
            match change {
                Change::Changed(path) | Change::Removed(path) if self.bg.git.signs.contains(&path) => {
                    self.bg.git_changed();
                    // Adding a file leaves what was committed as it is.
                    if !path.ends_with("index") {
                        let docs: Vec<DocId> = self.docs.keys().copied().collect();
                        docs.into_iter().for_each(|d| self.want_baseline(d));
                    }
                }
                Change::Changed(path) | Change::Removed(path) => {
                    self.secrets.look_again();
                    self.file_changed(&path);
                }
                Change::Folder(_) => {
                    self.secrets.look_again();
                    self.bg.folders_rev += 1;
                    self.bg.rescan_at.get_or_insert(now + Duration::from_millis(700));
                    self.bg.git_changed();
                }
            }
        }
        if self.bg.rescan_at.is_some_and(|at| at <= now) {
            self.bg.look_again(&self.project, &self.prefs.settings);
        }
        if let Some(next) = self.bg.next.take_if(|n| n.is_done()) {
            self.bg.scanned_at = now;
            let new = next.files();
            if self.prefs.settings.index_project {
                self.bg.symbols.follow(new.clone(), self.wake.clone());
            }
            if self.bg.files() != new {
                changed = true;
                self.bg.folders_rev += 1;
                self.bg.index = Some(next);
                self.watch();
            }
        }
        if !self.bg.indexed && self.bg.index.as_ref().is_some_and(FileIndex::is_done) {
            (self.bg.indexed, self.bg.scanned_at) = (true, now);
            changed = true;
            if self.prefs.settings.index_project {
                self.bg.symbols.follow(self.bg.files(), self.wake.clone());
            }
            self.watch();
        }
        changed |= self.follow_secrets();
        changed |= self.tick_bytes();
        self.start_git(now);
        self.start_diffs(now);
        self.start_lists(now);
        changed |= self.take_search(now);
        changed |= self.take_build();
        changed |= self.follow_servers(now);
        if self.complete_at.is_some_and(|at| at <= now) {
            self.complete_at = None;
            self.open_completion(false);
            changed = true;
        }
        changed
    }

    /// When [`Self::tick`] wants to be called again though nothing calls `wake`.
    pub fn next_tick(&self) -> Option<Duration> {
        let now = Instant::now();
        let diff = self.shown_docs().filter_map(|d| self.docs.get(&d)).filter(|d| needs_diff(d)).map(|d| d.edited_at + DIFF_IDLE).min();
        let list = self.shown_docs().filter_map(|d| self.docs.get(&d)).filter(|d| d.needs_list()).map(|d| d.edited_at + LIST_IDLE).min();
        let search = self.bg.search.as_ref().filter(|s| s.stale).map(|s| s.shown + RESULTS_EVERY);
        // What it says about how far it is.
        let seeking = self.is_seeking().then(|| now + Duration::from_millis(250));
        [diff, list, search, seeking, self.complete_at, self.servers.next_step(), self.bg.rescan_at, self.bg.git.due.filter(|_| !self.bg.git.busy)]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_duration_since(now))
    }

    fn shown_docs(&self) -> impl Iterator<Item = DocId> + '_ {
        self.groups.iter().flat_map(|g| &g.shown).filter_map(|v| self.view(*v)).map(|v| v.doc)
    }

    fn take(&mut self, done: Done) {
        match done {
            Done::Hunks { doc, rev, hunks } => self.change_doc(doc, |d| {
                d.diffing = false;
                if d.buffer.rev() == rev {
                    (d.hunks, d.hunks_rev) = (hunks, Some(rev));
                }
            }),
            Done::Servers { projects, installed } => self.take_servers(&projects, installed),
            Done::Beautified { view, doc, rev, sels, made } => self.beautified(view, (doc, rev), &sels, made),
            Done::Symbols { doc, rev, lang, symbols } => {
                let Some(d) = self.docs.get_mut(&doc) else { return };
                if let Some(path) = &d.path {
                    self.bg.symbols.set(path, symbols.clone());
                }
                d.take_symbols(rev, lang, symbols);
            }
            Done::Baseline { doc, path, text } => {
                let Some(d) = self.docs.get_mut(&doc).filter(|d| d.path.as_ref() == Some(&path)) else { return };
                d.baseline = text.map_or(Baseline::Saved, |t| Baseline::Committed(t.into()));
                d.hunks_rev = None;
            }
            Done::Secrets { values, files } => {
                if self.secrets.found(values, files) {
                    self.watch();
                }
            }
            Done::FileTypes(answers) => self.file_types.answered(answers),
            Done::TookFileTypes { row, result, on } => self.file_types.changed(row, result, on),
            Done::Git { root, branch, status } => {
                self.bg.git.busy = false;
                if self.bg.git.root.as_ref() == Some(&root) && self.prefs.settings.git_colors {
                    if self.bg.git.branch != branch {
                        // Another commit may be checked out.
                        let docs: Vec<DocId> = self.docs.keys().copied().collect();
                        if self.bg.git.branch.is_some() {
                            docs.into_iter().for_each(|d| self.want_baseline(d));
                        }
                    }
                    self.bg.git.branch = branch;
                    self.bg.git.status = status;
                }
            }
        }
    }

    fn start_git(&mut self, now: Instant) {
        let git = &mut self.bg.git;
        if git.busy || git.due.is_none_or(|at| at > now) || !self.prefs.settings.git_colors {
            return;
        }
        git.due = None;
        let Some(root) = git.root.clone() else { return };
        git.busy = true;
        let (tx, wake) = (self.done.0.clone(), self.wake.clone());
        let _ = crate::jobs::background("git", move || {
            let status = git::status(&root).unwrap_or_default();
            let _ = tx.send(Done::Git { branch: git::branch(&root), status, root });
            wake();
        });
    }

    fn start_diffs(&mut self, now: Instant) {
        let due: Vec<DocId> = self.shown_docs().collect();
        for id in due {
            let Some(doc) = self.docs.get_mut(&id).filter(|d| needs_diff(d) && now >= d.edited_at + DIFF_IDLE) else { continue };
            doc.diffing = true;
            let (old, new, rev) = (doc.baseline_text(), doc.buffer.text(), doc.buffer.rev());
            let (tx, wake) = (self.done.0.clone(), self.wake.clone());
            let _ = crate::jobs::background("diff", move || {
                let _ = tx.send(Done::Hunks { doc: id, rev, hunks: diff::hunks(&old, &new) });
                wake();
            });
        }
    }

    fn start_lists(&mut self, now: Instant) {
        let due: Vec<DocId> = self.shown_docs().collect();
        for id in due {
            let Some(doc) = self.docs.get_mut(&id).filter(|d| d.needs_list() && now >= d.edited_at + LIST_IDLE) else { continue };
            doc.listing = true;
            let (text, rev, lang) = (doc.buffer.clone(), doc.buffer.rev(), doc.lang());
            let (tx, wake) = (self.done.0.clone(), self.wake.clone());
            let _ = crate::jobs::background("symbols", move || {
                let symbols = Arc::new(notebrace_syntax::symbols(lang, &BufferLines(&text)));
                let _ = tx.send(Done::Symbols { doc: id, rev, lang, symbols });
                wake();
            });
        }
    }

    // ---- Find in Files ----

    /// Starts Find in Files with what the panel holds. With `replace` every match is replaced
    /// after asking.
    pub fn search_files(&mut self, replace: Option<String>) -> Result<(), String> {
        if self.find.pattern.is_empty() {
            return Err("nothing to find yet".into());
        }
        self.find.remember();
        let mut roots = self.project.roots();
        let mut filter = self.find.filter.clone();
        take_word(&mut filter, "@project");
        if filter.trim().is_empty() {
            // Everything that is open: the folders, and files from elsewhere.
            let outside = self.docs.values().filter_map(|d| d.path.clone()).filter(|p| !roots.iter().any(|r| p.starts_with(r)));
            let outside: Vec<PathBuf> = outside.filter(|_| !roots.is_empty()).collect();
            roots.extend(outside);
        }
        // The open files alone, when there is no folder to look in or they were asked for.
        let only_open = take_word(&mut filter, "@tabs") || (roots.is_empty() && filter.trim().is_empty());
        if take_word(&mut filter, "@this") {
            let path = self.current().ok().and_then(|(_, d)| d.path.clone()).ok_or("the current text has no file")?;
            roots = vec![path];
        } else if only_open {
            roots = self.docs.values().filter_map(|d| d.path.clone()).collect();
        }
        if roots.is_empty() && filter.trim().is_empty() {
            return Err("open a folder, or say where to look".into());
        }
        let settings = self.prefs.settings.clone();
        let request = in_files::Request {
            pattern: self.find.pattern.clone(),
            options: self.find.options.clone(),
            roots,
            open_texts: self.open_texts(),
            filter,
            scan: scan_options(&self.project, &self.prefs.settings),
            // Larger ones open as bytes.
            max_file_size: notebrace_files::MAX_FILE_SIZE,
            max_matches: 200_000,
            older: self.older_encoding().map(|encoding| {
                in_files::Older(Arc::new(move |bytes| {
                    let read = notebrace_files::decode(bytes.to_vec(), Some(&encoding));
                    (!read.lossy).then_some(read.text)
                }))
            }),
            marks: Some(in_files::Marks(Arc::new(move |path, text| {
                let first_line = text.lines().next().unwrap_or_default();
                let lang = crate::prefs::language_of(&settings, Some(path), first_line);
                secrets::secrets_of(path, lang, text, &Known::default())
            }))),
        };
        let job = in_files::start(request.clone(), self.wake.clone())?;
        let (doc, view) = self.results_tab();
        let (base, base_line) = self.docs.get(&doc).map_or((0, 0), |d| (d.buffer.len(), d.buffer.line_count() - 1));
        self.bg.search =
            Some(Search { job, request, files: Vec::new(), summary: None, doc, base, base_line, shown: Instant::now(), stale: true, replace });
        self.bg.source = Source::Find(doc);
        self.bg.result = None;
        self.show_results();
        self.go_to_line(view, base_line, 0);
        Ok(())
    }

    /// The text results go to, with its tab in front.
    fn results_tab(&mut self) -> (DocId, ViewId) {
        let open = self.docs.values().find(|d| d.kind == DocKind::FindResults).map(|d| d.id);
        let doc = open.unwrap_or_else(|| {
            let lang = notebrace_syntax::registry().by_key("found-in-files").unwrap_or(notebrace_syntax::LangId::PLAIN);
            let doc = self.new_doc(DocKind::FindResults, "", lang);
            self.change_doc(doc, |d| d.name = Some("Found in Files".into()));
            doc
        });
        let view = self.tab_of(doc).unwrap_or_else(|| self.add_view(doc, self.focused));
        self.activate(view);
        (doc, view)
    }

    /// Lays the results out again in their tab.
    fn show_results(&mut self) {
        let Some(search) = &mut self.bg.search else { return };
        search.files.sort_by(|a, b| a.path.cmp(&b.path));
        let context = if self.find.context { 2 } else { 0 };
        let formatted = in_files::format(&search.request, &search.files, search.summary.as_ref(), context);
        (search.stale, search.shown) = (false, Instant::now());
        let (id, base, base_line) = (search.doc, search.base, search.base_line);
        let Some(doc) = self.docs.get(&id) else {
            // The tab was closed: nobody is waiting.
            self.bg.search = None;
            return;
        };
        let end = doc.buffer.len();
        let base = base.min(end);
        let separator = if base > 0 { "\n" } else { "" };
        let old = doc.buffer.slice(base..end);
        let edit = crate::open::difference(&old, &format!("{separator}{}", formatted.text));
        let edit = edit.map(|e| Edit::replace(e.range.start + base..e.range.end + base, e.text));
        self.write_over(id, edit.as_slice());
        self.change_doc(id, |doc| {
            let offset = base + separator.len();
            doc.jumps.truncate(base_line);
            doc.jumps.resize(base_line + separator.len(), None);
            doc.jumps.extend(formatted.jumps);
            doc.match_spans.retain(|s| s.end <= base);
            doc.match_spans.extend(formatted.match_spans.into_iter().map(|s| s.start + offset..s.end + offset));
            let hidden = Arc::make_mut(&mut doc.hidden);
            hidden.retain(|s| s.end <= base);
            hidden.extend(formatted.marks.into_iter().map(|s| s.start + offset..s.end + offset));
        });
    }

    fn take_search(&mut self, now: Instant) -> bool {
        let Some(search) = &mut self.bg.search else { return false };
        if search.summary.is_some() && !search.stale {
            return false;
        }
        for event in search.job.poll() {
            search.stale = true;
            match event {
                in_files::Event::File(hits) => search.files.push(hits),
                in_files::Event::Done(summary) => search.summary = Some(summary),
            }
        }
        if !search.stale || (search.summary.is_none() && now < search.shown + RESULTS_EVERY) {
            return false;
        }
        let done = search.summary.clone();
        let replacing = search.replace.is_some();
        self.show_results();
        let Some(s) = done else { return true };
        if replacing && s.matches > 0 && !s.cancelled {
            self.ask(Request::ConfirmReplace { matches: s.matches, files: s.files_matched, more: s.truncated });
        }
        self.say(format!("{} in {}", count(s.matches, "match", "matches"), count(s.files_matched, "file", "files")));
        true
    }

    /// Replaces what the last Find in Files with a replacement found. Open texts change and stay
    /// unsaved; other files are written.
    pub fn replace_in_files(&mut self) -> Result<(usize, usize), String> {
        let search = self.bg.search.as_mut().ok_or("search first")?;
        // Once: what was found is not there any more.
        let replacement = search.replace.take().ok_or("search with a replacement first")?;
        let (request, paths) = (search.request.clone(), search.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
        let (mut total, mut files, mut failed) = (0, 0, Vec::new());
        let older = self.older_encoding();
        for path in paths {
            let open = self.doc_with_path(&path);
            let result = match open {
                Some(doc) => self.replace_in_open(doc, &request, &replacement),
                None => replace_on_disk(&path, older.as_ref(), &request, &replacement),
            };
            match result {
                Ok(0) => {}
                Ok(n) => {
                    total += n;
                    files += 1;
                    if open.is_none() {
                        self.servers.file_changed(&path, notebrace_servers::Change::Changed);
                    }
                }
                Err(e) => failed.push(format!("{}: {e}", path.display())),
            }
        }
        self.bg.git_changed();
        match failed.first() {
            Some(first) => Err(format!("replaced {total} in {files} files, but {} could not be written. {first}", failed.len())),
            None => Ok((total, files)),
        }
    }

    fn replace_in_open(&mut self, doc: DocId, request: &in_files::Request, replacement: &str) -> Result<usize, String> {
        let finder = Finder::new(&request.pattern, &request.options)?;
        let buffer = &self.docs.get(&doc).ok_or("closed")?.buffer;
        let edits = Seeker::new(buffer, &finder).replacements(0..buffer.len(), replacement)?;
        let n = edits.len();
        let view = self.views.values().find(|v| v.doc == doc).map(|v| v.id).ok_or("closed")?;
        self.edit(view, edits, crate::session::After::Follow, notebrace_text::EditKind::Other);
        Ok(n)
    }

    // ---- Builds ----

    /// Takes the errors out of the texts. Next Result still goes to them.
    pub(crate) fn hide_problems(&mut self) {
        for d in self.docs.values_mut() {
            d.problems.clear();
        }
    }

    /// Runs a build, writing to the output panel.
    pub fn start_build(&mut self, system: &Recipe, task: Option<usize>) -> Result<(), String> {
        let vars = self.build_variables();
        self.bg.build = None;
        self.hide_problems();
        self.secrets.look_again();
        self.bg.problems.clear();
        (self.bg.source, self.bg.result) = (Source::Build, None);
        let job = build::start(system, task, &vars, self.wake.clone())?;
        self.clear_output();
        self.print(&format!("> {}\n", job.command_line()));
        let from = self.output_text().len();
        self.bg.build = Some(Build { job, system: system.clone(), started: Instant::now(), from });
        if self.prefs.settings.build_opens_panel {
            self.panel = Some(Panel::Output);
        }
        Ok(())
    }

    pub fn build_variables(&self) -> BTreeMap<String, String> {
        let file = self.current().ok().and_then(|(_, d)| d.path.clone());
        let folders = self.project.roots();
        let folder = folders.iter().find(|p| file.as_ref().is_some_and(|f| f.starts_with(p))).or(folders.first());
        build::variables(file.as_deref(), folder.map(PathBuf::as_path), self.project.file.as_deref())
    }

    fn take_build(&mut self) -> bool {
        let Some(mut run) = self.bg.build.take() else { return false };
        let events = run.job.poll();
        let news = !events.is_empty();
        let (mut text, mut ended) = (String::new(), None);
        for event in events {
            match event {
                build::Event::Output(s) => text.push_str(&s),
                build::Event::Finished { code, seconds, killed } => {
                    ended = Some(match code {
                        _ if killed => format!("Stopped after {seconds:.1} s"),
                        Some(0) => format!("Done in {seconds:.1} s"),
                        Some(code) => format!("Failed with code {code} after {seconds:.1} s"),
                        None => format!("Ended by a signal after {seconds:.1} s"),
                    });
                }
                build::Event::Failed(why) => ended = Some(format!("Could not run: {why}")),
            }
        }
        self.print(&text);
        match ended {
            Some(how) => self.build_ended(&run, how),
            None => self.bg.build = Some(run),
        }
        news
    }

    fn build_ended(&mut self, run: &Build, how: String) {
        let line = if self.output_text().ends_with('\n') || self.output_text().is_empty() { "" } else { "\n" };
        self.print(&format!("{line}{how}\n"));
        let text = self.output_text();
        let printed = text.get(run.from..).unwrap_or_default();
        self.bg.problems = build::problems(&run.system, printed, run.job.start_in());
        // Above what the build printed stands its command.
        let above = text.lines().count() - printed.lines().count();
        self.bg.problems.iter_mut().for_each(|p| p.output_line += above);
        self.spread_problems();
        let n = self.bg.problems.len();
        self.say(if n > 0 { format!("{how}, {}", count(n, "problem", "problems")) } else { how });
        self.bg.git_changed();
    }

    /// Gives each open text the problems that are about it.
    pub(crate) fn spread_problems(&mut self) {
        for doc in self.docs.values_mut() {
            let path = doc.path.clone();
            doc.problems = self.bg.problems.iter().filter(|p| Some(&p.path) == path.as_ref()).cloned().collect();
        }
    }

    // ---- The output panel ----

    pub fn output_view(&mut self) -> ViewId {
        if let Some(view) = self.output.filter(|v| self.views.contains_key(v)) {
            return view;
        }
        let doc = self.new_doc(DocKind::Output, "", notebrace_syntax::LangId::PLAIN);
        self.change_doc(doc, |d| (d.read_only, d.name) = (true, Some("Output".into())));
        let id = ViewId(self.new_id());
        self.views.insert(id, crate::View::new(id, doc));
        self.output = Some(id);
        id
    }

    pub fn output_text(&self) -> String {
        self.output.and_then(|v| self.doc_of(v)).map(|d| d.buffer.slice(0..d.buffer.len())).unwrap_or_default()
    }

    fn clear_output(&mut self) {
        let view = self.output_view();
        if let Some((doc, len)) = self.doc_of(view).map(|d| (d.id, d.buffer.len()))
            && len > 0
        {
            self.write_over(doc, &[notebrace_text::Edit::delete(0..len)]);
        }
    }

    /// Adds to the output panel and keeps its end in view.
    pub fn print(&mut self, text: &str) {
        let view = self.output_view();
        let Some((doc, len)) = self.doc_of(view).map(|d| (d.id, d.buffer.len())) else { return };
        if text.is_empty() || len > OUTPUT_LIMIT {
            return;
        }
        let at_end = self.view(view).is_none_or(|v| v.sels.newest().head == len);
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        if len + text.len() > OUTPUT_LIMIT {
            text = "\n[The rest of the output is not shown]\n".into();
        }
        let end = len + text.len();
        self.write_over(doc, &[notebrace_text::Edit::insert(len, text)]);
        if at_end {
            self.set_sels(view, notebrace_text::Selections::caret(end), Some(crate::view::Reveal::Nearest));
        }
    }
}

fn needs_diff(d: &crate::Document) -> bool {
    d.kind == DocKind::File
        && !d.binary
        && d.settings.change_marks
        && !d.diffing
        && d.path.is_some()
        && !d.missing
        && d.hunks_rev != Some(d.buffer.rev())
        && d.buffer.len() < DIFF_LIMIT
}

fn replace_on_disk(path: &Path, older: Option<&Encoding>, request: &in_files::Request, replacement: &str) -> Result<usize, String> {
    let loaded = crate::open::read_text(path, None, older).map_err(|e| e.to_string())?;
    if loaded.binary || loaded.lossy {
        return Err("not a text file".into());
    }
    let (new, n) = in_files::replace_in_text(&loaded.text, request, replacement)?;
    if n > 0 {
        let options = notebrace_files::SaveOptions { encoding: loaded.encoding, line_ending: loaded.line_ending, expect: Some(loaded.stamp) };
        notebrace_files::save(path, &new, &options).map_err(|e| e.to_string())?;
    }
    Ok(n)
}

/// "1 match", "3 matches".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Search {
    pub fn cancel(&self) {
        self.job.cancel();
    }
}
