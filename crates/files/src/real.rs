//! The real place of a file, written the way people write it.

use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

/// Where `path` really is: absolute, with links followed and names spelled as the disk has them.
///
/// Windows gives such a path as `\\?\C:\work`. That form shows up in titles and copied paths, and
/// many programs refuse it, so it becomes `C:\work` again wherever that means the same file. It stays
/// only for names that nothing but the long form can reach.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    #[cfg(target_family = "wasm")]
    return crate::memory::shared().canonical(path);
    #[cfg(not(target_family = "wasm"))]
    {
        let full = std::fs::canonicalize(path)?;
        Ok(plain(&full).unwrap_or(full))
    }
}

/// `path` without the `\\?\` of Windows. `None` when it has none or needs it.
pub(crate) fn plain(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else { return None };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => OsString::from(format!("{}:", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut place = OsString::from(r"\\");
            place.extend([server, r"\".as_ref(), share]);
            place
        }
        _ => return None,
    };
    let rest = parts.as_path();
    if rest.components().any(|part| matches!(part, Component::Normal(name) if is_special(&name.to_string_lossy()))) {
        return None;
    }
    plain.push(rest);
    Some(plain.into())
}

/// A name that Windows reads as something else in a plain path: a device, or a name whose end it cuts off.
fn is_special(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_port = || {
        let number = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
        number.is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"))
    };
    name.ends_with([' ', '.']) || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || is_port()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_a_meaning_of_their_own_are_known() {
        for name in ["aux", "NUL.txt", "con .log", "com7", "LPT1.a.b", "COM\u{b2}", "ends in a space ", "dot.", "conin$"] {
            assert!(is_special(name), "{name:?}");
        }
        for name in ["auxiliary", "null", "com", "com10", "lpt", "a.con", ".gitignore", "a b"] {
            assert!(!is_special(name), "{name:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_long_form_stays_only_where_it_is_needed() {
        let long = "x".repeat(300);
        for (full, short) in [
            (r"\\?\C:\work\a b\c.rs".to_string(), Some(r"C:\work\a b\c.rs".to_string())),
            (r"\\?\C:\".to_string(), Some(r"C:\".to_string())),
            (r"\\?\UNC\server\share\a".to_string(), Some(r"\\server\share\a".to_string())),
            (format!(r"\\?\C:\{long}\a"), Some(format!(r"C:\{long}\a"))),
            (r"\\?\C:\work\aux.txt".to_string(), None),
            (r"\\?\C:\work \a".to_string(), None),
            (r"\\?\Volume{1}\a".to_string(), None),
            (r"C:\work".to_string(), None),
            (r"\\server\share\a".to_string(), None),
        ] {
            assert_eq!(plain(Path::new(&full)), short.map(PathBuf::from), "{full}");
        }
    }

    #[test]
    fn the_real_place_of_a_file_is_written_plainly() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "").unwrap();
        let real = canonical(&dir.path().join("a.txt")).unwrap();
        assert!(real.is_absolute() && real.is_file() && !real.to_string_lossy().contains('?'), "{}", real.display());
        assert_eq!(real.parent(), canonical(dir.path()).ok().as_deref());
        assert!(canonical(&dir.path().join("missing")).is_err());
    }
}
