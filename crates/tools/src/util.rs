//! Small helpers shared by the modules.

use std::ops::Range;
use std::path::Path;

/// `text[range]`, or an empty string when the range is out of bounds or splits a character.
pub(crate) fn slice(text: &str, range: Range<usize>) -> &str {
    text.get(range).unwrap_or("")
}

/// The whitespace a line starts with.
pub(crate) fn leading_space(line: &str) -> &str {
    let end = line.find(|c: char| !c.is_whitespace()).unwrap_or(line.len());
    slice(line, 0..end)
}

/// The longest prefix both strings share, cut at a character boundary.
pub(crate) fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let len = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    slice(a, 0..len)
}

/// The `*.json` files of a folder in name order. A missing folder is an empty list.
pub(crate) fn json_files(dir: &Path, problems: &mut Vec<String>) -> Vec<std::path::PathBuf> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // A web page has no folders of its own, so none of the user's.
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::Unsupported) => return Vec::new(),
        Err(error) => {
            problems.push(format!("Could not read the folder {}: {error}", dir.display()));
            return Vec::new();
        }
    };
    let mut files: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) && path.is_file())
        .collect();
    files.sort();
    files
}

/// Largest snippet or build file that is read.
const MAX_JSON: u64 = 4 << 20;

/// Reads a JSON file that may hold comments and trailing commas. The error names the file.
pub(crate) fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(path).map_err(|error| format!("{name}: {error}"))?.len();
    if size > MAX_JSON {
        return Err(format!("{name}: the file is larger than 4 MB"));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{name}: {error}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{name}: the file is not UTF-8 text"))?;
    let doc = craft_jsonc::parse(&text, false).map_err(|error| format!("{name}: {error}"))?;
    if doc.root.is_none() {
        return Err(format!("{name}: the file is empty"));
    }
    Ok(doc.to_value())
}

/// A program for a test to start. Another process writes it: Linux does not start a file while anyone
/// has it open for writing, and a program that another test starts just then holds what this one has
/// open.
#[cfg(all(test, unix))]
pub(crate) fn write_script(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    let draft = path.with_extension("txt");
    std::fs::write(&draft, text).unwrap();
    std::fs::set_permissions(&draft, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(std::process::Command::new("cp").arg("-p").arg(&draft).arg(path).status().unwrap().success());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_outside_the_text_or_inside_a_character_is_empty() {
        assert_eq!(slice("añb", 0..1), "a");
        assert_eq!(slice("añb", 0..2), "");
        assert_eq!(slice("añb", 3..99), "");
    }

    #[test]
    fn common_prefixes_stop_at_whole_characters() {
        assert_eq!(common_prefix("  \t x", "  \ty"), "  \t");
        assert_eq!(common_prefix("é", "è"), "");
    }
}
