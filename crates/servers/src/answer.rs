//! Reading the places a server answers with.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::units::{Units, lines};
use crate::uri;

/// More places than anybody looks through.
const MOST: usize = 1_000;
/// Lines of files up to this size are read to be shown.
const LONGEST_FILE: u64 = 32 << 20;

/// A place in a file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub path: PathBuf,
    /// Counted from 0.
    pub line: usize,
    character: usize,
    units: Units,
    /// The line as it is on the disk. Empty when it could not be read.
    pub text: String,
}

impl Spot {
    /// Bytes into `line`, the text of the line as the caller has it.
    pub fn column(&self, line: &str) -> usize {
        self.units.bytes(line, self.character)
    }
}

/// The places in the answer to a question for definitions or implementations: one place, a list of
/// them, a list of links, or nothing. Those that are no files of this computer are left out.
pub(crate) fn spots(answer: &Value, units: Units) -> Vec<Spot> {
    let one = std::slice::from_ref(answer);
    let all = answer.as_array().map_or(one, Vec::as_slice);
    let mut seen = HashSet::new();
    let mut spots: Vec<Spot> = all.iter().filter_map(|p| spot(p, units)).filter(|s| seen.insert(s.clone())).take(MOST).collect();
    fill_lines(&mut spots);
    spots
}

fn spot(place: &Value, units: Units) -> Option<Spot> {
    let is_link = place.get("targetUri").is_some();
    let range = if is_link { place.get("targetSelectionRange").or_else(|| place.get("targetRange")) } else { place.get("range") };
    let start = range?.get("start")?;
    let number = |name: &str| start.get(name).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    let path = uri::to_path(place.get(if is_link { "targetUri" } else { "uri" })?.as_str()?)?;
    Some(Spot { path, line: number("line")?, character: number("character")?, units, text: String::new() })
}

/// Reads every file once.
fn fill_lines(spots: &mut [Spot]) {
    let mut wanted: HashMap<PathBuf, HashMap<usize, String>> = HashMap::new();
    for spot in spots.iter() {
        wanted.entry(spot.path.clone()).or_default().insert(spot.line, String::new());
    }
    for (path, found) in &mut wanted {
        let text = read(path).unwrap_or_default();
        for (number, line) in lines(&text).enumerate() {
            if let Some(slot) = found.get_mut(&number) {
                line.clone_into(slot);
            }
        }
    }
    for spot in spots {
        spot.text = wanted.get(&spot.path).and_then(|found| found.get(&spot.line)).cloned().unwrap_or_default();
    }
}

fn read(path: &Path) -> Option<String> {
    let about = path.metadata().ok()?;
    if !about.is_file() || about.len() > LONGEST_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_shape_of_an_answer_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a b.rs");
        std::fs::write(&file, "one\r\n\u{1f600} two\r\n").unwrap();
        let uri = uri::of_path(&file).unwrap();
        let range =
            |line: u64, character: u64| json!({"start": {"line": line, "character": character}, "end": {"line": line, "character": character + 1}});
        let place = json!({"uri": uri, "range": range(1, 3)});
        let link = json!({"targetUri": uri, "targetRange": range(0, 0), "targetSelectionRange": range(1, 3), "originSelectionRange": range(9, 9)});
        for answer in [place.clone(), json!([place]), json!([link]), json!([place, link, place])] {
            let found = spots(&answer, Units::Utf16);
            assert_eq!(found.len(), 1, "{answer}");
            assert_eq!((found[0].line, found[0].text.as_str(), found[0].column(&found[0].text)), (1, "\u{1f600} two", 5));
        }
        assert_eq!(spots(&json!([{"uri": uri, "range": range(1, 5)}]), Units::Utf8)[0].column("\u{1f600} two"), 5);
        for nothing in [Value::Null, json!([]), json!({}), json!("x"), json!([{"uri": "jdt://x/y", "range": range(0, 0)}, {"uri": uri}, 3])] {
            assert!(spots(&nothing, Units::Utf16).is_empty(), "{nothing}");
        }
        // A file that is not there is still a place; its line is not known.
        let gone = uri::of_path(&dir.path().join("gone.rs")).unwrap();
        let gone = spots(&json!({"uri": gone, "range": range(7, 2)}), Units::Utf16);
        assert_eq!((gone[0].line, gone[0].text.as_str(), gone[0].column("abc")), (7, "", 2));
    }

    #[test]
    fn what_has_no_lines_to_show_is_still_a_place() {
        let dir = tempfile::tempdir().unwrap();
        let huge = dir.path().join("huge.rs");
        std::fs::File::create(&huge).unwrap().set_len(LONGEST_FILE + 1).unwrap();
        for path in [dir.path().to_owned(), huge] {
            let start = json!({"line": 0, "character": 0});
            let found = spots(&json!({"uri": uri::of_path(&path).unwrap(), "range": {"start": start}}), Units::Utf16);
            assert_eq!((found.len(), &found[0].path, found[0].text.as_str()), (1, &path, ""));
        }
    }
}
