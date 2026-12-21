//! The list of a project's files, gathered on a background thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Builder;
use web_time::{Duration, Instant};

use ignore::{WalkBuilder, WalkState};

use crate::Wake;
use crate::glob::Globs;

/// A file of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    /// Index of the project folder it was found in.
    pub root: usize,
    /// The path inside that folder, with `/`.
    pub rel: String,
}

/// What to leave out. Patterns are the ones of [`Globs`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanOptions {
    pub file_exclude: Vec<String>,
    /// Folders to leave out with everything in them.
    pub folder_exclude: Vec<String>,
    /// Leave out what `.gitignore` files, the repository and the user's git settings ignore. The
    /// folder does not have to be a repository.
    pub use_gitignore: bool,
    /// Stop after this many files; 0 means no limit.
    pub max_files: usize,
}

/// The exclude patterns of [`ScanOptions`], ready to be asked. The side bar can use it to hide the same
/// files the index leaves out.
#[derive(Clone, Debug, Default)]
pub struct Exclude {
    files: Globs,
    folders: Globs,
}

impl Exclude {
    pub fn new(options: &ScanOptions) -> Exclude {
        Exclude { files: Globs::new(&options.file_exclude), folders: Globs::new(&options.folder_exclude) }
    }

    /// Is this file left out? Looks at its own name only, not at the folders it is in.
    pub fn file(&self, rel: &str) -> bool {
        self.files.matches(rel)
    }

    /// Is this folder left out, with everything in it? `.git` always is.
    pub fn folder(&self, rel: &str) -> bool {
        rel == ".git" || rel.ends_with("/.git") || self.folders.matches(rel)
    }

    /// Is this file left out for its own name or for a folder it is in?
    pub fn file_or_its_folders(&self, rel: &str) -> bool {
        self.file(rel) || rel.match_indices('/').any(|(at, _)| rel.get(..at).is_some_and(|folder| self.folder(folder)))
    }
}

/// How often a list that is still growing is shown.
const SHOW_EVERY: Duration = Duration::from_millis(100);
const MAX_THREADS: usize = 6;

#[derive(Default)]
struct Shared {
    files: Mutex<Arc<Vec<FileEntry>>>,
    done: AtomicBool,
    truncated: AtomicBool,
    stop: AtomicBool,
}

/// The files of some folders. Dropping it stops the scan.
pub struct FileIndex {
    shared: Arc<Shared>,
}

impl FileIndex {
    /// Start reading the folders; returns at once. `wake` is called when [`FileIndex::files`] has more
    /// to show and when the scan is done.
    pub fn scan(roots: Vec<PathBuf>, options: ScanOptions, wake: Wake) -> FileIndex {
        FileIndex::scan_on(Builder::new(), roots, options, wake)
    }

    /// [`FileIndex::scan`] on a thread of this kind.
    fn scan_on(thread: Builder, roots: Vec<PathBuf>, options: ScanOptions, wake: Wake) -> FileIndex {
        let shared = Arc::new(Shared::default());
        // A web page has no threads, and its files are in memory: listing them takes no time.
        #[cfg(target_family = "wasm")]
        {
            drop(thread);
            run(&roots, &options, SHOW_EVERY, &shared, &wake);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let worker = shared.clone();
            let spawned = thread.name("file-index".into()).spawn(move || run(&roots, &options, SHOW_EVERY, &worker, &wake));
            if let Err(error) = spawned {
                log::error!("The file index cannot start: {error}");
                shared.done.store(true, Ordering::Release);
            }
        }
        FileIndex { shared }
    }

    /// What is known so far. Sorted by `rel` once the scan is done.
    pub fn files(&self) -> Arc<Vec<FileEntry>> {
        lock(&self.shared.files).clone()
    }

    pub fn is_done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }

    /// There are more files than [`ScanOptions::max_files`].
    pub fn truncated(&self) -> bool {
        self.shared.truncated.load(Ordering::Acquire)
    }
}

