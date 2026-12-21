//! Making NoteBrace the app for endings, and giving them back: what the Mac and Linux have in common.
//!
//! A system knows types of files rather than endings: "yaml" and "yml" are one type, and on Linux
//! one ending can have two. The app that had a type is written down before anything is changed, so
//! that it can have it back even after a crash.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::data::data;
use crate::{Outcome, cleaned};

/// What this needs from a system. Apps and types have the names the system gives them.
pub(crate) trait System {
    /// NoteBrace itself.
    fn ours(&self) -> String;
    fn types(&self, ending: &str) -> Result<Vec<String>, String>;
    /// The app that has the type now. On Linux only the user's own choice counts.
    fn current(&self, kind: &str) -> Option<String>;
    /// Whether an app is still installed.
    fn has(&self, app: &str) -> bool;
    /// One result for each type.
    fn set(&self, types: &[String], app: &str) -> Vec<Result<(), String>>;
    /// Leaves the type to the system's own choice.
    fn release(&self, kind: &str) -> Result<(), String>;
}

/// What is remembered between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    /// The app each type had before NoteBrace took it. `None`: the user had not chosen one.
    pub before: BTreeMap<String, Option<String>>,
    /// Endings that NoteBrace declared a type for on this user's account (Linux).
    pub declared: BTreeSet<String>,
}

pub(crate) struct Memory {
    file: PathBuf,
    pub kept: Kept,
}

impl Memory {
    /// A file that is missing or damaged remembers nothing; give back then leaves it to the system.
    pub fn read(file: PathBuf) -> Self {
        let kept = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { file, kept }
    }

    pub fn save(&self) -> Result<(), String> {
        let failed = |e: String| format!("{} cannot be written: {e}", self.file.display());
        let text = serde_json::to_vec_pretty(&self.kept).map_err(|e| failed(e.to_string()))?;
        self.file.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(|e| failed(e.to_string()))?;
        craft_atomic::atomic_write(&self.file, &text).map_err(|e| failed(e.to_string()))
    }
}

pub(crate) fn make_default(system: &dyn System, memory: &mut Memory, endings: &[String]) -> Result<Outcome, String> {
    let ours = system.ours();
    let mut outcome = Outcome::default();
    let asked = types_of(system, endings, &mut outcome);
    let mut todo = Vec::new();
    for kind in distinct(&asked) {
        let now = system.current(&kind);
        if now.as_ref() != Some(&ours) {
            memory.kept.before.insert(kind.clone(), now);
            todo.push(kind);
        }
    }
    memory.save()?;
    let results = system.set(&todo, &ours);
    report(system, asked, &todo, &failures(&todo, results), &mut outcome);
    Ok(outcome)
}

pub(crate) fn give_back(system: &dyn System, memory: &mut Memory, endings: &[String]) -> Result<Outcome, String> {
    let ours = system.ours();
    let mut outcome = Outcome::default();
    let asked = types_of(system, endings, &mut outcome);
    let mut types_by_app: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
    for kind in distinct(&asked) {
        // What another app took in the meantime stays with it.
        if system.current(&kind).as_ref() == Some(&ours) {
            let app = memory.kept.before.get(&kind).cloned().flatten().filter(|app| *app != ours && system.has(app));
            types_by_app.entry(app).or_default().push(kind);
        }
    }
    let (mut todo, mut failed) = (Vec::new(), BTreeMap::new());
    for (app, types) in types_by_app {
        // Without an earlier app, or when it is gone, the system chooses.
        let results = match app {
            Some(app) => system.set(&types, &app),
            None => types.iter().map(|kind| system.release(kind)).collect(),
        };
        failed.extend(failures(&types, results));
        todo.extend(types);
    }
    for kind in distinct(&asked) {
        if !failed.contains_key(&kind) {
            memory.kept.before.remove(&kind);
        }
    }
    memory.save()?;
    report(system, asked, &todo, &failed, &mut outcome);
    Ok(outcome)
}

type Asked = Vec<(String, Vec<String>)>;

fn types_of(system: &dyn System, endings: &[String], outcome: &mut Outcome) -> Asked {
    let mut asked = Vec::new();
    for ending in cleaned(endings, outcome) {
        match system.types(&ending) {
            Ok(types) => asked.push((ending, types)),
            Err(why) => outcome.refused.push((ending, why)),
        }
    }
    asked
}

fn distinct(asked: &Asked) -> BTreeSet<String> {
    asked.iter().flat_map(|(_, types)| types.iter().cloned()).collect()
}

