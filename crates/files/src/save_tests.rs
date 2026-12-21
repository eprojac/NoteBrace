// Adapted from WordCraft (crates/engine/src/io/safe_save.rs), Copyright (c) 2026 ArtCraft Team and
// the WordCraft contributors, MIT OR Apache-2.0.

use std::path::PathBuf;

use super::*;
use crate::load;

struct Scratch {
    dir: tempfile::TempDir,
    path: PathBuf,
}

/// A folder with one file, `notes.txt`.
fn scratch(bytes: &[u8]) -> Scratch {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    fs::write(&path, bytes).unwrap();
    Scratch { dir, path }
}

impl Scratch {
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

/// [`write_bytes`] on another file system.
fn write(system: &dyn AtomicFs, path: &Path, bytes: &[u8], expect: Option<&Stamp>) -> Result<Stamp, FileError> {
    write_with(system, path, bytes, expect, document())
}

fn expecting(stamp: &Stamp) -> SaveOptions {
    SaveOptions { expect: Some(stamp.clone()), line_ending: LineEnding::Unix, ..SaveOptions::default() }
}

/// The real file system, with a step that fails or something that happens meanwhile.
#[derive(Default)]
struct Faulty {
    /// The folder that takes no new files.
    refuses_new_in: Option<PathBuf>,
    /// Whether new files refuse what is written to them.
    refuses_bytes: bool,
    /// Whether a file gets another number once it was written, as on FAT and exFAT.
    changes_numbers: bool,
    /// The error every rename gives.
    rename: Option<i32>,
    /// The error every flush of a file gives.
    sync: Option<i32>,
    /// The error this flush of a file gives; the first is 1.
    nth_sync: Option<(usize, i32)>,
    /// The error every change of permissions gives.
    permissions: Option<i32>,
    /// The error every flush of a folder gives.
    sync_dir: Option<i32>,
    /// What another program does while a file is flushed.
    meanwhile: Option<Box<dyn Fn()>>,
    /// What another program does when the rename is tried.
    at_rename: Option<Box<dyn Fn()>>,
    syncs: Cell<usize>,
    created: RefCell<Vec<PathBuf>>,
}

fn fault(code: Option<i32>) -> io::Result<()> {
    code.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
}

impl AtomicFs for Faulty {
    fn create_new(&self, path: &Path, permissions: NewFilePermissions) -> io::Result<File> {
        if self.refuses_new_in.as_deref().is_some_and(|dir| path.parent() == Some(dir)) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let file = RealFs.create_new(path, permissions)?;
        self.created.borrow_mut().push(path.to_owned());
        if self.refuses_bytes { File::open(path) } else { Ok(file) }
    }
    fn sync(&self, file: &File) -> io::Result<()> {
        if let Some(meanwhile) = &self.meanwhile {
            meanwhile();
        }
        if self.changes_numbers {
            let path = self.created.borrow().last().unwrap().clone();
            let other = path.with_extension("other");
            fs::copy(&path, &other).and_then(|_| fs::rename(&other, &path)).unwrap();
        }
        self.syncs.set(self.syncs.get() + 1);
        fault(self.nth_sync.filter(|(nth, _)| *nth == self.syncs.get()).map(|(_, code)| code))?;
        fault(self.sync).and_then(|()| RealFs.sync(file))
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if let Some(at_rename) = &self.at_rename {
            at_rename();
        }
        fault(self.rename).and_then(|()| RealFs.rename(from, to))
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.hard_link(from, to)
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        RealFs.remove(path)
    }
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        fault(self.sync_dir).and_then(|()| RealFs.sync_dir(dir))
    }
    fn set_permissions(&self, file: &File, perms: Permissions) -> io::Result<()> {
        fault(self.permissions).and_then(|()| RealFs.set_permissions(file, perms))
    }
    #[cfg(unix)]
    fn set_group(&self, file: &File, gid: u32) -> io::Result<()> {
        RealFs.set_group(file, gid)
    }
}

