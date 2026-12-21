//! Build recipes: what to run for a file or a project, running it, and finding the problems it
//! reports.
//!
//! A build recipe is a small JSON file:
//!
//! ```json
//! {
//!     "name": "Report",
//!     "languages": ["markdown"],
//!     "files": ["book.toml"],
//!     "run": ["mdbook", "build"],
//!     "problem_pattern": "^(.+?):(\\d+):(\\d+): (.*)$",
//!     "tasks": [{"name": "Watch", "run": ["mdbook", "watch"]}]
//! }
//! ```
//!
//! * `run` is a program and its arguments. `shell` is a line for `/bin/sh`, on Windows for `cmd.exe`,
//!   and wins over `run`.
//! * `start_in` empty: the folder where one of `files` was found, else the folder of the file,
//!   else the project folder.
//! * `env` adds environment variables; `$PATH` in a value is the one the command would have had.
//! * Variables such as `$file` are described at [`variables`]; they work in every field but the
//!   regular expressions.
//! * `problem_pattern` and `detail_pattern` are described at [`problems`].

mod builtin;
mod choose;
mod job;
mod output;
mod path;
mod problems;
mod quotes;
mod vars;

use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use builtin::builtin;
pub use choose::choose;
pub use job::{Event, Job, start};
pub use path::search_path;
pub use problems::{Problem, problems};
pub use vars::{expand, variables};

use crate::util::{json_files, read_json};

/// How one kind of file or project is built.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub name: String,
    /// Keys of the languages it is for. Empty: any.
    pub languages: Vec<String>,
    /// File names, `*` and `?` allowed. When given, one of them must be in the folder of the file or
    /// in one above it.
    pub files: Vec<String>,
    pub run: Vec<String>,
    pub shell: String,
    pub start_in: String,
    pub env: BTreeMap<String, String>,
    pub problem_pattern: String,
    pub detail_pattern: String,
    pub tasks: Vec<Task>,
}

/// Another command of the same build recipe. Without a command it runs the main one.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub name: String,
    pub run: Vec<String>,
    pub shell: String,
}

/// Reads every `*.json` file of a folder, in name order. A file holds one build recipe, or several as
/// `{"systems": [...]}`. Also returns a message for everything that could not be used.
pub fn load_dir(dir: &Path) -> (Vec<Recipe>, Vec<String>) {
    let mut problems = Vec::new();
    let mut all = Vec::new();
    for path in json_files(dir, &mut problems) {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let value = match read_json(&path) {
            Ok(value) => value,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        match value.get("systems") {
            Some(Value::Array(systems)) => {
                for (index, system) in systems.iter().enumerate() {
                    read(&format!("{file}, system {}", index + 1), &stem, system, &mut all, &mut problems);
                }
            }
            Some(_) => problems.push(format!("{file}: \"systems\" must be a list")),
            None => read(&file, &stem, &value, &mut all, &mut problems),
        }
    }
    (all, problems)
}

const FIELDS: [&str; 10] = ["name", "languages", "files", "run", "shell", "start_in", "env", "problem_pattern", "detail_pattern", "tasks"];

fn read(place: &str, stem: &str, value: &Value, all: &mut Vec<Recipe>, problems: &mut Vec<String>) {
    if let Some(object) = value.as_object() {
        for key in object.keys().filter(|key| !FIELDS.contains(&key.as_str())) {
            problems.push(format!("{place}: \"{key}\" is not a build setting and is ignored"));
        }
    }
    let mut system = match Recipe::deserialize(value) {
        Ok(system) => system,
        Err(error) => return problems.push(format!("{place}: {error}")),
    };
    if system.name.trim().is_empty() {
        system.name = stem.to_string();
    }
    let empty = |run: &[String], shell: &str| run.iter().all(|part| part.trim().is_empty()) && shell.trim().is_empty();
    if empty(&system.run, &system.shell) && system.tasks.iter().all(|v| empty(&v.run, &v.shell)) {
        return problems.push(format!("{place}: there is neither \"run\" nor \"shell\""));
    }
    for (key, pattern) in [("problem_pattern", &mut system.problem_pattern), ("detail_pattern", &mut system.detail_pattern)] {
        if let Err(error) = Regex::new(pattern) {
            problems.push(format!("{place}: \"{key}\" is not a valid pattern: {}", error.to_string().lines().last().unwrap_or("").trim()));
            pattern.clear();
        }
    }
    all.push(system);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_builds_loads_and_reports_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("a.json", "{ // one system\n \"run\": [\"just\"], \"files\": [\"justfile\"], \"colour\": 1, }");
        write("b.json", "{\"systems\": [{\"name\": \"X\", \"shell\": \"x\", \"problem_pattern\": \"(\"}, {\"name\": \"none\"}, {\"run\": 5}]}");
        write("c.json", "[]");
        write("d.json", "{\"systems\": 3}");
        write("e.json", "{\"systems\": [5]}");
        let (all, problems) = load_dir(dir.path());
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].name.as_str(), all[0].run.len()), ("a", 1));
        assert_eq!((all[1].name.as_str(), all[1].problem_pattern.as_str()), ("X", ""));
        assert_eq!(problems.len(), 7, "{problems:#?}");
        assert!(problems[0].contains("colour"));
        assert!(problems[6].starts_with("e.json, system 1: "), "{}", problems[6]);
        assert_eq!(load_dir(Path::new("/no/such/folder")), (vec![], vec![]));
    }

    #[test]
    fn a_build_system_survives_being_written_and_read() {
        for system in builtin() {
            let text = serde_json::to_string(system).unwrap();
            assert_eq!(&serde_json::from_str::<Recipe>(&text).unwrap(), system);
        }
    }
}
