//! Files kept in memory: the disk of NoteBrace in a web page, which has none of its own.
//!
//! The page puts files in ([`Memory::put`]): the files of a folder the user opened, or samples. The
//! editor reads and writes them as it would on a disk: `notebrace-files` loads, saves and lists them,
//! and `notebrace-search` indexes and searches them. What the editor changed waits in
//! [`Memory::take_changes`] until the page copies it to the real files. Everything here is plain Rust,
//! so the tests run on every system; only the web build uses it in place of the disk.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo, clippy::unimplemented, clippy::unreachable)]

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A file's bytes and when they were written, or a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Folder,
    File { bytes: Arc<[u8]>, modified: (i64, u32) },
}

/// How a file or a folder looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    /// The number of bytes; 0 for a folder.
    pub len: u64,
    /// A folder, not a file.
    pub folder: bool,
    /// Seconds since 1970 and nanoseconds.
    pub modified: (i64, u32),
}

impl Meta {
    /// When it was modified, as a time of the standard library: what metadata on a disk gives.
    pub fn time(&self) -> std::time::SystemTime {
        let (seconds, nanos) = self.modified;
        std::time::UNIX_EPOCH + std::time::Duration::new(u64::try_from(seconds).unwrap_or(0), nanos)
    }
}

/// What the editor did to the files, for the page to do to the real ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The file has new bytes, or is new.
    Written(PathBuf),
    /// A new folder.
    Folder(PathBuf),
    /// The file or folder, and everything in it, is gone.
    Removed(PathBuf),
}

/// What the page did to a path, for the editors to notice as they would a change on a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// It was not there before.
    New,
    Changed,
    /// It is gone, with everything in it.
    Removed,
}

/// How many of the page's changes are kept for editors that have not looked yet.
const OUTSIDE_KEPT: usize = 50_000;

/// The files of a web page, by their absolute paths.
#[derive(Debug, Default)]
pub struct Memory {
    entries: BTreeMap<PathBuf, Entry>,
    changes: Vec<Change>,
    version: u64,
    /// What the page changed, and the number of the first of them.
    outside: Vec<(PathBuf, Outside)>,
    outside_start: u64,
}

static SHARED: Mutex<Memory> = Mutex::new(Memory::new());

/// The files every editor of the page shares.
pub fn shared() -> MutexGuard<'static, Memory> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `path` without `.` and `..`: only absolute paths name files here.
fn key(path: &Path) -> io::Result<PathBuf> {
    let mut key = PathBuf::from("/");
    if !path.has_root() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "a path in a web page starts with /"));
    }
    for part in path.components() {
        match part {
            Component::Normal(name) => key.push(name),
            Component::ParentDir => _ = key.pop(),
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
        }
    }
    Ok(key)
}

fn not_found() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "There is no such file.")
}

fn not_a_folder() -> io::Error {
    io::Error::new(io::ErrorKind::NotADirectory, "This is a file, not a folder.")
}

fn a_folder() -> io::Error {
    io::Error::new(io::ErrorKind::IsADirectory, "This is a folder, not a file.")
}

/// Now, in seconds since 1970 and nanoseconds.
fn now() -> (i64, u32) {
    let since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap_or_default();
    (i64::try_from(since.as_secs()).unwrap_or(i64::MAX), since.subsec_nanos())
}

impl Memory {
    /// No files and no folders but `/`.
    pub const fn new() -> Memory {
        Memory { entries: BTreeMap::new(), changes: Vec::new(), version: 0, outside: Vec::new(), outside_start: 0 }
    }

    /// Goes up with every change, by the page or by the editor: a list made at another version may be
    /// out of date.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The number the next change by the page gets.
    pub fn outside_count(&self) -> u64 {
        self.outside_start + self.outside.len() as u64
    }

    /// What the page changed from change number `from` on, oldest first, and the number to ask from
    /// next time. Of very many, only the latest are kept.
    pub fn outside_since(&self, from: u64) -> (Vec<(PathBuf, Outside)>, u64) {
        let skip = usize::try_from(from.saturating_sub(self.outside_start)).unwrap_or(usize::MAX);
        (self.outside.iter().skip(skip).cloned().collect(), self.outside_count())
    }

    fn by_the_page(&mut self, path: PathBuf, how: Outside) {
        self.version += 1;
        if self.outside.len() >= OUTSIDE_KEPT {
            let old = OUTSIDE_KEPT / 2;
            self.outside.drain(..old);
            self.outside_start += old as u64;
        }
        self.outside.push((path, how));
    }

