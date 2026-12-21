//! The bundled snippets and the ones in a folder of JSON files.

use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

use crate::util::{json_files, read_json};

/// One snippet as it is offered: what to type, what it is called, what it inserts.
#[derive(Clone, Debug, PartialEq)]
pub struct SnippetDef {
    pub trigger: String,
    pub label: String,
    /// In the language of [`super::parse`].
    pub body: String,
    /// Language keys. Empty means every language.
    pub languages: Vec<String>,
}

macro_rules! bundled {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../assets/snippets/", $name, ".json")))),*]
    };
}

const BUNDLED: &[(&str, &str)] = bundled![
    "javascript-common",
    "javascript",
    "typescript",
    "jsx",
    "python",
    "rust",
    "go",
    "c",
    "cpp",
    "csharp",
    "java",
    "kotlin",
    "swift",
    "ruby",
    "php",
    "shell",
    "html",
    "css",
    "scss",
    "sql",
    "markdown",
    "lua",
    "makefile",
    "dockerfile",
];

/// The snippets that come with the editor.
pub fn builtin() -> &'static [SnippetDef] {
    static ALL: OnceLock<Vec<SnippetDef>> = OnceLock::new();
    ALL.get_or_init(|| read_bundled().0)
}

/// The bundled snippets, and what is wrong with them: a test sees to it that this is nothing.
fn read_bundled() -> (Vec<SnippetDef>, Vec<String>) {
    let (mut all, mut problems) = (Vec::new(), Vec::new());
    for (name, text) in BUNDLED {
        read(name, &serde_json::from_str(text).unwrap_or_default(), &mut all, &mut problems);
    }
    (all, problems)
}

/// Reads every `*.json` file of a folder, in name order: `{"language": "rust", "snippets":
/// [{"trigger": "fn", "label": "Function", "body": "fn $1() {}"}]}`. `language` may be left out
/// (all languages) or be `"languages": ["c", "cpp"]`; a body may be a list of lines; comments are
/// allowed. Also returns a message for every file or snippet that could not be used.
pub fn load_dir(dir: &Path) -> (Vec<SnippetDef>, Vec<String>) {
    let mut problems = Vec::new();
    let mut all = Vec::new();
    for path in json_files(dir, &mut problems) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match read_json(&path) {
            Ok(value) => read(&name, &value, &mut all, &mut problems),
            Err(problem) => problems.push(problem),
        }
    }
    (all, problems)
}

fn read(file: &str, value: &Value, all: &mut Vec<SnippetDef>, problems: &mut Vec<String>) {
    let languages = match languages(value) {
        Ok(languages) => languages,
        Err(problem) => return problems.push(format!("{file}: {problem}")),
    };
    let Some(snippets) = value.get("snippets").and_then(Value::as_array) else {
        return problems.push(format!("{file}: there is no \"snippets\" list"));
    };
    for (index, item) in snippets.iter().enumerate() {
        let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
        let Some(trigger) = text("trigger") else {
            problems.push(format!("{file}: snippet {} has no \"trigger\"", index + 1));
            continue;
        };
        let Some(body) = item.get("body").and_then(body) else {
            problems.push(format!("{file}: \"{trigger}\" has no \"body\""));
            continue;
        };
        if let Err(problem) = super::parse(&body) {
            problems.push(format!("{file}: \"{trigger}\": {problem}"));
            continue;
        }
        let label = text("label").unwrap_or(trigger).to_string();
        all.push(SnippetDef { trigger: trigger.to_string(), label, body, languages: languages.clone() });
    }
}

fn body(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(lines) => lines.iter().map(Value::as_str).collect::<Option<Vec<_>>>().map(|lines| lines.join("\n")),
        _ => None,
    }
}

