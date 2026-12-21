//! Moving files and folders to the user's Trash.

use std::path::{Path, PathBuf};

use crate::FileError;
#[cfg(unix)]
use crate::names::{joined, split};

const NO_TRASH: &str = "This folder cannot be moved to the Trash.";

/// Moves the file or folder at `path` to the Trash and returns where it is now. Nothing is ever
/// deleted: when the Trash cannot take it, it stays where it is and the error says why. A link is
/// moved itself, not what it leads to. On Windows the Recycle Bin gives no path, and the
/// one that was passed is returned.
pub fn trash(path: &Path) -> Result<PathBuf, FileError> {
    let path = super::entry(path);
    std::fs::symlink_metadata(path)?;
    // `.` and `..` have no name of their own.
    if path.file_name().is_none() {
        return Err(FileError::Io(NO_TRASH.into()));
    }
    let path = std::path::absolute(path)?;
    move_away(&path)
}

/// `~/.Trash` takes what is on the home folder's volume. Other volumes have a trash of their own,
/// which the `trash` tool of macOS 15 and later knows. It is also asked when the system keeps
/// `~/.Trash` from apps without full disk access.
#[cfg(target_os = "macos")]
fn move_away(path: &Path) -> Result<PathBuf, FileError> {
    let home = std::env::home_dir().ok_or_else(|| FileError::Io("Your home folder was not found.".into()))?;
    into_folder(path, &home.join(".Trash")).or_else(|refused| with_tool(path, refused, Path::new("/usr/bin/trash")))
}

/// Asks `tool` to take `path`, which `refused` to go into the Trash of the home folder.
#[cfg(target_os = "macos")]
fn with_tool(path: &Path, refused: std::io::Error, tool: &Path) -> Result<PathBuf, FileError> {
    use std::io::ErrorKind;
    if matches!(refused.kind(), ErrorKind::CrossesDevices | ErrorKind::PermissionDenied)
        && let Ok(done) = std::process::Command::new(tool).args(["-v", "-s"]).arg(path).output()
        && done.status.success()
        && std::fs::symlink_metadata(path).is_err()
    {
        return Ok(moved_to(path, &String::from_utf8_lossy(&done.stdout)).unwrap_or_else(|| path.to_owned()));
    }
    Err(match refused.kind() {
        ErrorKind::CrossesDevices => FileError::Io(format!("{} is on another volume. Move it to the Trash in Finder.", super::quoted(path))),
        // A folder that holds the Trash.
        ErrorKind::InvalidInput => FileError::Io(NO_TRASH.into()),
        _ => refused.into(),
    })
}

/// Where the `trash` tool put `path`, from the line `# Moved "path" to "place"` it prints.
#[cfg(target_os = "macos")]
fn moved_to(path: &Path, output: &str) -> Option<PathBuf> {
    let place = output.trim_end_matches('\n').strip_prefix(&format!("# Moved \"{}\" to \"", path.display()))?.strip_suffix('"')?;
    Some(PathBuf::from(place)).filter(|place| std::fs::symlink_metadata(place).is_ok())
}

/// Moves `path` into the folder `trash` under its own name, or the first free `name 2.ext`.
#[cfg(target_os = "macos")]
fn into_folder(path: &Path, trash: &Path) -> std::io::Result<PathBuf> {
    use std::io::ErrorKind;
    use std::os::unix::fs::DirBuilderExt;
    if std::fs::metadata(trash).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(trash)?;
    }
    let mut number = 1u32;
    loop {
        let place = trash.join(numbered(path, number, 0));
        match super::move_to_free(path, &place) {
            Ok(()) => return Ok(place),
            Err(e) if e.kind() == ErrorKind::AlreadyExists && number < 100_000 => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// `name.ext`, then `name 2.ext`, `name 3.ext`, each with room for `spare` more characters.
#[cfg(unix)]
fn numbered(path: &Path, number: u32, spare: usize) -> std::ffi::OsString {
    let (stem, extension) = split(path.file_name().unwrap_or_default());
    if number < 2 {
        return joined(&stem, &extension, spare);
    }
    let mut tail = std::ffi::OsString::from(format!(" {number}"));
    tail.push(extension);
    joined(&stem, &tail, spare)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn move_away(path: &Path) -> Result<PathBuf, FileError> {
    let home = std::env::home_dir().ok_or_else(|| FileError::Io("Your home folder was not found.".into()))?;
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|data| data.is_absolute()).unwrap_or_else(|| home.join(".local/share"));
    let user = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&home)?);
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    xdg::trash(path, &data.join("Trash"), xdg::volume_of, user, &now)
}

