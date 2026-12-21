//! The `PATH` a build runs with. An app started from the Dock or Finder gets a very short one, so the
//! user's login shell is asked once for the one it sets up.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(3);
/// Stands before the answer, because start-up files may print anything.
const MARK: &str = "notebrace-path=";

/// The search path: the one of the login shell, then what this process has besides it. The first
/// call may take up to three seconds; call it from a background thread.
pub fn search_path() -> OsString {
    static LOGIN: OnceLock<Option<String>> = OnceLock::new();
    let login = LOGIN.get_or_init(|| {
        if cfg!(windows) {
            return None;
        }
        let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty()).unwrap_or_else(|| default_shell().into());
        ask(Path::new(&shell), TIMEOUT)
    });
    merge(login.as_deref(), std::env::var_os("PATH").as_deref())
}

fn default_shell() -> &'static str {
    if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" }
}

fn ask(shell: &Path, timeout: Duration) -> Option<String> {
    let mut command = Command::new(shell);
    command.args(["-l", "-c", &format!("printf '\\n{MARK}%s\\n' \"$PATH\"")]);
    command.current_dir(std::env::home_dir().filter(|home| home.is_dir()).unwrap_or_else(|| "/".into()));
    let output = crate::process::run(command, b"", timeout, 1 << 20).inspect_err(|error| log::warn!("login shell: {error:?}")).ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let path = text.lines().rev().find_map(|line| line.strip_prefix(MARK))?.trim();
    (!path.is_empty()).then(|| path.to_string())
}

fn merge(first: Option<&str>, second: Option<&OsStr>) -> OsString {
    let mut folders: Vec<std::path::PathBuf> = Vec::new();
    for path in [first.map(OsStr::new), second].into_iter().flatten() {
        for folder in std::env::split_paths(path) {
            if !folder.as_os_str().is_empty() && !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    std::env::join_paths(folders).unwrap_or_else(|_| second.unwrap_or_default().to_os_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn fake_shell(dir: &Path, script: &str) -> std::path::PathBuf {
        let path = dir.join("shell");
        crate::util::write_script(&path, &format!("#!/bin/sh\n{script}\n"));
        path
    }

    #[test]
    fn paths_are_joined_without_repeats_login_shell_first() {
        assert_eq!(merge(Some("/opt/bin:/usr/bin"), Some(OsStr::new("/usr/bin:/bin::/opt/bin"))), "/opt/bin:/usr/bin:/bin");
        assert_eq!(merge(None, Some(OsStr::new("/bin"))), "/bin");
        assert_eq!(merge(None, None), "");
    }

    #[test]
    fn noise_from_start_up_files_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(dir.path(), "echo welcome; PATH=/my/bin; eval \"$3\"; echo bye");
        assert_eq!(ask(&shell, Duration::from_secs(10)).unwrap(), "/my/bin");
    }

    #[test]
    fn a_shell_that_hangs_or_is_missing_gives_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(dir.path(), "sleep 30");
        let started = std::time::Instant::now();
        assert_eq!(ask(&shell, Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(ask(Path::new("/no/such/shell"), TIMEOUT), None);
    }

    #[test]
    fn the_search_path_holds_the_system_folders() {
        assert!(std::env::split_paths(&search_path()).any(|folder| folder == Path::new("/bin")));
    }

    #[test]
    fn without_a_shell_named_the_one_of_the_system_is_asked() {
        let path = ask(Path::new(default_shell()), TIMEOUT).unwrap();
        assert!(std::env::split_paths(&path).any(|folder| folder == Path::new("/bin")), "{path}");
    }
}
