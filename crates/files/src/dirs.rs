//! The folders NoteBrace keeps its own files in.
//!
//! Everything is below one folder: `~/Library/Application Support/NoteBrace` on macOS,
//! `%APPDATA%\NoteBrace` on Windows and `$XDG_CONFIG_HOME/notebrace` (`~/.config/notebrace`)
//! elsewhere. The environment variable `NOTEBRACE_HOME` names another one, and [`set_root`] wins
//! over both.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{PoisonError, RwLock};

use crate::FileError;

static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The folder everything is in.
pub fn settings() -> PathBuf {
    if let Some(chosen) = CHOSEN.read().unwrap_or_else(PoisonError::into_inner).clone() {
        return chosen;
    }
    root_with(|key| std::env::var_os(key), std::env::home_dir())
}

/// Where the user's settings, key bindings, snippets, colour schemes and builds are.
pub fn user() -> PathBuf {
    settings().join("User")
}

/// Where the open windows and unsaved text are kept between runs.
pub fn session() -> PathBuf {
    settings().join("Session")
}

/// Uses `root` for the rest of the process, for a separate profile or a test. Set it before
/// anything is read: paths handed out earlier do not change. A relative path starts in the current
/// folder, and stays there when that changes.
pub fn set_root(root: PathBuf) {
    let root = std::path::absolute(&root).unwrap_or(root);
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = Some(root);
}

/// Creates the folders that are missing. The session holds unsaved text, so on Unix only the user
/// may look into it.
pub fn create() -> Result<(), FileError> {
    std::fs::create_dir_all(user())?;
    create_private(&session())
}

/// Creates `dir` and the folders above it, for this user only where the system has permissions.
pub(crate) fn create_private(dir: &std::path::Path) -> Result<(), FileError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    Ok(builder.create(dir)?)
}

fn root_with(env: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> PathBuf {
    let folder = |key: &str| env(key).filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some(root) = folder("NOTEBRACE_HOME") {
        return std::path::absolute(&root).unwrap_or(root);
    }
    let platform = if cfg!(target_os = "macos") {
        home.map(|home| home.join("Library/Application Support/NoteBrace"))
    } else if cfg!(windows) {
        folder("APPDATA").or_else(|| home.map(|home| home.join("AppData/Roaming"))).map(|data| data.join("NoteBrace"))
    } else {
        // The specification says to ignore a relative path.
        let config = folder("XDG_CONFIG_HOME").filter(|config| config.is_absolute());
        config.or_else(|| home.map(|home| home.join(".config"))).map(|config| config.join("notebrace"))
    };
    // An account without a home folder: the settings last as long as the temporary files.
    platform.unwrap_or_else(|| std::env::temp_dir().join("NoteBrace"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_variable_wins_over_the_platforms_folder() {
        let home = || Some(PathBuf::from("/home/me"));
        let env = |key: &str| (key == "NOTEBRACE_HOME").then(|| OsString::from("/elsewhere/brace"));
        // Windows puts the current drive before it.
        assert_eq!(root_with(env, home()), std::path::absolute("/elsewhere/brace").unwrap());
        let empty = |key: &str| (key == "NOTEBRACE_HOME").then(OsString::new);
        let usual = root_with(empty, home());
        assert_eq!(usual, root_with(|_| None, home()));
        assert!(usual.starts_with("/home/me"), "{}", usual.display());
        assert!(usual.ends_with("NoteBrace") || usual.ends_with("notebrace"));
    }

    #[test]
    fn a_process_that_chose_no_folder_takes_the_one_in_the_environment() {
        let Some(dir) = crate::again::folder() else {
            let dir = tempfile::tempdir().unwrap();
            let name = "dirs::tests::a_process_that_chose_no_folder_takes_the_one_in_the_environment";
            return crate::again::run(name, dir.path(), &[("NOTEBRACE_HOME", dir.path().as_os_str())]);
        };
        assert_eq!((settings(), user(), session()), (dir.clone(), dir.join("User"), dir.join("Session")));
    }

    #[test]
    fn an_account_without_a_home_folder_still_gets_one() {
        assert!(root_with(|_| None, None).starts_with(std::env::temp_dir()));
    }

    #[test]
    fn a_chosen_folder_holds_the_user_and_session_folders() {
        // The only test of this crate that sets the process-wide folder.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("profile");
        set_root(root.clone());
        assert_eq!((settings(), user(), session()), (root.clone(), root.join("User"), root.join("Session")));
        create().unwrap();
        create().unwrap();
        assert!(user().is_dir() && session().is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(session()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        set_root(PathBuf::from("profile"));
        assert!(user().is_absolute() && user().ends_with("profile/User"), "{}", user().display());
    }
}
