//! Reading scheme files.
//!
//! ```json
//! {
//!   "type": "notebrace-scheme",
//!   "id": "my-scheme", "name": "My Scheme", "kind": "dark",
//!   "contrast": "normal",            // or "high"
//!   "colors": {
//!     "bg": "#1b2118", "fg": "#e4e9da", "chrome": "#141911", "accent": "#a6d93a",
//!     "comment": "#75806a", "string": "#e5c76b", "keyword": "#8fd14f", "func": "#6fcfb0",
//!     "type": "#f0a35e", "number": "#e58fb0", "tag": "#b4e06a", "selection": "#3b4f24",
//!     "caret": "#ffffff"             // any colour of Scheme::COLORS can be set as well
//!   },
//!   "rules": [ { "scope": "comment, string.escape", "color": "#8899aa", "italic": true } ]
//! }
//! ```
//!
//! Only `name` and the two colours `bg` and `fg` are needed; what is missing is worked out.

use super::derive::{self, Palette};
use super::{Patch, Rgba, Rule, Scheme};
use crate::jsonc::{self, describe};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::Path;

/// The names of the twelve base colours in a file.
const BASE: [&str; 12] = ["bg", "fg", "chrome", "accent", "comment", "string", "keyword", "func", "type", "number", "tag", "selection"];

type Group = Map<String, Value>;

/// Reads one scheme file. The message of an error is for the user.
pub fn parse(text: &str) -> Result<Scheme, String> {
    match jsonc::read(text)?.root {
        Some(root) => scheme(&root.to_value()),
        None => Err("the file is empty".to_owned()),
    }
}

/// Reads a file with several schemes in a list.
pub(super) fn parse_list(text: &str) -> Result<Vec<Scheme>, String> {
    let root = jsonc::read(text)?.root.map(|root| root.to_value());
    let entries = root.as_ref().and_then(Value::as_array).ok_or("this must be a list of schemes")?;
    entries.iter().map(scheme).collect()
}

/// Reads every `.json` and `.jsonc` file of a folder, in the order of their names. A folder that is
/// not there holds no schemes. The second list says which files could not be used, and why.
pub fn load_dir(dir: &Path) -> (Vec<Scheme>, Vec<String>) {
    let (mut schemes, mut problems) = (Vec::new(), Vec::new());
    let mut files: Vec<_> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).filter(|path| is_scheme_file(path)).collect(),
        // A web page has no folders of its own: there are no schemes of the user's either.
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::Unsupported) => return (schemes, problems),
        Err(e) => return (schemes, vec![format!("{}: the folder cannot be read: {e}", dir.display())]),
    };
    files.sort();
    let mut ids = HashSet::new();
    for path in files {
        match load(&path) {
            Ok(scheme) if ids.insert(scheme.id.clone()) => schemes.push(scheme),
            Ok(scheme) => problems.push(format!("{}: another file already has the id \"{}\"", path.display(), scheme.id)),
            Err(problem) => problems.push(format!("{}: {problem}", path.display())),
        }
    }
    (schemes, problems)
}

fn is_scheme_file(path: &Path) -> bool {
    let named = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("jsonc"));
    let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
    named && !hidden && path.is_file()
}

fn load(path: &Path) -> Result<Scheme, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("the file cannot be read: {e}"))?.len();
    if size > jsonc::MAX_BYTES as u64 {
        return Err("the file is too large to be a colour scheme".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("the file cannot be read: {e}"))?;
    parse(std::str::from_utf8(&bytes).map_err(|_| "the file is not UTF-8 text".to_owned())?)
}

fn scheme(value: &Value) -> Result<Scheme, String> {
    let file = group(value, "a colour scheme")?;
    known(file, &["type", "id", "name", "about", "author", "kind", "contrast", "colors", "rules"], "a scheme")?;
    match file.get("type").map(|t| t.as_str()) {
        None | Some(Some("notebrace-scheme")) => {}
        Some(_) => return Err("this is not a NoteBrace scheme: \"type\" must be \"notebrace-scheme\"".to_owned()),
    }
    let name = text(file, "name")?.or(text(file, "id")?).ok_or("the scheme needs a \"name\"")?;
    let id = text(file, "id")?.map_or_else(|| id_of(name), str::to_owned);
    let about = text(file, "about")?.unwrap_or_default();
    text(file, "author")?;
    let high_contrast = match text(file, "contrast")? {
        None | Some("normal") => false,
        Some("high") => true,
        Some(other) => return Err(format!("\"contrast\" must be \"normal\" or \"high\", not \"{other}\"")),
    };

    let colors = group(file.get("colors").ok_or("the scheme has no \"colors\"")?, "\"colors\"")?;
    let names: Vec<&str> = BASE.iter().chain(Scheme::COLORS).copied().collect();
    known(colors, &names, "\"colors\"")?;
    let color = |name: &str| -> Result<Option<Rgba>, String> {
        match colors.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Rgba::parse(text).map(Some).map_err(|e| format!("\"{name}\": {e}")),
            Some(Value::Null) if name == "selection_foreground" => Ok(None),
            Some(other) => Err(format!("\"{name}\" must be a colour such as \"#1b2118\", but it is {}", describe(other))),
        }
    };
    let either = |short: &str, long: &str| color(long).and_then(|c| c.map_or_else(|| color(short), |c| Ok(Some(c))));
    let solid = |c: Rgba| Rgba(c.0, c.1, c.2, 255);
    let background = solid(either("bg", "background")?.ok_or("\"colors\" needs \"bg\", the colour behind the text")?);
    let seen = |c: Rgba| c.over(background);
    let foreground = seen(either("fg", "foreground")?.ok_or("\"colors\" needs \"fg\", the colour of plain text")?);
    let dark = match text(file, "kind")? {
        None => background.luminance() < foreground.luminance(),
        Some("dark") => true,
        Some("light") => false,
        Some(other) => return Err(format!("\"kind\" must be \"dark\" or \"light\", not \"{other}\"")),
    };
    let base = |name: &str, otherwise: Rgba| color(name).map(|c| c.map_or(otherwise, seen));
    let keyword = base("keyword", foreground)?;
    let accent = base("accent", keyword)?;
    let palette = Palette {
        background,
        foreground,
        chrome: base("chrome", if dark { background.mix(Rgba::BLACK, 0.25) } else { background.mix(foreground, 0.06) })?,
        accent,
        comment: base("comment", background.mix(foreground, 0.5))?,
        string: base("string", foreground)?,
        keyword,
        func: base("func", foreground)?,
        kind: base("type", foreground)?,
        number: base("number", foreground)?,
        tag: base("tag", keyword)?,
        selection: base("selection", background.mix(accent, 0.3))?,
        dark,
        high_contrast,
    };
    let mut scheme = derive::scheme(id, name.to_owned(), about.to_owned(), palette);

    // These three were the start of everything else and have been dealt with.
    scheme.set_colors(|name| if matches!(name, "background" | "accent" | "selection") { Ok(None) } else { color(name) })?;
    if colors.get("selection_foreground").is_some_and(Value::is_null) {
        scheme.selection_foreground = None;
    }
    scheme.rules.extend(rules(file.get("rules"))?);
    Ok(scheme)
}

