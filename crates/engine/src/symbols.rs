//! Definitions across the project, gathered on a thread.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockWriteGuard};
use std::time::SystemTime;

use web_time::{Duration, Instant};

use notebrace_search::Wake;
use notebrace_search::index::FileEntry;
use notebrace_servers::Change;
use notebrace_syntax::{LangId, Lines, Symbol, SymbolKind, registry};

/// Somewhere to go, as lists show it.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub path: PathBuf,
    /// From zero.
    pub line: usize,
    /// Bytes into the line.
    pub column: usize,
    pub label: String,
    pub detail: String,
}

/// Files larger than this are not read for symbols.
const MAX_FILE: u64 = 1_500_000;

pub struct TextLines<'a>(Vec<&'a str>);

impl<'a> TextLines<'a> {
    pub fn new(text: &'a str) -> Self {
        Self(text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect())
    }
}

impl Lines for TextLines<'_> {
    fn line_count(&self) -> usize {
        self.0.len()
    }
    fn line(&self, i: usize) -> Cow<'_, str> {
        Cow::Borrowed(self.0.get(i).copied().unwrap_or_default())
    }
}

/// How a file looked when it was read: length and time.
type Look = Option<(u64, SystemTime)>;

struct Known {
    look: Look,
    /// The file is open, and these are the symbols of the text as it is there.
    live: bool,
    /// It was open until a moment ago, and what was there may never have been saved.
    unsure: bool,
    symbols: Arc<Vec<Symbol>>,
}

type Table = Arc<RwLock<HashMap<PathBuf, Known>>>;
/// Files that turned out to be others on the disk than when they were read.
type News = Arc<Mutex<BTreeMap<PathBuf, Change>>>;

/// The symbols of every indexed file. Dropping it stops the thread.
#[derive(Default)]
pub struct ProjectSymbols {
    table: Table,
    news: News,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    /// Goes up when the table changes.
    version: Arc<AtomicUsize>,
    total: usize,
    /// Only looking whether files changed, which nobody has to be told.
    quiet: bool,
}

impl Drop for ProjectSymbols {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn look(path: &Path) -> Look {
    #[cfg(target_family = "wasm")]
    return notebrace_files::memory::shared().meta(path).ok().filter(|m| !m.folder).map(|m| (m.len, m.time()));
    #[cfg(not(target_family = "wasm"))]
    std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

fn read_symbols(path: &Path) -> Option<Vec<Symbol>> {
    let lang = registry().detect(Some(path), "");
    #[cfg(target_family = "wasm")]
    let bytes = {
        let (bytes, meta) = notebrace_files::memory::shared().read(path).ok()?;
        (lang != LangId::PLAIN && meta.len <= MAX_FILE).then(|| bytes.to_vec())?
    };
    #[cfg(not(target_family = "wasm"))]
    let bytes = {
        if lang == LangId::PLAIN || std::fs::metadata(path).ok()?.len() > MAX_FILE {
            return None;
        }
        std::fs::read(path).ok()?
    };
    let text = String::from_utf8(bytes).ok()?;
    Some(notebrace_syntax::symbols(lang, &TextLines::new(&text)))
}

fn note(news: &News, path: &Path, change: Change) {
    news.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_path_buf(), change);
}

/// Reads the file again when it is not as the table knows it. True when the table changed. What
/// happened to the file is put into `news`, when somebody wants to know.
fn refresh(table: &Table, path: &Path, news: Option<&News>) -> bool {
    let now = look(path);
    let same = |k: &Known| k.live || (k.look == now && now.is_some() && !k.unsure);
    if table.read().is_ok_and(|t| t.get(path).is_some_and(same)) {
        return false;
    }
    // Kept without symbols too, so that it is not read over and over.
    let symbols = Arc::new(read_symbols(path).unwrap_or_default());
    let known = now.map(|_| Known { look: now, live: false, unsure: false, symbols });
    let Some(change) = put(&mut write(table), path, known) else { return false };
    if let (Some(news), Some(change)) = (news, change) {
        note(news, path, change);
    }
    true
}

/// Keeps what was read of a file, or forgets the file. Not when it was opened meanwhile: the text there
/// is newer, and the answer is nothing. Otherwise it is what happened to the file, if anything did.
fn put(table: &mut HashMap<PathBuf, Known>, path: &Path, read: Option<Known>) -> Option<Option<Change>> {
    if table.get(path).is_some_and(|k| k.live) {
        return None;
    }
    let Some(known) = read else { return Some(table.remove(path).map(|_| Change::Deleted)) };
    let look = known.look;
    Some(match table.insert(path.to_path_buf(), known) {
        Some(old) => (old.look != look).then_some(Change::Changed),
        None => Some(Change::Created),
    })
}

/// The table, to be changed. A thread that stopped with a panic left whole entries in it.
fn write(table: &Table) -> RwLockWriteGuard<'_, HashMap<PathBuf, Known>> {
    table.write().unwrap_or_else(PoisonError::into_inner)
}

impl ProjectSymbols {
    /// The files of the project were listed: reads those that are new or changed.
    pub fn follow(&mut self, files: Arc<Vec<FileEntry>>, wake: Wake) {
        let (read, all) = self.progress();
        let now: HashSet<&Path> = files.iter().map(|f| f.path.as_path()).collect();
        let mut gone = Vec::new();
        let first = {
            let mut table = write(&self.table);
            table.retain(|path, known| {
                let stays = known.live || now.contains(path.as_path());
                if !stays {
                    gone.push(path.clone());
                }
                stays
            });
            table.values().all(|known| known.live)
        };
        *self = self.read(files.clone(), gone, read >= all && !first, wake);
    }

