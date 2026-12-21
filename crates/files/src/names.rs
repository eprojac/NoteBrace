//! Names for copies of a file, kept as short as a folder demands.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

/// The longest name a folder takes: in UTF-16 units on macOS and Windows, in bytes elsewhere.
const LONGEST: usize = 255;
/// A longer "extension" is a sentence that happens to hold a dot.
const LONGEST_EXTENSION: usize = 40;

/// `name` before its last dot, and the rest with the dot. A leading dot starts no extension.
pub(crate) fn split(name: &OsStr) -> (Cow<'_, OsStr>, OsString) {
    let path = std::path::Path::new(name);
    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) if units(extension) <= LONGEST_EXTENSION => {
            let mut tail = OsString::from(".");
            tail.push(extension);
            (Cow::Borrowed(stem), tail)
        }
        _ => (Cow::Borrowed(name), OsString::new()),
    }
}

/// `stem` and `tail` in one name that leaves room for `spare` more ASCII characters. Where that is
/// too long, the end of `stem` is cut off.
pub(crate) fn joined(stem: &OsStr, tail: &OsStr, spare: usize) -> OsString {
    let room = LONGEST.saturating_sub(units(tail)).saturating_sub(spare);
    let mut name = if units(stem) <= room { stem.to_owned() } else { cut(&stem.to_string_lossy(), room).into() };
    name.push(tail);
    name
}

/// As many whole characters from the start of `text` as fit in `room`.
fn cut(text: &str, room: usize) -> &str {
    let mut used = 0usize;
    let end = text.char_indices().find(|(_, c)| {
        used += if cfg!(any(target_os = "macos", windows)) { c.len_utf16() } else { c.len_utf8() };
        used > room
    });
    end.and_then(|(end, _)| text.get(..end)).unwrap_or(text)
}

fn units(name: &OsStr) -> usize {
    if cfg!(any(target_os = "macos", windows)) { name.to_string_lossy().encode_utf16().count() } else { name.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_split_at_its_extension() {
        for (name, stem, tail) in [
            ("a.txt", "a", ".txt"),
            ("a.tar.gz", "a.tar", ".gz"),
            (".env", ".env", ""),
            ("Makefile", "Makefile", ""),
            ("end.", "end", "."),
            ("漢字.md", "漢字", ".md"),
            ("", "", ""),
        ] {
            assert_eq!(split(name.as_ref()), (Cow::Borrowed(OsStr::new(stem)), tail.into()), "{name}");
        }
        let sentence = format!("No. {}", "x".repeat(60));
        assert_eq!(split(sentence.as_ref()).1, "");
    }

    #[test]
    fn only_a_name_that_is_too_long_is_cut_and_between_characters() {
        let join = |stem: &str, tail: &str, spare| joined(stem.as_ref(), tail.as_ref(), spare).into_string().unwrap();
        assert_eq!(join("notes", " 2.txt", 10), "notes 2.txt");
        assert_eq!(join(&"n".repeat(251), ".txt", 0).len(), 255);
        assert_eq!(join(&"n".repeat(251), " 2.txt", 10), format!("{} 2.txt", "n".repeat(239)));
        for letter in ["é", "漢", "😀", "e\u{301}"] {
            let name = join(&letter.repeat(255), " copy.txt", 0);
            assert!(units(name.as_ref()) <= LONGEST && units(name.as_ref()) > LONGEST - 4, "{letter}");
            assert!(name.ends_with(" copy.txt") && name.starts_with(letter));
        }
        // Nothing to cut: the system refuses such a name itself.
        assert_eq!(join("", &"x".repeat(300), 0).len(), 300);
    }
}
