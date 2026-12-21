//! `$file` and friends.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::util::slice;

/// Every variable a build may use. One that has no value right now is empty; any other name is left
/// in the text, so that `$HOME` reaches the shell.
const NAMES: [&str; 14] = [
    "file",
    "file_folder",
    "file_name",
    "file_stem",
    "file_ending",
    "folder",
    "project",
    "project_folder",
    "project_name",
    "project_stem",
    "user_folder",
    "platform",
    "build_folder",
    "build_top",
];

/// Deepest nesting of fallbacks.
const MAX_DEPTH: usize = 32;

/// The variables for a file, the open folder and the project file. Those without a value are left out.
///
/// | Name | For `/work/app/src/main.rs` |
/// |---|---|
/// | `file` | `/work/app/src/main.rs` |
/// | `file_folder` | `/work/app/src` |
/// | `file_name` | `main.rs` |
/// | `file_stem`, `file_ending` | `main`, `rs` |
/// | `folder` | the open folder |
/// | `project`, `project_folder`, `project_name`, `project_stem` | the same for the project file |
/// | `user_folder` | the folder with the user's own build recipes and snippets |
/// | `platform` | `macos`, `linux` or `windows` |
///
/// A build that is started also knows `build_folder` and `build_top`: the nearest and the outermost
/// folder with one of the build recipe's `files`.
pub fn variables(file: Option<&Path>, folder: Option<&Path>, project: Option<&Path>) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    let mut set = |name: &str, value: Option<std::borrow::Cow<str>>| {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            vars.insert(name.to_string(), value.into_owned());
        }
    };
    if let Some(file) = file {
        set("file", Some(file.to_string_lossy()));
        set("file_folder", file.parent().map(Path::to_string_lossy));
        set("file_name", file.file_name().map(|n| n.to_string_lossy()));
        set("file_stem", file.file_stem().map(|n| n.to_string_lossy()));
        set("file_ending", file.extension().map(|n| n.to_string_lossy()));
    }
    set("folder", folder.map(Path::to_string_lossy));
    if let Some(project) = project {
        // A project may be a plain folder.
        let is_folder = project.is_dir();
        set("project", Some(project.to_string_lossy()));
        set("project_folder", if is_folder { Some(project) } else { project.parent() }.map(Path::to_string_lossy));
        set("project_name", project.file_name().map(|n| n.to_string_lossy()));
        set("project_stem", if is_folder { project.file_name() } else { project.file_stem() }.map(|n| n.to_string_lossy()));
    }
    set("user_folder", user_folder().as_deref().map(Path::to_string_lossy));
    set("platform", Some(std::env::consts::OS.into()));
    vars
}

/// Where the user's own build recipes are. An editor that runs with another profile sets `user_folder`
/// itself.
fn user_folder() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let root = set("NOTEBRACE_HOME").or_else(|| {
        if cfg!(target_os = "macos") {
            std::env::home_dir().map(|home| home.join("Library/Application Support/NoteBrace"))
        } else if cfg!(windows) {
            set("APPDATA").map(|data| data.join("NoteBrace"))
        } else {
            set("XDG_CONFIG_HOME").or_else(|| std::env::home_dir().map(|home| home.join(".config"))).map(|config| config.join("notebrace"))
        }
    });
    root.map(|root| root.join("User"))
}

/// Fills in `$name`, `${name}` and `${name:fallback}`; a fallback may hold further variables and is
/// used when the variable is missing or empty. `\$` is a plain dollar sign, but on Windows the `\` of
/// `$folder\$file_name` only stands between two parts of a path. Names that are neither in `vars` nor
/// listed at [`variables`] stay as they are.
pub fn expand(text: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    for part in parts(text, vars, false).0 {
        out.push_str(match &part {
            Part::Text(text) | Part::Value(text) => text,
        });
    }
    out
}

/// A piece of expanded text: written by the author, or the value of a variable.
#[derive(Debug, PartialEq)]
pub(super) enum Part {
    Text(String),
    Value(String),
}

/// Text in pieces, and the names that had neither a value nor a fallback. `keep_escapes` leaves `\$`
/// as it is, for a shell to read.
pub(super) fn parts(text: &str, vars: &BTreeMap<String, String>, keep_escapes: bool) -> (Vec<Part>, Vec<String>) {
    let mut expander = Expander { text, pos: 0, vars, keep_escapes, missing: Vec::new() };
    let parts = expander.run(0, true);
    (parts, expander.missing)
}

struct Expander<'a> {
    text: &'a str,
    pos: usize,
    vars: &'a BTreeMap<String, String>,
    keep_escapes: bool,
    missing: Vec<String>,
}