impl Faulty {
    /// The files this save created that are still there, the saved one left out.
    fn left(&self, saved: &Path) -> Vec<PathBuf> {
        let mut paths = self.created.borrow().clone();
        // Not created but linked or renamed: names the temporary file had later.
        paths.extend(
            paths.first().into_iter().flat_map(|first| ["new", "other"].map(|extension| first.with_extension(extension))).collect::<Vec<_>>(),
        );
        paths.retain(|path| path != saved && path.exists());
        paths.sort();
        paths.dedup();
        paths
    }
}

const EIO: i32 = if cfg!(windows) { 1117 } else { 5 };
const EBUSY: i32 = if cfg!(windows) { 170 } else { 16 };
const ENOSPC: i32 = if cfg!(windows) { 112 } else { 28 };
#[cfg(unix)]
const ENOTSUP: i32 = if cfg!(target_os = "linux") { 95 } else { 45 };

#[test]
fn what_was_saved_is_what_is_loaded() {
    for encoding in Encoding::all() {
        for line_ending in LineEnding::ALL {
            let s = scratch(b"old");
            let options = SaveOptions { encoding: encoding.clone(), line_ending: *line_ending, expect: None };
            let stamp = save(&s.path, "one\ntwo\n\nlast line without a newline", &options).unwrap();
            let loaded = load(&s.path, Some(encoding)).unwrap();
            assert_eq!(loaded.text, "one\ntwo\n\nlast line without a newline", "{encoding}");
            assert_eq!((&loaded.encoding, loaded.line_ending), (encoding, *line_ending));
            assert_eq!(loaded.stamp, stamp, "{encoding}");
            assert_eq!(s.names(), ["notes.txt"]);
        }
    }
}

#[test]
fn loading_and_saving_without_an_edit_gives_the_same_bytes() {
    let files: &[&[u8]] = &[
        b"",
        b"\n",
        b"no newline at the end",
        b"a\r\nb\r\n",
        b"a\rb\r",
        "\u{FEFF}with a mark\n".as_bytes(),
        b"\xFF\xFEa\0\r\0\n\0",
        b"\xFE\xFF\0a\0\n",
        b"h\0i\0 \0y\0o\0u\0\n\0",
        b"\xCF\xF0\xE8\xE2\xE5\xF2, \xEC\xE8\xF0!\r\n",
        "e\u{301} 👩‍💻 漢字\n".as_bytes(),
    ];
    for bytes in files {
        let s = scratch(bytes);
        let loaded = load(&s.path, None).unwrap();
        let options = SaveOptions { encoding: loaded.encoding, line_ending: loaded.line_ending, expect: Some(loaded.stamp) };
        save(&s.path, &loaded.text, &options).unwrap();
        assert_eq!(fs::read(&s.path).unwrap(), *bytes);
    }
}

#[test]
fn a_new_file_is_created_and_its_stamp_allows_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("νοωυή φαήλ 漢字.txt");
    let first = save(&path, "one\n", &SaveOptions::default()).unwrap();
    let second = save(&path, "two\n", &expecting(&first)).unwrap();
    assert!(!second.same_content(&first));
    assert_eq!(fs::read_to_string(&path).unwrap(), "two\n");
    assert_eq!(save(&path, "three", &expecting(&first)), Err(FileError::ChangedOnDisk));
}

#[test]
fn a_file_changed_since_it_was_read_is_not_overwritten() {
    let s = scratch(b"mine");
    let read = load(&s.path, None).unwrap().stamp;
    fs::write(&s.path, "hers").unwrap();
    assert_eq!(save(&s.path, "mine, edited", &expecting(&read)), Err(FileError::ChangedOnDisk));
    assert_eq!(fs::read(&s.path).unwrap(), b"hers");
    assert_eq!(s.names(), ["notes.txt"]);
    // Told to overwrite, it does.
    save(&s.path, "mine, edited", &SaveOptions::default()).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"mine, edited");
}

