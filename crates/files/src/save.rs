// Adapted from WordCraft (crates/engine/src/io/safe_save.rs), Copyright (c) 2026 ArtCraft Team and
// the WordCraft contributors, MIT OR Apache-2.0.

//! Writing a file without ever leaving a damaged one.
//!
//! The new text is written to a temporary file in the same folder, flushed to the disk, read back
//! and compared, and only then renamed over the file, whose folder is flushed as well. Until the
//! rename the old file is untouched, so a crash, a full disk or a pulled plug leaves either the old
//! version or the new one. [`craft_atomic`] does those steps and keeps what belongs to the file: its
//! permissions and group, its access list on Linux, its extended attributes, hidden flag and
//! creation date on macOS, its hidden and system attributes on Windows, and the link when the path
//! is a symbolic one. Another hard link to the file keeps the old text.
//!
//! Right before the rename the file on disk is compared with the version the caller read. When it
//! is another one the save stops, so nobody else's work is overwritten.
//!
//! Where the folder refuses the temporary file or the rename (a writable file in a read-only
//! folder, a file mounted into a container, some network shares), the old version and the new one
//! are first stored and flushed beside each other, and then the file is overwritten in place. If
//! that fails halfway, both copies stay and the error says where they are. Every other failure
//! leaves the file as it was and nothing beside it.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use craft_atomic::{AtomicFs, NewFilePermissions, RealFs, RenameRetry, WriteOptions};

use crate::endings::with_ending;
use crate::error::sentence;
use crate::stamp::{Look, read_block};
use crate::{Encoding, FileError, LineEnding, Stamp, stamp};

/// How [`save`] writes a file.
#[derive(Clone, Debug, Default)]
pub struct SaveOptions {
    /// The encoding to write, with or without a byte order mark.
    pub encoding: Encoding,
    /// The ending every line gets.
    pub line_ending: LineEnding,
    /// The version the text came from. When the file holds other bytes now, the save stops with
    /// [`FileError::ChangedOnDisk`]. A file that was only touched does not count as changed, and
    /// one that was deleted is written again. `None` overwrites whatever is there.
    pub expect: Option<Stamp>,
}

/// Writes `text` to `path` and returns the version of the file now on disk, for the next save's
/// [`SaveOptions::expect`]. On an error the file is as it was.
pub fn save(path: &Path, text: &str, options: &SaveOptions) -> Result<Stamp, FileError> {
    write_bytes(path, &encode(text, &options.encoding, options.line_ending)?, options.expect.as_ref())
}

/// The bytes [`save`] writes for `text`.
pub fn encode<'a>(text: &'a str, encoding: &Encoding, line_ending: LineEnding) -> Result<Cow<'a, [u8]>, FileError> {
    match with_ending(text, line_ending) {
        Cow::Borrowed(text) => encoding.encode(text),
        Cow::Owned(text) => encoding.encode(&text).map(|bytes| Cow::Owned(bytes.into_owned())),
    }
}

/// [`save`] for bytes that are ready to be written. New files get the usual permissions.
pub fn write_bytes(path: &Path, bytes: &[u8], expect: Option<&Stamp>) -> Result<Stamp, FileError> {
    #[cfg(target_family = "wasm")]
    return crate::memory::write_file(&mut crate::memory::shared(), path, bytes, expect);
    #[cfg(not(target_family = "wasm"))]
    write_with(&RealFs, path, bytes, expect, document())
}

/// Writes a file of the app's own: a new one is readable by this user only.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<Stamp, FileError> {
    #[cfg(target_family = "wasm")]
    return crate::memory::write_file(&mut crate::memory::shared(), path, bytes, None);
    #[cfg(not(target_family = "wasm"))]
    write_with(&RealFs, path, bytes, None, WriteOptions::default().with_new_file_permissions(NewFilePermissions::Private))
}

/// How the user's files are written: in place where there is no other way.
fn document() -> WriteOptions {
    WriteOptions::default().with_copy_when_refused(true)
}

/// Removes the temporary files that saves interrupted by a crash left in `dir` an hour ago or
/// earlier, and returns how many there were. Subfolders are not searched.
pub fn sweep_leftovers(dir: &Path) -> usize {
    craft_atomic::sweep_temp_files(dir, Duration::from_secs(60 * 60)).unwrap_or(0)
}

