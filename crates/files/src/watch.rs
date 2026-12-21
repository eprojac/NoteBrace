//! Noticing that another program changed an open file or a folder shown in the side bar.
//!
//! One background thread looks at the length and the times of every watched path twice a second. It
//! never reads a file, and sleeps without waking while nothing is watched. That works the same on
//! every file system, network shares included, and costs a few microseconds a file.
//!
//! A changed file is reported once it has looked the same twice, 50 ms apart, so a program that is
//! still writing is not interrupted; one that never stops writing is reported every half second.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use web_time::{Duration, Instant};

use crate::Wake;
use crate::stamp::Look;

/// How often everything is looked at.
const POLL: Duration = Duration::from_millis(500);
/// How long a file must look the same before its change is reported.
const SETTLE: Duration = Duration::from_millis(50);
/// After this many looks a file that keeps changing is reported anyway.
const PATIENCE: u32 = 10;
/// File systems may keep times in steps of two seconds. A folder changed more recently than this
/// can change again without its time showing it, so its names are compared as well.
const COARSE: Duration = Duration::from_secs(3);
/// New folders that are looked at on the thread that asks.
const AT_ONCE: usize = 100;

/// Something that happened on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The file has a new version, or is back after it was removed. The bytes may still be the
    /// same, when it was only touched or given other permissions: [`crate::stamp`] tells.
    Changed(PathBuf),
    /// The file is gone.
    Removed(PathBuf),
    /// Something was added to, removed from or renamed in the folder, or the folder itself is gone.
    Folder(PathBuf),
}

/// Watches the open files and the folders that are listed somewhere. Dropping it stops its thread.
pub struct Watcher {
    wake: Wake,
    /// The way to the thread; `None` until something is watched.
    inbox: Option<Sender<Message>>,
    found: Arc<Mutex<Vec<Change>>>,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    /// In a web page: the number of the page's next change to the files (see `memory`).
    #[cfg(target_family = "wasm")]
    outside: u64,
}

impl Watcher {
    /// A watcher of nothing yet. `wake` is called on the background thread each time there is
    /// something for [`Watcher::poll`].
    pub fn new(wake: Wake) -> Watcher {
        Watcher {
            wake,
            inbox: None,
            found: Arc::default(),
            files: Vec::new(),
            folders: Vec::new(),
            #[cfg(target_family = "wasm")]
            outside: notebrace_memory::shared().outside_count(),
        }
    }

    /// The files to watch from now on. Every change after this call is reported. A file that was
    /// watched already goes on as before, and the same list again costs nothing, so it can be
    /// passed every frame.
    pub fn set_files(&mut self, files: Vec<PathBuf>) {
        if files == self.files {
            return;
        }
        let list = with_starts(&files, &self.files, |_, path| Some(look_at_file(path).ok().flatten()));
        self.send(Message::Files(list));
        self.files = files;
    }

    /// The folders to watch from now on, each without its subfolders. Works like
    /// [`Watcher::set_files`], but of many new folders only the first are looked at before this
    /// returns; a change of the others counts from a moment later.
    pub fn set_folders(&mut self, folders: Vec<PathBuf>) {
        if folders == self.folders {
            return;
        }
        let list = with_starts(&folders, &self.folders, |i, path| (i < AT_ONCE).then(|| (look_at_folder(path), names_in(path))));
        self.send(Message::Folders(list));
        self.folders = folders;
    }

    /// The app itself just wrote or read the file at `path`: the version there now is not news.
    pub fn seen(&mut self, path: &Path) {
        if self.files.iter().any(|own| own == path) {
            self.send(Message::Seen(path.to_owned(), look_at_file(path).ok().flatten()));
            self.found.lock().unwrap_or_else(PoisonError::into_inner).retain(|change| !matches!(change, Change::Changed(own) if own == path));
        }
    }