#[test]
fn every_check_before_a_save_sees_another_version_also_after_one_that_found_none() {
    let s = scratch(b"mine");
    let mine = stamp(&s.path).unwrap();
    // Only what was left alone for a moment need not be read again.
    std::thread::sleep(Duration::from_millis(100));
    let guard = Guard { expect: Some(&mine), seen: Cell::new(None) };
    for _ in 0..3 {
        assert_eq!(guard.check(&s.path), Ok(()));
        assert!(guard.seen.get().is_some());
    }
    fs::write(&s.path, "hers").unwrap();
    assert_eq!(guard.check(&s.path), Err(FileError::ChangedOnDisk));
}

#[test]
fn a_file_that_was_touched_or_deleted_is_written() {
    let s = scratch(b"mine");
    let read = load(&s.path, None).unwrap().stamp;
    File::options().write(true).open(&s.path).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    let saved = save(&s.path, "edited", &expecting(&read)).unwrap();
    fs::remove_file(&s.path).unwrap();
    save(&s.path, "edited again", &expecting(&saved)).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited again");
}

#[test]
fn a_change_made_while_the_new_version_was_being_written_stops_the_save() {
    let s = scratch(b"mine");
    let read = load(&s.path, None).unwrap().stamp;
    let guard = Guard { expect: Some(&read), seen: Cell::new(None) };
    guard.check(&s.path).unwrap();
    // Same length, and the old modified time put back: only the bytes and the change time tell. Where
    // the standard library does not give the change time, the modified time has to differ.
    let time = fs::metadata(&s.path).unwrap().modified().unwrap() + Duration::from_secs(if cfg!(unix) { 0 } else { 1 });
    fs::write(&s.path, "hers").unwrap();
    File::options().write(true).open(&s.path).unwrap().set_modified(time).unwrap();
    assert_eq!(guard.check(&s.path), Err(FileError::ChangedOnDisk));
}

#[test]
fn the_last_check_is_made_right_before_the_rename() {
    let s = scratch(b"mine");
    let read = load(&s.path, None).unwrap().stamp;
    let path = s.path.clone();
    let meanwhile = Box::new(move || fs::write(&path, "somebody else's work").unwrap());
    let saved = write(&Faulty { meanwhile: Some(meanwhile), ..Faulty::default() }, &s.path, b"mine, edited", Some(&read));
    assert_eq!(saved, Err(FileError::ChangedOnDisk));
    assert_eq!(fs::read(&s.path).unwrap(), b"somebody else's work");
    assert_eq!(s.names(), ["notes.txt"]);
}

#[test]
fn a_character_the_encoding_lacks_leaves_the_file_alone() {
    let s = scratch(b"old");
    let options = SaveOptions { encoding: Encoding::WINDOWS_1252, ..SaveOptions::default() };
    assert!(matches!(save(&s.path, "漢", &options), Err(FileError::CannotEncode { character: '漢', .. })));
    assert_eq!(fs::read(&s.path).unwrap(), b"old");
}

#[test]
fn another_hard_link_keeps_the_old_text() {
    let s = scratch(b"original");
    let alias = s.dir.path().join("alias.txt");
    fs::hard_link(&s.path, &alias).unwrap();
    save(&s.path, "replaced", &SaveOptions::default()).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"replaced");
    assert_eq!(fs::read(&alias).unwrap(), b"original");
    assert_eq!(s.names(), ["alias.txt", "notes.txt"]);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_stays_a_link_and_its_file_is_written() {
    let s = scratch(b"original");
    let elsewhere = tempfile::tempdir().unwrap();
    let link = elsewhere.path().join("link.txt");
    std::os::unix::fs::symlink(&s.path, &link).unwrap();
    let read = load(&link, None).unwrap().stamp;
    save(&link, "through the link", &expecting(&read)).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&s.path).unwrap(), b"through the link");
    // A link whose file does not exist yet creates it.
    let dangling = elsewhere.path().join("dangling.txt");
    std::os::unix::fs::symlink(s.dir.path().join("new.txt"), &dangling).unwrap();
    save(&dangling, "created", &SaveOptions::default()).unwrap();
    assert_eq!(s.names(), ["new.txt", "notes.txt"]);
}