    fn entry(&self, key: &Path) -> Option<&Entry> {
        if key.parent().is_none() { Some(&Entry::Folder) } else { self.entries.get(key) }
    }

    /// Makes the folders above `key` that are missing; `made` gets each new one.
    fn folders_above(&mut self, key: &Path, made: &mut Vec<PathBuf>) -> io::Result<()> {
        let Some(parent) = key.parent() else { return Ok(()) };
        match self.entry(parent) {
            Some(Entry::Folder) => Ok(()),
            Some(Entry::File { .. }) => Err(not_a_folder()),
            None => {
                self.folders_above(parent, made)?;
                self.entries.insert(parent.to_path_buf(), Entry::Folder);
                made.push(parent.to_path_buf());
                Ok(())
            }
        }
    }

    /// Puts a file in for the page, with the folders above it, as it is on the page's side already:
    /// it is not a change to copy back. `modified` is in milliseconds since 1970.
    pub fn put(&mut self, path: &Path, bytes: &[u8], modified: f64) -> io::Result<()> {
        let key = key(path)?;
        if matches!(self.entry(&key), Some(Entry::Folder)) {
            return Err(a_folder());
        }
        self.folders_above(&key, &mut Vec::new())?;
        // Whole milliseconds; a time the page does not know is 1970.
        let millis = if modified.is_finite() && modified > 0.0 { modified as u64 } else { 0 };
        let modified = (i64::try_from(millis / 1000).unwrap_or(i64::MAX), u32::try_from(millis % 1000).unwrap_or(0) * 1_000_000);
        let how =
            if self.entries.insert(key.clone(), Entry::File { bytes: bytes.into(), modified }).is_some() { Outside::Changed } else { Outside::New };
        self.by_the_page(key, how);
        Ok(())
    }

    /// Puts a folder in for the page, with the folders above it.
    pub fn put_folder(&mut self, path: &Path) -> io::Result<()> {
        let key = key(path)?;
        match self.entry(&key) {
            Some(Entry::Folder) => return Ok(()),
            Some(Entry::File { .. }) => return Err(not_a_folder()),
            None => {}
        }
        self.folders_above(&key, &mut Vec::new())?;
        self.entries.insert(key.clone(), Entry::Folder);
        self.by_the_page(key, Outside::New);
        Ok(())
    }

    /// Takes a file or a folder out for the page, with everything in it. Nothing to copy back.
    pub fn forget(&mut self, path: &Path) {
        if let Ok(key) = key(path) {
            self.entries.retain(|p, _| !p.starts_with(&key));
            self.by_the_page(key, Outside::Removed);
        }
    }

    /// What is at `path`.
    pub fn meta(&self, path: &Path) -> io::Result<Meta> {
        match self.entry(&key(path)?).ok_or_else(not_found)? {
            Entry::Folder => Ok(Meta { len: 0, folder: true, modified: (0, 0) }),
            Entry::File { bytes, modified } => Ok(Meta { len: bytes.len() as u64, folder: false, modified: *modified }),
        }
    }