fn write_with(system: &dyn AtomicFs, path: &Path, bytes: &[u8], expect: Option<&Stamp>, options: WriteOptions) -> Result<Stamp, FileError> {
    if path.as_os_str().as_encoded_bytes().last().is_some_and(|&b| std::path::is_separator(char::from(b))) {
        return Err(FileError::NotAFile);
    }
    // A rename would replace a folder's link, a device or a pipe with a file.
    let existing = match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Some(meta),
        Ok(_) => return Err(FileError::NotAFile),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if existing.is_none() && !folder_exists(path) {
        return Err(FileError::NotFound);
    }
    let guard = Guard { expect, seen: Cell::new(None) };
    guard.check(path)?;

    let steps = Steps::new(system, path, bytes, &guard, existing.as_ref());
    let written = options.atomic_write_with_custom(&steps, RenameRetry::platform(), path, |file| {
        file.write_all(bytes)?;
        // Writing a large file takes a while.
        guard.check(path).map_err(|e| steps.stop(e))
    });
    drop(steps.turn.take());
    match written {
        Ok(()) => {}
        // The new version is in place; only the folder could not be flushed after it.
        Err(e) if craft_atomic::written_but_not_flushed(&e) => log::warn!("{e}"),
        Err(e) => return Err(steps.failed(&e)),
    }
    let meta = match steps.placed.take() {
        Some(meta) => meta,
        None => written_whole(path, bytes)?,
    };
    Ok(Stamp::of(bytes, &meta))
}

/// Whether the folder `path` is to be written in exists. A link to a missing file may name a file
/// in another folder; the write finds out.
fn folder_exists(path: &Path) -> bool {
    let is_link = fs::symlink_metadata(path).is_ok();
    is_link || path.parent().is_some_and(|dir| dir.as_os_str().is_empty() || dir.is_dir())
}

/// Stops a save when the file is not the version the caller read.
struct Guard<'a> {
    expect: Option<&'a Stamp>,
    /// How the file looked when its bytes were last compared: while it looks the same, they need
    /// not be read again. `None` while a change could go unseen that way.
    seen: Cell<Option<Look>>,
}

impl Guard<'_> {
    fn check(&self, path: &Path) -> Result<(), FileError> {
        let Some(expect) = self.expect else { return Ok(()) };
        let meta = match fs::metadata(path) {
            // Deleted meanwhile: there is no other version to lose.
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            found => found?,
        };
        let look = Look::of(&meta);
        if self.seen.get() == Some(look) {
            return Ok(());
        }
        if meta.len() != expect.size() || !stamp(path)?.same_content(expect) {
            return Err(FileError::ChangedOnDisk);
        }
        self.seen.set(Some(look).filter(Look::tells_changes));
        Ok(())
    }
}

/// Held from the last check until the new version is in its place. Without it two saves of this process
/// could both find the version they expect, and the later one would undo the earlier one.
static TURN: Mutex<()> = Mutex::new(());

fn wait_for_turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The file system as one save uses it: `system`, with the checks around the rename, with the
/// refusals that are no reason to fail, and with a list of what has to go when the save fails.
struct Steps<'a> {
    system: &'a dyn AtomicFs,
    path: &'a Path,
    bytes: &'a [u8],
    guard: &'a Guard<'a>,
    existing: Option<&'a Metadata>,
    /// [`TURN`], while the target is overwritten in place.
    turn: RefCell<Option<MutexGuard<'static, ()>>>,
    /// Why this save was stopped by one of its own checks.
    stopped: RefCell<Option<FileError>>,
    /// The files created beside the target: the temporary one and, once the target is about to be
    /// overwritten in place, the copies of the new version and the old one.
    made: RefCell<Vec<PathBuf>>,
    /// How many files were created and not flushed yet.
    unflushed: Cell<usize>,
    /// The temporary file was flushed.
    staged: Cell<bool>,
    /// The target itself was created or overwritten in place.
    overwritten: Cell<bool>,
    /// The new file's metadata, taken before the rename, which keeps it: whatever another program
    /// does to the file afterwards is not this version.
    placed: Cell<Option<Metadata>>,
}

