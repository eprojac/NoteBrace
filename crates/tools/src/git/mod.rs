//! What Git knows about a folder. The repository and its branch are read from the file system; the
//! `git` program is only run for the committed text of a file, for the status, and for the branch of
//! a repository that keeps it in a table.

mod program;
mod status;

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub use status::{FileStatus, status};

/// Time limits: a hanging network drive or a huge repository must not keep a thread for ever.
const TEXT_TIME: Duration = Duration::from_secs(10);
/// The largest committed file that is handed out.
const MAX_TEXT: usize = 256 << 20;

/// The top folder of the repository that `path` (a file or a folder) is in. Nothing is run.
pub fn repo_root(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|folder| !folder.as_os_str().is_empty() && git_dir(folder).is_some()).map(Path::to_path_buf)
}

/// The checked out branch, or the start of the commit's id when none is.
pub fn branch(root: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir(root)?.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        if reference == "refs/heads/.invalid" {
            return branch_in_table(root);
        }
        return Some(reference.strip_prefix("refs/heads/").unwrap_or(reference).to_string()).filter(|name| !name.is_empty());
    }
    (head.len() >= 40 && head.bytes().all(|b| b.is_ascii_hexdigit())).then(|| head.chars().take(7).collect())
}

/// Repositories in the "reftable" format keep a placeholder in HEAD for programs that do not know it.
fn branch_in_table(root: &Path) -> Option<String> {
    let ask = |arguments: &[&str]| {
        let answer = program::run(root, arguments, b"", TEXT_TIME, 1 << 16).ok()?;
        Some(String::from_utf8_lossy(&answer).trim().to_string()).filter(|name| !name.is_empty())
    };
    ask(&["symbolic-ref", "--quiet", "--short", "HEAD"]).or_else(|| ask(&["rev-parse", "--short=7", "HEAD"]))
}

/// Files that change when something is committed, added or checked out, by whatever program.
pub fn signs(root: &Path) -> Vec<PathBuf> {
    git_dir(root).map(|dir| ["HEAD", "index", "logs/HEAD"].map(|name| dir.join(name)).to_vec()).unwrap_or_default()
}

/// The folder with the repository's data: `.git`, or where a `.git` file points to, as in worktrees
/// and submodules.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    let kind = std::fs::metadata(&git).ok()?;
    let dir = if kind.is_dir() {
        git
    } else if kind.len() < 8192 {
        root.join(std::fs::read_to_string(&git).ok()?.strip_prefix("gitdir:")?.trim())
    } else {
        return None;
    };
    // HEAD may be a link whose target does not exist, so it is not followed.
    std::fs::symlink_metadata(dir.join("HEAD")).ok().map(|_| dir)
}

/// The bytes of a file as last committed. `None` when the last commit does not have it, when there
/// is no commit yet, or when the file is outside of the repository.
pub fn head_text(root: &Path, file: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = if file.is_absolute() { file.to_path_buf() } else { root.join(file) };
    let top = repo_root(root);
    let root = top.as_deref().unwrap_or(root);
    let Some(name) = name_in_repository(root, &file) else { return Ok(None) };
    // Asked this way, one process tells a missing file and a missing commit from a real failure.
    // Names are separated by line breaks; a name with one in it is as good as missing.
    if name.contains('\n') {
        return Ok(None);
    }
    let answer = program::run(root, &["cat-file", "--batch"], format!("HEAD:{name}\n").as_bytes(), TEXT_TIME, MAX_TEXT)?;
    let Some(end) = answer.iter().position(|b| *b == b'\n') else { return Ok(None) };
    let (head, rest) = answer.split_at_checked(end).unwrap_or((&answer, &[]));
    let head = String::from_utf8_lossy(head);
    let mut words = head.rsplit(' ');
    let (Some(size), Some("blob")) = (words.next().and_then(|size| size.parse::<usize>().ok()), words.next()) else {
        // On a Mac a name may be stored with its accents as characters of their own, and Git has it
        // with them joined. It only translates names that it gets as an argument.
        if cfg!(target_os = "macos") && !name.is_ascii() {
            return Ok(program::run(root, &["cat-file", "blob", &format!("HEAD:{name}")], b"", TEXT_TIME, MAX_TEXT).ok());
        }
        return Ok(None);
    };
    let text = rest.get(1..).and_then(|rest| rest.get(..size)).ok_or("Git sent only a part of the file.")?;
    Ok(Some(text.to_vec()))
}

