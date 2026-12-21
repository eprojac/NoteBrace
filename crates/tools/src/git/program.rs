//! Finding and running the `git` program.
// A web page has no programs: there `find` says so, and the rest is not used.
#![cfg_attr(target_family = "wasm", allow(dead_code, unused_imports))]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use crate::process::{RunError, is_program, run as run_process};

/// Folders that are searched after the `PATH`, which is short for an app started from the Finder.
#[cfg(not(windows))]
fn usual() -> Vec<PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin"].map(PathBuf::from).to_vec()
}

/// Folders that are searched after the `PATH`: where the installer of Git for Windows puts it, for
/// everybody and for one user.
#[cfg(windows)]
fn usual() -> Vec<PathBuf> {
    let places = [("ProgramFiles", r"Git\cmd"), ("LOCALAPPDATA", r"Programs\Git\cmd")];
    let found = places.into_iter().filter_map(|(name, below)| Some(PathBuf::from(std::env::var_os(name)?).join(below)));
    // On a path without a drive, anyone who may write to the current drive could put a program.
    found.filter(|folder| folder.is_absolute()).collect()
}

/// The folders of a `PATH`, then the usual ones. One that is relative starts at whatever folder is open
/// right now, and a repository could have put programs of its own there.
fn folders(path: &OsStr) -> impl Iterator<Item = PathBuf> {
    std::env::split_paths(path).filter(|folder| folder.is_absolute()).chain(usual())
}

/// A web page runs no programs.
#[cfg(target_family = "wasm")]
pub(super) fn find() -> Result<&'static Path, String> {
    Err("A web page cannot run Git, so it shows no changes and no file status.".into())
}

/// Where Git is, or a message that says it is missing. Only a hit is remembered: it may be installed
/// while the editor runs.
#[cfg(not(target_family = "wasm"))]
pub(super) fn find() -> Result<&'static Path, String> {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    if let Some(found) = FOUND.get() {
        return Ok(found);
    }
    let found = look(folders(&std::env::var_os("PATH").unwrap_or_default()))?;
    Ok(FOUND.get_or_init(|| found))
}

fn look(folders: impl Iterator<Item = PathBuf>) -> Result<PathBuf, String> {
    let mut places = folders.map(|folder| folder.join(if cfg!(windows) { "git.exe" } else { "git" }));
    let found = places.find(|git| is_program(git));
    found.ok_or_else(|| "Git was not found on this computer. Install it to see changes and file status.".to_string())
}

/// Runs `git` in `root` and returns what it printed. The error is a message for the user.
pub(super) fn run(root: &Path, arguments: &[&str], input: &[u8], timeout: Duration, limit: usize) -> Result<Vec<u8>, String> {
    run_at(find()?, root, arguments, input, timeout, limit)
}

fn run_at(git: &Path, root: &Path, arguments: &[&str], input: &[u8], timeout: Duration, limit: usize) -> Result<Vec<u8>, String> {
    let mut command = Command::new(git);
    // The file system monitor is a program that the repository chooses: never start it from here.
    command.args(["--no-optional-locks", "--no-pager", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false"]);
    command.arg("-C").arg(root).args(arguments);
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR"] {
        command.env_remove(name);
    }
    command.envs([("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_NO_LAZY_FETCH", "1"), ("LC_ALL", "C")]);
    // Filters such as git-lfs are looked up in the PATH.
    let path = std::env::var_os("PATH").unwrap_or_default();
    command.env("PATH", std::env::join_paths(folders(&path)).unwrap_or(path));
    let output = run_process(command, input, timeout, limit).map_err(|error| match error {
        RunError::NotStarted(why) => format!("Git could not be started: {why}"),
        RunError::Timeout => format!("Git did not answer within {} seconds.", timeout.as_secs()),
        RunError::TooMuchOutput => "Git sent more than the editor can take.".to_string(),
    })?;
    if output.success { Ok(output.stdout) } else { Err(explain(&String::from_utf8_lossy(&output.stderr))) }
}

fn explain(message: &str) -> String {
    if message.contains("not a git repository") {
        return "This folder is not in a Git repository.".to_string();
    }
    if message.contains("dubious ownership") {
        return "Git does not trust this repository because another user owns it. \"git config --global --add safe.directory\" with its folder allows it.".to_string();
    }
    let line = message.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("it gave no reason");
    format!("Git failed: {}", line.trim_start_matches("fatal: ").trim_start_matches("error: "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_for_people() {
        assert_eq!(explain("fatal: not a git repository (or any parent): .git\n"), "This folder is not in a Git repository.");
        assert_eq!(explain("\nfatal: bad object\nmore"), "Git failed: bad object");
        assert_eq!(explain(""), "Git failed: it gave no reason");
        assert!(explain("fatal: detected dubious ownership in repository at '/x'").contains("another user"));
    }

    #[test]
    fn git_is_taken_from_the_first_folder_that_has_it() {
        let [empty, text, full] = [(); 3].map(|()| tempfile::tempdir().unwrap());
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        let git = full.path().join(name);
        #[cfg(windows)]
        std::fs::write(&git, "").unwrap();
        #[cfg(unix)]
        crate::util::write_script(&git, "#!/bin/sh\n");
        // A file that cannot be started is none.
        std::fs::write(text.path().join(if cfg!(windows) { "git" } else { name }), "").unwrap();
        let folders = [empty.path(), text.path(), full.path()].map(Path::to_path_buf);
        assert_eq!(look(folders.into_iter()), Ok(git));
        let missing = look([empty.path().to_path_buf()].into_iter()).unwrap_err();
        assert!(missing.contains("not found on this computer. Install it"), "{missing}");
    }

    #[test]
    fn folders_that_move_with_the_open_one_are_never_searched() {
        let own = tempfile::tempdir().unwrap();
        let path = std::env::join_paths(["", "bin", ".", own.path().to_str().unwrap()].map(PathBuf::from)).unwrap();
        let searched: Vec<PathBuf> = folders(&path).collect();
        assert_eq!(searched[0], own.path());
        assert!(searched.iter().all(|folder| folder.is_absolute()), "{searched:?}");
    }

    /// Starting `/usr/bin/git` on a Mac without developer tools would open a window.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_git_of_the_developer_tools_answers_when_it_is_taken() {
        if is_program(Path::new("/usr/bin/git")) {
            let version = run_at(Path::new("/usr/bin/git"), Path::new("/"), &["--version"], b"", Duration::from_secs(20), 4096);
            assert!(version.unwrap().starts_with(b"git version"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_git_that_does_not_answer_well_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let git = dir.path().join("git");
        crate::util::write_script(&git, "#!/bin/sh\ncase \"$*\" in *slow) sleep 60;; *much) yes;; esac\n");
        let ask = |git: &Path, what: &str, seconds: u64| run_at(git, dir.path(), &[what], b"", Duration::from_secs(seconds), 1000).unwrap_err();
        assert_eq!(ask(&git, "slow", 1), "Git did not answer within 1 seconds.");
        assert_eq!(ask(&git, "much", 60), "Git sent more than the editor can take.");
        assert!(ask(&dir.path().join("gone"), "status", 60).starts_with("Git could not be started: "));
    }
}