fn failures(types: &[String], results: Vec<Result<(), String>>) -> BTreeMap<String, String> {
    types.iter().cloned().zip(results).filter_map(|(kind, result)| Some((kind, result.err()?))).collect()
}

/// How many types NoteBrace does not have yet.
pub(crate) fn types_to_change(system: &dyn System, endings: &[String]) -> usize {
    let ours = Some(system.ours());
    distinct(&types_of(system, endings, &mut Outcome::default())).iter().filter(|kind| system.current(kind) != ours).count()
}

/// An ending is done when all its types are. `todo` has the types that were to change.
fn report(system: &dyn System, asked: Asked, todo: &[String], failed: &BTreeMap<String, String>, outcome: &mut Outcome) {
    let changed: BTreeSet<&String> = todo.iter().filter(|kind| !failed.contains_key(*kind)).collect();
    let others = data().endings().map(|(ending, _)| ending).filter(|ending| asked.iter().all(|(e, _)| e != ending));
    let shares = |ending: &&str| system.types(ending).is_ok_and(|types| types.iter().any(|kind| changed.contains(kind)));
    outcome.also = others.filter(shares).map(str::to_owned).collect();
    for (ending, types) in asked {
        match types.iter().find_map(|kind| failed.get(kind)) {
            Some(why) => outcome.refused.push((ending, why.clone())),
            None => outcome.done.push(ending),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A system where the first two letters of an ending are its type, so "yaml" and "yam" share one.
    struct Fake {
        apps: RefCell<BTreeMap<String, String>>,
        gone: Vec<&'static str>,
    }

    impl Fake {
        fn with(apps: &[(&str, &str)]) -> Self {
            Self { apps: RefCell::new(apps.iter().map(|(t, a)| ((*t).to_owned(), (*a).to_owned())).collect()), gone: Vec::new() }
        }
        fn app(&self, kind: &str) -> Option<String> {
            self.apps.borrow().get(kind).cloned()
        }
    }

    impl System for Fake {
        fn ours(&self) -> String {
            "brace".to_owned()
        }
        fn types(&self, ending: &str) -> Result<Vec<String>, String> {
            match ending {
                "none" => Err("no type".to_owned()),
                "two" => Ok(vec!["one".to_owned(), "two".to_owned()]),
                _ => Ok(vec![ending.chars().take(2).collect()]),
            }
        }
        fn current(&self, kind: &str) -> Option<String> {
            self.app(kind)
        }
        fn has(&self, app: &str) -> bool {
            !self.gone.contains(&app)
        }
        fn set(&self, types: &[String], app: &str) -> Vec<Result<(), String>> {
            let set = |kind: &String| {
                if kind == "lo" {
                    return Err("locked".to_owned());
                }
                self.apps.borrow_mut().insert(kind.clone(), app.to_owned());
                Ok(())
            };
            types.iter().map(set).collect()
        }
        fn release(&self, kind: &str) -> Result<(), String> {
            self.apps.borrow_mut().remove(kind);
            Ok(())
        }
    }

    fn memory() -> (tempfile::TempDir, Memory) {
        let folder = tempfile::tempdir().unwrap();
        let memory = Memory::read(folder.path().join("below/kinds.json"));
        (folder, memory)
    }

    fn list(endings: &[&str]) -> Vec<String> {
        endings.iter().map(|e| (*e).to_owned()).collect()
    }

    #[test]
    fn the_app_before_gets_its_files_back() {
        let system = Fake::with(&[("ya", "other"), ("rs", "brace")]);
        let (_folder, mut memory) = memory();
        let outcome = make_default(&system, &mut memory, &list(&["yaml", ".YAM", "rs", "new"])).unwrap();
        assert_eq!(outcome, Outcome { done: list(&["yaml", "yam", "rs", "new"]), ..Outcome::default() });
        assert_eq!((system.app("ya"), system.app("ne")), (Some("brace".into()), Some("brace".into())));

        // The next run reads it from the file.
        let mut memory = Memory::read(memory.file.clone());
        assert_eq!(memory.kept.before, BTreeMap::from([("ya".into(), Some("other".into())), ("ne".into(), None)]));
        let outcome = give_back(&system, &mut memory, &list(&["yam", "new", "rs"])).unwrap();
        assert_eq!(outcome.done, ["yam", "new", "rs"]);
        assert_eq!((system.app("ya"), system.app("ne"), system.app("rs")), (Some("other".into()), None, None));
        assert!(Memory::read(memory.file.clone()).kept.before.is_empty());
    }

    #[test]
    fn what_changes_with_an_ending_is_named() {
        let system = Fake::with(&[("rs", "other"), ("lo", "other")]);
        let (_folder, mut memory) = memory();
        let rs = list(&["rs", "lock"]);
        let relatives = list(&["rst", "rss"]);
        assert_eq!(make_default(&system, &mut memory, &rs).unwrap().also, relatives, "and none of what was refused");
        assert!(make_default(&system, &mut memory, &rs).unwrap().also.is_empty(), "it had them already");
        assert_eq!(give_back(&system, &mut memory, &rs).unwrap().also, relatives);
        assert!(give_back(&system, &mut memory, &rs).unwrap().also.is_empty());
    }

    #[test]
    fn only_types_of_other_apps_are_counted() {
        let system = Fake::with(&[("rs", "brace"), ("md", "other")]);
        assert_eq!(types_to_change(&system, &list(&["rs", "md", "new", "newer", "a b"])), 2);
    }

    #[test]
    fn asking_twice_still_remembers_the_first_app() {
        let system = Fake::with(&[("md", "other")]);
        let (_folder, mut memory) = memory();
        for _ in 0..2 {
            make_default(&system, &mut memory, &list(&["md"])).unwrap();
        }
        give_back(&system, &mut memory, &list(&["md"])).unwrap();
        assert_eq!(system.app("md"), Some("other".into()));
    }

    #[test]
    fn what_the_user_gave_to_another_app_since_stays_there() {
        let system = Fake::with(&[("md", "first")]);
        let (_folder, mut memory) = memory();
        make_default(&system, &mut memory, &list(&["md"])).unwrap();
        system.apps.borrow_mut().insert("md".into(), "second".into());
        assert_eq!(give_back(&system, &mut memory, &list(&["md"])).unwrap().done, ["md"]);
        assert_eq!(system.app("md"), Some("second".into()));
    }

    #[test]
    fn an_app_that_is_gone_leaves_the_choice_to_the_system() {
        let mut system = Fake::with(&[("md", "old")]);
        let (_folder, mut memory) = memory();
        make_default(&system, &mut memory, &list(&["md"])).unwrap();
        system.gone.push("old");
        assert_eq!(give_back(&system, &mut memory, &list(&["md"])).unwrap().done, ["md"]);
        assert_eq!(system.app("md"), None);
    }

    #[test]
    fn a_no_is_not_followed_by_another_question() {
        let system = Fake::with(&[("lo", "brace")]);
        let (_folder, mut memory) = memory();
        memory.kept.before.insert("lo".into(), Some("other".into()));
        let outcome = give_back(&system, &mut memory, &list(&["lock"])).unwrap();
        assert_eq!(outcome.refused, [("lock".to_owned(), "locked".to_owned())]);
        assert_eq!(system.app("lo"), Some("brace".into()));
        assert!(memory.kept.before.contains_key("lo"), "it can be tried again");
    }

    #[test]
    fn refusals_name_the_ending_and_the_reason() {
        let system = Fake::with(&[("on", "other")]);
        let (_folder, mut memory) = memory();
        let outcome = make_default(&system, &mut memory, &list(&["a b", "none", "lock", "two"])).unwrap();
        let refused = [("a b", "It is not an ending"), ("none", "no type"), ("lock", "locked")];
        assert_eq!(outcome.refused, refused.map(|(e, why)| (e.to_owned(), why.to_owned())));
        assert_eq!(outcome.done, ["two"], "an ending with two types");
        assert_eq!((system.app("one"), system.app("two")), (Some("brace".into()), Some("brace".into())));
    }

    #[test]
    fn nothing_is_changed_when_it_cannot_be_remembered() {
        let system = Fake::with(&[("md", "other")]);
        let (folder, _) = memory();
        let file = folder.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let mut memory = Memory::read(file.join("kinds.json"));
        assert!(make_default(&system, &mut memory, &list(&["md"])).unwrap_err().contains("cannot be written"));
        assert_eq!(system.app("md"), Some("other".into()));
    }

    #[test]
    fn a_damaged_memory_is_an_empty_one() {
        let (folder, _) = memory();
        let file = folder.path().join("kinds.json");
        std::fs::write(&file, "{\"before\": 3").unwrap();
        assert_eq!(Memory::read(file).kept, Kept::default());
    }
}