#[cfg(unix)]
#[test]
fn a_replaced_file_keeps_its_mode_and_a_new_one_gets_the_usual_one() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let s = scratch(b"#!/bin/sh\n");
    for kept in [0o755, 0o640, 0o600, 0o666, 0o4755, 0o2755] {
        fs::set_permissions(&s.path, Permissions::from_mode(kept)).unwrap();
        save(&s.path, "#!/bin/sh\necho\n", &SaveOptions::default()).unwrap();
        assert_eq!(mode(&s.path), kept, "{kept:o}");
    }
    let usual = s.dir.path().join("usual");
    fs::write(&usual, "").unwrap();
    let new = s.dir.path().join("new");
    save(&new, "text", &SaveOptions::default()).unwrap();
    assert_eq!(mode(&new), mode(&usual));
}

#[cfg(unix)]
#[test]
fn a_file_keeps_its_group() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
    let s = scratch(b"original");
    let own = fs::metadata(&s.path).unwrap().gid();
    let groups = std::process::Command::new("id").arg("-G").output().unwrap();
    let groups = String::from_utf8(groups.stdout).unwrap();
    // Somebody who is in one group only cannot give a file another one.
    let Some(other) = groups.split_whitespace().map(|id| id.parse().unwrap()).find(|id| *id != own) else { return };
    chown(&s.path, None, Some(other)).unwrap();
    fs::set_permissions(&s.path, Permissions::from_mode(0o660)).unwrap();
    save(&s.path, "edited", &SaveOptions::default()).unwrap();
    let meta = fs::metadata(&s.path).unwrap();
    assert_eq!((meta.gid(), meta.mode() & 0o777), (other, 0o660));
}

#[cfg(unix)]
#[test]
fn a_file_its_owner_may_write_but_not_read_takes_the_save() {
    use std::os::unix::fs::PermissionsExt;
    let s = scratch(b"original");
    fs::set_permissions(&s.path, Permissions::from_mode(0o200)).unwrap();
    save(&s.path, "edited", &SaveOptions::default()).unwrap();
    assert_eq!(fs::metadata(&s.path).unwrap().permissions().mode() & 0o777, 0o200);
    fs::set_permissions(&s.path, Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
    assert_eq!(s.names(), ["notes.txt"]);
}

#[cfg(target_os = "macos")]
#[test]
fn extended_attributes_and_the_creation_date_are_kept() {
    let s = scratch(b"original");
    let value = b"tagged";
    rustix::fs::setxattr(&s.path, "com.example.notebrace", value, rustix::fs::XattrFlags::empty()).unwrap();
    let created = fs::metadata(&s.path).unwrap().created().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    save(&s.path, "edited", &SaveOptions::default()).unwrap();
    let mut found = [0u8; 16];
    let len = rustix::fs::getxattr(&s.path, "com.example.notebrace", &mut found).unwrap();
    assert_eq!(&found[..len], value);
    assert_eq!(fs::metadata(&s.path).unwrap().created().unwrap(), created);
}

#[cfg(target_os = "macos")]
#[test]
fn a_hidden_file_stays_hidden() {
    use std::os::macos::fs::MetadataExt;
    let s = scratch(b"original");
    let hidden = std::process::Command::new("/usr/bin/chflags").arg("hidden,nodump").arg(&s.path).status().unwrap();
    let before = fs::metadata(&s.path).unwrap().st_flags();
    assert!(hidden.success() && before & 0x8001 == 0x8001);
    let saved = save(&s.path, "edited", &SaveOptions::default()).unwrap();
    assert_eq!(fs::metadata(&s.path).unwrap().st_flags() & 0x8001, 0x8001);
    assert_eq!(saved, stamp(&s.path).unwrap());
    // Where it cannot be hidden the text still counts, and the log has the rest.
    keep_flags(&s.dir.path().join("gone"), fs::metadata(&s.path).ok().as_ref());
    assert_eq!(s.names(), ["notes.txt"]);
}

#[cfg(unix)]
#[test]
fn a_read_only_file_is_denied_and_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let s = scratch(b"original");
    fs::set_permissions(&s.path, Permissions::from_mode(0o444)).unwrap();
    // Root may write it anyway.
    if File::options().write(true).open(&s.path).is_err() {
        assert_eq!(save(&s.path, "edited", &SaveOptions::default()), Err(FileError::Denied));
        assert_eq!(fs::read(&s.path).unwrap(), b"original");
        assert_eq!(s.names(), ["notes.txt"]);
    }
}

