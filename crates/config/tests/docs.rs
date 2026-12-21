//! The default keys and settings against the tables in docs/commands.md, row by row, and the
//! commands of that table against the ones the engine registers. And the names in
//! docs/architecture.md against the code of the crates.

use notebrace_config::keys::{self, Binding, Chord, KeyScheme};
use notebrace_config::{Platform, Settings, settings};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

const PLATFORMS: [Platform; 3] = [Platform::Mac, Platform::Windows, Platform::Linux];

fn document() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/commands.md")).unwrap()
}

/// The cells of a table row; a bar written `\|` belongs to its cell.
fn cells(line: &str) -> Vec<String> {
    let inner = line.trim().strip_prefix('|').unwrap().strip_suffix('|').unwrap();
    inner.replace("\\|", "\u{1}").split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
}

/// The rows of the table of commands.
fn table(text: &str) -> Vec<&str> {
    let rows = text.split("\n## ").next().unwrap().lines();
    let rows: Vec<&str> = rows.filter(|l| l.starts_with('|') && !l.starts_with("|---") && !l.starts_with("| Command")).collect();
    assert!(rows.len() > 180, "the table has only {} rows", rows.len());
    rows
}

/// The command ids in a text.
fn ids(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '.');
    words.filter(|w| *w == "macro" || w.split_once('.').is_some_and(|(area, name)| !area.is_empty() && !name.is_empty()))
}

/// The keys of a cell on `platform`, where `Windows` or `Linux` before some keeps them for it, and
/// whether a remark after them names a condition.
fn keys_of(cell: &str, platform: Platform) -> (Vec<&str>, bool) {
    let (keys, remark) = cell.split_once(" (").unwrap_or((cell, ""));
    let here = keys.split("; ").filter_map(|part| match part.split_once(' ') {
        Some(("Windows", keys)) => (platform == Platform::Windows).then_some(keys),
        Some(("Linux", keys)) => (platform == Platform::Linux).then_some(keys),
        _ => Some(part),
    });
    (here.filter(|part| !part.is_empty()).collect(), !remark.is_empty())
}

struct Wanted {
    line: String,
    command: String,
    args: Value,
    keys: Vec<Chord>,
    /// The document says it depends on where the caret is or what is open.
    conditional: bool,
}

fn chain(text: &str, platform: Platform) -> Vec<Chord> {
    text.split_whitespace().map(|step| Chord::parse_for(step, platform).unwrap_or_else(|e| panic!("{text}: {e}"))).collect()
}

/// `super+1 … super+9` with `{"index":0} … {"index":8}`.
fn series(args: &str, keys: &str) -> Vec<(Value, String)> {
    let bounds = |text: &str| -> (Value, Value) {
        let (a, b) = text.split_once('…').unwrap();
        (serde_json::from_str(a.trim()).unwrap(), serde_json::from_str(b.trim()).unwrap())
    };
    let (first, last) = bounds(args);
    let name = first.as_object().unwrap().keys().next().unwrap().clone();
    let (from, to) = (first[&name].as_u64().unwrap(), last[&name].as_u64().unwrap());
    let (key, end) = keys.split_once('…').unwrap();
    let (stem, digit) = key.trim().split_at(key.trim().len() - 1);
    let digit: u64 = digit.parse().unwrap();
    assert_eq!(end.trim(), format!("{stem}{}", digit + to - from), "{keys}");
    (from..=to).map(|n| (json!({ name.as_str(): n }), format!("{stem}{}", digit + n - from))).collect()
}

/// Every binding the document asks for on a platform.
fn wanted(platform: Platform) -> Vec<Wanted> {
    let text = document();
    let mut all: Vec<Wanted> = Vec::new();
    for line in table(&text) {
        let row = cells(line);
        let [names, args, mac, other] = &row[..] else { panic!("{} cells in {line}", row.len()) };
        // "each caret.move and caret.moveTo above, except bracket and ctrl with a letter, also with shift held"
        if names.starts_with("(each caret.move") {
            assert!(names.contains("caret.moveTo above, except bracket and ctrl with a letter"), "{names}");
            let moves: Vec<_> = all
                .iter()
                .filter(|w| w.command.starts_with("caret.move") && w.args["to"] != "bracket" && !matches!(w.keys[0].key, keys::Key::Char(_)))
                .map(|w| (w.command.clone(), w.args.clone(), w.keys.clone()))
                .collect();
            for (command, mut args, keys) in moves {
                args["extend"] = json!(true);
                let key = keys.iter().map(|c| format!("shift+{c}")).collect::<Vec<_>>().join(" ");
                all.push(Wanted { line: line.to_owned(), command, args, keys: chain(&key, platform), conditional: false });
            }
            continue;
        }
        // Described in the second part of the document and tested by what they do, in keys.rs.
        if ["text.insertPair", "text.stepOver", "text.deletePair", "text.openBraces", "macro", "text.insert"].contains(&names.as_str()) {
            continue;
        }
        let command = ids(names).last().unwrap();
        let (parts, conditional) = keys_of(if platform.is_mac() { mac } else { other }, platform);
        let read = |args: &str| if args.is_empty() { Value::Null } else { serde_json::from_str(args).unwrap_or_else(|e| panic!("{line}: {e}")) };
        for keys in parts {
            let bindings: Vec<(Value, String)> = if keys.contains('…') {
                series(args, keys)
            } else if args.contains(" / ") {
                args.split(" / ").map(read).zip(keys.split(" / ").map(str::to_owned)).collect()
            } else {
                keys.split(", ").map(|key| (read(args), key.to_owned())).collect()
            };
            for (args, key) in bindings {
                all.push(Wanted { line: line.to_owned(), command: command.to_owned(), args, keys: chain(&key, platform), conditional });
            }
        }
    }
    all
}

