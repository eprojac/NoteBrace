//! Spelling in comments, strings and prose, with the suite's checker (craft-proof).

use std::ops::Range;

use notebrace_syntax::{LangId, Scope, Token};

use crate::brackets::scope_in;

/// Whether words in `scope` are prose worth checking in a text of this language.
fn is_prose(scope: Scope, lang: LangId, prose: bool) -> bool {
    if lang == LangId::PLAIN {
        return true;
    }
    match scope {
        Scope::Comment | Scope::DocComment | Scope::Heading | Scope::Quote => true,
        Scope::String | Scope::Text | Scope::Bold | Scope::Italic | Scope::Strike => prose,
        _ => false,
    }
}

/// Misspelt words of one line, as byte ranges. `prose` is true for languages that are mostly
/// text. Names with digits, capitals inside, underscores or paths are left alone.
pub fn check_line(line: &str, tokens: &[Token], lang: LangId, prose: bool, dictionary: &str, known: &dyn Fn(&str) -> bool) -> Vec<Range<usize>> {
    if line.len() > 4000 {
        return Vec::new();
    }
    let language = language(dictionary);
    craft_proof::words(line)
        .into_iter()
        .filter_map(|(a, b)| {
            let word = line.get(a..b)?;
            let joined = |c: Option<char>| c.is_some_and(|c| c == '_' || c == '/' || c == '\\' || c == '@' || c == '#' || c.is_ascii_digit());
            let touches = joined(line.get(..a)?.chars().next_back()) || joined(line.get(b..)?.chars().next());
            let odd = word.chars().count() < 3
                || word.chars().skip(1).any(char::is_uppercase)
                || word.chars().any(|c| !c.is_alphabetic() && c != '\'' && c != '’');
            (!touches && !odd && is_prose(scope_in(tokens, a), lang, prose) && !known(word) && !craft_proof::is_correct_in(word, language))
                .then_some(a..b)
        })
        .collect()
}

/// The checker's name for a setting such as `en_GB`. Hunspell dictionaries may lie in the user's
/// `Dictionaries` folder.
fn language(dictionary: &str) -> craft_proof::ProofLang {
    static FOLDER: std::sync::Once = std::sync::Once::new();
    FOLDER.call_once(|| craft_proof::set_dictionaries_folder(Some(notebrace_files::dirs::user().join("Dictionaries"))));
    craft_proof::ProofLang::from_tag(Some(dictionary))
}

/// The dictionaries there are, each as the setting names it and as people do. The one in use is
/// always among them.
pub fn dictionaries(now: &str) -> Vec<(String, String)> {
    let english = [("en_US", "English, American"), ("en_GB", "English, British"), ("en_CA", "English, Canadian"), ("en_AU", "English, Australian")];
    let mut all: Vec<(String, String)> = english.iter().map(|(tag, name)| ((*tag).to_owned(), (*name).to_owned())).collect();
    // Sets the folder, too.
    let _ = language(now);
    let own = std::fs::read_dir(notebrace_files::dirs::user().join("Dictionaries")).into_iter().flatten().flatten().map(|e| e.path());
    let own = own.filter(|p| p.extension().is_some_and(|e| e == "dic"));
    let system = craft_proof::installed_dictionaries().into_iter().filter_map(|(_, file)| file);
    let mut others: Vec<String> = own.chain(system).filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).collect();
    others.push(now.to_owned());
    others.sort();
    others.dedup();
    others.retain(|tag| !tag.is_empty() && !all.iter().any(|(known, _)| known.eq_ignore_ascii_case(&tag.replace('-', "_"))));
    all.extend(others.into_iter().map(|tag| (tag.clone(), tag)));
    all
}

/// Why nothing is checked with this dictionary.
pub fn problem(dictionary: &str) -> Option<String> {
    let wanted = language(dictionary);
    let there = wanted.is_english()
        || craft_proof::pack_dictionary_file(wanted).is_some()
        || craft_proof::installed_dictionaries().iter().any(|(l, file)| *l == wanted && file.is_some());
    let folder = notebrace_files::dirs::user().join("Dictionaries");
    (!there).then(|| format!("there is no dictionary \"{dictionary}\"; put {dictionary}.dic and {dictionary}.aff into {}", folder.display()))
}

pub fn suggest(word: &str, dictionary: &str) -> Vec<String> {
    craft_proof::suggest_in(word, 8, language(dictionary))
}

/// Languages that are mostly words.
pub fn is_prose_language(key: &str) -> bool {
    matches!(key, "plain" | "markdown" | "latex" | "git-commit" | "text")
}
