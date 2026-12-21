//! Creating, renaming, duplicating and trashing files and folders.
//!
//! None of these ever replaces something that is already there, and each returns the path of what
//! it made.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::FileError;
use crate::names::{joined, split};

mod trash;

pub use trash::trash;

/// Creates an empty file. Folders that are missing above it are created.
pub fn create_file(path: &Path) -> Result<PathBuf, FileError> {
    below_new_folders(path, || File::options().write(true).create_new(true).open(path).map(drop).map_err(|e| refused(e, path)))?;
    Ok(path.to_owned())
}

/// Creates a folder, and those that are missing above it.
pub fn create_folder(path: &Path) -> Result<PathBuf, FileError> {
    below_new_folders(path, || fs::create_dir(path).map_err(|e| refused(e, path)))?;
    Ok(path.to_owned())
}

/// Gives the file or folder `from` the path `to`, which can be in another folder of the same
/// volume. Changing only the letter case of a name works on file systems that ignore it. A link is
/// renamed itself, not what it leads to.
pub fn rename(from: &Path, to: &Path) -> Result<PathBuf, FileError> {
    let (from, to) = (entry(from), entry(to));
    let source = fs::symlink_metadata(from)?;
    if from == to {
        return Ok(to.to_owned());
    }
    if source.is_dir() && is_inside(to, from) {
        return Err(FileError::Io("A folder cannot be moved into itself.".into()));
    }
    if is_same_entry(from, to) {
        fs::rename(from, to)?;
        return Ok(to.to_owned());
    }
    below_new_folders(to, || move_to_free(from, to).map_err(|e| not_moved(e, from, to)))?;
    Ok(to.to_owned())
}

/// The error after `from` could not be moved to `to`.
fn not_moved(e: io::Error, from: &Path, to: &Path) -> FileError {
    match e.kind() {
        io::ErrorKind::CrossesDevices => FileError::Io(format!("{} cannot be moved to another volume. Copy it there instead.", quoted(from))),
        _ => refused(e, to),
    }
}

/// Copies the file or folder at `path` beside itself, under the first free name of `name copy.ext`,
/// `name copy 2.ext` and so on. Links inside a folder are copied as links.
pub fn duplicate(path: &Path) -> Result<PathBuf, FileError> {
    let path = entry(path);
    let source = fs::symlink_metadata(path)?;
    // `..` and `/` have no name to copy, and a copy of `..` would be inside itself.
    let Some(name) = path.file_name() else {
        return Err(FileError::Io("This folder cannot be duplicated.".into()));
    };
    let mut number = 1u32;
    loop {
        let copy = path.with_file_name(copy_name(name, source.is_dir(), number));
        let made = if source.is_dir() {
            copy_folder(path, &copy)
        } else if source.is_symlink() {
            copy_link(path, &copy)
        } else if source.is_file() {
            copy_file(path, &copy)
        } else {
            return Err(FileError::NotAFile);
        };
        match made {
            Ok(()) => return Ok(copy),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 10_000 => number += 1,
            Err(e) => return Err(refused(e, &copy)),
        }
    }
}

/// Shows the file or folder in Finder, File Explorer or the desktop's file manager. On Linux it can
/// take two seconds when the file manager does not answer.
pub fn reveal(path: &Path) -> Result<(), FileError> {
    #[cfg(windows)]
    return reveal_in_explorer(path, std::env::var_os("SystemRoot"));
    #[cfg(target_family = "wasm")]
    return Err(FileError::Io(format!("A web page cannot show {} in a file manager", path.display())));
    #[cfg(not(any(windows, target_family = "wasm")))]
    {
        fs::symlink_metadata(path)?;
        craft_platform::open::reveal(path).map_err(|e| FileError::Io(crate::error::sentence(&e)))
    }
}

/// Explorer ends with an error code also when it has done what it was asked, so only a start that
/// fails is one.
#[cfg(windows)]
fn reveal_in_explorer(path: &Path, windows: Option<OsString>) -> Result<(), FileError> {
    fs::symlink_metadata(path)?;
    Ok(explorer(path, windows)?.spawn().map(drop)?)
}