fn fits(binding: &Binding, wanted: &Wanted) -> bool {
    binding.command == wanted.command && binding.args == wanted.args && binding.keys == wanted.keys
}

#[test]
fn every_row_of_the_table_has_its_keys() {
    for (platform, least) in PLATFORMS.into_iter().zip([130, 110, 110]) {
        let (rows, bindings) = (wanted(platform), keys::defaults(KeyScheme::NoteBrace, platform));
        assert!(rows.len() > least, "only {} keys were found in the table for {platform:?}", rows.len());
        let missing: Vec<String> = rows
            .iter()
            .filter(|w| !bindings.iter().any(|b| fits(b, w)))
            .map(|w| format!("{} {} {:?} — {}", w.command, w.args, w.keys, w.line))
            .collect();
        assert!(missing.is_empty(), "{platform:?}:\n{}", missing.join("\n"));
    }
}

#[test]
fn keys_with_a_remark_have_conditions_and_the_others_always_work() {
    for platform in PLATFORMS {
        for w in wanted(platform) {
            let always = keys::defaults(KeyScheme::NoteBrace, platform).iter().any(|b| fits(b, &w) && b.when.is_empty());
            assert_eq!(always, !w.conditional, "{platform:?}: {}", w.line);
        }
    }
}

/// Every command the engine registers: an id and, after it, what menus call it.
fn registered() -> BTreeSet<String> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/src/cmd");
    let pattern = regex::Regex::new(r#""((?:[a-z]+\.[a-zA-Z0-9]+)|macro)",\s*"[A-Z]"#).unwrap();
    let mut found = BTreeSet::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        found.extend(pattern.captures_iter(&text).map(|c| c[1].to_owned()));
    }
    assert!(found.len() > 200, "only {} commands were found", found.len());
    found
}

#[test]
fn the_table_lists_the_commands_there_are() {
    let text = document();
    let listed: BTreeSet<String> = table(&text).iter().flat_map(|l| ids(&cells(l)[0]).map(str::to_owned).collect::<Vec<_>>()).collect();
    let there = registered();
    assert_eq!(listed.difference(&there).collect::<Vec<_>>(), [""; 0], "in the table but not in the engine");
    assert_eq!(there.difference(&listed).collect::<Vec<_>>(), [""; 0], "in the engine but not in the table");
}

#[test]
fn keys_run_commands_there_are() {
    let there = registered();
    for (scheme, platform) in KeyScheme::ALL.iter().flat_map(|scheme| PLATFORMS.map(|platform| (*scheme, platform))) {
        let commands = keys::defaults(scheme, platform).iter().map(|b| b.command.as_str());
        let wrong: Vec<&str> = commands.filter(|c| !there.contains(*c)).collect();
        assert!(wrong.is_empty(), "{scheme:?} {platform:?}: {wrong:?}");
    }
}

#[test]
fn the_key_files_hold_nothing_the_document_does_not_ask_for() {
    let by_place = ["text.insertPair", "text.stepOver", "text.deletePair", "text.openBraces"];
    for platform in PLATFORMS {
        let rows = wanted(platform);
        for b in keys::defaults(KeyScheme::NoteBrace, platform) {
            let known = rows.iter().any(|w| fits(b, w)) || (by_place.contains(&b.command.as_str()) && !b.when.is_empty());
            assert!(known, "{platform:?}: {:?} {} {}", b.keys, b.command, b.args);
        }
    }
}