/// The trash folders of the freedesktop.org Trash specification 1.0: `files` holds what was
/// trashed, and `info` a record of where each came from and when. Compiled for the tests on macOS.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
mod xdg {
    use std::fs::{self, File};
    use std::io::{self, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    use super::numbered;
    use crate::FileError;

    const RECORD: &str = ".trashinfo";

    /// Moves `path` to the trash folder `home`, or to the one of its own volume when it is on
    /// another. `volume_of` tells where the volume of a folder starts, and `now` is the local time as
    /// `YYYY-MM-DDThh:mm:ss`.
    pub(super) fn trash(
        path: &Path,
        home: &Path,
        volume_of: impl FnOnce(&Path) -> io::Result<PathBuf>,
        user: u32,
        now: &str,
    ) -> Result<PathBuf, FileError> {
        match into_trash(path, home, path, now) {
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => return Err(FileError::Io(super::NO_TRASH.into())),
            done => return Ok(done?),
        }
        // Through a link the volume would seem to start at the link.
        let folder = fs::canonicalize(path.parent().unwrap_or(path))?;
        let path = folder.join(path.file_name().unwrap_or_default());
        let top = volume_of(&folder)?;
        // In a volume's own trash the record is relative, so it holds wherever the volume is mounted.
        Ok(into_trash(&path, &volume_trash(&top, user), path.strip_prefix(&top).unwrap_or(&path), now)?)
    }

    /// The trash folder of the volume mounted at `top`: a shared `.Trash` the administrator set up
    /// with the sticky bit, else `.Trash-<user>`.
    pub(super) fn volume_trash(top: &Path, user: u32) -> PathBuf {
        let shared = top.join(".Trash");
        let usable = fs::symlink_metadata(&shared).is_ok_and(|meta| meta.is_dir() && meta.permissions().mode() & 0o1000 != 0);
        if usable { shared.join(user.to_string()) } else { top.join(format!(".Trash-{user}")) }
    }

    /// The highest folder above `folder`, or itself, that is on the same volume.
    pub(super) fn volume_of(folder: &Path) -> io::Result<PathBuf> {
        let volume = fs::metadata(folder)?.dev();
        let same = |folder: &&Path| fs::metadata(folder).is_ok_and(|meta| meta.dev() == volume);
        Ok(folder.ancestors().take_while(same).last().unwrap_or(folder).to_owned())
    }

    fn into_trash(path: &Path, trash: &Path, origin: &Path, now: &str) -> io::Result<PathBuf> {
        let (files, info) = (trash.join("files"), trash.join("info"));
        for folder in [&files, &info] {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(folder)?;
        }
        let record = format!("[Trash Info]\nPath={}\nDeletionDate={now}\n", encoded(origin));
        let mut number = 1u32;
        loop {
            let name = numbered(path, number, RECORD.len());
            number += 1;
            let mut record_name = name.clone();
            record_name.push(RECORD);
            let record_path = info.join(record_name);
            // Creating the record takes the name, also from other programs.
            let mut file = match File::options().write(true).create_new(true).open(&record_path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 100_000 => continue,
                opened => opened?,
            };
            let place = files.join(&name);
            match file.write_all(record.as_bytes()).and_then(|()| super::super::move_to_free(path, &place)) {
                Ok(()) => return Ok(place),
                Err(e) => {
                    let _ = fs::remove_file(&record_path);
                    if e.kind() != io::ErrorKind::AlreadyExists || number >= 100_000 {
                        return Err(e);
                    }
                }
            }
        }
    }

    /// The path with every byte that is not plain in a URL as `%XX`.
    fn encoded(path: &Path) -> String {
        let mut out = String::new();
        for &b in path.as_os_str().as_bytes() {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
                out.push(char::from(b));
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }
}

/// The Recycle Bin, through the Visual Basic library that comes with Windows: calling the shell
/// directly needs `unsafe`. The path goes in an environment variable, so nothing in a file name is
/// read as a command. Only fixed drives have a bin; on any other the library would delete.
#[cfg(windows)]
fn move_away(path: &Path) -> Result<PathBuf, FileError> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName Microsoft.VisualBasic
$path = $env:NOTEBRACE_TRASH_PATH
if ((New-Object System.IO.DriveInfo ([System.IO.Path]::GetPathRoot($path))).DriveType -ne 'Fixed') { exit 1 }
if (Test-Path -LiteralPath $path -PathType Container) {
  [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($path, 'OnlyErrorDialogs', 'SendToRecycleBin')
} else {
  [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($path, 'OnlyErrorDialogs', 'SendToRecycleBin')
}";
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        // The library does not know the long form with `\\?\`.
        .env("NOTEBRACE_TRASH_PATH", crate::real::plain(path).as_deref().unwrap_or(path))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    recycled(status.success(), path)
}

/// Whether `path` went into the Recycle Bin: the script has to say so, and nothing may be there any more.
#[cfg(windows)]
fn recycled(done: bool, path: &Path) -> Result<PathBuf, FileError> {
    if done && std::fs::symlink_metadata(path).is_err() {
        Ok(path.to_owned())
    } else {
        Err(FileError::Io("It could not be moved to the Recycle Bin.".into()))
    }
}

#[cfg(not(any(unix, windows)))]
fn move_away(_: &Path) -> Result<PathBuf, FileError> {
    Err(FileError::Io("This system has no Trash.".into()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    const NOW: &str = "2026-12-19T14:05:06";

    fn no_other_volume(folder: &Path) -> std::io::Result<PathBuf> {
        Err(std::io::Error::other(format!("{} is not on another volume", folder.display())))
    }

    #[test]
    fn the_name_is_numbered_before_the_extension() {
        let name = |path: &str, number| numbered(Path::new(path), number, 0).into_string().unwrap();
        assert_eq!(name("/x/notes.txt", 1), "notes.txt");
        assert_eq!(name("/x/notes.txt", 2), "notes 2.txt");
        assert_eq!(name("/x/.env", 3), ".env 3");
        assert_eq!(name("/x/漢字", 2), "漢字 2");
    }

    #[test]
    fn a_long_name_is_cut_so_that_the_number_and_the_record_fit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{}.txt", "n".repeat(251)));
        for number in 1..=3 {
            fs::write(&path, number.to_string()).unwrap();
            let place = xdg::trash(&path, &dir.path().join("Trash"), no_other_volume, 501, NOW).unwrap();
            assert_eq!(fs::read_to_string(&place).unwrap(), number.to_string());
        }
        #[cfg(target_os = "macos")]
        for end in ["n.txt", "n 2.txt", "n 3.txt"] {
            fs::write(&path, end).unwrap();
            let place = into_folder(&path, &dir.path().join(".Trash")).unwrap();
            assert!(place.to_string_lossy().ends_with(end), "{}", place.display());
            assert_eq!(fs::read_to_string(&place).unwrap(), end);
        }
    }

    /// Runs itself again with another home folder, so that the real Trash is left alone.
    #[test]
    fn the_trash_is_the_one_in_the_home_folder() {
        if let Some(dir) = crate::again::folder() {
            assert_eq!(std::env::home_dir().unwrap(), dir.join("home"));
            // The separator does not make it the folder the link leads to.
            let link = trash(&dir.join("link/")).unwrap();
            assert!(link.is_symlink() && dir.join("folder/file").is_file());
            assert_eq!(trash(&dir.join("folder/")).unwrap(), link.with_file_name("folder"));
            assert_eq!(trash(&dir.join("home")), Err(FileError::Io(NO_TRASH.into())));
            return;
        }
        // Linux has a variable for it, which counts only with a whole path.
        let places: &[(bool, &str)] =
            if cfg!(target_os = "macos") { &[(false, ".Trash")] } else { &[(false, ".local/share/Trash/files"), (true, "data/Trash/files")] };
        for (whole, place) in places {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            fs::create_dir(&home).unwrap();
            fs::create_dir(dir.path().join("folder")).unwrap();
            fs::write(dir.path().join("folder/file"), "").unwrap();
            std::os::unix::fs::symlink(dir.path().join("folder"), dir.path().join("link")).unwrap();
            let data = if *whole { home.join("data") } else { "data".into() };
            let name = "ops::trash::tests::the_trash_is_the_one_in_the_home_folder";
            crate::again::run(name, dir.path(), &[("HOME", home.as_os_str()), ("XDG_DATA_HOME", data.as_os_str())]);
            assert!(home.join(place).join("folder/file").is_file(), "{place}");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_the_home_folders_trash_refuses_goes_to_the_tool() {
        use std::io::ErrorKind::{CrossesDevices, InvalidInput, NotFound, PermissionDenied};
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tool = |name: &str, script: &str| {
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let place = dir.path().join("a 14-32-45.txt");
        let telling = tool("telling", &format!("mv \"$3\" '{0}' && echo \"# Moved \\\"$3\\\" to \\\"{0}\\\"\"", place.display()));
        let silent = tool("silent", "rm \"$3\"");
        let failing = tool("failing", "exit 1");
        let lying = tool("lying", "exit 0");
        let path = dir.path().join("a.txt");
        fs::write(&path, "text").unwrap();
        let ask = |kind: std::io::ErrorKind, tool: &Path| with_tool(&path, kind.into(), tool);

        let elsewhere = Err(FileError::Io("“a.txt” is on another volume. Move it to the Trash in Finder.".into()));
        for tool in [&failing, &lying, &dir.path().join("missing")] {
            assert_eq!(ask(CrossesDevices, tool), elsewhere, "{}", tool.display());
        }
        assert_eq!(ask(PermissionDenied, &failing), Err(FileError::Denied));
        // It is not asked to do what cannot be done.
        assert_eq!(ask(InvalidInput, &telling), Err(FileError::Io(NO_TRASH.into())));
        assert_eq!(ask(NotFound, &telling), Err(FileError::NotFound));
        assert_eq!(fs::read_to_string(&path).unwrap(), "text");

        assert_eq!(ask(PermissionDenied, &telling), Ok(place.clone()));
        assert_eq!(fs::read_to_string(&place).unwrap(), "text");
        // Without a word about the place, the one it had is all there is to say.
        fs::write(&path, "text").unwrap();
        assert_eq!(ask(CrossesDevices, &silent), Ok(path.clone()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_place_the_trash_tool_names_is_taken_when_something_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("a\" to \"b 14-32-45.txt");
        fs::write(&place, "").unwrap();
        let path = Path::new("/Volumes/stick/a\" to \"b.txt");
        let line = format!("# Moved \"{}\" to \"{}\"\n", path.display(), place.display());
        assert_eq!(moved_to(path, &line), Some(place));
        for other in ["", "# Moved", "# Moved \"/Volumes/stick/a\" to \"b.txt\" to \"/gone\"\n"] {
            assert_eq!(moved_to(path, other), None, "{other}");
        }
    }

    #[test]
    fn what_is_not_there_cannot_be_trashed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(trash(&dir.path().join("missing")), Err(FileError::NotFound));
        assert!(matches!(trash(Path::new("..")), Err(FileError::Io(_))));
        assert!(matches!(trash(Path::new("/")), Err(FileError::Io(_))));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn files_and_folders_go_to_the_trash_under_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(".Trash");
        let path = dir.path().join("a.txt");
        for (text, name) in [("one", "a.txt"), ("two", "a 2.txt"), ("three", "a 3.txt")] {
            fs::write(&path, text).unwrap();
            let place = into_folder(&path, &bin).unwrap();
            assert_eq!(place, bin.join(name));
            assert_eq!(fs::read_to_string(place).unwrap(), text);
            assert!(!path.exists());
        }
        let folder = dir.path().join("folder");
        fs::create_dir_all(folder.join("inside")).unwrap();
        assert!(into_folder(&folder, &bin).unwrap().join("inside").is_dir());
        // A link goes, and what it leads to stays.
        let target = dir.path().join("target");
        fs::write(&target, "kept").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join("link")).unwrap();
        assert!(fs::symlink_metadata(into_folder(&dir.path().join("link"), &bin).unwrap()).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "kept");
    }

    #[test]
    fn the_linux_trash_records_where_a_file_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Trash");
        let path = dir.path().join("50% é.txt");
        for (name, text) in [("50% é.txt", "one"), ("50% é 2.txt", "two")] {
            fs::write(&path, text).unwrap();
            let place = xdg::trash(&path, &home, no_other_volume, 501, NOW).unwrap();
            assert_eq!(place, home.join("files").join(name));
            assert_eq!(fs::read_to_string(place).unwrap(), text);
            let record = fs::read_to_string(home.join("info").join(format!("{name}.trashinfo"))).unwrap();
            let origin = format!("{}/50%25%20%C3%A9.txt", dir.path().display());
            assert_eq!(record, format!("[Trash Info]\nPath={origin}\nDeletionDate={NOW}\n"));
        }
        assert!(!path.exists());
    }

    #[test]
    fn a_failed_move_leaves_no_record_in_the_linux_trash() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Trash");
        assert_eq!(xdg::trash(&dir.path().join("missing"), &home, no_other_volume, 501, NOW), Err(FileError::NotFound));
        assert_eq!(fs::read_dir(home.join("info")).unwrap().count(), 0);
        // A file without a record is in the way: the next name is taken.
        fs::write(home.join("files/a"), "older").unwrap();
        fs::write(dir.path().join("a"), "newer").unwrap();
        assert_eq!(xdg::trash(&dir.path().join("a"), &home, no_other_volume, 501, NOW).unwrap(), home.join("files/a 2"));
        assert_eq!(fs::read_to_string(home.join("files/a")).unwrap(), "older");
        assert_eq!(fs::read_dir(home.join("info")).unwrap().count(), 1);
    }

    #[test]
    fn a_linux_volume_starts_at_the_highest_folder_that_is_on_it() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let volume = |folder: &Path| fs::metadata(folder).unwrap().dev();
        let top = xdg::volume_of(&folder).unwrap();
        assert!(folder.starts_with(&top) && volume(&top) == volume(&folder), "{}", top.display());
        assert!(top.parent().is_none_or(|above| volume(above) != volume(&top)), "{}", top.display());
        assert!(xdg::volume_of(&dir.path().join("missing")).is_err());
    }

    /// With the temporary files in memory as another volume, which every Linux has. Only folders of
    /// the test itself are used, so it says where that volume starts.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_on_another_linux_volume_goes_to_the_trash_there() {
        let home = tempfile::tempdir().unwrap();
        let Ok(stick) = tempfile::tempdir_in("/dev/shm") else { return };
        if xdg::volume_of(home.path()).unwrap() == xdg::volume_of(stick.path()).unwrap() {
            return;
        }
        fs::create_dir(stick.path().join("a b")).unwrap();
        fs::write(stick.path().join("a b/notes.txt"), "text").unwrap();
        let link = home.path().join("link");
        std::os::unix::fs::symlink(stick.path().join("a b"), &link).unwrap();
        let start = |folder: &Path| {
            assert_eq!(folder, stick.path().join("a b"));
            Ok(stick.path().to_owned())
        };
        let place = xdg::trash(&link.join("notes.txt"), &home.path().join("Trash"), start, 1000, NOW).unwrap();
        assert_eq!(place, stick.path().join(".Trash-1000/files/notes.txt"));
        assert_eq!(fs::read_to_string(place).unwrap(), "text");
        let record = fs::read_to_string(stick.path().join(".Trash-1000/info/notes.txt.trashinfo")).unwrap();
        assert!(record.contains("\nPath=a%20b/notes.txt\n"), "{record}");
        assert_eq!(fs::read_dir(home.path().join("Trash/info")).unwrap().count(), 0);
    }

    #[test]
    fn another_linux_volume_has_its_own_trash_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(xdg::volume_trash(dir.path(), 1000), dir.path().join(".Trash-1000"));
        fs::create_dir(dir.path().join(".Trash")).unwrap();
        assert_eq!(xdg::volume_trash(dir.path(), 1000), dir.path().join(".Trash-1000"), "without the sticky bit it is not safe to share");
        fs::set_permissions(dir.path().join(".Trash"), fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(xdg::volume_trash(dir.path(), 1000), dir.path().join(".Trash/1000"));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn what_the_recycle_bin_cannot_take_stays_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        // Only the long form reaches a file with this name, and the library for the bin does not know that form.
        let path = std::path::absolute(dir.path()).unwrap().join("aux.txt");
        let path = PathBuf::from(format!(r"\\?\{}", path.display()));
        std::fs::write(&path, "text").unwrap();
        assert!(trash(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "text");
        assert_eq!(trash(&dir.path().join("missing")), Err(FileError::NotFound));
        assert!(matches!(trash(Path::new("..")), Err(FileError::Io(_))));
    }

    #[test]
    fn only_what_is_gone_after_a_success_went_to_the_recycle_bin() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone.txt");
        assert_eq!(recycled(true, &gone), Ok(gone.clone()));
        assert!(recycled(false, &gone).is_err() && recycled(true, dir.path()).is_err());
    }
}