/// The path of a file below the repository, with `/` between the parts.
fn name_in_repository(root: &Path, file: &Path) -> Option<String> {
    let below = file.strip_prefix(root).map(Path::to_path_buf).or_else(|_| {
        // One of the two goes through a link, like /tmp on macOS.
        let folder = file.parent().ok_or(())?.canonicalize().map_err(|_| ())?;
        let real = folder.join(file.file_name().ok_or(())?);
        real.strip_prefix(root.canonicalize().map_err(|_| ())?).map(Path::to_path_buf).map_err(|_| ())
    });
    let mut parts: Vec<String> = Vec::new();
    for part in below.ok()?.components() {
        match part {
            Component::ParentDir => _ = parts.pop()?,
            part => parts.push(part.as_os_str().to_str()?.to_string()),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A repository in a temporary folder; `None` when Git is not installed.
    fn repository() -> Option<(tempfile::TempDir, PathBuf)> {
        let dir = tempfile::tempdir().unwrap();
        // Windows has no links on the way to it, and writes the real place in a form Git does not like.
        let root = if cfg!(windows) { dir.path().to_path_buf() } else { dir.path().canonicalize().unwrap() };
        git(&root, &["init", "-q", "-b", "main"])?;
        Some((dir, root))
    }

    fn git(root: &Path, arguments: &[&str]) -> Option<()> {
        let output = run(root, arguments)?;
        assert!(output.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&output.stderr));
        Some(())
    }

    /// Merges the branch `other`, which has to end in conflicts.
    fn merge_with_conflicts(root: &Path) {
        assert!(!run(root, &["merge", "other"]).unwrap().status.success());
    }

    fn run(root: &Path, arguments: &[&str]) -> Option<std::process::Output> {
        let mut command = std::process::Command::new("git");
        command.arg("-C").arg(root).args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ]);
        command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null");
        command.args(arguments).output().ok()
    }

    fn write(root: &Path, name: &str, text: &str) -> PathBuf {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn the_root_and_the_branch_are_read_without_running_git() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let file = write(root, "src/a/b.rs", "");
        assert_ne!(repo_root(&file).as_deref(), Some(root), "a .git folder without HEAD is not a repository");
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/feature/über\n").unwrap();
        assert_eq!(repo_root(&file).as_deref(), Some(root));
        assert_eq!(repo_root(root).as_deref(), Some(root));
        assert_eq!(branch(root).unwrap(), "feature/über");
        std::fs::write(root.join(".git/HEAD"), "0123456789abcdef0123456789abcdef01234567\n").unwrap();
        assert_eq!(branch(root).unwrap(), "0123456");
        std::fs::write(root.join(".git/HEAD"), "junk").unwrap();
        assert_eq!(branch(root), None);
        std::fs::write(root.join("src/.git"), format!("gitdir: ../.git{}", " ".repeat(10_000))).unwrap();
        assert_eq!(repo_root(&file).as_deref(), Some(root), "a file this long does not point to a repository");
    }

    #[test]
    fn a_worktree_points_to_its_own_head() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "main/.git/worktrees/side/HEAD", "ref: refs/heads/side\n");
        let file = write(dir.path(), "side/src/x", "");
        std::fs::write(dir.path().join("side/.git"), "gitdir: ../main/.git/worktrees/side\n").unwrap();
        assert_eq!(repo_root(&file).unwrap(), dir.path().join("side"));
        assert_eq!(branch(&dir.path().join("side")).unwrap(), "side");
    }

    #[test]
    fn committed_text_comes_back_byte_for_byte() {
        let Some((_dir, root)) = repository() else { return };
        let file = write(&root, "src/mein Text é.txt", "one\r\ntwo\n\0no line break");
        assert_eq!(head_text(&root, &file).unwrap(), None, "there is no commit yet");
        write(&root, "empty", "");
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "first"]);
        std::fs::write(&file, "changed").unwrap();
        assert_eq!(status(&root.join("src")).unwrap(), [(file.clone(), FileStatus::Modified)].into(), "asked for a folder inside");
        assert_eq!(head_text(&root.join("src"), Path::new("mein Text é.txt")).unwrap().unwrap().len(), 23);
        assert_eq!(head_text(&root, &file).unwrap().unwrap(), b"one\r\ntwo\n\0no line break");
        assert_eq!(head_text(&root, Path::new("./src/../empty")).unwrap().unwrap(), b"");
        for name in ["src", "missing", "src/a b blob 3", "with\nbreak", "/elsewhere/x", "../x"] {
            assert_eq!(head_text(&root, Path::new(name)).unwrap(), None, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_reached_through_a_link_is_the_file_in_the_repository() {
        let Some((_dir, root)) = repository() else { return };
        write(&root, "src/a", "committed");
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "first"]);
        let elsewhere = tempfile::tempdir().unwrap();
        let link = elsewhere.path().join("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert_eq!(head_text(&root, &link.join("src/a")).unwrap().unwrap(), b"committed");
        assert_eq!(head_text(&link, &root.join("src/a")).unwrap().unwrap(), b"committed");
        assert_eq!(head_text(&root, &elsewhere.path().join("src/a")).unwrap(), None);
    }

    #[test]
    fn the_status_tells_every_kind_of_change() {
        let Some((_dir, root)) = repository() else { return };
        for name in ["changed", "gone", "old name", "same", "staged", "mode/ü"] {
            write(&root, name, &format!("the text of {name}, long enough to be recognised\n"));
        }
        write(&root, ".gitignore", "target/\n*.log\n");
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "first"]);
        write(&root, "changed", "x");
        write(&root, "staged", "y");
        std::fs::remove_file(root.join("gone")).unwrap();
        git(&root, &["add", "staged"]);
        git(&root, &["mv", "old name", "new name"]);
        write(&root, "added", "z");
        git(&root, &["add", "added"]);
        write(&root, "new folder/a", "");
        // Windows takes no line break in a name.
        let odd = if cfg!(windows) { "new folder/b c" } else { "new folder/b\nc" };
        write(&root, odd, "");
        write(&root, "target/out/x", "");
        write(&root, "x.log", "");
        let expected: BTreeMap<PathBuf, FileStatus> = [
            ("changed", FileStatus::Modified),
            ("staged", FileStatus::Modified),
            ("gone", FileStatus::Deleted),
            ("new name", FileStatus::Renamed),
            ("added", FileStatus::Added),
            ("new folder/a", FileStatus::Untracked),
            (odd, FileStatus::Untracked),
            ("target", FileStatus::Ignored),
            ("x.log", FileStatus::Ignored),
        ]
        .map(|(name, status)| (root.join(name), status))
        .into();
        assert_eq!(status(&root).unwrap(), expected);
    }

    #[test]
    fn both_sides_changed_is_a_conflict() {
        let Some((_dir, root)) = repository() else { return };
        let commit = |text: &str| {
            write(&root, "a", text);
            git(&root, &["add", "a"]);
            git(&root, &["commit", "-qm", text])
        };
        commit("base");
        git(&root, &["switch", "-qc", "other"]);
        commit("theirs");
        git(&root, &["switch", "-q", "main"]);
        commit("ours");
        merge_with_conflicts(&root);
        assert_eq!(status(&root).unwrap()[&root.join("a")], FileStatus::Conflicted);
    }

    #[test]
    fn a_worktree_a_lone_commit_and_a_new_branch_are_told_by_name() {
        let Some((_dir, root)) = repository() else { return };
        assert_eq!(branch(&root).unwrap(), "main", "without a commit");
        assert_eq!(status(&root).unwrap(), BTreeMap::new());
        write(&root, "a b", "main");
        assert_eq!(status(&root).unwrap(), [(root.join("a b"), FileStatus::Untracked)].into());
        git(&root, &["add", "."]);
        assert_eq!(status(&root).unwrap(), [(root.join("a b"), FileStatus::Added)].into());
        git(&root, &["commit", "-qm", "first"]);
        let side = root.join("side tree");
        git(&root, &["worktree", "add", "-q", "-b", "feature/é", "side tree"]);
        assert_eq!((repo_root(&side.join("a b")), branch(&side)), (Some(side.clone()), Some("feature/é".to_string())));
        write(&side, "a b", "side");
        git(&side, &["commit", "-qam", "second"]);
        write(&side, "a b", "now");
        assert_eq!(status(&side).unwrap(), [(side.join("a b"), FileStatus::Modified)].into());
        assert_eq!(head_text(&side, &side.join("a b")).unwrap().unwrap(), b"side");
        assert_eq!(head_text(&root, &root.join("a b")).unwrap().unwrap(), b"main");
        git(&root, &["switch", "-q", "--detach"]);
        let commit = branch(&root).unwrap();
        assert!(commit.len() == 7 && commit.bytes().all(|b| b.is_ascii_hexdigit()), "{commit}");
    }

    #[test]
    fn names_with_anything_in_them_are_found_as_they_are_on_the_disk() {
        let Some((_dir, root)) = repository() else { return };
        // The last two have their accents as characters of their own, as the Finder may write them.
        let names = ["-n", "\"q\"", "a\tb", " x ", "back\\slash", "HEAD:x", "日本/語", "e\u{301}.txt", "O\u{308}l/a\u{308} b"];
        let on_windows = |name: &&str| name.chars().all(|c| !"\"\t\\:".contains(c)) && !name.ends_with(' ');
        let names: Vec<&str> = names.into_iter().filter(|name| cfg!(unix) || on_windows(name)).collect();
        for name in &names {
            write(&root, name, name);
        }
        let all = |status: FileStatus| names.iter().map(|name| (root.join(name), status)).collect::<BTreeMap<_, _>>();
        assert_eq!(status(&root).unwrap(), all(FileStatus::Untracked));
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "first"]);
        for name in &names {
            write(&root, name, "new");
            assert_eq!(head_text(&root, &root.join(name)).unwrap().as_deref(), Some(name.as_bytes()), "{name:?}");
        }
        assert_eq!(status(&root).unwrap(), all(FileStatus::Modified));
        assert_eq!(head_text(&root, Path::new("e\u{301}")).unwrap(), None);
    }

    #[test]
    fn every_kind_of_conflict_is_one_and_a_renamed_file_stays_renamed_when_edited() {
        let Some((_dir, root)) = repository() else { return };
        let text = "a text of some length\nwith a few lines\nto be recognised\n";
        for name in ["edited", "we delete", "they delete", "old é name"] {
            write(&root, name, text);
        }
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "base"]);
        git(&root, &["switch", "-qc", "other"]);
        for name in ["edited", "we delete", "both add"] {
            write(&root, name, "theirs\n");
        }
        std::fs::remove_file(root.join("they delete")).unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "theirs"]);
        git(&root, &["switch", "-q", "main"]);
        for name in ["edited", "they delete", "both add"] {
            write(&root, name, "ours\n");
        }
        std::fs::remove_file(root.join("we delete")).unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "ours"]);
        git(&root, &["mv", "old é name", "new é name"]);
        write(&root, "new é name", &format!("{text}one more\n"));
        let renamed = status(&root).unwrap();
        assert_eq!(renamed, [(root.join("new é name"), FileStatus::Renamed)].into());
        git(&root, &["stash", "-q"]);
        merge_with_conflicts(&root);
        let conflicts = ["edited", "we delete", "they delete", "both add"].map(|name| (root.join(name), FileStatus::Conflicted));
        assert_eq!(status(&root).unwrap(), conflicts.into());
        assert_eq!(branch(&root).unwrap(), "main");
    }

    #[test]
    fn a_repository_with_its_branches_in_a_table_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let made = std::process::Command::new("git").args(["init", "-q", "-b", "topic/x", "--ref-format=reftable"]).arg(dir.path()).output();
        // Older versions of Git do not know the format.
        if !made.is_ok_and(|output| output.status.success()) {
            return;
        }
        assert_eq!(branch(dir.path()).unwrap(), "topic/x");
        git(dir.path(), &["commit", "-q", "--allow-empty", "-m", "first"]);
        git(dir.path(), &["switch", "-q", "--detach"]);
        assert_eq!(branch(dir.path()).unwrap().len(), 7);
    }

    #[test]
    fn a_commit_can_be_seen_in_one_of_the_signs() {
        let Some((_dir, root)) = repository() else { return };
        let seen = || signs(&root).iter().map(|file| std::fs::read(file).ok()).collect::<Vec<_>>();
        let before = seen();
        write(&root, "a", "text");
        git(&root, &["add", "."]);
        let added = seen();
        git(&root, &["commit", "-qm", "first"]);
        assert!(before != added && added != seen());
        assert_eq!(signs(tempfile::tempdir().unwrap().path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn git_tells_the_branch_when_the_head_file_only_holds_a_place() {
        let Some((_dir, root)) = repository() else { return };
        assert_eq!(branch_in_table(&root).unwrap(), "main", "it knows this in every format");
        git(&root, &["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&root, &["switch", "-q", "--detach"]);
        assert_eq!(branch_in_table(&root).unwrap().len(), 7, "the commit where there is no branch");
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/.invalid\n").unwrap();
        assert_eq!(branch(&root), None, "and here there is no table");
    }

    #[test]
    fn a_folder_without_a_repository_is_a_friendly_error() {
        let dir = tempfile::tempdir().unwrap();
        if program::find().is_ok() {
            let error = status(dir.path()).unwrap_err();
            assert!(error.contains("not in a Git repository"), "{error}");
        }
        assert!(status(Path::new("/no/such/folder")).is_err());
    }
}