fn rules(value: Option<&Value>) -> Result<Vec<Rule>, String> {
    let entries = match value {
        None => return Ok(Vec::new()),
        Some(Value::Array(entries)) => entries,
        Some(other) => return Err(format!("\"rules\" must be a list in [ ], but it is {}", describe(other))),
    };
    let mut rules = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        rules.extend(rule(entry).map_err(|e| format!("rule {}: {e}", i + 1))?);
    }
    Ok(rules)
}

fn rule(value: &Value) -> Result<Vec<Rule>, String> {
    let entry = group(value, "a rule")?;
    known(entry, &["scope", "color", "background", "bold", "italic", "underline", "strike"], "a rule")?;
    let color = |name: &str| text(entry, name)?.map(Rgba::parse).transpose().map_err(|e| format!("\"{name}\": {e}"));
    let flag = |name: &str| match entry.get(name) {
        None => Ok(None),
        Some(Value::Bool(on)) => Ok(Some(*on)),
        Some(other) => Err(format!("\"{name}\" must be true or false, but it is {}", describe(other))),
    };
    let patch = Patch {
        color: color("color")?,
        background: color("background")?,
        bold: flag("bold")?,
        italic: flag("italic")?,
        underline: flag("underline")?,
        strike: flag("strike")?,
    };
    let scopes: Vec<&str> = text(entry, "scope")?.unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if scopes.is_empty() {
        return Err("\"scope\" must name at least one scope, such as \"comment\"".to_owned());
    }
    Ok(scopes.into_iter().map(|scope| Rule { scope: scope.to_owned(), patch }).collect())
}

fn group<'v>(value: &'v Value, what: &str) -> Result<&'v Group, String> {
    value.as_object().ok_or_else(|| format!("{what} must be a group in {{ }}, but it is {}", describe(value)))
}

/// The text of a member; `None` when it is not there.
fn text<'v>(group: &'v Group, name: &str) -> Result<Option<&'v str>, String> {
    match group.get(name) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.trim()).filter(|t| !t.is_empty())),
        Some(other) => Err(format!("\"{name}\" must be text in double quotes, but it is {}", describe(other))),
    }
}

/// Refuses names nothing reads, which are nearly always spelling mistakes.
fn known(group: &Group, names: &[&str], place: &str) -> Result<(), String> {
    match group.keys().find(|key| !names.contains(&key.as_str())) {
        None => Ok(()),
        Some(wrong) => Err(format!("\"{}\" means nothing in {place}", wrong.chars().take(60).collect::<String>().escape_debug())),
    }
}

/// `My Scheme (warm)` becomes `my-scheme-warm`.
fn id_of(name: &str) -> String {
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    if words.is_empty() { "scheme".to_owned() } else { words.join("-") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_schemes_is_read_when_none_has_a_mistake() {
        assert_eq!(parse_list(crate::scheme::BUILTIN_TEXT).err(), None, "the ones that come with the editor");
        let one = r##"{"name": "One", "colors": {"bg": "#101010", "fg": "#eeeeee"}}"##;
        let names = |schemes: Vec<Scheme>| schemes.into_iter().map(|scheme| scheme.name).collect::<Vec<_>>();
        assert_eq!(parse_list(&format!("[{one}, {one}]")).map(names), Ok(vec!["One".to_owned(), "One".to_owned()]));
        let with_a_mistake = format!("[{one}, {{\"name\": \"Two\"}}]");
        for (text, says) in
            [(with_a_mistake.as_str(), "no \"colors\""), ("{}", "must be a list"), ("// nothing", "must be a list"), ("[", "too early")]
        {
            assert!(parse_list(text).is_err_and(|error| error.contains(says)), "{text}");
        }
    }
}