impl<'a> Expander<'a> {
    /// Reads to the end, or to the `}` of the fallback it is in. `used` is false for a fallback that
    /// is only skipped.
    fn run(&mut self, depth: usize, used: bool) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut text = String::new();
        // Braces of `${other}`, which stays in the text.
        let mut foreign = 0usize;
        while let Some(c) = slice(self.text, self.pos..self.text.len()).chars().next() {
            self.pos += c.len_utf8();
            match c {
                '\\' if (self.next_is(b'$') && !self.is_in_path()) || (depth > 0 && self.next_is(b'}')) => {
                    if self.keep_escapes && depth == 0 {
                        text.push('\\');
                    }
                    text.push(if self.next_is(b'$') { '$' } else { '}' });
                    self.pos += 1;
                }
                '}' if foreign > 0 => {
                    foreign -= 1;
                    text.push('}');
                }
                '}' if depth > 0 => break,
                '$' => {
                    let start = self.pos;
                    let braced = self.next_is(b'{');
                    self.pos += usize::from(braced);
                    let name = self.name(self.pos);
                    self.pos += name.len();
                    let known = self.is_known(name);
                    let complete = !braced || self.next_is(b'}') || (self.next_is(b':') && depth < MAX_DEPTH);
                    if !known || !complete {
                        text.push('$');
                        text.push_str(slice(self.text, start..self.pos));
                        foreign += usize::from(braced && depth > 0);
                        continue;
                    }
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    let value = self.vars.get(name).filter(|value| !value.is_empty());
                    let has_fallback = braced && self.next_is(b':');
                    self.pos += usize::from(braced);
                    let fallback = if has_fallback { self.run(depth + 1, used && value.is_none()) } else { Vec::new() };
                    match value {
                        Some(value) => parts.push(Part::Value(value.clone())),
                        None if has_fallback => parts.extend(fallback),
                        None if used => self.missing.push(name.to_string()),
                        None => {}
                    }
                }
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        parts
    }

    fn next_is(&self, byte: u8) -> bool {
        self.text.as_bytes().get(self.pos) == Some(&byte)
    }

    /// The name that starts at `at`, maybe an empty one.
    fn name(&self, at: usize) -> &'a str {
        let rest = slice(self.text, at..self.text.len());
        rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or_default()
    }

    fn is_known(&self, name: &str) -> bool {
        self.vars.contains_key(name) || NAMES.contains(&name)
    }

    /// Whether the `\` in front of the `$` here belongs to a path.
    fn is_in_path(&self) -> bool {
        let brace = usize::from(self.text.as_bytes().get(self.pos + 1) == Some(&b'{'));
        cfg!(windows) && self.is_known(self.name(self.pos + 1 + brace))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_file_gives_its_parts() {
        let v = variables(Some(Path::new("/work/app/über uns.tar.gz")), Some(Path::new("/work")), Some(Path::new("/work/site.notebrace-project")));
        for (name, value) in [
            ("file", "/work/app/über uns.tar.gz"),
            ("file_folder", "/work/app"),
            ("file_name", "über uns.tar.gz"),
            ("file_stem", "über uns.tar"),
            ("file_ending", "gz"),
            ("folder", "/work"),
            ("project_folder", "/work"),
            ("project_name", "site.notebrace-project"),
            ("project_stem", "site"),
            ("platform", std::env::consts::OS),
        ] {
            assert_eq!(v[name], value, "{name}");
        }
        assert!(v["user_folder"].ends_with("User"));
        assert!(!variables(None, None, None).contains_key("file"));
    }

    #[test]
    fn variables_and_nested_fallbacks_are_filled_in() {
        let v = vars(&[("file", "/a b.c"), ("file_folder", "/x"), ("project", "")]);
        assert_eq!(expand("cc \"$file\" -o ${file}.out", &v), "cc \"/a b.c\" -o /a b.c.out");
        assert_eq!(expand("${folder:${file_folder}}/out", &v), "/x/out");
        assert_eq!(expand("${project:${folder:none}}|${file:unused ${folder:x}}", &v), "none|/a b.c");
        assert_eq!(expand("[$folder]", &v), "[]");
    }

    #[test]
    fn names_of_others_and_escapes_stay() {
        let v = vars(&[("file", "F")]);
        assert_eq!(expand("$HOME ${HOME:-/root} $1 $$ ${ \\$x $files $", &v), "$HOME ${HOME:-/root} $1 $$ ${ $x $files $");
        // On Windows it is the sign between folders.
        assert_eq!(expand("\\$file \\${file}", &v), if cfg!(windows) { "\\F \\F" } else { "$file ${file}" });
        assert_eq!(expand("${folder:a${HOME}b\\}c}d", &v), "a${HOME}b}cd");
        assert_eq!(expand("${file", &v), "${file");
        assert_eq!(expand("${folder:open", &v), "open");
        assert_eq!(expand("é$file日", &v), "éF日");
    }

    #[test]
    fn values_are_never_expanded_again() {
        assert_eq!(expand("$file", &vars(&[("file", "$folder \\$x"), ("folder", "no")])), "$folder \\$x");
    }

    #[test]
    fn missing_values_are_reported_unless_a_fallback_covers_them() {
        let v = vars(&[("folder", "/f")]);
        assert_eq!(parts("$file ${folder:$project} ${project:$file_name} ${project:x}", &v, false).1, ["file", "file_name"]);
    }

    #[test]
    fn hostile_nesting_ends_quickly() {
        let started = std::time::Instant::now();
        expand(&"${folder:".repeat(200_000), &vars(&[]));
        expand(&"${file:${x".repeat(200_000), &vars(&[("file", "F")]));
        assert!(started.elapsed().as_secs() < 5);
    }
}