#[test]
fn folders_and_missing_folders_are_refused() {
    let s = scratch(b"");
    assert_eq!(save(s.dir.path(), "x", &SaveOptions::default()), Err(FileError::NotAFile));
    assert_eq!(save(&s.dir.path().join("no/such/file"), "x", &SaveOptions::default()), Err(FileError::NotFound));
    assert_eq!(s.names(), ["notes.txt"]);
}

#[cfg(unix)]
#[test]
fn a_device_is_never_replaced_by_a_file() {
    assert_eq!(save(Path::new("/dev/null"), "x", &SaveOptions::default()), Err(FileError::NotAFile));
}

#[test]
fn a_folder_that_refuses_the_temporary_file_still_takes_the_save() {
    let s = scratch(b"a rather long original text");
    let read = stamp(&s.path).unwrap();
    let faulty = Faulty { refuses_new_in: Some(s.dir.path().to_path_buf()), ..Faulty::default() };
    let saved = write(&faulty, &s.path, b"edited", Some(&read)).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
    assert_eq!(saved, stamp(&s.path).unwrap());
    assert_eq!(s.names(), ["notes.txt"], "no copies are left behind");
}

#[cfg(unix)]
#[test]
fn a_writable_file_in_a_read_only_folder_is_written_in_place() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let s = scratch(b"original");
    let alias = s.dir.path().join("alias.txt");
    fs::hard_link(&s.path, &alias).unwrap();
    let read = stamp(&s.path).unwrap();
    let before = fs::metadata(&s.path).unwrap().ino();
    let lock = |mode| fs::set_permissions(s.dir.path(), Permissions::from_mode(mode)).unwrap();
    lock(0o555);
    // Root may create files there anyway.
    let refuses = fs::write(s.dir.path().join("probe"), "").is_err();
    // Writing in place would change the other name's file too, so that is refused.
    let linked = save(&s.path, "edited", &expecting(&read));
    lock(0o755);
    fs::remove_file(&alias).unwrap();
    lock(0o555);
    let alone = save(&s.path, "edited", &expecting(&read));
    let again = save(&s.path, "stale", &expecting(&read));
    let new = save(&s.dir.path().join("new.txt"), "x", &SaveOptions::default());
    lock(0o755);
    if refuses {
        assert_eq!(linked, Err(FileError::Denied));
        assert_eq!(alone, stamp(&s.path));
        assert_eq!(fs::metadata(&s.path).unwrap().ino(), before);
        assert_eq!(again, Err(FileError::ChangedOnDisk));
        assert_eq!(new, Err(FileError::Denied));
        assert_eq!(fs::read(&s.path).unwrap(), b"edited");
        assert_eq!(s.names(), ["notes.txt"]);
    }
}

