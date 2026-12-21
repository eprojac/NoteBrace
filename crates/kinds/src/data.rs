//! `data/kinds.toml`, read once.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

/// A group of files people know under one name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    pub id: String,
    pub title: String,
    /// One sentence about it.
    pub detail: String,
    /// Without the dot, in lower case.
    pub endings: Vec<String>,
    /// Files known by their whole name; a `*` stands for anything.
    pub names: Vec<String>,
    /// The types Linux itself has for these endings.
    pub mimes: Vec<String>,
    /// In the set that is ticked at first.
    pub recommended: bool,
    /// What file managers call a single file of the kind.
    pub(crate) one: String,
    /// Source code, rather than prose or data.
    #[serde(default)]
    pub(crate) code: bool,
}

/// What a system knows without NoteBrace.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Known {
    #[serde(rename = "known")]
    pub endings: Vec<String>,
    /// Types of these endings that it does not count as kinds of plain text.
    pub types: Vec<String>,
    /// Types that only its newer versions know, with their endings.
    #[serde(default)]
    pub newer: BTreeMap<String, Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Data {
    #[serde(rename = "kind")]
    kinds: Vec<Kind>,
    other_meanings: BTreeMap<String, String>,
    pub macos: Known,
    pub linux: Known,
}

impl Data {
    /// Every ending, with the kind it belongs to.
    pub fn endings(&self) -> impl Iterator<Item = (&str, &Kind)> {
        self.kinds.iter().flat_map(|kind| kind.endings.iter().map(move |ending| (ending.as_str(), kind)))
    }
}

pub(crate) fn data() -> &'static Data {
    // The file is part of the program, and the tests read it.
    static DATA: LazyLock<Data> = LazyLock::new(|| toml::from_str(include_str!("../data/kinds.toml")).unwrap_or_default());
    &DATA
}

pub fn kinds() -> &'static [Kind] {
    &data().kinds
}

/// What else files with this ending can be, such as "video recordings" for `ts`.
pub fn other_meaning(ending: &str) -> Option<&'static str> {
    data().other_meanings.get(ending).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use super::*;
    use crate::valid_ending;

    fn kind_of(ending: &str) -> &'static Kind {
        data().endings().find(|(e, _)| *e == ending).unwrap_or_else(|| panic!("{ending} is in no kind")).1
    }

    #[test]
    fn the_list_is_read_whole() {
        toml::from_str::<Data>(include_str!("../data/kinds.toml")).unwrap();
        assert!(kinds().len() >= 15, "{}", kinds().len());
        let ids: BTreeSet<&str> = kinds().iter().map(|k| k.id.as_str()).collect();
        assert_eq!(ids.len(), kinds().len());
        for kind in kinds() {
            assert!(!kind.title.is_empty() && kind.detail.ends_with('.') && !kind.endings.is_empty(), "{}", kind.id);
            assert!(!kind.one.is_empty() && !kind.one.contains(['<', '&']), "{}: it goes into XML as it is", kind.id);
        }
    }

    #[test]
    fn every_ending_is_valid_and_in_one_kind_only() {
        let mut seen = BTreeMap::new();
        for (ending, kind) in data().endings() {
            assert_eq!(valid_ending(ending).as_deref(), Some(ending));
            assert_eq!(seen.insert(ending, &kind.id), None, "{ending}");
        }
        let data = data();
        for ending in data.macos.endings.iter().chain(&data.linux.endings).chain(data.other_meanings.keys()) {
            assert!(seen.contains_key(ending.as_str()), "{ending} is in no kind");
        }
        for ending in data.macos.newer.values().flatten() {
            assert!(seen.contains_key(ending.as_str()) && !data.macos.endings.contains(ending), "{ending}");
        }
    }

    #[test]
    fn names_and_types_look_like_names_and_types() {
        for kind in kinds() {
            for name in &kind.names {
                assert!(!name.is_empty() && !name.contains(['/', '\\', '"', '<', '&', ' ']), "{name}");
            }
            for mime in &kind.mimes {
                let (main, sub) = mime.split_once('/').unwrap();
                assert!(["text", "application", "image", "message", "model"].contains(&main), "{mime}");
                assert!(!sub.is_empty() && !sub.contains([';', '/', ' ']), "{mime}");
                assert_eq!(kinds().iter().filter(|k| k.mimes.contains(mime)).count(), 1, "{mime}");
            }
        }
    }

    #[test]
    fn what_other_apps_usually_open_is_not_recommended() {
        for ending in ["html", "htm", "svg", "csv", "plist", "ipynb", "url", "bat", "desktop", "pem"] {
            assert!(!kind_of(ending).recommended, "{ending}");
        }
        for ending in ["env", "rs", "py", "md", "json", "toml", "txt", "log", "ts"] {
            assert!(kind_of(ending).recommended, "{ending}");
        }
        assert_eq!(other_meaning("ts"), Some("video recordings"));
        assert_eq!(other_meaning("rs"), None);
    }

    /// Everything NoteBrace colours can be opened with it. The language files are read as text,
    /// because crates of this layer do not depend on each other.
    #[test]
    fn every_ending_and_name_of_a_language_is_in_a_kind() {
        #[derive(Deserialize)]
        struct Language {
            #[serde(default)]
            extensions: Vec<String>,
            #[serde(default)]
            file_names: Vec<String>,
        }
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../syntax/languages");
        let endings: BTreeSet<&str> = data().endings().map(|(e, _)| e).collect();
        let names: BTreeSet<&str> = kinds().iter().flat_map(|k| &k.names).map(String::as_str).collect();
        let mut read = 0;
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "toml") {
                continue;
            }
            let language: Language = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            for ending in &language.extensions {
                assert!(endings.contains(ending.as_str()), "{}: .{ending} is in no kind", path.display());
            }
            for name in &language.file_names {
                let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                let known = names.contains(name.as_str()) || ending.is_some_and(|e| endings.contains(e.as_str()));
                assert!(known, "{}: {name} is in no kind", path.display());
            }
            read += 1;
        }
        assert!(read > 40, "{read}");
    }
}