impl<'a> Steps<'a> {
    fn new(system: &'a dyn AtomicFs, path: &'a Path, bytes: &'a [u8], guard: &'a Guard<'a>, existing: Option<&'a Metadata>) -> Steps<'a> {
        Steps {
            system,
            path,
            bytes,
            guard,
            existing,
            turn: RefCell::default(),
            stopped: RefCell::default(),
            made: RefCell::default(),
            unflushed: Cell::new(0),
            staged: Cell::new(false),
            overwritten: Cell::new(false),
            placed: Cell::new(None),
        }
    }

    /// When an administrator saves another user's file, the new file is that user's again.
    fn keep_owner(&self, file: &File) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(replaced) = self.existing {
            use std::os::unix::fs::{MetadataExt, fchown};
            let permissions = file.metadata()?.permissions();
            // Only the administrator may give a file away; for anyone else it becomes their own.
            let _ = fchown(file, Some(replaced.uid()), None);
            if file.metadata()?.permissions() != permissions {
                // Giving it away cleared the set-user-ID and set-group-ID bits.
                self.set_permissions(file, permissions)?;
            }
        }
        #[cfg(not(unix))]
        let _ = file;
        Ok(())
    }

    /// Remembers `why`. The returned error is of a kind that is neither tried again nor followed
    /// by a copy in place.
    fn stop(&self, why: FileError) -> io::Error {
        let error = io::Error::new(io::ErrorKind::NotFound, why.to_string());
        self.stopped.replace(Some(why));
        error
    }

    /// Remembers a file that was just created at `path`.
    fn created(&self, path: &Path) {
        self.unflushed.set(self.unflushed.get() + 1);
        let mut made = self.made.borrow_mut();
        // The first is the temporary file. The copies have its name with another extension, and
        // what has another name is the target.
        if made.first().is_none_or(|first| first.file_stem() == path.file_stem()) {
            made.push(path.to_owned());
        } else {
            self.overwritten.set(true);
        }
    }

    /// The error for the user after the save failed with `e`. Unless the target was changed, the
    /// files beside it are removed: `craft_atomic` leaves the temporary one where a file's number
    /// changes once something is written to it (FAT and exFAT), and the copies wherever the save
    /// stops after they were made.
    fn failed(&self, e: &io::Error) -> FileError {
        let stopped = self.stopped.take();
        let made = self.made.take();
        let copied = made.len() > 1;
        let looks_the_same = || fs::metadata(self.path).ok().map(|meta| Look::of(&meta)) == self.existing.map(Look::of);
        let unchanged = stopped.is_some() || !copied || (!self.overwritten.get() && (self.existing.is_none() || looks_the_same()));
        if !unchanged {
            // The message says where both versions are.
            return FileError::Io(sentence(&e.to_string()));
        }
        for file in made {
            let _ = self.system.remove(&file);
        }
        if let Some(why) = stopped {
            return why;
        }
        // Another program's version came in while this one was being prepared, and a step stumbled
        // over it before the next check did.
        if let Err(changed @ FileError::ChangedOnDisk) = self.guard.check(self.path) {
            return changed;
        }
        use io::ErrorKind::{InvalidFilename, NotADirectory, NotFound, PermissionDenied, QuotaExceeded, ReadOnlyFilesystem, StorageFull};
        match e.kind() {
            kind @ (InvalidFilename | NotADirectory | NotFound | PermissionDenied | QuotaExceeded | ReadOnlyFilesystem | StorageFull) => {
                io::Error::from(kind).into()
            }
            // The message would lead to copies that are gone.
            _ if copied => FileError::Io("The file could not be overwritten, and its folder takes no new one. It was not changed.".into()),
            _ => FileError::Io(sentence(&e.to_string())),
        }
    }
}