    /// In a web page, what the page did to its files is what happened.
    #[cfg(target_family = "wasm")]
    fn hear_the_page(&mut self) {
        use notebrace_memory::Outside;
        let (news, next) = notebrace_memory::shared().outside_since(self.outside);
        self.outside = next;
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        for (path, how) in news {
            let folder = path.parent().map(|p| Change::Folder(p.to_path_buf()));
            match how {
                Outside::New => found.extend([Change::Changed(path)].into_iter().chain(folder)),
                Outside::Changed => found.push(Change::Changed(path)),
                Outside::Removed => found.extend([Change::Removed(path)].into_iter().chain(folder)),
            }
        }
    }

    /// What happened since the last call, oldest first and only the latest for each path.
    pub fn poll(&mut self) -> Vec<Change> {
        #[cfg(target_family = "wasm")]
        self.hear_the_page();
        let found = std::mem::take(&mut *self.found.lock().unwrap_or_else(PoisonError::into_inner));
        if found.is_empty() {
            return found;
        }
        // Paths that are no longer watched may still have been on their way.
        let files: HashSet<&Path> = self.files.iter().map(PathBuf::as_path).collect();
        let folders: HashSet<&Path> = self.folders.iter().map(PathBuf::as_path).collect();
        let mut seen = HashSet::new();
        let mut latest: Vec<Change> = found
            .into_iter()
            .rev()
            .filter(|change| match change {
                Change::Changed(path) | Change::Removed(path) => files.contains(path.as_path()) && seen.insert((true, path.clone())),
                Change::Folder(path) => folders.contains(path.as_path()) && seen.insert((false, path.clone())),
            })
            .collect();
        latest.reverse();
        latest
    }

    /// Hands `message` to the thread, starting it when it is the first one.
    fn send(&mut self, message: Message) {
        let inbox = self.inbox.get_or_insert_with(|| {
            let (inbox, messages) = mpsc::channel();
            // A web page has no threads, and what changes its files is the page itself.
            #[cfg(target_family = "wasm")]
            drop(messages);
            #[cfg(not(target_family = "wasm"))]
            {
                let (found, wake) = (Arc::clone(&self.found), Arc::clone(&self.wake));
                let thread = std::thread::Builder::new().name("notebrace-watch".into()).spawn(move || run(&messages, &found, &wake));
                let _ = thread.inspect_err(|e| log::warn!("files are not watched: the thread could not be started ({e})"));
            }
            inbox
        });
        // The thread listens for as long as this watcher is there. Without one nothing is reported.
        let _ = inbox.send(message);
    }
}

/// Each path of `new` once, with how it looks now when it was not in `old`. `look` gets the number
/// of the path too.
fn with_starts<T>(new: &[PathBuf], old: &[PathBuf], look: impl Fn(usize, &Path) -> Option<T>) -> Vec<(PathBuf, Option<T>)> {
    let old: HashSet<&PathBuf> = old.iter().collect();
    let mut listed = HashSet::new();
    let paths = new.iter().filter(|path| listed.insert(*path)).enumerate();
    paths.map(|(i, path)| (path.clone(), if old.contains(path) { None } else { look(i, path) })).collect()
}

enum Message {
    /// The files to watch; with a look for each that is new.
    Files(Vec<(PathBuf, Option<Option<Look>>)>),
    Folders(Vec<(PathBuf, Option<(Option<Look>, Option<u64>)>)>),
    /// How the app left a file.
    Seen(PathBuf, Option<Look>),
}

/// `Ok(None)` when there is no file; an error when that cannot be told (a share that does not
/// answer), which is no news.
fn look_at_file(path: &Path) -> io::Result<Option<Look>> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(meta.is_file().then(|| Look::of(&meta))),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

fn look_at_folder(path: &Path) -> Option<Look> {
    std::fs::metadata(path).ok().filter(Metadata::is_dir).map(|meta| Look::of(&meta))
}

/// A number that changes when the names in a folder do. The temporary files of a save are left
/// out, so saving a file is no change to its folder. `None` when the folder cannot be read.
fn names_in(path: &Path) -> Option<u64> {
    let mut sum = 0u64;
    for entry in std::fs::read_dir(path).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") && name.as_encoded_bytes().ends_with(b".craft_tmp") {
            continue;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        name.hash(&mut hasher);
        entry.file_type().is_ok_and(|kind| kind.is_dir()).hash(&mut hasher);
        // The order in which names are listed is not fixed.
        sum = sum.wrapping_add(hasher.finish() | 1);
    }
    Some(sum)
}