/// The Explorer in the folder `windows`, asked to show `path`.
#[cfg(windows)]
fn explorer(path: &Path, windows: Option<OsString>) -> io::Result<std::process::Command> {
    use std::os::windows::process::CommandExt;
    let windows = windows.map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = std::process::Command::new(windows.join("explorer.exe"));
    command.raw_arg(selecting(path)?);
    Ok(command)
}

/// What Explorer is told: it splits its line at blanks and commas by itself, and knows neither `/`
/// between folders nor the `\\?\` in front of a path.
#[cfg(windows)]
fn selecting(path: &Path) -> io::Result<OsString> {
    let path = std::path::absolute(path)?;
    let mut argument = OsString::from("/select,\"");
    argument.push(crate::real::plain(&path).unwrap_or(path));
    argument.push("\"");
    Ok(argument)
}

/// `path` without a separator at its end, which would make a link stand for what it leads to.
fn entry(path: &Path) -> &Path {
    path.components().as_path()
}

/// Creates the folders that are missing above `path`, then `make`s what `path` names. When that
/// fails, the folders go again.
fn below_new_folders(path: &Path, make: impl FnOnce() -> Result<(), FileError>) -> Result<(), FileError> {
    let missing = |dir: &&Path| !dir.as_os_str().is_empty() && !dir.is_dir();
    // The deepest first.
    let new: Vec<&Path> = path.ancestors().skip(1).take_while(missing).collect();
    let made = match new.first() {
        Some(dir) => fs::create_dir_all(dir).map_err(|e| {
            // A file can have the name of a folder that is missing.
            let file = new.iter().find(|dir| fs::symlink_metadata(dir).is_ok() && !dir.is_dir());
            file.map_or_else(|| e.into(), |file| refused(io::ErrorKind::AlreadyExists.into(), file))
        }),
        None => Ok(()),
    };
    made.and_then(|()| make()).inspect_err(|_| {
        for dir in new {
            // Only an empty folder is removed.
            let _ = fs::remove_dir(dir);
        }
    })
}

/// The error for `path`, which names it when something is in the way.
fn refused(e: io::Error, path: &Path) -> FileError {
    match e.kind() {
        io::ErrorKind::AlreadyExists => FileError::Io(format!("{} already exists.", quoted(path))),
        _ => e.into(),
    }
}

/// The name at the end of `path`, for a message.
fn quoted(path: &Path) -> String {
    format!("“{}”", path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
}

/// Whether `path`, which may not exist yet, is below the folder `folder`, however both are written.
fn is_inside(path: &Path, folder: &Path) -> bool {
    let Ok(folder) = fs::canonicalize(folder) else { return false };
    path.ancestors().skip(1).find_map(|above| fs::canonicalize(above).ok()).is_some_and(|above| above.starts_with(folder))
}

/// Whether `from` and `to` are two ways to write one name: in other letter case or with accents
/// composed another way, on a file system that ignores that. A second hard link is another name.
fn is_same_entry(from: &Path, to: &Path) -> bool {
    let lower = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
    let only_case = from.parent() == to.parent() && lower(from) == lower(to);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (Ok(a), Ok(b)) = (fs::symlink_metadata(from), fs::symlink_metadata(to)) else { return false };
        (a.dev(), a.ino()) == (b.dev(), b.ino()) && (only_case || a.is_dir() || a.nlink() == 1)
    }
    #[cfg(not(unix))]
    {
        only_case && fs::canonicalize(from).ok().is_some_and(|from| fs::canonicalize(to).ok() == Some(from))
    }
}

