//! The table of the usual servers, `data/servers.toml`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

const TEXT: &str = include_str!("../data/servers.toml");

/// The usual servers for a group of languages.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Known {
    /// Keys of languages, and what the protocol calls them.
    pub languages: BTreeMap<String, String>,
    pub commands: Vec<Vec<String>>,
    pub root_files: Vec<String>,
    #[serde(default)]
    pub side_work: Vec<String>,
    #[serde(default)]
    pub watches: bool,
}

#[derive(Deserialize, Default)]
struct File {
    server: Vec<Known>,
}

pub(crate) fn table() -> &'static [Known] {
    static TABLE: LazyLock<Vec<Known>> = LazyLock::new(|| toml::from_str::<File>(TEXT).unwrap_or_default().server);
    &TABLE
}

pub(crate) fn of(language: &str) -> Option<&'static Known> {
    table().iter().find(|k| k.languages.contains_key(language))
}

/// The names of the usual servers for the language with this key, the preferred one first. Empty when
/// none is known.
pub fn usual(language: &str) -> Vec<&'static str> {
    of(language).into_iter().flat_map(|k| &k.commands).filter_map(|c| c.first()).map(String::as_str).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_well_formed() {
        toml::from_str::<File>(TEXT).unwrap();
        let mut seen = std::collections::HashSet::new();
        for k in table() {
            assert!(!k.commands.is_empty() && k.commands.iter().all(|c| c.iter().all(|word| !word.is_empty())), "{k:?}");
            assert!(k.commands.iter().all(|c| c.first().is_some_and(|name| !name.contains(['/', '\\']))), "{k:?}");
            assert!(!k.root_files.is_empty() && k.root_files.iter().all(|f| !f.contains('/')), "{k:?}");
            assert!(k.side_work.iter().all(|word| *word == word.to_lowercase()), "{k:?}");
            assert!(k.languages.iter().all(|(key, id)| !id.is_empty() && seen.insert(key)), "a language is there twice: {k:?}");
        }
        assert_eq!(usual("rust"), ["rust-analyzer"]);
        assert!(usual("plain").is_empty());
    }

    /// The other crate is not used here, so its files are looked at.
    #[test]
    fn every_language_is_one_the_editor_knows() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../syntax/languages");
        for key in table().iter().flat_map(|k| k.languages.keys()) {
            assert!(std::path::Path::new(folder).join(format!("{key}.toml")).is_file(), "there is no language {key}");
        }
    }
}