#[test]
fn alternatives_come_in_the_order_of_the_table() {
    // The first one is what a menu shows.
    for platform in PLATFORMS {
        let mut place = std::collections::HashMap::new();
        for w in wanted(platform) {
            let at = keys::defaults(KeyScheme::NoteBrace, platform).iter().position(|b| fits(b, &w)).unwrap();
            let before = place.insert((w.command.clone(), w.args.to_string()), at);
            assert!(before.is_none_or(|before| before < at), "{platform:?}: {} {}", w.command, w.args);
        }
    }
}

#[test]
fn every_command_with_free_keys_in_the_table_shows_the_first_one_in_menus() {
    for platform in PLATFORMS {
        let map = keys::Keymap::new(vec![keys::defaults(KeyScheme::NoteBrace, platform).to_vec()]);
        let mut seen = std::collections::HashSet::new();
        for w in wanted(platform) {
            let first = seen.insert((w.command.clone(), w.args.to_string()));
            let free = keys::defaults(KeyScheme::NoteBrace, platform).iter().any(|b| fits(b, &w) && b.when.is_empty());
            if first && free {
                assert_eq!(map.shortcut(&w.command, &w.args).map(|b| &b.keys), Some(&w.keys), "{platform:?}: {}", w.line);
            }
        }
    }
}

#[test]
fn questions_are_the_ones_the_document_lists() {
    let text = document();
    let (_, rest) = text.split_once("Questions the editor answers:").unwrap();
    let list = rest.split("\n#").next().unwrap();
    let named: Vec<&str> = list.split('`').skip(1).step_by(2).filter(|k| !k.starts_with("setting.")).collect();
    let mut known = keys::QUESTIONS.to_vec();
    let mut listed = named.clone();
    known.sort_unstable();
    listed.sort_unstable();
    assert_eq!(known, listed);
}

/// `name default` pairs of one cell: a JSON value after each name, remarks in ( ) left out.
fn settings_of(cell: &str) -> Vec<(String, Value)> {
    let mut rest = cell;
    let mut found = Vec::new();
    while let Some((name, after)) = rest.split_once(' ') {
        let mut values = serde_json::Deserializer::from_str(after).into_iter::<Value>();
        let value = values.next().unwrap().unwrap_or_else(|e| panic!("{name}: {e}"));
        rest = after[values.byte_offset()..].trim_start();
        if rest.starts_with('(') {
            rest = rest.split_once(')').unwrap().1;
        }
        rest = rest.trim_start_matches([',', ' ']);
        found.push((name.to_owned(), value));
    }
    found
}

#[test]
fn the_settings_are_those_of_the_table_in_its_order_with_its_defaults() {
    let text = document();
    let (_, rest) = text.split_once("\n# Settings").unwrap();
    let rows = rest.lines().filter(|l| l.starts_with('|') && !l.starts_with("|---") && !l.starts_with("| Group"));
    let wanted: Vec<(String, Value)> = rows.flat_map(|l| settings_of(&cells(l)[1])).collect();
    assert!(wanted.len() > 90, "only {} settings were found", wanted.len());
    let file = settings::parse(settings::DEFAULT_TEXT).unwrap();
    let names: Vec<&str> = wanted.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, Settings::NAMES);
    for (name, value) in &wanted {
        assert_eq!(&file[name], value, "{name} in the default file");
        assert_eq!(Settings::default().get(name).as_ref(), Some(value), "{name} in Settings::default()");
    }
}

/// The code in a folder, all files in one text.
fn code_in(folder: &Path) -> String {
    let mut code = String::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            code += &code_in(&path);
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            code += &std::fs::read_to_string(path).unwrap();
        }
    }
    code
}

#[test]
fn what_the_crates_offer_by_the_document_is_in_their_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let document = std::fs::read_to_string(root.join("docs/architecture.md")).unwrap();
    let names = |text: &str| -> BTreeSet<String> {
        let names = Regex::new(r"pub (?:const )?(fn|struct|enum|trait|type|const|mod) (\w+)|pub (\w+):").unwrap();
        let name = |found: regex::Captures| found.iter().skip(1).flatten().map(|part| part.as_str()).collect::<Vec<_>>().join(" ");
        names.captures_iter(text).map(name).collect()
    };
    let parts: Vec<(&str, &str)> = document.split("\n### `notebrace_").skip(1).filter_map(|part| part.split_once('`')).collect();
    assert!(parts.len() >= 10, "{} crates are described", parts.len());
    for (name, part) in parts {
        let described: String = part.split("\n### ").next().unwrap().split("```").skip(1).step_by(2).collect();
        let described = names(&described);
        assert!(!described.is_empty(), "{name}");
        let there = names(&code_in(&root.join("crates").join(name).join("src")));
        let missing: Vec<_> = described.difference(&there).collect();
        assert!(missing.is_empty(), "crates/{name} has none of these: {missing:?}");
    }
}