#[test]
fn a_file_system_that_cannot_rename_still_takes_the_save() {
    let s = scratch(b"original");
    let saved = write(&Faulty { rename: Some(EBUSY), ..Faulty::default() }, &s.path, b"edited", None).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
    assert_eq!(saved, stamp(&s.path).unwrap());
    assert_eq!(s.names(), ["notes.txt"]);
    // A new file too.
    let new = s.dir.path().join("new.txt");
    write(&Faulty { rename: Some(EBUSY), ..Faulty::default() }, &new, b"created", None).unwrap();
    assert_eq!(fs::read(&new).unwrap(), b"created");
    assert_eq!(s.names(), ["new.txt", "notes.txt"]);
}

#[test]
fn a_save_that_fails_leaves_the_old_version_and_nothing_beside_it() {
    let none = Faulty::default;
    let in_place = || Faulty { rename: Some(EBUSY), ..none() };
    let cases: [(&str, Faulty, &str); 9] = [
        ("the disk takes no more", Faulty { refuses_bytes: true, ..none() }, if cfg!(windows) { "Permission denied" } else { "Cannot save" }),
        ("the disk is full at the end", Faulty { sync: Some(ENOSPC), ..none() }, "The disk is full."),
        ("the disk breaks", Faulty { sync: Some(EIO), ..none() }, "Cannot save"),
        ("on FAT", Faulty { sync: Some(EIO), changes_numbers: cfg!(unix), ..none() }, "Cannot save"),
        ("on FAT, not renamed", Faulty { rename: Some(ENOSPC), changes_numbers: cfg!(unix), ..none() }, "The disk is full."),
        ("the rename fails", Faulty { rename: Some(ENOSPC), ..none() }, "The disk is full."),
        ("no copy of the old version", Faulty { nth_sync: Some((2, EIO)), ..in_place() }, "It was not changed."),
        ("no space for the copy", Faulty { nth_sync: Some((2, ENOSPC)), ..in_place() }, "It was not changed."),
        ("the copies are not certain to last", Faulty { sync_dir: Some(EIO), ..in_place() }, "It was not changed."),
    ];
    for (what, faulty, message) in cases {
        let s = scratch(b"original");
        let error = write(&faulty, &s.path, b"edited", None).unwrap_err().to_string();
        assert!(error.contains(message), "{what}: {error}");
        assert_eq!(fs::read(&s.path).unwrap(), b"original", "{what}");
        assert_eq!(s.names(), ["notes.txt"], "{what}");
        if !message.starts_with("It was") {
            let new = s.dir.path().join("new.txt");
            faulty.syncs.set(0);
            write(&faulty, &new, b"created", None).unwrap_err();
            assert_eq!(s.names(), ["notes.txt"], "{what}, a new file");
        }
    }
}

#[test]
fn when_overwriting_in_place_breaks_off_both_versions_are_kept_and_named() {
    let s = scratch(b"original");
    // The temporary file, the copy of the old version, and then the file itself.
    let faulty = Faulty { rename: Some(EBUSY), nth_sync: Some((3, EIO)), ..Faulty::default() };
    let error = write(&faulty, &s.path, b"edited", None).unwrap_err().to_string();
    let left = faulty.left(&s.path);
    assert_eq!(left.len(), 2, "{error} {left:?}");
    for (extension, text) in [("new", "edited"), ("old", "original")] {
        let copy = left.iter().find(|path| path.extension().is_some_and(|e| e == extension)).unwrap();
        assert_eq!(fs::read_to_string(copy).unwrap(), text);
        assert!(error.contains(&copy.display().to_string()), "{error}");
        // On Windows the old version is in the folder for temporary files of the system, where it would
        // be in the way of a later test that gets the same number as a process.
        fs::remove_file(copy).unwrap();
    }
}

