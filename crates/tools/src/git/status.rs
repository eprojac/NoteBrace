//! `git status`, read from its stable machine format.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::program;

const STATUS_TIME: Duration = Duration::from_secs(20);
const MAX_STATUS: usize = 64 << 20;

/// How a file differs from the last commit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    Conflicted,
    Ignored,
}

/// Every file that differs from the last commit, by its full path (below `root` as it was given).
/// Files without a change are not listed. An ignored folder is one entry; untracked files are listed
/// one by one. A renamed file is listed under its new name. For a folder inside of a repository the
/// whole repository is listed.
pub fn status(root: &Path) -> Result<BTreeMap<PathBuf, FileStatus>, String> {
    let top = super::repo_root(root);
    let root = top.as_deref().unwrap_or(root);
    let arguments = ["status", "--porcelain=v2", "-z", "--untracked-files=all", "--ignored=matching"];
    let files = parse(&program::run(root, &arguments, b"", STATUS_TIME, MAX_STATUS)?, root);
    #[cfg(target_os = "macos")]
    let files = {
        let mut names = Names::default();
        files.into_iter().map(|(path, status)| (names.on_disk(root, path), status)).collect()
    };
    Ok(files)
}

/// Names as the disk has them. On a Mac `é` may be stored as two characters, the letter and its
/// accent, while Git always tells it as one: both open the same file, but they are different paths.
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Names {
    /// The names that are not plain ASCII in the folders looked at, by the number of their file.
    folders: std::collections::HashMap<PathBuf, Vec<(u64, std::ffi::OsString)>>,
}

#[cfg(target_os = "macos")]
impl Names {
    fn on_disk(&mut self, root: &Path, path: PathBuf) -> PathBuf {
        use std::os::unix::fs::{DirEntryExt, MetadataExt};

        let Ok(below) = path.strip_prefix(root) else { return path };
        if below.as_os_str().is_ascii() {
            return path;
        }
        let mut real = root.to_path_buf();
        for part in below {
            if part.is_ascii() {
                real.push(part);
                continue;
            }
            let names = self.folders.entry(real.clone()).or_insert_with(|| {
                let entries = std::fs::read_dir(&real).into_iter().flatten().flatten();
                entries.map(|entry| (entry.ino(), entry.file_name())).filter(|(_, name)| !name.is_ascii()).collect()
            });
            let number = || std::fs::symlink_metadata(real.join(part)).ok().map(|data| data.ino());
            let found = if names.iter().any(|(_, name)| name == part) {
                None
            } else {
                number().and_then(|number| names.iter().find(|(other, _)| *other == number))
            };
            let name = found.map_or(part, |(_, name)| name).to_os_string();
            real.push(name);
        }
        real
    }
}

fn parse(output: &[u8], root: &Path) -> BTreeMap<PathBuf, FileStatus> {
    let mut files = BTreeMap::new();
    let mut entries = output.split(|b| *b == 0);
    while let Some(entry) = entries.next() {
        // Every kind of entry has a fixed number of words before the path.
        let (status, words) = match entry.first() {
            Some(b'1') => (changed(entry), 8),
            Some(b'2') => {
                // The old name follows as an entry of its own.
                entries.next();
                (changed(entry), 9)
            }
            Some(b'u') => (Some(FileStatus::Conflicted), 10),
            Some(b'?') => (Some(FileStatus::Untracked), 1),
            Some(b'!') => (Some(FileStatus::Ignored), 1),
            _ => continue,
        };
        if let (Some(status), Some(name)) = (status, entry.splitn(words + 1, |b| *b == b' ').nth(words))
            && let Some(name) = path(name)
        {
            files.insert(root.join(name), status);
        }
    }
    files
}

/// The status from the two letters of an entry: the index, then the working tree.
fn changed(entry: &[u8]) -> Option<FileStatus> {
    let (index, tree) = (*entry.get(2)?, *entry.get(3)?);
    Some(match (index, tree) {
        (_, b'D') | (b'D', _) => FileStatus::Deleted,
        (b'R', _) | (_, b'R') => FileStatus::Renamed,
        (b'A' | b'C', _) | (_, b'A' | b'C') => FileStatus::Added,
        _ => FileStatus::Modified,
    })
}

/// A path without the `/` at the end of a folder.
fn path(name: &[u8]) -> Option<PathBuf> {
    let name = name.strip_suffix(b"/").unwrap_or(name);
    if name.is_empty() {
        return None;
    }
    #[cfg(unix)]
    return Some(PathBuf::from(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(name)));
    #[cfg(not(unix))]
    return Some(PathBuf::from(String::from_utf8_lossy(name).into_owned()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_read_with_spaces_and_old_names() {
        let output = b"# branch.oid 1\x001 .M N... 100644 100644 100644 aa bb a b.txt\x002 R. N... 100644 100644 100644 aa bb R100 new\x00old\x00\
            u UU N... 1 2 3 4 a b c con flict\x00? un tracked\x00! out/\x001 AM N... 1 2 3 a b add\x001 .D N... 1 2 3 a b del\x00";
        let files = parse(output, Path::new("/r"));
        let expected = [
            ("/r/a b.txt", FileStatus::Modified),
            ("/r/add", FileStatus::Added),
            ("/r/con flict", FileStatus::Conflicted),
            ("/r/del", FileStatus::Deleted),
            ("/r/new", FileStatus::Renamed),
            ("/r/out", FileStatus::Ignored),
            ("/r/un tracked", FileStatus::Untracked),
        ];
        assert_eq!(files.into_iter().collect::<Vec<_>>(), expected.map(|(p, s)| (PathBuf::from(p), s)));
    }

    #[test]
    fn broken_output_is_skipped() {
        assert!(parse(b"\x001\x002 R\x00old\x00? \x00! /\x00x y\x001 .M short\x00", Path::new("/r")).is_empty());
    }
}
