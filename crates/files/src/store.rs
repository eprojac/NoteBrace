//! JSON values on disk, for the session, the unsaved text in it and other state of the app.
//!
//! A value is replaced in one step, so a crash leaves the old one. A file that cannot be read is
//! set aside rather than deleted, and the app starts without it.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::dirs::create_private;
use crate::error::sentence;
use crate::names::joined;
use crate::save::write_private;
use crate::{FileError, read_bytes};

/// How many damaged versions of one file are kept.
const KEPT: u32 = 9;

/// The value in the file at `path`. `None` when there is no file, or when it does not hold a `T`:
/// it is then renamed to `<name>.damaged-1` (up to 9), so it can still be looked at.
pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    read_or_aside(path).ok().flatten()
}

/// [`read`], with the new name of a file that did not hold a `T` as the error.
pub fn read_or_aside<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, PathBuf> {
    let bytes = match read_bytes(path) {
        Ok((bytes, _)) => bytes,
        Err(FileError::NotFound) => return Ok(None),
        Err(e) => {
            log::warn!("{} could not be read: {e}", path.display());
            return Ok(None);
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(Some(value)),
        Err(e) => {
            let aside = damaged_name(path);
            if let Err(move_error) = std::fs::rename(path, &aside) {
                log::warn!("{} is damaged ({e}) and could not be moved aside ({move_error})", path.display());
                return Err(path.to_path_buf());
            }
            log::warn!("{} is damaged ({e}); it was moved to {}", path.display(), aside.display());
            Err(aside)
        }
    }
}

/// Writes `value` to `path` in one step. Missing folders are created. A new file is readable by
/// the user only, since the session can hold unsaved text of any kind.
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), FileError> {
    let mut bytes = serde_json::to_vec(value).map_err(|e| FileError::Io(sentence(&e.to_string())))?;
    bytes.push(b'\n');
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty() && !dir.is_dir()) {
        create_private(dir)?;
    }
    write_private(path, &bytes).map(drop)
}

/// The first free name for a damaged file; the last one is used again and again.
fn damaged_name(path: &Path) -> PathBuf {
    let name = |number: u32| {
        let name = path.file_name().unwrap_or_default();
        path.with_file_name(joined(name, format!(".damaged-{number}").as_ref(), 0))
    };
    (1..KEPT).map(name).find(|free| std::fs::symlink_metadata(free).is_err()).unwrap_or_else(|| name(KEPT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn a_value_is_read_back_and_folders_are_created() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Session/windows/one.json");
        let value = BTreeMap::from([("text".to_owned(), "漢字 \u{0} \"quoted\" 👩‍💻\n".to_owned())]);
        write(&path, &value).unwrap();
        assert_eq!(read::<BTreeMap<String, String>>(&path), Some(value));
        write(&path, &BTreeMap::from([("a", 1)])).unwrap();
        assert_eq!(read::<BTreeMap<String, i32>>(&path), Some(BTreeMap::from([("a".to_owned(), 1)])));
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_what_is_stored() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        write(&path, &"unsaved text").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_missing_file_is_no_value_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read::<i32>(&dir.path().join("missing.json")), None);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_not_fatal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        for (round, damaged) in ["{\"half\": [1, 2", "", "\"another type\"", "\u{0}\u{0}"].into_iter().enumerate() {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(read::<Vec<i32>>(&path), None);
            assert!(!path.exists());
            let aside = dir.path().join(format!("session.json.damaged-{}", round + 1));
            assert_eq!(std::fs::read_to_string(aside).unwrap(), damaged);
        }
        write(&path, &vec![1]).unwrap();
        assert_eq!(read::<Vec<i32>>(&path), Some(vec![1]));
    }

    #[test]
    fn damaged_files_do_not_pile_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        for _ in 0..20 {
            std::fs::write(&path, "{").unwrap();
            assert_eq!(read::<Vec<i32>>(&path), None);
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), KEPT as usize);
    }

    #[test]
    fn a_damaged_file_that_cannot_be_set_aside_stays_and_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        // Every name for a damaged version is taken, the last one by something a file cannot replace.
        for number in 1..=KEPT {
            std::fs::create_dir_all(dir.path().join(format!("session.json.damaged-{number}/inside"))).unwrap();
        }
        std::fs::write(&path, "{").unwrap();
        assert_eq!(read_or_aside::<i32>(&path), Err(path.clone()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }

    #[test]
    fn a_value_that_cannot_be_stored_leaves_the_old_one_and_nothing_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        write(&path, &1).unwrap();
        // JSON has only text as a key.
        assert!(matches!(write(&path, &BTreeMap::from([(vec![1], 2)])), Err(FileError::Io(_))));
        assert!(write(&path.join("below a file.json"), &2).is_err());
        assert_eq!(write(dir.path(), &2), Err(FileError::NotAFile));
        assert_eq!(read::<i32>(dir.path()), None);
        assert_eq!(read::<i32>(&path), Some(1));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_file_with_the_longest_name_is_set_aside_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("n".repeat(255));
        for left in 1..=2 {
            std::fs::write(&path, "{").unwrap();
            assert_eq!(read::<i32>(&path), None);
            assert!(!path.exists());
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), left);
        }
    }

    #[test]
    fn deeply_nested_json_is_damage_and_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(&path, "[".repeat(1_000_000)).unwrap();
        assert_eq!(read::<serde_json::Value>(&path), None);
        assert!(!path.exists());
    }
}