#[test]
fn a_change_made_meanwhile_is_kept_and_named_when_a_step_of_the_save_fails() {
    type Change = Box<dyn Fn()>;
    // The first three go on to overwrite the file in place, and find it changed just before that.
    let cases: [fn(&Path, Change) -> Faulty; 4] = [
        |dir, change| Faulty { refuses_new_in: Some(dir.to_owned()), meanwhile: Some(change), ..Faulty::default() },
        |_, change| Faulty { rename: Some(EBUSY), at_rename: Some(change), ..Faulty::default() },
        |_, change| Faulty { changes_numbers: cfg!(unix), meanwhile: Some(change), ..Faulty::default() },
        |_, change| Faulty { rename: Some(ENOSPC), at_rename: Some(change), ..Faulty::default() },
    ];
    for (case, faulty) in cases.into_iter().enumerate() {
        let s = scratch(b"mine");
        let read = load(&s.path, None).unwrap().stamp;
        // Once: while the file is locked to be overwritten, nobody can write to it on Windows.
        let (path, hers) = (s.path.clone(), Cell::new(Some("hers")));
        let faulty = faulty(s.dir.path(), Box::new(move || _ = hers.take().map(|hers| fs::write(&path, hers).unwrap())));
        assert_eq!(write(&faulty, &s.path, b"mine, edited", Some(&read)), Err(FileError::ChangedOnDisk), "{case}");
        assert_eq!(fs::read(&s.path).unwrap(), b"hers", "{case}");
        assert_eq!((s.names(), faulty.left(&s.path)), (vec!["notes.txt".to_owned()], Vec::new()), "{case}");
    }
}

#[test]
fn names_at_the_limit_are_saved_and_impossible_ones_refused() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    for name in ["n".repeat(255), "漢".repeat(85), ".".to_owned() + &"x".repeat(254)] {
        let first = save(&at(&name), "one", &SaveOptions::default()).unwrap();
        save(&at(&name), "two", &expecting(&first)).unwrap();
        assert_eq!(fs::read(at(&name)).unwrap(), b"two");
    }
    fs::write(at("file"), "").unwrap();
    for (name, refused) in [
        ("new/", FileError::NotAFile),
        ("file/", FileError::NotAFile),
        (".", FileError::NotAFile),
        ("file/below", FileError::NotFound),
        ("missing/file", FileError::NotFound),
    ] {
        assert_eq!(save(&at(name), "x", &SaveOptions::default()), Err(refused), "{name}");
    }
    for name in ["n".repeat(256), "a\0b".to_owned()] {
        let refused = save(&at(&name), "x", &SaveOptions::default());
        assert!(matches!(refused, Err(FileError::Io(_))) || crate::on_wine() && refused.is_err(), "{refused:?}");
    }
    assert_eq!(save(Path::new(""), "x", &SaveOptions::default()), Err(FileError::NotFound));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(at("missing/file"), at("dangling")).unwrap();
        assert_eq!(save(&at("dangling"), "x", &SaveOptions::default()), Err(FileError::NotFound));
        std::os::unix::fs::symlink(at("circle"), at("circle")).unwrap();
        assert!(matches!(save(&at("circle"), "x", &SaveOptions::default()), Err(FileError::Io(_))));
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), if cfg!(unix) { 6 } else { 4 });
}

#[cfg(unix)]
#[test]
fn a_share_without_permissions_takes_the_save_and_a_real_refusal_stops_it() {
    use std::os::unix::fs::PermissionsExt;
    let s = scratch(b"original");
    fs::set_permissions(&s.path, Permissions::from_mode(0o640)).unwrap();
    write(&Faulty { permissions: Some(ENOTSUP), ..Faulty::default() }, &s.path, b"edited", None).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
    fs::set_permissions(&s.path, Permissions::from_mode(0o640)).unwrap();
    assert!(write(&Faulty { permissions: Some(EIO), ..Faulty::default() }, &s.path, b"refused", None).is_err());
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
    assert_eq!(s.names(), ["notes.txt"]);
}