    /// `gone` are files that were in the list before.
    fn read(&self, files: Arc<Vec<FileEntry>>, mut gone: Vec<PathBuf>, quiet: bool, wake: Wake) -> Self {
        let total = files.len();
        let (table, news, version) = (self.table.clone(), self.news.clone(), self.version.clone());
        let this = Self { table, news, version, total, quiet, stop: Arc::default(), done: Arc::default() };
        let next = Arc::new(AtomicUsize::new(0));
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
        for _ in 0..threads {
            let (files, table, stop, done) = (files.clone(), this.table.clone(), this.stop.clone(), this.done.clone());
            let (next, version, wake) = (next.clone(), this.version.clone(), wake.clone());
            // What is read for the first time is no news.
            let news = quiet.then(|| this.news.clone());
            let gone = std::mem::take(&mut gone);
            let _ = crate::jobs::background("symbols", move || {
                if let Some(news) = &news {
                    // Some may still be there, and only be left out of the list.
                    gone.iter().filter(|path| look(path).is_none()).for_each(|path| note(news, path, Change::Deleted));
                }
                while !stop.load(Ordering::Relaxed) {
                    let Some(entry) = files.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    if refresh(&table, &entry.path, news.as_ref()) {
                        version.fetch_add(1, Ordering::Relaxed);
                    }
                    if done.fetch_add(1, Ordering::Relaxed) + 1 == files.len() {
                        wake();
                    }
                }
            });
        }
        this
    }

    /// Looks for files that changed since they were read, for as long as someone waits for it.
    pub fn look_again(&self, files: &[FileEntry]) {
        let until = Instant::now() + Duration::from_millis(400);
        let changed = files.iter().take_while(|_| Instant::now() < until).filter(|f| refresh(&self.table, &f.path, Some(&self.news))).count();
        self.version.fetch_add(changed, Ordering::Relaxed);
    }

    /// `(files read, files there are)`.
    pub fn progress(&self) -> (usize, usize) {
        let done = if self.quiet { self.total } else { self.done.load(Ordering::Relaxed).min(self.total) };
        (done, self.total)
    }

    /// The files that were found changed on the disk since the last call.
    pub(crate) fn take_news(&self) -> BTreeMap<PathBuf, Change> {
        std::mem::take(&mut *self.news.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn version(&self) -> usize {
        self.version.load(Ordering::Relaxed)
    }

    /// The symbols of an open text.
    pub fn set(&self, path: &Path, symbols: Arc<Vec<Symbol>>) {
        let mut t = write(&self.table);
        if t.get(path).is_some_and(|k| k.live && k.symbols == symbols) {
            return;
        }
        t.insert(path.to_path_buf(), Known { look: None, live: true, unsure: false, symbols });
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    /// The text was closed: what is on the disk counts again. What happened to it until now was noticed
    /// while it was open.
    pub fn closed(&self, path: &Path) {
        if let Some(known) = write(&self.table).get_mut(path) {
            (known.live, known.unsure, known.look) = (false, true, look(path));
        }
    }

    /// Calls `f` with every definition.
    pub fn each(&self, mut f: impl FnMut(&Path, &Symbol)) {
        for (path, known) in self.table.read().unwrap_or_else(PoisonError::into_inner).iter() {
            known.symbols.iter().for_each(|s| f(path, s));
        }
    }

    /// Where `name` is defined: code before headings and keys.
    pub fn definitions(&self, name: &str) -> Vec<(PathBuf, Symbol)> {
        let find = || {
            let mut out = Vec::new();
            self.each(|path, s| {
                if defines(s, name) {
                    out.push((path.to_path_buf(), s.clone()));
                }
            });
            out
        };
        let mut out = find();
        // Another program may have moved them.
        if out.iter().filter(|(path, _)| refresh(&self.table, path, Some(&self.news))).count() > 0 {
            self.version.fetch_add(1, Ordering::Relaxed);
            out = find();
        }
        out.sort_by(|a, b| (rank(a.1.kind), &a.0, a.1.line).cmp(&(rank(b.1.kind), &b.0, b.1.line)));
        out
    }
}

fn defines(s: &Symbol, name: &str) -> bool {
    s.name == name || (s.kind == SymbolKind::Selector && s.name.trim_start_matches(['.', '#']) == name)
}

fn rank(kind: SymbolKind) -> u8 {
    match kind {
        SymbolKind::Heading | SymbolKind::Key | SymbolKind::Tag | SymbolKind::Other => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_counts_more_than_the_file_until_it_is_closed() {
        let path = Path::new("a.rs");
        let names = |text: &str| Arc::new(notebrace_syntax::symbols(registry().by_key("rust").unwrap(), &TextLines::new(text)));
        let read = |text: &str| Some(Known { look: None, live: false, unsure: false, symbols: names(text) });
        let known = ProjectSymbols::default();
        let there = || {
            let mut all = Vec::new();
            known.each(|_, s| all.push(s.name.clone()));
            all
        };
        assert_eq!(put(&mut write(&known.table), path, read("fn disk() {}")), Some(Some(Change::Created)));
        known.set(path, names("fn typed() {}"));
        // A thread that began to read the file before it was opened ends now.
        assert_eq!(put(&mut write(&known.table), path, read("fn disk() {}")), None);
        assert_eq!(put(&mut write(&known.table), path, None), None);
        assert_eq!(there(), ["typed"]);
        known.closed(path);
        assert_eq!(put(&mut write(&known.table), path, read("fn disk() {}")), Some(None), "nothing happened to the file");
        assert_eq!(there(), ["disk"]);
        assert_eq!(put(&mut write(&known.table), path, None), Some(Some(Change::Deleted)));
        assert!(there().is_empty());
    }
}