impl Drop for FileIndex {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

/// What a panicking thread left behind is still a list of files.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The list while it grows.
struct Growing {
    files: Vec<FileEntry>,
    shown: usize,
    shown_at: Instant,
}

fn run(roots: &[PathBuf], options: &ScanOptions, show_every: Duration, shared: &Shared, wake: &Wake) {
    let growing = Mutex::new(Growing { files: Vec::new(), shown: 0, shown_at: Instant::now() });
    let count = AtomicUsize::new(0);
    walk(roots, options, &shared.stop, &|_| (), &|batch| {
        let room = match options.max_files {
            0 => batch.len(),
            max => max.saturating_sub(count.fetch_add(batch.len(), Ordering::Relaxed)).min(batch.len()),
        };
        let full = room < batch.len();
        if full {
            shared.truncated.store(true, Ordering::Release);
        }
        let mut growing = lock(&growing);
        growing.files.extend(batch.into_iter().take(room).map(|found| found.file));
        // Copying the list gets dearer as it grows, so it has to have grown by half.
        if growing.shown_at.elapsed() >= show_every && growing.files.len() > growing.shown + growing.shown / 2 {
            *lock(&shared.files) = Arc::new(growing.files.clone());
            growing.shown = growing.files.len();
            growing.shown_at = Instant::now();
            drop(growing);
            wake();
        }
        !full
    });
    if shared.stop.load(Ordering::Acquire) {
        shared.done.store(true, Ordering::Release);
        return; // nobody is waiting for it
    }
    let mut files = std::mem::take(&mut lock(&growing).files);
    files.sort_unstable_by(|a, b| a.rel.cmp(&b.rel).then(a.root.cmp(&b.root)));
    *lock(&shared.files) = Arc::new(files);
    shared.done.store(true, Ordering::Release);
    wake();
}

/// Files handed over together.
pub(crate) const BATCH: usize = 128;

/// What [`walk`] comes across.
pub(crate) struct Found {
    pub file: FileEntry,
    /// It is a link to a file somewhere else, maybe to one that is found as well.
    pub link: bool,
}

/// What [`walk`] goes past.
pub(crate) enum Passed {
    /// The options leave this file out. The folders they leave out are not looked into.
    Excluded(FileEntry),
    /// A file or folder that the system does not open.
    Unreadable,
}

/// Hand every file below the roots to `sink`, from several threads, until it returns false or `stop`
/// is set, and tell `passed` about the others. A root can also be a file. Links to files are followed,
/// links to folders are not.
pub(crate) fn walk(
    roots: &[PathBuf],
    options: &ScanOptions,
    stop: &AtomicBool,
    passed: &(dyn Fn(Passed) + Sync),
    sink: &(dyn Fn(Vec<Found>) -> bool + Sync),
) {
    #[cfg(target_family = "wasm")]
    crate::in_memory::walk(roots, options, stop, passed, sink);
    #[cfg(not(target_family = "wasm"))]
    walk_disk(roots, options, stop, passed, sink);
}

#[cfg(not(target_family = "wasm"))]
fn walk_disk(
    roots: &[PathBuf],
    options: &ScanOptions,
    stop: &AtomicBool,
    passed: &(dyn Fn(Passed) + Sync),
    sink: &(dyn Fn(Vec<Found>) -> bool + Sync),
) {
    let exclude = Exclude::new(options);
    let full = AtomicBool::new(false);
    let ended = || stop.load(Ordering::Relaxed) || full.load(Ordering::Relaxed);
    let threads = std::thread::available_parallelism().map_or(2, usize::from).min(MAX_THREADS);
    for (number, root) in roots.iter().enumerate() {
        if ended() {
            return;
        }
        let mut builder = WalkBuilder::new(root);
        builder.standard_filters(false).threads(threads);
        if options.use_gitignore {
            builder.git_ignore(true).git_global(true).git_exclude(true).parents(true).require_git(false);
        }
        let (exclude, ended, full) = (&exclude, &ended, &full);
        builder.build_parallel().run(|| {
            let mut batch = Batch { files: Vec::new(), sink, full };
            Box::new(move |entry| {
                if ended() {
                    return WalkState::Quit;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        log::debug!("Not indexed: {error}");
                        passed(Passed::Unreadable);
                        return WalkState::Continue;
                    }
                };
                let path = entry.path();
                let rel = relative(root, path);
                let Some(kind) = entry.file_type() else { return WalkState::Continue };
                if kind.is_dir() {
                    return if entry.depth() > 0 && exclude.folder(&rel) { WalkState::Skip } else { WalkState::Continue };
                }
                // `.git` is a file in worktrees and submodules.
                let is_file = kind.is_file() || kind.is_symlink() && std::fs::metadata(path).is_ok_and(|target| target.is_file());
                if !is_file || entry.depth() > 0 && (rel == ".git" || rel.ends_with("/.git")) {
                    return WalkState::Continue;
                }
                // A root that is a file was asked for by name.
                let excluded = entry.depth() > 0 && exclude.file(&rel);
                let file = FileEntry { rel, root: number, path: entry.into_path() };
                if excluded {
                    passed(Passed::Excluded(file));
                } else {
                    batch.push(Found { link: kind.is_symlink(), file });
                }
                WalkState::Continue
            })
        });
    }
}