#[cfg(target_vendor = "apple")]
#[test]
fn a_refused_full_flush_becomes_a_plain_one() {
    let s = scratch(b"original");
    const EINVAL: i32 = 22;
    write(&Faulty { sync: Some(EINVAL), ..Faulty::default() }, &s.path, b"edited", None).unwrap();
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
}

#[test]
fn a_folder_that_cannot_be_flushed_is_still_a_save() {
    let s = scratch(b"original");
    let saved = write(&Faulty { sync_dir: Some(EIO), ..Faulty::default() }, &s.path, b"edited", None).unwrap();
    assert_eq!(saved, stamp(&s.path).unwrap());
    assert_eq!(fs::read(&s.path).unwrap(), b"edited");
}

#[test]
fn a_file_that_does_not_read_back_the_same_is_not_put_in_place() {
    let s = scratch(b"original");
    assert!(written_whole(&s.path, b"original").is_ok());
    for other in [&b"originaL"[..], b"original+", b"origina", b""] {
        assert!(matches!(written_whole(&s.path, other), Err(FileError::Io(_))));
    }
    let big = vec![7u8; 200_000];
    fs::write(&s.path, &big).unwrap();
    assert!(written_whole(&s.path, &big).is_ok());
    let mut wrong = big.clone();
    wrong[150_000] = 8;
    assert!(written_whole(&s.path, &wrong).is_err());
}

#[test]
fn leftovers_of_a_crash_are_swept_once_they_are_old() {
    let s = scratch(b"text");
    let old = s.dir.path().join(".notes.txt.4242-0.craft_tmp");
    let fresh = s.dir.path().join(".notes.txt.4242-1.craft_tmp");
    fs::write(&old, "half").unwrap();
    fs::write(&fresh, "half").unwrap();
    File::options().write(true).open(&old).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(7200)).unwrap();
    assert_eq!(sweep_leftovers(s.dir.path()), 1);
    assert_eq!(s.names(), [".notes.txt.4242-1.craft_tmp", "notes.txt"]);
    assert_eq!(sweep_leftovers(&s.dir.path().join("missing")), 0);
}

#[test]
fn two_saves_at_once_leave_one_whole_version() {
    let s = scratch(b"original");
    let versions: Vec<String> = (0..6).map(|i| format!("{i}").repeat(200_000)).collect();
    let saved: Vec<&String> = std::thread::scope(|scope| {
        let saves: Vec<_> = versions.iter().map(|version| (version, scope.spawn(|| save(&s.path, version, &SaveOptions::default())))).collect();
        let ends = saves.into_iter().map(|(version, save)| (version, save.join().unwrap()));
        ends.filter_map(|(version, end)| match end {
            Ok(_) => Some(version),
            // One that finds the file replaced between two of its steps says so, and has changed nothing.
            Err(e) => {
                assert!(e.to_string().contains("replaced while saving"), "{e}");
                None
            }
        })
        .collect()
    });
    let left = fs::read_to_string(&s.path).unwrap();
    assert!(saved.contains(&&left));
    assert_eq!(s.names(), ["notes.txt"]);
}

#[test]
fn of_two_saves_that_expect_the_same_version_only_one_succeeds() {
    let s = scratch(b"0");
    let count = || {
        let mut saved = 0;
        for _ in 0..40 {
            let read = load(&s.path, None).unwrap();
            let next = read.text.parse::<u32>().unwrap() + 1;
            match save(&s.path, &next.to_string(), &expecting(&read.stamp)) {
                Ok(_) => saved += 1,
                Err(e) => assert_eq!(e, FileError::ChangedOnDisk),
            }
        }
        saved
    };
    let saved: u32 = std::thread::scope(|scope| [(); 4].map(|()| scope.spawn(count)).into_iter().map(|thread| thread.join().unwrap()).sum());
    assert_eq!(load(&s.path, None).unwrap().text, saved.to_string());
    assert_eq!(s.names(), ["notes.txt"]);
}