    /// `path` without `.` and `..`, when something is there: what `canonicalize` gives on a disk.
    pub fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        let key = key(path)?;
        self.meta(&key).map(|_| key)
    }

    /// Whether there is a file or a folder at `path`.
    pub fn exists(&self, path: &Path) -> bool {
        self.meta(path).is_ok()
    }

    /// Whether there is a folder at `path`.
    pub fn is_folder(&self, path: &Path) -> bool {
        self.meta(path).is_ok_and(|m| m.folder)
    }

    /// Whether there is a file at `path`.
    pub fn is_file(&self, path: &Path) -> bool {
        self.meta(path).is_ok_and(|m| !m.folder)
    }

    /// The bytes of the file at `path`.
    pub fn read(&self, path: &Path) -> io::Result<(Arc<[u8]>, Meta)> {
        let meta = self.meta(path)?;
        match self.entry(&key(path)?) {
            Some(Entry::File { bytes, .. }) => Ok((bytes.clone(), meta)),
            _ => Err(a_folder()),
        }
    }

    /// The names in the folder at `path`, each with whether it is a folder, in the order of their bytes.
    pub fn list(&self, path: &Path) -> io::Result<Vec<(String, bool)>> {
        let key = key(path)?;
        if !self.meta(&key)?.folder {
            return Err(not_a_folder());
        }
        let below = self.entries.range(key.clone()..).skip_while(|(p, _)| **p == key).take_while(|(p, _)| p.starts_with(&key));
        Ok(below
            .filter(|(p, _)| p.parent() == Some(key.as_path()))
            .filter_map(|(p, e)| Some((p.file_name()?.to_string_lossy().into_owned(), *e == Entry::Folder)))
            .collect())
    }

    /// Every file below the folder `root`, by path.
    pub fn files_below(&self, root: &Path) -> Vec<PathBuf> {
        let Ok(root) = key(root) else { return Vec::new() };
        let below = self.entries.range(root.clone()..).take_while(|(p, _)| p.starts_with(&root));
        below.filter(|(_, e)| matches!(e, Entry::File { .. })).map(|(p, _)| p.clone()).collect()
    }

    /// Writes the file at `path`, whose folder must be there, for the page to copy.
    pub fn write(&mut self, path: &Path, bytes: &[u8]) -> io::Result<Meta> {
        let key = key(path)?;
        match key.parent().map(|parent| self.entry(parent)) {
            Some(Some(Entry::Folder)) => {}
            Some(Some(Entry::File { .. })) => return Err(not_a_folder()),
            _ => return Err(not_found()),
        }
        if matches!(self.entry(&key), Some(Entry::Folder)) {
            return Err(a_folder());
        }
        self.entries.insert(key.clone(), Entry::File { bytes: bytes.into(), modified: now() });
        self.changes.push(Change::Written(key.clone()));
        self.version += 1;
        self.meta(&key)
    }

    /// Makes the folder at `path` and those above it, for the page to copy.
    pub fn create_folders(&mut self, path: &Path) -> io::Result<()> {
        let key = key(path)?;
        let mut made = Vec::new();
        match self.entry(&key) {
            Some(Entry::Folder) => return Ok(()),
            Some(Entry::File { .. }) => return Err(not_a_folder()),
            None => self.folders_above(&key, &mut made)?,
        }
        self.entries.insert(key.clone(), Entry::Folder);
        made.push(key);
        self.version += 1;
        self.changes.extend(made.into_iter().map(Change::Folder));
        Ok(())
    }

    /// Deletes the file or folder at `path` and everything in it, for the page to copy.
    pub fn remove(&mut self, path: &Path) -> io::Result<()> {
        let key = key(path)?;
        if key.parent().is_none() || !self.exists(&key) {
            return Err(not_found());
        }
        self.entries.retain(|p, _| !p.starts_with(&key));
        self.changes.push(Change::Removed(key));
        self.version += 1;
        Ok(())
    }

    /// What the editor changed since the last call, in order.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Whether the editor changed something since [`Memory::take_changes`] was last called.
    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(path: &str) -> &Path {
        Path::new(path)
    }

    fn with(files: &[(&str, &str)]) -> Memory {
        let mut m = Memory::new();
        for (path, text) in files {
            m.put(p(path), text.as_bytes(), 1_700_000_000_250.0).unwrap();
        }
        m
    }

    #[test]
    fn files_put_in_by_the_page_bring_their_folders_and_are_not_changes() {
        let mut m = with(&[("/p/src/main.rs", "fn main() {}\n"), ("/p/README.md", "# P\n")]);
        assert!(m.is_folder(p("/p/src")) && m.is_folder(p("/")) && m.is_file(p("/p/src/main.rs")));
        assert_eq!(m.meta(p("/p/README.md")).unwrap(), Meta { len: 4, folder: false, modified: (1_700_000_000, 250_000_000) });
        let time = m.meta(p("/p/README.md")).unwrap().time();
        assert_eq!(time.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(), 1_700_000_000_250);
        assert_eq!(m.list(p("/p")).unwrap(), [("README.md".to_owned(), false), ("src".to_owned(), true)]);
        assert_eq!(m.list(p("/")).unwrap(), [("p".to_owned(), true)]);
        assert_eq!(m.files_below(p("/p")), [PathBuf::from("/p/README.md"), PathBuf::from("/p/src/main.rs")]);
        assert!(m.take_changes().is_empty());
        m.put_folder(p("/p/empty/deep")).unwrap();
        m.put_folder(p("/p/empty")).unwrap();
        assert!(m.is_folder(p("/p/empty/deep")));
        let version = m.version();
        m.forget(p("/p/src"));
        assert!(!m.exists(p("/p/src/main.rs")) && !m.exists(p("/p/src")) && m.version() > version);
        // A time the page does not know is 1970.
        m.put(p("/t"), b"", f64::NAN).unwrap();
        assert_eq!(m.meta(p("/t")).unwrap().modified, (0, 0));
    }

    #[test]
    fn paths_are_absolute_and_go_up_and_down() {
        let m = with(&[("/a/b/c.txt", "c")]);
        assert!(m.is_file(p("/a/./b/../b/c.txt")));
        assert!(m.is_file(p("/../a/b/c.txt")));
        assert_eq!(m.canonical(p("/a/./b/../b")).unwrap(), PathBuf::from("/a/b"));
        assert_eq!(m.canonical(p("/a/x")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(m.meta(p("a/b/c.txt")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!m.exists(p("/a/b/d.txt")));
    }

    #[test]
    fn files_and_folders_do_not_stand_in_for_each_other() {
        let mut m = with(&[("/a/file", "x")]);
        assert_eq!(m.put(p("/a/file/below"), b"y", 0.0).unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.put(p("/a"), b"y", 0.0).unwrap_err().kind(), io::ErrorKind::IsADirectory);
        assert_eq!(m.put_folder(p("/a/file")).unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.list(p("/a/file")).unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.list(p("/nothing")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(m.read(p("/a")).unwrap_err().kind(), io::ErrorKind::IsADirectory);
        assert_eq!(m.write(p("/a"), b"y").unwrap_err().kind(), io::ErrorKind::IsADirectory);
        assert_eq!(m.write(p("/a/file/below"), b"y").unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.write(p("/missing/file"), b"y").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(m.create_folders(p("/a/file")).unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.create_folders(p("/a/file/x")).unwrap_err().kind(), io::ErrorKind::NotADirectory);
        assert_eq!(m.meta(p("/")).unwrap(), Meta { len: 0, folder: true, modified: (0, 0) });
        assert_eq!(m.remove(p("/")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(m.remove(p("/b")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(m.files_below(p("relative")).is_empty());
        m.forget(p("relative"));
        assert!(m.is_file(p("/a/file")));
    }

    #[test]
    fn what_the_editor_does_waits_for_the_page() {
        let mut m = with(&[("/p/a.txt", "a")]);
        let meta = m.write(p("/p/b.txt"), b"bb").unwrap();
        assert!(meta.len == 2 && !meta.folder && meta.modified.0 > 1_700_000_000);
        m.create_folders(p("/p/new/deeper")).unwrap();
        m.create_folders(p("/p/new")).unwrap();
        m.remove(p("/p/a.txt")).unwrap();
        assert_eq!(
            m.take_changes(),
            [
                Change::Written("/p/b.txt".into()),
                Change::Folder("/p/new".into()),
                Change::Folder("/p/new/deeper".into()),
                Change::Removed("/p/a.txt".into())
            ]
        );
        assert!(m.take_changes().is_empty());
        assert_eq!(m.read(p("/p/b.txt")).unwrap().0.as_ref(), b"bb");
    }

    #[test]
    fn editors_hear_what_the_page_changed_since_they_last_looked() {
        let mut m = Memory::new();
        let start = m.outside_count();
        m.put(p("/p/a"), b"1", 0.0).unwrap();
        m.put(p("/p/a"), b"2", 0.0).unwrap();
        m.put_folder(p("/p/f")).unwrap();
        m.forget(p("/p/f"));
        let (seen, next) = m.outside_since(start);
        let a = || PathBuf::from("/p/a");
        let f = || PathBuf::from("/p/f");
        assert_eq!(seen, [(a(), Outside::New), (a(), Outside::Changed), (f(), Outside::New), (f(), Outside::Removed)]);
        assert_eq!(m.outside_since(next), (Vec::new(), next));
        // What the editor itself does is not news to it.
        m.write(p("/p/b"), b"").unwrap();
        assert!(m.has_changes() && m.outside_since(next).0.is_empty());
        m.take_changes();
        assert!(!m.has_changes());
        // Of very many changes the latest are kept.
        for _ in 0..OUTSIDE_KEPT {
            m.put(p("/p/a"), b"3", 0.0).unwrap();
        }
        let (kept, last) = m.outside_since(0);
        assert!(kept.len() <= OUTSIDE_KEPT && kept.len() > OUTSIDE_KEPT / 4 && last == next + OUTSIDE_KEPT as u64);
    }

    #[test]
    fn the_page_has_one_set_of_files() {
        shared().put(p("/shared/one"), b"1", 0.0).unwrap();
        assert!(shared().is_file(p("/shared/one")));
        shared().forget(p("/shared"));
    }
}