/// The path inside the root, with `/`. The name of the file when the root is the file itself.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    let inside = path.strip_prefix(root).unwrap_or(path);
    let inside = if inside.as_os_str().is_empty() { Path::new(path.file_name().unwrap_or_default()) } else { inside };
    let text = inside.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' { text.into_owned() } else { text.replace(std::path::MAIN_SEPARATOR, "/") }
}

/// The files one thread has found and not handed over yet.
struct Batch<'a> {
    files: Vec<Found>,
    sink: &'a (dyn Fn(Vec<Found>) -> bool + Sync),
    full: &'a AtomicBool,
}

impl Batch<'_> {
    fn push(&mut self, file: Found) {
        self.files.push(file);
        if self.files.len() >= BATCH {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let files = std::mem::take(&mut self.files);
        if !files.is_empty() && !(self.sink)(files) {
            self.full.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        dir
    }

    fn finished(roots: &[&Path], options: ScanOptions) -> FileIndex {
        let woken = Arc::new(AtomicUsize::new(0));
        let wake = woken.clone();
        let roots = roots.iter().map(|r| r.to_path_buf()).collect();
        let index = FileIndex::scan(roots, options, Arc::new(move || _ = wake.fetch_add(1, Ordering::SeqCst)));
        let start = Instant::now();
        while woken.load(Ordering::SeqCst) == 0 || !index.is_done() {
            assert!(start.elapsed() < Duration::from_secs(20), "the scan does not end");
            std::thread::sleep(Duration::from_millis(1));
        }
        index
    }

    fn names(index: &FileIndex) -> Vec<String> {
        index.files().iter().map(|f| f.rel.clone()).collect()
    }

    #[test]
    fn all_files_are_listed_sorted_and_git_is_not() {
        let dir = project(&["b.rs", "a/z.rs", ".gitignore", ".env", ".git/config", "a/.git/HEAD", "a b/é.txt", "sub/.git"]);
        let index = finished(&[dir.path()], ScanOptions::default());
        assert_eq!(names(&index), [".env", ".gitignore", "a b/é.txt", "a/z.rs", "b.rs"]);
        let files = index.files();
        assert_eq!(files[3], FileEntry { path: dir.path().join("a/z.rs"), root: 0, rel: "a/z.rs".into() });
        assert!(!index.truncated());
    }

    #[test]
    fn excluded_files_and_folders_are_left_out() {
        let dir =
            project(&["a.pyc", "a.py", "x/b.pyc", "node_modules/m.js", "x/node_modules/m.js", "build/a", "x/build/a", "x/build/out/b", "out/c"]);
        let options = ScanOptions {
            file_exclude: vec!["*.pyc".into()],
            folder_exclude: vec!["node_modules".into(), "//build".into(), "build/out".into()],
            ..ScanOptions::default()
        };
        assert_eq!(names(&finished(&[dir.path()], options)), ["a.py", "out/c", "x/build/a"]);
    }

    #[test]
    fn ignore_files_count_only_when_asked() {
        let dir = project(&["a.rs", "a.log", "target/x", "sub/b.tmp", "sub/b.rs"]);
        fs::write(dir.path().join(".gitignore"), "*.log\n/target\n").unwrap();
        fs::write(dir.path().join("sub/.gitignore"), "*.tmp\n").unwrap();
        let all = finished(&[dir.path()], ScanOptions::default());
        assert_eq!(all.files().len(), 7);
        let some = finished(&[dir.path()], ScanOptions { use_gitignore: true, ..ScanOptions::default() });
        assert_eq!(names(&some), [".gitignore", "a.rs", "sub/.gitignore", "sub/b.rs"]);
    }

    #[test]
    fn ignore_files_can_make_exceptions_at_every_level() {
        let dir = project(&["a.log", "keep.log", "sub/keep.log", "sub/b.log", "sub/out/c", "out/keep.log", "x/out.txt", "é.tmp"]);
        fs::write(dir.path().join(".gitignore"), "*.log\n!keep.log\nout/\né.*\n").unwrap();
        fs::write(dir.path().join("sub/.gitignore"), "keep.log\n!b.log\n").unwrap();
        let index = finished(&[dir.path()], ScanOptions { use_gitignore: true, ..ScanOptions::default() });
        assert_eq!(names(&index), [".gitignore", "keep.log", "sub/.gitignore", "sub/b.log", "x/out.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_read_does_not_hide_the_others() {
        use std::os::unix::fs::PermissionsExt;
        let dir = project(&["a", "locked/b", "z/c"]);
        let lock = |mode| fs::set_permissions(dir.path().join("locked"), fs::Permissions::from_mode(mode)).unwrap();
        lock(0o000);
        let found = names(&finished(&[dir.path()], ScanOptions::default()));
        let nothing = names(&finished(&[&dir.path().join("locked")], ScanOptions::default()));
        lock(0o755);
        // The administrator can read everything.
        if found.len() < 3 {
            assert_eq!((found, nothing), (vec!["a".to_string(), "z/c".into()], Vec::new()));
        }
    }

    #[test]
    fn several_roots_know_their_files() {
        let (one, two) = (project(&["b", "c"]), project(&["a", "c"]));
        let index = finished(&[one.path(), two.path()], ScanOptions::default());
        let found: Vec<_> = index.files().iter().map(|f| (f.rel.clone(), f.root)).collect();
        assert_eq!(found, [("a".to_string(), 1), ("b".into(), 0), ("c".into(), 0), ("c".into(), 1)]);
    }

    #[test]
    fn the_limit_is_kept_and_reported() {
        // So many that the limit is reached while there are still files to come.
        let names: Vec<String> = (0..1_500).map(|i| format!("d{}/f{i}", i % 7)).collect();
        let dir = project(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let index = finished(&[dir.path()], ScanOptions { max_files: 200, ..ScanOptions::default() });
        assert_eq!(index.files().len(), 200);
        assert!(index.truncated());
        let index = finished(&[dir.path()], ScanOptions { max_files: 1_500, ..ScanOptions::default() });
        assert_eq!(index.files().len(), 1_500);
        assert!(!index.truncated());
    }

    #[test]
    fn a_long_list_is_shown_while_it_grows() {
        let names: Vec<String> = (0..1_500).map(|i| format!("d{}/f{i}", i % 7)).collect();
        let dir = project(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let shared = Arc::new(Shared::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let wake: Wake = {
            let (shared, seen) = (shared.clone(), seen.clone());
            Arc::new(move || lock(&seen).push((lock(&shared.files).len(), shared.done.load(Ordering::Acquire))))
        };
        run(&[dir.path().into()], &ScanOptions::default(), Duration::ZERO, &shared, &wake);
        let mut seen = std::mem::take(&mut *lock(&seen));
        assert_eq!(seen.pop(), Some((1_500, true)));
        assert!(!seen.is_empty() && seen.iter().all(|(files, done)| *files > 0 && !done), "{seen:?}");
    }

    #[test]
    fn without_a_thread_the_list_is_empty_and_done() {
        let dir = project(&["a"]);
        // No computer has room for a stack of this size.
        let thread = Builder::new().stack_size(1 << 60);
        let index = FileIndex::scan_on(thread, vec![dir.path().into()], ScanOptions::default(), Arc::new(|| ()));
        assert!(index.is_done() && index.files().is_empty());
    }

    #[test]
    fn a_missing_root_and_no_root_give_an_empty_list() {
        assert!(finished(&[Path::new("/no/such/folder")], ScanOptions::default()).files().is_empty());
        assert!(finished(&[], ScanOptions::default()).files().is_empty());
    }

    #[test]
    fn a_root_that_is_a_file_lists_that_file() {
        let dir = project(&["a/x.rs"]);
        assert_eq!(names(&finished(&[&dir.path().join("a/x.rs")], ScanOptions::default())), ["x.rs"]);
        let options = ScanOptions { file_exclude: vec!["*.rs".into()], ..ScanOptions::default() };
        assert_eq!(names(&finished(&[&dir.path().join("a/x.rs")], options)), ["x.rs"], "asked for by name");
    }

    #[cfg(unix)]
    #[test]
    fn links_to_files_are_followed_and_links_to_folders_are_not() {
        let dir = project(&["real/a.rs"]);
        std::os::unix::fs::symlink(dir.path().join("real/a.rs"), dir.path().join("link.rs")).unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("real/loop")).unwrap();
        std::os::unix::fs::symlink("nowhere", dir.path().join("broken")).unwrap();
        assert_eq!(names(&finished(&[dir.path()], ScanOptions::default())), ["link.rs", "real/a.rs"]);
        let root = dir.path().join("real/loop");
        let index = finished(&[&root], ScanOptions::default());
        assert_eq!(names(&index), ["link.rs", "real/a.rs"], "a project folder may be a link");
        assert_eq!(index.files()[0].path, root.join("link.rs"));
    }

    #[test]
    fn dropping_the_index_stops_the_scan_and_nobody_is_woken() {
        let names: Vec<String> = (0..3_000).map(|i| format!("d{}/f{i}", i % 300)).collect();
        let dir = project(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let mut stopped = 0;
        for _ in 0..20 {
            let woken = Arc::new(AtomicUsize::new(0));
            let wake = woken.clone();
            let index = FileIndex::scan(vec![dir.path().into()], ScanOptions::default(), Arc::new(move || _ = wake.fetch_add(1, Ordering::SeqCst)));
            let shared = index.shared.clone();
            drop(index);
            let start = Instant::now();
            while !shared.done.load(Ordering::SeqCst) {
                assert!(start.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(1));
            }
            stopped += usize::from(woken.load(Ordering::SeqCst) == 0);
        }
        assert!(stopped > 0, "every scan went on to the end");
    }

    #[test]
    fn excludes_can_be_asked_about_single_paths() {
        let exclude = Exclude::new(&ScanOptions { file_exclude: vec!["*.o".into()], folder_exclude: vec!["out".into()], ..ScanOptions::default() });
        assert!(exclude.file("a/b.o") && !exclude.file("a/b.c"));
        assert!(exclude.folder("a/out") && exclude.folder(".git") && exclude.folder("a/.git") && !exclude.folder("a"));
        assert!(exclude.file_or_its_folders("a/out/b.c") && !exclude.file_or_its_folders("a/b.c"));
    }
}