struct WatchedFile {
    known: Option<Look>,
    /// A new look, waiting to be seen a second time.
    pending: Option<Option<Look>>,
    waits: u32,
}

struct WatchedFolder {
    look: Option<Look>,
    names: Option<u64>,
}

#[derive(Default)]
struct Watched {
    files: HashMap<PathBuf, WatchedFile>,
    folders: HashMap<PathBuf, WatchedFolder>,
}

impl Watched {
    fn take(&mut self, message: Message) {
        match message {
            Message::Files(list) => {
                let mut old = std::mem::take(&mut self.files);
                let watched = |(path, look): (PathBuf, Option<Option<Look>>)| {
                    let file = match look {
                        Some(known) => WatchedFile { known, pending: None, waits: 0 },
                        None => old.remove(&path)?,
                    };
                    Some((path, file))
                };
                self.files = list.into_iter().filter_map(watched).collect();
            }
            Message::Folders(list) => {
                let mut old = std::mem::take(&mut self.folders);
                let watched = |(path, start): (PathBuf, Option<(Option<Look>, Option<u64>)>)| {
                    let folder = match start {
                        Some((look, names)) => WatchedFolder { look, names },
                        None => old.remove(&path).unwrap_or_else(|| WatchedFolder { look: look_at_folder(&path), names: names_in(&path) }),
                    };
                    Some((path, folder))
                };
                self.folders = list.into_iter().filter_map(watched).collect();
            }
            Message::Seen(path, look) => {
                self.files.insert(path, WatchedFile { known: look, pending: None, waits: 0 });
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }

    /// Looks at everything once: what happened, and whether a file is still changing.
    fn look(&mut self) -> (Vec<Change>, bool) {
        let mut changes = Vec::new();
        let mut settling = false;
        for (path, file) in &mut self.files {
            let Ok(now) = look_at_file(path) else { continue };
            if now == file.known {
                file.pending = None;
                file.waits = 0;
            } else if file.pending == Some(now) || file.waits >= PATIENCE {
                *file = WatchedFile { known: now, pending: None, waits: 0 };
                changes.push(if now.is_some() { Change::Changed(path.clone()) } else { Change::Removed(path.clone()) });
            } else {
                file.pending = Some(now);
                file.waits += 1;
                settling = true;
            }
        }
        for (path, folder) in &mut self.folders {
            let now = look_at_folder(path);
            if now == folder.look && !now.is_some_and(|look| look.modified_within(COARSE)) {
                continue;
            }
            folder.look = now;
            let names = names_in(path);
            if names != folder.names {
                folder.names = names;
                changes.push(Change::Folder(path.clone()));
            }
        }
        (changes, settling)
    }
}

/// The background thread. It ends when the watcher is dropped, which closes `inbox`.
fn run(inbox: &Receiver<Message>, found: &Mutex<Vec<Change>>, wake: &Wake) {
    let mut watched = Watched::default();
    let mut pause = POLL;
    loop {
        if watched.is_empty() {
            let Ok(message) = inbox.recv() else { return };
            watched.take(message);
        }
        let next = Instant::now() + pause;
        loop {
            match inbox.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(message) => watched.take(message),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let started = Instant::now();
        let (changes, settling) = watched.look();
        // A slow share or thousands of folders get looked at less often, so that looking never
        // takes more than a fifth of the thread's time.
        pause = if settling { SETTLE } else { POLL }.max(started.elapsed() * 4);
        if !changes.is_empty() {
            found.lock().unwrap_or_else(PoisonError::into_inner).extend(changes);
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture {
        dir: tempfile::TempDir,
        watcher: Watcher,
        woken: Arc<AtomicUsize>,
    }

    fn fixture() -> Fixture {
        let woken = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&woken);
        let watcher = Watcher::new(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        Fixture { dir: tempfile::tempdir().unwrap(), watcher, woken }
    }

    impl Fixture {
        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
        fn file(&self, name: &str, text: &str) -> PathBuf {
            fs::write(self.path(name), text).unwrap();
            self.path(name)
        }
        /// The first changes to arrive. They take long on a busy computer, where looking at many files is slow.
        fn changes(&mut self) -> Vec<Change> {
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                let changes = self.watcher.poll();
                if !changes.is_empty() || Instant::now() > end {
                    return changes;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        /// What arrives in a time that is long enough for everything there is.
        fn quiet(&mut self) -> Vec<Change> {
            std::thread::sleep(POLL * 2 + SETTLE * 4);
            self.watcher.poll()
        }
    }

    #[test]
    fn a_changed_file_is_reported_once_and_wakes_the_app() {
        let mut f = fixture();
        let path = f.file("a.txt", "one");
        f.watcher.set_files(vec![path.clone(), path.clone()]);
        assert!(f.watcher.poll().is_empty());
        f.file("a.txt", "other");
        assert_eq!(f.changes(), [Change::Changed(path)]);
        assert_eq!(f.woken.load(Ordering::SeqCst), 1);
        assert_eq!(f.quiet(), []);
    }

    #[test]
    fn every_way_to_change_a_file_is_noticed() {
        let mut f = fixture();
        let path = f.file("a.txt", "one");
        f.watcher.set_files(vec![path.clone()]);
        let expected = [Change::Changed(path.clone())];
        // Replaced by another file of the same length. Windows has only the times to tell it by, and
        // dates writes by a clock that ticks every 16 ms: one in the same tick would look the same.
        #[cfg(windows)]
        std::thread::sleep(Duration::from_millis(50));
        let other = f.file("new", "two");
        fs::rename(other, &path).unwrap();
        assert_eq!(f.changes(), expected);
        // Removed and created again.
        fs::remove_file(&path).unwrap();
        f.file("a.txt", "six");
        assert_eq!(f.changes(), expected);
        // Made shorter, then empty.
        for text in ["no", ""] {
            f.file("a.txt", text);
            assert_eq!(f.changes(), expected);
        }
        // The same length, and the modified time put back.
        f.file("a.txt", "one");
        assert_eq!(f.changes(), expected);
        #[cfg(unix)]
        {
            let time = fs::metadata(&path).unwrap().modified().unwrap();
            f.file("a.txt", "two");
            fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
            assert_eq!(f.changes(), expected);
        }
        // A folder under its name is no file.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(f.changes(), [Change::Removed(path)]);
    }

    #[test]
    fn thousands_of_files_are_watched_and_each_change_is_reported_once() {
        let mut f = fixture();
        let files: Vec<PathBuf> = (0..2000).map(|i| f.file(&format!("{i}"), "1")).collect();
        f.watcher.set_files(files.clone());
        for path in files.iter().step_by(2) {
            fs::write(path, "22").unwrap();
        }
        let mut changed = HashSet::new();
        while changed.len() < 1000 {
            let changes = f.changes();
            assert!(!changes.is_empty(), "{} of 1000 arrived", changed.len());
            for change in changes {
                assert!(matches!(&change, Change::Changed(path) if files.contains(path)) && changed.insert(format!("{change:?}")), "{change:?}");
            }
        }
        assert_eq!(f.quiet(), []);
    }

    #[test]
    fn a_removed_file_is_reported_and_so_is_its_return() {
        let mut f = fixture();
        let path = f.file("a.txt", "one");
        f.watcher.set_files(vec![path.clone()]);
        fs::remove_file(&path).unwrap();
        assert_eq!(f.changes(), [Change::Removed(path.clone())]);
        f.file("a.txt", "one");
        assert_eq!(f.changes(), [Change::Changed(path)]);
    }

    #[test]
    fn a_file_that_does_not_exist_yet_can_be_watched() {
        let mut f = fixture();
        let path = f.path("later.txt");
        f.watcher.set_files(vec![path.clone()]);
        assert_eq!(f.quiet(), []);
        f.file("later.txt", "here");
        assert_eq!(f.changes(), [Change::Changed(path)]);
    }

    #[test]
    fn the_apps_own_save_is_not_news_but_the_next_change_is() {
        let mut f = fixture();
        let path = f.file("a.txt", "one");
        f.watcher.set_files(vec![path.clone()]);
        crate::save(&path, "two", &crate::SaveOptions::default()).unwrap();
        f.watcher.seen(&path);
        // A file nobody watches is none of its business.
        let other = f.file("b.txt", "one");
        f.watcher.seen(&other);
        f.file("b.txt", "three");
        assert_eq!(f.quiet(), []);
        f.file("a.txt", "three");
        assert_eq!(f.changes(), [Change::Changed(path)]);
    }

    #[test]
    fn lists_that_come_again_or_grow_lose_no_change() {
        let mut f = fixture();
        let (path, folder) = (f.file("a.txt", "one"), f.path("src"));
        fs::create_dir(&folder).unwrap();
        f.watcher.set_files(vec![path.clone()]);
        f.watcher.set_folders(vec![folder.clone()]);
        f.file("a.txt", "other");
        f.file("src/new.rs", "");
        f.watcher.set_files(vec![path.clone()]);
        f.watcher.set_folders(vec![folder.clone()]);
        let missing = f.path("missing");
        f.watcher.set_files(vec![missing.clone(), path.clone()]);
        f.watcher.set_folders(vec![missing, folder.clone()]);
        let mut changes = f.changes();
        while changes.len() < 2 {
            let more = f.changes();
            assert!(!more.is_empty(), "only {changes:?}");
            changes.extend(more);
        }
        assert!(changes.contains(&Change::Changed(path)) && changes.contains(&Change::Folder(folder)), "{changes:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_looked_at_for_now_is_not_reported_as_gone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (folder, path) = (dir.path().join("share"), dir.path().join("share/a.txt"));
        fs::create_dir(&folder).unwrap();
        fs::write(&path, "one").unwrap();
        let mut watched = Watched::default();
        watched.take(Message::Files(vec![(path.clone(), Some(look_at_file(&path).unwrap()))]));
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
        // The administrator may look at it anyway, and finds it unchanged.
        assert_eq!(watched.look(), (Vec::new(), false));
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(watched.look(), (Vec::new(), false));
    }

    #[test]
    fn a_file_is_forgotten_when_it_is_no_longer_listed() {
        let mut f = fixture();
        let (a, b) = (f.file("a", "1"), f.file("b", "1"));
        f.watcher.set_files(vec![a.clone(), b.clone()]);
        f.watcher.set_files(vec![b.clone()]);
        f.file("a", "22");
        f.file("b", "22");
        assert_eq!(f.changes(), [Change::Changed(b)]);
        f.watcher.set_files(Vec::new());
        f.file("a", "333");
        assert_eq!(f.quiet(), []);
        // Watched again: only what happens from now on counts.
        f.watcher.set_files(vec![a.clone()]);
        assert_eq!(f.quiet(), []);
        f.file("a", "4444");
        assert_eq!(f.changes(), [Change::Changed(a)]);
    }

    #[test]
    fn a_folder_reports_names_that_come_go_and_change() {
        let mut f = fixture();
        let folder = f.path("src");
        fs::create_dir(&folder).unwrap();
        f.watcher.set_folders(vec![folder.clone()]);
        let expected = [Change::Folder(folder.clone())];
        f.file("src/a.rs", "");
        assert_eq!(f.changes(), expected);
        fs::rename(f.path("src/a.rs"), f.path("src/b.rs")).unwrap();
        assert_eq!(f.changes(), expected);
        fs::remove_file(f.path("src/b.rs")).unwrap();
        assert_eq!(f.changes(), expected);
        fs::remove_dir(&folder).unwrap();
        assert_eq!(f.changes(), expected);
        fs::create_dir(&folder).unwrap();
        assert_eq!(f.changes(), expected);
    }

    #[test]
    fn writing_a_file_is_no_change_to_its_folder() {
        let mut f = fixture();
        let path = f.file("a.rs", "one");
        f.watcher.set_folders(vec![f.dir.path().to_path_buf()]);
        fs::write(&path, "two").unwrap();
        crate::save(&path, "three", &crate::SaveOptions::default()).unwrap();
        fs::create_dir(f.path("sub")).unwrap();
        assert_eq!(f.changes(), [Change::Folder(f.dir.path().to_path_buf())]);
        // Nor is something inside a subfolder.
        f.file("sub/deep.rs", "");
        crate::save(&path, "four", &crate::SaveOptions::default()).unwrap();
        assert_eq!(f.quiet(), []);
    }

    #[test]
    fn the_temporary_file_of_a_save_is_no_name_of_its_folder() {
        let f = fixture();
        f.file("a.rs", "");
        let names = names_in(f.dir.path());
        f.file(".a.rs.1234.craft_tmp", "half of it");
        assert_eq!(names_in(f.dir.path()), names);
        f.file(".hidden", "");
        assert_ne!(names_in(f.dir.path()), names);
    }

    #[test]
    fn of_many_new_folders_the_last_one_is_watched_too() {
        let mut f = fixture();
        let folders: Vec<PathBuf> = (0..AT_ONCE + 20).map(|i| f.path(&format!("{i}"))).collect();
        folders.iter().for_each(|folder| fs::create_dir(folder).unwrap());
        f.watcher.set_folders(folders.clone());
        let last = folders.last().unwrap();
        // The thread has to look at it once before it can tell a change.
        let reported = (0..100).any(|i| {
            fs::write(last.join(i.to_string()), "").unwrap();
            std::thread::sleep(POLL / 5);
            f.watcher.poll() == [Change::Folder(last.clone())]
        });
        assert!(reported);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_left_alone_for_long_still_reports_its_next_change() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_owned();
        fs::File::open(&folder).unwrap().set_modified(web_time::SystemTime::now() - COARSE * 10).unwrap();
        let mut watched = Watched::default();
        watched.take(Message::Folders(vec![(folder.clone(), None)]));
        assert_eq!(watched.look(), (Vec::new(), false));
        fs::write(folder.join("new"), "").unwrap();
        assert_eq!(watched.look(), (vec![Change::Folder(folder)], false));
    }

    #[test]
    fn a_file_that_keeps_changing_is_reported_before_it_settles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        fs::write(&path, "").unwrap();
        let mut watched = Watched::default();
        watched.take(Message::Files(vec![(path.clone(), Some(look_at_file(&path).unwrap()))]));
        let mut looks = 0;
        loop {
            looks += 1;
            fs::write(&path, "x".repeat(looks)).unwrap();
            let (changes, settling) = watched.look();
            if !changes.is_empty() {
                assert_eq!(changes, [Change::Changed(path)]);
                break;
            }
            assert!(settling && looks < 50);
        }
        assert_eq!(looks, PATIENCE as usize + 1);
    }

    #[test]
    fn the_thread_ends_with_the_watcher() {
        let mut f = fixture();
        let path = f.file("a.txt", "one");
        f.watcher.set_files(vec![path.clone()]);
        let alive = Arc::downgrade(&f.watcher.found);
        drop(f.watcher);
        let end = Instant::now() + Duration::from_secs(5);
        while alive.upgrade().is_some() {
            assert!(Instant::now() < end, "the thread is still running");
            std::thread::sleep(Duration::from_millis(10));
        }
        fs::write(&path, "two").unwrap();
        assert_eq!(f.woken.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_the_latest_change_of_a_path_is_handed_out() {
        let mut f = fixture();
        let (a, b) = (f.file("a", ""), f.file("b", ""));
        f.watcher.set_files(vec![a.clone(), b.clone()]);
        let list =
            [Change::Changed(a.clone()), Change::Changed(b.clone()), Change::Removed(a.clone()), Change::Changed(PathBuf::from("/not watched"))];
        f.watcher.found.lock().unwrap().extend(list);
        assert_eq!(f.watcher.poll(), [Change::Changed(b), Change::Removed(a)]);
    }
}