/// Renames `from` to `to`; `AlreadyExists` when something has that name. macOS and Linux do both
/// in one step, where the file system can.
// Adapted from WordCraft (crates/engine/src/io/safe_save.rs), Copyright (c) 2026 ArtCraft Team and
// the WordCraft contributors, MIT OR Apache-2.0.
fn move_to_free(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use rustix::io::Errno;
        match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            Err(e) if [Errno::NOSYS, Errno::INVAL, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    look_and_move(from, to)
}

/// [`move_to_free`] in two steps: a file that appears between the look and the rename is replaced.
fn look_and_move(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

/// `name copy.ext`, then `name copy 2.ext`. The copy of a copy counts on instead of piling up.
fn copy_name(name: &OsStr, is_folder: bool, number: u32) -> OsString {
    // A folder's name has no extension.
    let (stem, extension) = if is_folder { (name.into(), OsString::new()) } else { split(name) };
    let stem = stem.to_string_lossy();
    let counted = stem.rsplit_once(' ').filter(|(_, count)| count.bytes().all(|b| b.is_ascii_digit())).map_or(&*stem, |(first, _)| first);
    let base = counted.strip_suffix(" copy").or_else(|| stem.strip_suffix(" copy")).unwrap_or(&stem);
    let mut tail = OsString::from(if number == 1 { " copy".to_owned() } else { format!(" copy {number}") });
    tail.push(extension);
    joined(base.as_ref(), &tail, 0)
}

/// `AlreadyExists` only when `to` was there before.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        // A clone takes no time and no space. It exists only within one APFS volume.
        use rustix::fs::{CWD, CloneFlags, fclonefileat};
        const COPY_ACCESS_LIST: CloneFlags = CloneFlags::from_bits_retain(4);
        match fclonefileat(File::open(from)?, CWD, to, COPY_ACCESS_LIST) {
            Err(e) if e != rustix::io::Errno::EXIST => {}
            done => return Ok(done?),
        }
    }
    // Takes the name first: the copy itself would replace a file.
    drop(File::options().write(true).create_new(true).open(to)?);
    fs::copy(from, to).map(drop).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, to);
    #[cfg(windows)]
    return if from.is_dir() { std::os::windows::fs::symlink_dir(target, to) } else { std::os::windows::fs::symlink_file(target, to) };
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, to);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// `AlreadyExists` only when `to` was there before. A copy that fails halfway is removed.
fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    copy_entries(from, to).map_err(|e| {
        let _ = fs::remove_dir_all(to);
        // Something inside that is in the way is no reason to try the next name.
        if e.kind() == io::ErrorKind::AlreadyExists { io::Error::other(format!("the copy of {} was disturbed: {e}", quoted(from))) } else { e }
    })
}