impl AtomicFs for Steps<'_> {
    fn create_new(&self, path: &Path, permissions: NewFilePermissions) -> io::Result<File> {
        self.system.create_new(path, permissions).inspect(|_| self.created(path))
    }

    fn create_new_keeping(&self, path: &Path, permissions: NewFilePermissions, keep: Option<&Metadata>) -> io::Result<File> {
        self.system.create_new_keeping(path, permissions, keep).inspect(|_| self.created(path))
    }

    fn sync(&self, file: &File) -> io::Result<()> {
        // The first file flushed is the temporary one.
        if !self.staged.replace(true) {
            self.keep_owner(file)?;
        }
        match self.unflushed.get().checked_sub(1) {
            Some(left) => self.unflushed.set(left),
            // Every file this save created is flushed: this is the target.
            None => self.overwritten.set(true),
        }
        or_plain_fsync(self.system.sync(file), file)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        keep_flags(from, self.existing);
        let meta = written_whole(from, self.bytes).map_err(|e| self.stop(e))?;
        let turn = self.turn.take().unwrap_or_else(wait_for_turn);
        if cfg!(windows) {
            // It has no number that tells one file from another at the same name, and its clock ticks so
            // slowly that two versions can have the same time: the last check reads the bytes again.
            self.guard.seen.set(None);
        }
        self.guard.check(to).map_err(|e| self.stop(e))?;
        self.system.rename(from, to)?;
        drop(turn);
        self.placed.set(Some(meta));
        Ok(())
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.system.hard_link(from, to).inspect(|()| self.made.borrow_mut().push(to.to_owned()))
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.system.remove(path)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        // Before the target is overwritten in place, the folders of both copies are flushed: the
        // last moment to notice another program's change. The target is locked by now, and Windows
        // lets nobody read a locked file: there the copy of the old version is what it holds.
        let about_to_overwrite = self.made.borrow().len() > 1 && !self.overwritten.get();
        if about_to_overwrite {
            self.turn.borrow_mut().get_or_insert_with(wait_for_turn);
            let made = self.made.borrow();
            let old = made.iter().find(|copy| cfg!(windows) && copy.extension().is_some_and(|extension| extension == "old"));
            let held = if cfg!(windows) { old.map(PathBuf::as_path) } else { Some(self.path) };
            held.map_or(Ok(()), |held| self.guard.check(held)).map_err(|e| self.stop(e))?;
        }
        self.system.sync_dir(dir)
    }

    fn set_permissions(&self, file: &File, permissions: Permissions) -> io::Result<()> {
        match self.system.set_permissions(file, permissions) {
            // Shares without Unix permissions refuse to set them; there are none to keep.
            Err(e) if not_supported(&e) => Ok(()),
            set => set,
        }
    }

    #[cfg(unix)]
    fn set_group(&self, file: &File, gid: u32) -> io::Result<()> {
        self.system.set_group(file, gid)
    }
}

/// The metadata of the file at `path`, once it is certain that it holds exactly `bytes`.
fn written_whole(path: &Path, bytes: &[u8]) -> Result<Metadata, FileError> {
    let meta = fs::metadata(path)?;
    let damaged = || FileError::Io("The file was not written correctly: the disk returned something else than what was saved.".into());
    if meta.len() != bytes.len() as u64 {
        return Err(damaged());
    }
    let mut file = match File::open(path) {
        // A file whose permissions let its owner write but not read.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Ok(meta),
        opened => opened?,
    };
    let mut block = vec![0u8; 64 * 1024];
    for expected in bytes.chunks(block.len()) {
        let read = read_block(&mut file, &mut block)?;
        if block.get(..read) != Some(expected) {
            return Err(damaged());
        }
    }
    Ok(meta)
}

/// Gives the new file at `path` the flags of the one it replaces that a user sets: hidden from
/// Finder, and left out of dumps. The standard library can read them but not set them, so the
/// system's tool does, for the few files that have any.
fn keep_flags(path: &Path, replaced: Option<&Metadata>) {
    #[cfg(target_os = "macos")]
    if let Some(replaced) = replaced {
        const NODUMP: u32 = 0x1;
        const HIDDEN: u32 = 0x8000;
        let flags = std::os::macos::fs::MetadataExt::st_flags(replaced) & (NODUMP | HIDDEN);
        if flags != 0 {
            let set = std::process::Command::new("/usr/bin/chflags").arg(format!("{flags:o}")).arg(path).output();
            if !set.is_ok_and(|done| done.status.success()) {
                log::warn!("{}: the hidden flag could not be kept", path.display());
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (path, replaced);
}

/// `full`, the result of a full flush of `file`. Some Apple file systems answer one with `EINVAL`;
/// a plain `fsync` does then, as it does for the other refusals [`craft_atomic::sync_file`] knows.
fn or_plain_fsync(full: io::Result<()>, file: &File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        const EINVAL: i32 = 22;
        if full.as_ref().is_err_and(|e| e.raw_os_error() == Some(EINVAL)) {
            return rustix::fs::fsync(file).map_err(io::Error::from);
        }
    }
    let _ = file;
    full
}

/// What file systems without permissions answer when some are set: `ENOTSUP` and `EOPNOTSUPP`, which
/// the standard library does not count as `Unsupported`, and on Linux `ENOTTY`, the answer of kio-fuse.
const NO_PERMISSIONS: &[i32] = if cfg!(target_os = "linux") {
    &[95, 25]
} else if cfg!(unix) {
    &[45, 102]
} else {
    &[]
};

fn not_supported(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Unsupported || e.raw_os_error().is_some_and(|code| NO_PERMISSIONS.contains(&code))
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
