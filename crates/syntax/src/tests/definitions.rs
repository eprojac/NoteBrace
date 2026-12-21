//! Checks over every bundled definition.

use crate::bundled::FILES;
use crate::definition::GrammarDef;
use crate::grammar::Grammar;
use crate::symbols::SymbolRole;
use crate::{LangId, registry};

#[test]
fn every_definition_compiles_without_problems() {
    let bad = registry().problems();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_example_in_the_documentation_works() {
    let text = include_str!("../../languages/README.md");
    let example = text.split("```toml\n").nth(1).and_then(|rest| rest.split("```").next()).unwrap();
    let definition: GrammarDef = toml::from_str(example).unwrap();
    let (grammar, mut problems) = Grammar::compile(LangId(0), &definition, registry());
    problems.extend(grammar.problems());
    assert!(problems.is_empty(), "{problems:?}");
    assert!(grammar.context_named("string").is_some());
}

#[test]
fn every_kind_of_symbol_in_the_documentation_can_be_used() {
    let row = include_str!("../../languages/README.md").lines().find(|line| line.starts_with("| `symbol` |")).unwrap();
    let kinds: Vec<&str> = row.split('`').skip(3).step_by(2).collect();
    assert!(kinds.len() > 12, "{kinds:?}");
    for kind in kinds {
        assert!(SymbolRole::parse(kind).is_some(), "{kind}");
    }
    for nothing in ["", "headings", "heading-", "underline"] {
        assert_eq!(SymbolRole::parse(nothing), None, "{nothing:?}");
    }
}

#[test]
fn every_language_file_is_in_the_list() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("languages");
    let mut files: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    files.retain_mut(|name| name.strip_suffix(".toml").map(str::to_string).map(|key| *name = key).is_some());
    let mut listed: Vec<&str> = FILES.iter().map(|(key, _)| *key).collect();
    files.sort();
    listed.sort_unstable();
    assert_eq!(files, listed);
}