fn copy_entries(from: &Path, to: &Path) -> io::Result<()> {
    let mut folders = vec![(from.to_owned(), to.to_owned())];
    let mut next = 0;
    while let Some((from, to)) = folders.get(next).cloned() {
        next += 1;
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let (source, copy) = (entry.path(), to.join(entry.file_name()));
            let kind = entry.file_type()?;
            if kind.is_dir() {
                fs::create_dir(&copy)?;
                folders.push((source, copy));
            } else if kind.is_symlink() {
                copy_link(&source, &copy)?;
            } else if kind.is_file() {
                copy_file(&source, &copy)?;
            } else {
                log::warn!("{} is not a file or folder and was not copied", source.display());
            }
        }
    }
    // Last, and the deepest first: a folder that may not be written could not have been filled.
    for (from, to) in folders.iter().rev() {
        fs::set_permissions(to, fs::metadata(from)?.permissions())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exists_error(name: &str) -> FileError {
        FileError::Io(format!("“{name}” already exists."))
    }

    #[test]
    fn files_and_folders_are_created_with_the_folders_above_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("src/ui/漢字.rs");
        assert_eq!(create_file(&file).unwrap(), file);
        assert_eq!(fs::read(&file).unwrap(), b"");
        let folder = dir.path().join("a/b/c");
        assert_eq!(create_folder(&folder).unwrap(), folder);
        assert!(folder.is_dir());
        fs::write(&file, "kept").unwrap();
        assert_eq!(create_file(&file), Err(exists_error("漢字.rs")));
        assert_eq!(create_folder(&folder), Err(exists_error("c")));
        assert_eq!(create_folder(&file), Err(exists_error("漢字.rs")));
        assert_eq!(fs::read(&file).unwrap(), b"kept");
        assert!(create_file(&file.join("below a file")).is_err());
    }

    #[test]
    fn renaming_moves_and_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "a").unwrap();
        fs::write(at("b"), "b").unwrap();
        assert_eq!(rename(&at("a"), &at("b")), Err(exists_error("b")));
        assert_eq!((fs::read(at("a")).unwrap(), fs::read(at("b")).unwrap()), (b"a".to_vec(), b"b".to_vec()));
        assert_eq!(rename(&at("a"), &at("new/deep/c")).unwrap(), at("new/deep/c"));
        assert!(!at("a").exists());
        assert_eq!(rename(&at("b"), &at("b")).unwrap(), at("b"));
        assert_eq!(rename(&at("missing"), &at("d")), Err(FileError::NotFound));
        // An empty folder would be replaced by a plain rename.
        fs::create_dir(at("empty")).unwrap();
        assert_eq!(rename(&at("new"), &at("empty")), Err(exists_error("empty")));
        assert_eq!(rename(&at("new"), &at("new/inside")), Err(FileError::Io("A folder cannot be moved into itself.".into())));
    }

    #[test]
    fn a_file_system_that_cannot_do_it_in_one_step_replaces_nothing_either() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "a").unwrap();
        fs::write(at("b"), "b").unwrap();
        assert_eq!(look_and_move(&at("a"), &at("b")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(look_and_move(&at("a"), &at(&"n".repeat(300))).is_err());
        look_and_move(&at("a"), &at("c")).unwrap();
        assert_eq!((fs::read(at("b")).unwrap(), fs::read(at("c")).unwrap()), (b"b".to_vec(), b"a".to_vec()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_move_to_another_volume_is_told_to_be_a_copy() {
        let error = |kind: io::ErrorKind| not_moved(kind.into(), Path::new("/stick/a.txt"), Path::new("/disk/b.txt"));
        let FileError::Io(message) = error(io::ErrorKind::CrossesDevices) else { panic!() };
        assert_eq!(message, "“a.txt” cannot be moved to another volume. Copy it there instead.");
        assert_eq!(error(io::ErrorKind::AlreadyExists), exists_error("b.txt"));
    }

    #[test]
    fn a_name_can_change_only_its_letter_case() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("readme.md"), "text").unwrap();
        rename(&dir.path().join("readme.md"), &dir.path().join("README.md")).unwrap();
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [if crate::on_wine() { "readme.md" } else { "README.md" }]);
    }

    #[test]
    fn a_folder_cannot_be_moved_into_itself_however_that_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::create_dir(at("folder")).unwrap();
        fs::write(at("folder/file"), "x").unwrap();
        for inside in ["folder/a", "folder/a/b/c", "folder/../folder/a", "./folder/a/"] {
            assert_eq!(rename(&at("folder"), &at(inside)), Err(FileError::Io("A folder cannot be moved into itself.".into())), "{inside}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(at("folder"), at("link")).unwrap();
            assert!(rename(&at("folder"), &at("link/a")).is_err());
        }
        assert_eq!(fs::read_dir(at("folder")).unwrap().count(), 1);
        // A name that only starts the same is not inside.
        rename(&at("folder"), &at("folder 2")).unwrap();
        assert!(at("folder 2/file").is_file());
    }

    #[test]
    fn what_fails_leaves_no_new_folders() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "a").unwrap();
        let too_long = "n".repeat(300);
        for new in [format!("x/y/{too_long}"), format!("{too_long}/x/y"), format!("x/{too_long}/y")] {
            for failed in [rename(&at("a"), &at(&new)), create_file(&at(&new)), create_folder(&at(&new))] {
                let names_the_reason = matches!(&failed, Err(FileError::Io(text)) if text.contains("too long"));
                assert!(names_the_reason || crate::on_wine() && failed.is_err(), "{failed:?}");
                assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            }
        }
        assert_eq!(create_file(&at("a/b/c")), Err(exists_error("a")));
        assert_eq!(fs::read(at("a")).unwrap(), b"a");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_renamed_and_copied_itself_even_with_a_separator_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::create_dir(at("folder")).unwrap();
        std::os::unix::fs::symlink(at("folder"), at("link")).unwrap();
        assert_eq!(rename(&at("link/"), &at("other/")).unwrap(), at("other"));
        assert_eq!(duplicate(&at("other/")).unwrap(), at("other copy"));
        assert!(at("folder").is_dir() && !at("link").exists());
        for link in ["other", "other copy"] {
            assert_eq!(fs::read_link(at(link)).unwrap(), at("folder"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_second_hard_link_is_another_name_and_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "x").unwrap();
        fs::hard_link(at("a"), at("b")).unwrap();
        assert_eq!(rename(&at("a"), &at("b")), Err(exists_error("b")));
        assert!(at("a").exists() && at("b").exists());
    }

    #[test]
    fn copies_are_numbered_and_keep_the_extension() {
        let name = |from: &str, number| copy_name(from.as_ref(), false, number).into_string().unwrap();
        assert_eq!(name("main.rs", 1), "main copy.rs");
        assert_eq!(name("main.rs", 2), "main copy 2.rs");
        assert_eq!(name("main copy.rs", 2), "main copy 2.rs");
        assert_eq!(name("main copy 2.rs", 3), "main copy 3.rs");
        assert_eq!(name("chapter 2.md", 1), "chapter 2 copy.md");
        assert_eq!(name(".gitignore", 1), ".gitignore copy");
        assert_eq!(name("Makefile", 1), "Makefile copy");
        assert_eq!(name("é漢.txt", 1), "é漢 copy.txt");
        assert_eq!(copy_name("v1.2".as_ref(), true, 1), "v1.2 copy");
    }

    #[test]
    fn a_file_is_duplicated_under_the_next_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "text").unwrap();
        let first = duplicate(&path).unwrap();
        let second = duplicate(&path).unwrap();
        let third = duplicate(&first).unwrap();
        assert_eq!([&first, &second, &third], [&dir.path().join("a copy.txt"), &dir.path().join("a copy 2.txt"), &dir.path().join("a copy 3.txt")]);
        assert_eq!(fs::read(&third).unwrap(), b"text");
        assert_eq!(duplicate(&dir.path().join("missing")), Err(FileError::NotFound));
        // A copy of the folder above would be inside the folder it copies.
        fs::create_dir(dir.path().join("in")).unwrap();
        assert_eq!(duplicate(&dir.path().join("in/..")), Err(FileError::Io("This folder cannot be duplicated.".into())));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
    }

    #[test]
    fn a_file_with_the_longest_name_can_be_duplicated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{}.txt", "n".repeat(251)));
        fs::write(&path, "text").unwrap();
        for end in ["n copy.txt", "n copy 2.txt", "n copy 3.txt"] {
            let copy = duplicate(&path).unwrap();
            assert!(copy.to_string_lossy().ends_with(end), "{}", copy.display());
            assert_eq!(fs::read(&copy).unwrap(), b"text");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_is_duplicated_with_its_links_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("project");
        fs::create_dir_all(folder.join("src/deep")).unwrap();
        fs::write(folder.join("src/deep/run.sh"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(folder.join("src/deep/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(folder.join("src/deep"), fs::Permissions::from_mode(0o555)).unwrap();
        // A link to the folder itself must not be followed.
        std::os::unix::fs::symlink(&folder, folder.join("loop")).unwrap();
        let copy = duplicate(&folder).unwrap();
        assert_eq!(copy, dir.path().join("project copy"));
        assert_eq!(fs::read_link(copy.join("loop")).unwrap(), folder);
        let mode = |path: &str| fs::metadata(copy.join(path)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("src/deep/run.sh"), mode("src/deep")), (0o755, 0o555));
        for path in [&folder, &copy] {
            fs::set_permissions(path.join("src/deep"), fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_read_leaves_no_half_copy() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("project");
        fs::create_dir_all(folder.join("locked")).unwrap();
        fs::write(folder.join("file"), "x").unwrap();
        for (locked, copied) in [(folder.join("locked"), &folder), (folder.join("file"), &folder.join("file"))] {
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
            let readable = File::open(&locked).is_ok();
            let copy = duplicate(copied);
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
            // Root may read it anyway.
            if !readable {
                assert_eq!(copy, Err(FileError::Denied));
                assert_eq!((fs::read_dir(dir.path()).unwrap().count(), fs::read_dir(&folder).unwrap().count()), (1, 2));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_is_no_file_folder_or_link_is_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("run");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("notes"), "x").unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(folder.join("socket")).unwrap();
        assert_eq!(duplicate(&folder.join("socket")), Err(FileError::NotAFile));
        // It does not keep the rest of its folder from being copied.
        let copy = duplicate(&folder).unwrap();
        let names: Vec<_> = fs::read_dir(copy).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(names, ["notes"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_link_is_copied_as_a_link() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::create_dir(at("folder")).unwrap();
        fs::write(at("file"), "x").unwrap();
        // Not everybody may make links on Windows, and Wine only says that it did.
        let _ = symlink_file(at("file"), at("to file")).and(symlink_dir(at("folder"), at("to folder")));
        if !at("to folder").is_symlink() {
            return;
        }
        for (link, target) in [("to file", "file"), ("to folder", "folder")] {
            let copy = duplicate(&at(link)).unwrap();
            assert!(copy.is_symlink(), "{target}");
            assert_eq!(fs::canonicalize(&copy).unwrap(), fs::canonicalize(at(target)).unwrap());
        }
    }

    #[cfg(windows)]
    #[test]
    fn explorer_gets_a_path_it_understands() {
        for path in [r"C:/work/a b, c.txt", r"C:\work\x\..\a b, c.txt", r"\\?\C:\work\a b, c.txt"] {
            for (windows, program) in [(Some(r"D:\Win".into()), r"D:\Win\explorer.exe"), (None, r"C:\Windows\explorer.exe")] {
                let command = explorer(Path::new(path), windows).unwrap();
                assert_eq!(command.get_program(), program);
                assert_eq!(command.get_args().collect::<Vec<_>>(), ["/select,\"C:\\work\\a b, c.txt\""], "{path}");
            }
        }
    }

    #[test]
    fn something_missing_cannot_be_revealed() {
        assert_eq!(reveal(Path::new("/no/such/file")), Err(FileError::NotFound));
    }

    /// Runs itself again where the programs of the system are not found, so that no window opens.
    #[cfg(unix)]
    #[test]
    fn the_file_manager_is_asked_to_show_a_file() {
        use std::os::unix::fs::PermissionsExt;
        let Some(dir) = crate::again::folder() else {
            let dir = tempfile::tempdir().unwrap();
            let tools = dir.path().join("tools");
            fs::create_dir(&tools).unwrap();
            for name in ["open", "dbus-send", "xdg-open"] {
                fs::write(tools.join(name), "#!/bin/sh\necho \"$*\" > \"${0%/*}.asked\"\n").unwrap();
                fs::set_permissions(tools.join(name), fs::Permissions::from_mode(0o755)).unwrap();
            }
            return crate::again::run("ops::tests::the_file_manager_is_asked_to_show_a_file", dir.path(), &[("PATH", tools.as_os_str())]);
        };
        let file = dir.join("notes.txt");
        fs::write(&file, "").unwrap();
        assert_eq!(reveal(&file), Ok(()));
        let asked = fs::read_to_string(dir.join("tools.asked")).unwrap();
        assert!(asked.contains("notes.txt"), "{asked}");
        fs::remove_dir_all(dir.join("tools")).unwrap();
        assert!(matches!(reveal(&file), Err(FileError::Io(_))));
    }

    #[cfg(windows)]
    #[test]
    fn an_explorer_that_cannot_be_started_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(reveal_in_explorer(dir.path(), Some(dir.path().into())).is_err());
    }
}