fn languages(value: &Value) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for key in ["language", "languages"] {
        match value.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(one)) => out.push(one.trim().to_lowercase()),
            Some(Value::Array(many)) => {
                for one in many {
                    out.push(one.as_str().ok_or_else(|| format!("\"{key}\" must hold language names"))?.trim().to_lowercase());
                }
            }
            Some(_) => return Err(format!("\"{key}\" must be a language name or a list of them")),
        }
    }
    out.retain(|language| !language.is_empty());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::super::{Context, parse};
    use super::*;

    #[test]
    fn the_bundled_snippets_cover_every_promised_language() {
        assert_eq!(read_bundled().1, Vec::<String>::new());
        let all = builtin();
        assert!(all.len() >= 120, "{}", all.len());
        for language in [
            "javascript",
            "typescript",
            "jsx",
            "python",
            "rust",
            "go",
            "c",
            "cpp",
            "csharp",
            "java",
            "kotlin",
            "swift",
            "ruby",
            "php",
            "shell",
            "html",
            "css",
            "scss",
            "sql",
            "markdown",
            "lua",
            "makefile",
            "dockerfile",
        ] {
            assert!(all.iter().filter(|s| s.languages.iter().any(|l| l == language)).count() >= 5, "{language}");
        }
    }

    #[test]
    fn every_bundled_snippet_parses_and_leaves_no_snippet_syntax_behind() {
        let cx = Context { vars: Default::default(), indent: String::new(), tab: "\t".into() };
        for def in builtin() {
            let snippet = parse(&def.body).unwrap_or_else(|e| panic!("{}: {e}", def.trigger));
            let e = snippet.expand(&cx);
            assert!(!e.text.is_empty() && !def.label.is_empty());
            assert!(!e.text.contains("TM_SELECTED_TEXT") && !e.text.contains("FILENAME"), "{:?}: {}", def.languages, e.text);
            let plain_dollars = ["php", "shell", "scss", "makefile"];
            if !def.languages.iter().any(|l| plain_dollars.contains(&l.as_str())) && def.trigger != "getj" {
                assert!(!e.text.contains('$'), "{:?} {}: {}", def.languages, def.trigger, e.text);
            }
            for stop in &e.stops {
                for range in &stop.ranges {
                    assert!(e.text.get(range.clone()).is_some());
                    assert_eq!(e.text[range.clone()], e.text[stop.ranges[0].clone()], "{}", def.trigger);
                }
            }
        }
    }

    /// Reads the bodies a second time with two small patterns, so that a mistake in the parser shows.
    #[test]
    fn the_stops_of_every_bundled_snippet_cover_exactly_their_default_text() {
        let stop = regex::Regex::new(r"\\.|\$\{(\d+)(?::([^$\\{}/?+-][^$\\{}]*)\}|\|((?:[^,|\\]|\\.)*)|[:/}])|\$(\d+)").unwrap();
        let cx = Context { vars: Default::default(), indent: "  ".into(), tab: "\t".into() };
        for def in builtin() {
            let e = parse(&def.body).unwrap().expand(&cx);
            let mut numbers = std::collections::BTreeSet::new();
            for found in stop.captures_iter(&def.body) {
                let Some(number) = found.get(1).or(found.get(4)) else { continue };
                let number: u32 = number.as_str().parse().unwrap();
                numbers.insert(number);
                if let Some(text) = found.get(2).or(found.get(3)) {
                    let stop = e.stops.iter().find(|stop| stop.number == number).unwrap();
                    assert_eq!(&e.text[stop.ranges[0].clone()], text.as_str().replace('\n', "\n  "), "{}: stop {number}", def.trigger);
                }
            }
            let expected: Vec<u32> = numbers.iter().copied().filter(|n| *n > 0).chain([0]).collect();
            assert_eq!(e.stops.iter().map(|stop| stop.number).collect::<Vec<_>>(), expected, "{}", def.trigger);
            assert!(e.stops.len() > 1 || ["center", "cut", "help"].contains(&def.trigger.as_str()), "{} has nothing to fill in", def.trigger);
        }
    }

    #[test]
    fn a_trigger_is_used_once_per_language() {
        let mut seen = HashSet::new();
        for def in builtin() {
            for language in &def.languages {
                assert!(seen.insert((language.clone(), def.trigger.clone())), "{language} {}", def.trigger);
            }
        }
    }

    #[test]
    fn bundled_bodies_read_well_once_expanded() {
        let expand = |language: &str, trigger: &str, vars: &[(&str, &str)]| {
            let def = builtin().iter().find(|d| d.trigger == trigger && d.languages.iter().any(|l| l == language)).unwrap();
            let vars = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            parse(&def.body).unwrap().expand(&Context { vars, indent: String::new(), tab: "  ".into() }).text
        };
        assert_eq!(expand("shell", "fn", &[]), "name() {\n  local value=\"$1\"\n  \n}");
        assert_eq!(expand("c", "guard", &[("TM_FILENAME_BASE", "my-list")]), "#ifndef MY_LIST_H\n#define MY_LIST_H\n\n\n\n#endif");
        assert_eq!(expand("javascript", "getj", &[]).lines().nth(2).unwrap(), "  throw new Error(`Request failed: ${response.status}`);");
        assert_eq!(expand("jsx", "state", &[]), "const [value, setValue] = useState(null);");
        assert_eq!(expand("java", "cls", &[("TM_FILENAME_BASE", "Main")]), "public class Main {\n  \n}");
        assert_eq!(expand("php", "fore", &[("TM_SELECTED_TEXT", "use($item);")]), "foreach ($items as $item) {\n  use($item);\n}");
        assert_eq!(expand("typescript", "enum", &[]).lines().next().unwrap(), "const Level = { Low: 'low', High: 'high' } as const;");
        assert!(expand("dockerfile", "apt", &[]).contains("update \\\n  && apt-get"));
    }

    #[test]
    fn a_folder_of_snippets_loads_and_reports_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "a.json",
            "{\n // mine\n \"language\": \"Rust\", \"snippets\": [\n {\"trigger\": \"x\", \"label\": \"X\", \"body\": [\"a$1\", \"b\"]},\n {\"trigger\": \"bad\", \"body\": \"${1:\"},\n {\"body\": \"b\"},\n {\"trigger\": \"nobody\"},\n {\"trigger\": \"number\", \"body\": 5}\n ]}",
        );
        write("b.json", "{\"languages\": [\"c\", \"cpp\"], \"snippets\": [{\"trigger\": \"y\", \"body\": \"é\"}]}");
        write("c.json", "{ not json");
        write("d.json", "{\"snippets\": [{\"trigger\": \"any\", \"body\": \"z\"}]}");
        write("e.json", "{}");
        write("f.json", "{\"language\": 3, \"snippets\": []}");
        write("g.json", "// nothing yet\n");
        write("h.json", &" ".repeat((4 << 20) + 1));
        write("notes.txt", "nothing");
        let (all, problems) = load_dir(dir.path());
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], SnippetDef { trigger: "x".into(), label: "X".into(), body: "a$1\nb".into(), languages: vec!["rust".into()] });
        assert_eq!((all[1].label.as_str(), all[1].languages.len()), ("y", 2));
        assert!(all[2].languages.is_empty());
        let expected = [
            "a.json: \"bad\": Line 1",
            "a.json: snippet 3 has no \"trigger\"",
            "a.json: \"nobody\" has no \"body\"",
            "a.json: \"number\" has no \"body\"",
            "c.json: ",
            "e.json: there is no \"snippets\" list",
            "f.json: \"language\" must be",
            "g.json: the file is empty",
            "h.json: the file is larger than 4 MB",
        ];
        assert_eq!(problems.len(), expected.len(), "{problems:#?}");
        for (problem, start) in problems.iter().zip(expected) {
            assert!(problem.starts_with(start), "{problem}");
        }
        let (none, problems) = load_dir(&dir.path().join("a.json"));
        assert!(none.is_empty() && problems[0].starts_with("Could not read the folder"), "a file is no folder: {problems:?}");
    }

    #[test]
    fn a_missing_folder_is_empty_and_no_problem() {
        assert_eq!(load_dir(Path::new("/no/such/folder")), (vec![], vec![]));
    }
}
