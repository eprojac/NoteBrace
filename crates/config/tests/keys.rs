//! Chords, key files, conditions and the keymap.

use notebrace_config::Platform;
use notebrace_config::keys::{self, Binding, Chord, ChordError, Condition, Key, KeyScheme, Keymap, Mods, Pressed, Test};
use serde_json::{Value, json};
use std::collections::HashMap;

const MAC: Platform = Platform::Mac;
const WINDOWS: Platform = Platform::Windows;
const LINUX: Platform = Platform::Linux;
const ALL: [Platform; 3] = [MAC, WINDOWS, LINUX];

/// Every key scheme on every platform, with its bindings.
fn every_scheme() -> impl Iterator<Item = (KeyScheme, Platform, &'static [Binding])> {
    let pairs = KeyScheme::ALL.iter().flat_map(|scheme| ALL.map(|platform| (*scheme, platform)));
    pairs.map(|(scheme, platform)| (scheme, platform, keys::defaults(scheme, platform)))
}

fn chord(text: &str) -> Chord {
    Chord::parse_for(text, MAC).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn map(files: &[&str]) -> Keymap {
    let layers = files.iter().map(|text| {
        let (bindings, problems) = keys::parse(text, MAC);
        assert!(problems.is_empty(), "{problems:?}");
        bindings
    });
    Keymap::new(layers.collect())
}

/// Presses the steps in turn and says what the last one led to.
fn press(map: &mut Keymap, steps: &str, query: &dyn Fn(&Condition) -> bool) -> String {
    let mut last = String::new();
    for step in steps.split_whitespace() {
        last = match map.press(chord(step), query) {
            Pressed::Run(i) => map.bindings()[i].command.clone(),
            Pressed::Waiting(steps) => format!("waiting after {}", steps.iter().map(Chord::to_string).collect::<Vec<_>>().join(" ")),
            Pressed::Nothing { pending } => format!("nothing, gave up {}", pending.len()),
        };
    }
    last
}

const YES: &dyn Fn(&Condition) -> bool = &|_| true;
const NO: &dyn Fn(&Condition) -> bool = &|_| false;

// ---------------------------------------------------------------- chords

#[test]
fn chords_are_read_in_every_spelling() {
    let cmd = |key| Chord::new(Mods::SUPER, key);
    for text in ["super+k", "cmd+k", "command+K", "Super+K", "meta+k", "primary+k", " super + k "] {
        assert_eq!(Chord::parse_for(text, MAC), Ok(cmd(Key::Char('k'))), "{text}");
    }
    assert_eq!(Chord::parse_for("primary+k", LINUX), Ok(Chord::new(Mods::CTRL, Key::Char('k'))));
    assert_eq!(Chord::parse_for("super+k", LINUX), Ok(cmd(Key::Char('k'))));
    assert_eq!(chord("option+f5"), Chord::new(Mods::ALT, Key::F(5)));
    assert_eq!(chord("shift+alt+super+ctrl+pageup"), Chord::new(Mods { ctrl: true, super_key: true, alt: true, shift: true }, Key::PageUp));
    for (names, key) in [
        (&["esc", "Escape"][..], Key::Escape),
        (&["return", "enter"], Key::Enter),
        (&["page up", "page_up", "pgup", "PageUp"], Key::PageUp),
        (&["ArrowUp", "up"], Key::Up),
        (&["del", "delete"], Key::Delete),
        (&["OpenBracket", "["], Key::Char('[')),
        (&["plus", "+"], Key::Char('+')),
        (&["break", "pause"], Key::Break),
        (&["f20"], Key::F(20)),
        (&["space", "spacebar"], Key::Space),
    ] {
        for name in names {
            assert_eq!(chord(name), Chord::new(Mods::NONE, key), "{name}");
        }
    }
}

#[test]
fn the_plus_key_can_be_bound() {
    assert_eq!(chord("ctrl++"), Chord::new(Mods::CTRL, Key::Char('+')));
    assert_eq!(chord("+"), Chord::character('+'));
    assert_eq!(chord("super+shift++").to_string(), "super+shift++");
    assert_ne!(chord("super++"), chord("super+shift+="), "written differently, shown differently");
    assert!(chord("super++").same_press(&chord("super+shift+=")), "but one press on a US keyboard");
    assert!(chord("super+}").same_press(&chord("super+shift+]")));
    assert!(!chord("super++").same_press(&chord("super+=")));
    assert!(!chord("super++").same_press(&chord("ctrl++")));
}

#[test]
fn chords_that_make_no_sense_say_why() {
    let error = |text: &str| Chord::parse_for(text, MAC).unwrap_err();
    assert_eq!(error(""), ChordError::Empty);
    assert_eq!(error("   "), ChordError::Empty);
    assert_eq!(error("ctrl+shift+"), ChordError::MissingKey("ctrl+shift+".into()));
    assert_eq!(error("ctrl"), ChordError::MissingKey("ctrl".into()));
    assert_eq!(error("ctrl+shift"), ChordError::MissingKey("ctrl+shift".into()));
    assert_eq!(error("super+k super+k"), ChordError::Steps("super+k super+k".into()));
    assert_eq!(error("k k"), ChordError::Steps("k k".into()));
    assert_eq!(error("hyper+k"), ChordError::UnknownModifier("hyper".into()));
    assert_eq!(error("++"), ChordError::UnknownModifier("+".into()));
    assert_eq!(error("ctrl+ctrl+k"), ChordError::Repeated("ctrl".into()));
    assert_eq!(error("ctrl+control+k"), ChordError::Repeated("control".into()));
    assert_eq!(error("ctrl+kk"), ChordError::UnknownKey("kk".into()));
    assert_eq!(error("f99"), ChordError::UnknownKey("f99".into()));
    assert_eq!(error("\u{7}"), ChordError::UnknownKey("\u{7}".into()));
    assert_eq!(error(&"ctrl+".repeat(50_000)), ChordError::TooLong);
    for text in ["", "ctrl+", "a b", "x+y", "ctrl+ctrl+a", "zz"] {
        assert!(error(text).to_string().len() > 15);
    }
}

#[test]
fn every_chord_is_read_back_from_its_text() {
    let mut all: Vec<Key> = (' '..='~').map(Key::of_char).chain((1..=20).map(Key::F)).collect();
    all.extend([Key::Up, Key::Down, Key::Left, Key::Right, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Insert, Key::Delete]);
    all.extend([
        Key::Backspace,
        Key::Enter,
        Key::Tab,
        Key::Escape,
        Key::Space,
        Key::Break,
        Key::Menu,
        Key::Char('é'),
        Key::Char('φ'),
        Key::Char('中'),
    ]);
    for key in all {
        for bits in 0..16 {
            let mods = Mods { ctrl: bits & 1 != 0, super_key: bits & 2 != 0, alt: bits & 4 != 0, shift: bits & 8 != 0 };
            let chord = Chord::new(mods, key);
            assert_eq!(Chord::parse_for(&chord.to_string(), LINUX), Ok(chord), "{chord}");
            assert!(!chord.label(MAC).is_empty() && !chord.label(Platform::Windows).is_empty());
        }
    }
}

#[test]
fn typed_characters_are_chords_of_their_own() {
    for c in ['(', '"', '\'', '`', '{', '7', 'a', ' ', 'é', '中'] {
        assert_eq!(chord(&if c == ' ' { "space".to_owned() } else { c.to_string() }), Chord::character(c), "{c}");
        assert!(Chord::character(c).is_typed());
    }
    assert_eq!(Chord::character('A'), chord("shift+a"));
    assert_eq!(Chord::character('A'), chord("A"));
    assert_eq!(Chord::character('É'), chord("shift+é"));
    assert_ne!(Chord::character('A'), Chord::character('a'));
    assert_eq!(Chord::character('İ'), Chord::new(Mods::NONE, Key::Char('İ')), "its small form is two characters");
    for (code, key) in [('\n', "enter"), ('\r', "enter"), ('\t', "tab"), ('\u{8}', "backspace"), ('\u{7f}', "delete"), ('\u{1b}', "escape")] {
        assert_eq!(Chord::character(code), chord(key));
    }
    for text in ["ctrl+a", "alt+(", "super+space", "enter", "f1", "tab"] {
        assert!(!chord(text).is_typed(), "{text}");
        assert_eq!(chord(text).typed(), None, "{text}");
    }
    for c in ['a', 'A', '7', '(', ' ', 'É', 'İ'] {
        assert_eq!(Chord::character(c).typed(), Some(c));
    }
    // A key that is named by its place, with Shift, types what is printed above.
    for (key, shift, typed) in [('6', true, '^'), ('6', false, '6'), (';', true, ':'), ('w', true, 'W'), ('/', true, '?')] {
        assert_eq!(Chord::new(Mods { shift, ..Mods::NONE }, Key::Char(key)).typed_on_us_keys(), Some(typed));
    }
    assert_eq!(chord("shift+enter").typed_on_us_keys(), None);
}

#[test]
fn every_key_the_window_reports_has_a_name_in_key_files() {
    use craft_keymap::Key as Reported;
    for key in Reported::ALL.iter().copied().filter(|key| *key != Reported::IntlBackslash) {
        let own = Key::from_craft(key).unwrap_or_else(|| panic!("{key:?} is unknown"));
        assert_eq!((Key::parse(key.name()), Key::parse(&own.to_string())), (Some(own), Some(own)), "{key:?}");
    }
    assert_eq!(Key::from_craft(Reported::PageUp), Some(Key::PageUp));
    assert_eq!(Key::from_craft(Reported::F12), Some(Key::F(12)));
    assert_eq!(Key::from_craft(Reported::OpenCurlyBracket), Some(Key::Char('{')));
    assert_eq!(Key::from_craft(Reported::IntlBackslash), None, "it types something else on every keyboard");
}

#[test]
fn menus_show_signs_on_a_mac_and_words_elsewhere() {
    for (text, mac, windows) in [
        ("ctrl+alt+shift+super+k", "⌃⌥⇧⌘K", "Win+Ctrl+Alt+Shift+K"),
        ("super++", "⌘+", "Win++"),
        ("ctrl+shift+p", "⌃⇧P", "Ctrl+Shift+P"),
        ("shift+enter", "⇧↩", "Shift+Enter"),
        ("alt+backspace", "⌥⌫", "Alt+Backspace"),
        ("super+up", "⌘↑", "Win+Up"),
        ("ctrl+`", "⌃`", "Ctrl+`"),
        ("f12", "F12", "F12"),
        ("ctrl+break", "⌃Break", "Ctrl+Break"),
        ("escape", "⎋", "Escape"),
        ("ctrl+pagedown", "⌃Page Down", "Ctrl+Page Down"),
        ("(", "(", "("),
    ] {
        assert_eq!((chord(text).label(MAC).as_str(), chord(text).label(Platform::Windows).as_str()), (mac, windows));
    }
    assert_eq!(chord("super+k").label(LINUX), "Super+K");
    let chain = &map(&[r#"[{"keys": "super+k super+b", "run": "x"}]"#]).bindings()[0].clone();
    assert_eq!((Keymap::label(chain, MAC).as_str(), Keymap::label(chain, LINUX).as_str()), ("⌘K ⌘B", "Super+K Super+B"));
}

// ---------------------------------------------------------------- key files

#[test]
fn a_binding_is_read_with_all_its_parts() {
    let text = r#"[
      // skip
      {"keys": "super+k super+d", "run": "select.skipNext", "with": {"n": 2}, "when": [
        {"ask": "scope", "is_not": "string", "every_caret": true},
        {"ask": "panel_open", "is": true}, // nothing but a key: it has to be true
      ]},
    ]"#;
    let (bindings, problems) = keys::parse(text, MAC);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        bindings,
        [Binding {
            keys: vec![chord("super+k"), chord("super+d")],
            command: "select.skipNext".into(),
            args: json!({"n": 2}),
            when: vec![
                Condition { ask: "scope".into(), test: Test::IsNot, value: json!("string"), every_caret: true },
                Condition { ask: "panel_open".into(), test: Test::Is, value: json!(true), every_caret: false },
            ],
        }]
    );
}

#[test]
fn a_wrong_binding_is_reported_with_its_line_and_the_others_stay() {
    let text = r#"[
{"keys": "ctrl+a", "run": "first"},
{"keys": "ctrl+", "run": "x"},
{"keys": " ", "run": "x"},
{"keys": ["ctrl+a"], "run": "x"},
{"keys": "ctrl+a hyper+k", "run": "x"},
{"run": "x"},
{"keys": "ctrl+a"},
{"keys": "ctrl+a", "run": 7},
{"keys": "ctrl+a", "run": "x", "with": [1]},
{"keys": "ctrl+a", "run": "x", "when": {"ask": "selected_text"}},
{"keys": "ctrl+a", "run": "x", "when": [{"is": true}]},
{"keys": "ctrl+a", "run": "x", "when": [{"ask": "selected_text", "is": "a", "contains": "b"}]},
{"keys": "ctrl+a", "run": "x", "when": [{"ask": "selected_text", "matches": true}]},
{"keys": "ctrl+a", "run": "x", "when": [{"ask": "selected_text", "contains": "(["}]},
{"keys": "ctrl+a", "run": "x", "when": [{"ask": "selected_text", "every_caret": 1}]},
{"keys": "a b c d e f g h i", "run": "x"},
"ctrl+a",
null,
{"keys": "ctrl+b", "run": "kept", "always": true},
{"keys": "ctrl+c", "run": "kept too", "when": [{"ask": "mood"}, {"ask": "setting.indent_widht", "like": 1}]},
{"keys": "ctrl+d", "run": "x", "platform": "Amiga"},
{"keys": "ctrl+d", "run": "x", "platform": 7},
{"keys": "ctrl+z", "run": "last"}
]"#;
    let (bindings, problems) = keys::parse(text, MAC);
    let commands: Vec<&str> = bindings.iter().map(|b| b.command.as_str()).collect();
    assert_eq!(commands, ["first", "kept", "kept too", "last"]);
    let expected = [
        "line 3: \"ctrl+\" has no key after the modifiers",
        "line 4: \"keys\" is empty",
        "line 5: \"keys\" must be text such as \"ctrl+k ctrl+d\", but it is a list",
        "line 6: ",
        "line 7: this binding has no \"keys\"",
        "line 8: this binding has no \"run\"",
        "line 9: \"run\" must be a command's name in double quotes, but it is the number 7",
        "line 10: \"with\" must be a group in { }, but it is a list",
        "line 11: \"when\" must be a list in [ ], but it is a group in { }",
        "line 12: this condition has no \"ask\"",
        "line 13: a condition can hold its question against one thing only",
        "line 14: \"matches\" needs a pattern in double quotes, not true",
        "line 15: the pattern \"([\" cannot be used: ",
        "line 16: \"every_caret\" must be true or false, but it is the number 1",
        "line 17: \"keys\" has 9 steps; a binding can have 8",
        "line 18: a binding must be a group in { }, but it is the text \"ctrl+a\"",
        "line 19: a binding must be a group in { }, but it is null",
        "line 20: \"always\" means nothing in a binding; use keys, run, with, when and platform",
        "line 21: the editor cannot answer \"mood\"",
        "line 21: \"like\" means nothing in a condition; use ask, every_caret and one of is",
        "line 21: the editor cannot answer \"setting.indent_widht\"",
        "line 22: \"platform\" must be \"macOS\", \"Windows\" or \"Linux\", but it is the text \"Amiga\"",
        "line 23: \"platform\" must be \"macOS\", \"Windows\" or \"Linux\", but it is the number 7",
    ];
    assert_eq!(problems.len(), expected.len(), "{problems:#?}");
    for (problem, start) in problems.iter().zip(expected) {
        assert!(problem.starts_with(start), "{problem}\ndoes not start with\n{start}");
    }
}

#[test]
fn a_binding_for_one_platform_is_left_out_on_the_others() {
    let text = r#"[
        {"keys": "f1", "run": "everywhere"},
        {"keys": "f2", "run": "mac", "platform": "macOS"},
        {"keys": "f3", "run": "windows", "platform": "windows"},
        {"platform": "Linux", "keys": "f4", "run": "linux"},
        {"keys": ["f4", 4], "run": "wrong everywhere", "platform": "Linux"}
    ]"#;
    for (platform, own) in [(MAC, "mac"), (WINDOWS, "windows"), (LINUX, "linux")] {
        let (bindings, problems) = keys::parse(text, platform);
        assert_eq!(bindings.iter().map(|b| b.command.as_str()).collect::<Vec<_>>(), ["everywhere", own]);
        assert_eq!(problems.len(), 1, "a mistake is reported wherever the file is read: {problems:?}");
    }
}

#[test]
fn files_that_are_no_lists_hold_no_bindings() {
    for text in ["", "// later", "[]", "\u{feff}[]"] {
        assert_eq!(keys::parse(text, MAC), (vec![], vec![]), "{text}");
    }
    for text in ["{}", "7", "[", "[{\"keys\": [\"a\"]", "[{]", "{\"keys\": [\"a\"], \"command\": \"x\"}"] {
        let (bindings, problems) = keys::parse(text, MAC);
        assert!(bindings.is_empty() && problems.len() == 1, "{text}: {problems:?}");
    }
}

#[test]
fn the_default_files_have_no_mistakes() {
    for (scheme, platform, all) in every_scheme() {
        let (bindings, problems) = keys::parse(&keys::default_text(scheme, platform), platform);
        assert_eq!(problems, Vec::<String>::new(), "{scheme:?} {platform:?}");
        assert_eq!(all, bindings);
        let windows_key = all.iter().any(|b| b.keys.iter().any(|k| k.mods.super_key));
        assert_eq!(windows_key, platform.is_mac(), "nothing needs the Windows key: {scheme:?}");
    }
}

#[test]
fn default_keys_are_written_the_way_they_are_shown() {
    for (scheme, platform, all) in every_scheme() {
        let text = keys::default_text(scheme, platform);
        for binding in all {
            let steps: Vec<String> = binding.keys.iter().map(ToString::to_string).collect();
            let quoted = serde_json::to_string(&steps.join(" ")).unwrap();
            assert!(text.contains(&quoted), "{scheme:?}: {quoted}");
        }
    }
}

/// The bindings of one key file on a platform.
fn file(name: &str, platform: Platform) -> Vec<Binding> {
    let system = if platform.is_mac() { "mac" } else { "other" };
    let path = format!("{}/data/keys/{name}-{system}.jsonc", env!("CARGO_MANIFEST_DIR"));
    keys::parse(&std::fs::read_to_string(path).unwrap(), platform).0
}

#[test]
fn what_all_schemes_have_in_common_is_written_once() {
    for platform in ALL {
        let [ours, others @ ..] = ["notebrace", "vscode", "sublime", "vim"].map(|name| file(name, platform));
        let everywhere: Vec<_> = ours.iter().filter(|b| others.iter().all(|all| all.contains(b))).collect();
        assert!(everywhere.is_empty(), "{platform:?}: this belongs into the shared file: {everywhere:?}");
    }
}

fn presses(a: &Binding, b: &Binding) -> bool {
    a.keys.len() == b.keys.len() && a.keys.iter().zip(&b.keys).all(|(x, y)| x.same_press(y))
}

// ---------------------------------------------------------------- few keys, and each in its place

#[test]
fn none_of_our_own_keys_takes_two_steps() {
    // So none of them is a longer key of another editor with the same meaning.
    for platform in ALL {
        let longer: Vec<_> = keys::defaults(KeyScheme::NoteBrace, platform).iter().filter(|b| b.keys.len() > 1).collect();
        assert!(longer.is_empty(), "{platform:?}: {longer:?}");
    }
}

/// What has two keys, and why.
fn may_have_two(scheme: KeyScheme, platform: Platform, command: &str, args: &Value) -> bool {
    match command {
        // With Shift these do the same while one types.
        "edit.newline" => true,
        "edit.delete" | "caret.move" if args["by"] == "characters" || args["by"] == "lines" => true,
        // Control and a letter in every text field of a Mac.
        "edit.delete" => platform == MAC && args["by"] == "line",
        // The plus is above the equals sign on a US keyboard and alone on others.
        "view.fontLarger" => true,
        // macOS or the input method may keep the first one for itself.
        "tools.suggest" => true,
        // The text fields of Windows and of GNOME cut with Shift+Delete too, and egui does on Windows.
        "edit.cut" => platform != MAC,
        // That editor is known for both. Two of these are two things there, and one here.
        "tools.commands" | "go.nextFound" | "go.previousFound" | "select.earlier" => scheme == KeyScheme::VsCode,
        "edit.redo" => scheme == KeyScheme::VsCode && platform != MAC,
        // Home and End, which only larger keyboards of a Mac have.
        "caret.moveTo" => platform == MAC && ["lineStart", "lineEnd"].iter().any(|to| args["to"] == *to),
        _ => false,
    }
}

#[test]
fn one_thing_has_one_key() {
    for (scheme, platform, all) in every_scheme() {
        let always: Vec<&Binding> = all.iter().filter(|b| b.when.is_empty()).collect();
        for (i, b) in always.iter().enumerate() {
            let other = always[..i].iter().find(|o| o.command == b.command && o.args == b.args);
            assert!(other.is_none() || may_have_two(scheme, platform, &b.command, &b.args), "{scheme:?} {platform:?}: {b:?}, {other:?}");
        }
    }
}

#[test]
fn the_app_leaves_vim_its_keys_with_ctrl() {
    // What Vim has for Ctrl and a key in normal mode, whether NoteBrace does it or not.
    let normal = "abcdefghijlmnoprtuvwxyz]^\\";
    for (_, platform, all) in every_scheme().filter(|(scheme, ..)| *scheme == KeyScheme::Vim) {
        let taken: Vec<_> =
            all.iter().filter(|b| b.keys[0].mods == Mods::CTRL && matches!(b.keys[0].key, Key::Char(c) if normal.contains(c))).collect();
        assert!(taken.is_empty(), "{platform:?}: {taken:?}");
    }
}

// ---------------------------------------------------------------- conflicts

/// Pairs where the later binding hides the earlier one for good.
fn hidden_pairs(bindings: &[Binding]) -> Vec<String> {
    let mut pairs = Vec::new();
    for (i, early) in bindings.iter().enumerate() {
        for late in bindings.iter().skip(i + 1).filter(|late| presses(early, late)) {
            // Without conditions, or with no more conditions than the earlier one.
            if late.when.iter().all(|c| early.when.contains(c)) {
                pairs.push(format!("{:?}: {} {} hides {} {}", late.keys, late.command, late.args, early.command, early.args));
            }
        }
    }
    pairs
}

#[test]
fn no_default_binding_silently_hides_another() {
    for (scheme, platform, all) in every_scheme() {
        assert_eq!(hidden_pairs(all), Vec::<String>::new(), "{scheme:?} {platform:?}");
    }
}

#[test]
fn no_default_key_is_also_the_start_of_a_longer_one() {
    for (scheme, platform, all) in every_scheme() {
        for long in all.iter().filter(|b| b.keys.len() > 1) {
            let short = all.iter().find(|b| b.keys.len() < long.keys.len() && b.keys.iter().zip(&long.keys).all(|(x, y)| x.same_press(y)));
            assert!(short.is_none(), "{scheme:?} {platform:?}: {:?} waits for {:?}", short, long.keys);
        }
    }
}

/// Bindings of one key that can fit at once although neither has all conditions of the other. The
/// order is meant: each one wins over those before it. Also in docs/commands.md.
const CHAINS: &[(&str, &[&str])] = &[
    ("tab", &["snippet.expand", "suggestion.accept", "snippet.nextField", "suggestion.accept"]),
    ("enter", &["text.openBraces", "find.openResult", "suggestion.accept"]),
    ("escape", &["view.closePanel", "select.single", "snippet.leave", "suggestion.cancel", "view.closePanel"]),
];

/// Answers a question can have, enough of them to tell the conditions of the defaults apart.
fn answers(key: &str) -> Vec<Value> {
    let texts = |list: &[&str]| list.iter().map(|t| json!(t)).collect();
    match key {
        "before_caret" => texts(&["", "x", "x ", "f(", "[", "{", "\"", "'", "`", "\\", "&"]),
        "after_caret" => texts(&["", " ", "x", ")", "]", "}", "\"", "'", "`"]),
        "panel" => texts(&["", "find", "replace", "files", "live", "output"]),
        "language" => texts(&["plain", "rust", "html", "css", "found-in-files"]),
        "scope" => texts(&["text", "string", "comment"]),
        "carets" => vec![json!(1), json!(2)],
        "nothing_selected" | "suggestions_open" | "suggestion_is_meant" => vec![json!(false), json!(true)],
        key if ["setting.", "snippet_", "panel_"].iter().any(|start| key.starts_with(start)) => vec![json!(false), json!(true)],
        _ => panic!("{key} is new in the defaults: say here what it can be"),
    }
}

/// Every combination of answers to the questions these bindings ask for.
fn situations(bindings: &[&Binding]) -> Vec<HashMap<String, Value>> {
    let mut all = vec![HashMap::new()];
    for c in bindings.iter().flat_map(|b| &b.when) {
        if all[0].contains_key(&c.ask) {
            continue;
        }
        let with = |known: &HashMap<String, Value>, answer| {
            let mut known = known.clone();
            known.insert(c.ask.clone(), answer);
            known
        };
        all = all.iter().flat_map(|known| answers(&c.ask).into_iter().map(|a| with(known, a)).collect::<Vec<_>>()).collect();
    }
    all
}

#[test]
fn of_two_bindings_that_fit_at_once_the_more_particular_one_comes_later() {
    for (scheme, platform, all) in every_scheme() {
        let mut in_order = Vec::new();
        for (i, first) in all.iter().enumerate() {
            let same = |b: &&Binding| presses(b, first);
            if all[..i].iter().any(|b| same(&b)) {
                continue;
            }
            let group: Vec<&Binding> = all[i..].iter().filter(same).collect();
            let particular = |early: &Binding, late: &Binding| late.when.len() > early.when.len() && early.when.iter().all(|c| late.when.contains(c));
            let unclear = situations(&group).iter().any(|known| {
                let holds = |c: &Condition| c.holds(std::slice::from_ref(&known[&c.ask]));
                let fits: Vec<&Binding> = group.iter().copied().filter(|b| b.when.iter().all(holds)).collect();
                fits.iter().enumerate().any(|(n, late)| fits[..n].iter().any(|early| !particular(early, late)))
            });
            if unclear {
                let mut commands: Vec<&str> = group.iter().filter(|b| !b.when.is_empty()).map(|b| b.command.as_str()).collect();
                commands.dedup();
                in_order.push((first.keys.iter().map(Chord::to_string).collect::<Vec<_>>().join(" "), commands));
            }
        }
        in_order.sort();
        let mut chains: Vec<_> = CHAINS.iter().map(|(key, commands)| ((*key).to_owned(), commands.to_vec())).collect();
        chains.sort();
        assert_eq!(in_order, chains, "{scheme:?} {platform:?}");
    }
}

#[test]
fn no_default_key_stands_in_the_way_of_typing() {
    // That editor has these four although they type a sign on some keyboards of a Mac. Whoever chooses its
    // keys looks for them there.
    let known = ["alt+z", "alt+shift+a", "alt+shift+f", "alt+shift+i"].map(chord);
    let sign = |c: &Chord| matches!(c.key, Key::Char(_) | Key::Space);
    let held = |c: &Chord| (c.mods.ctrl, c.mods.alt, c.mods.super_key);
    for (scheme, platform, all) in every_scheme() {
        for b in all {
            assert!(!b.when.is_empty() || !b.keys[0].is_typed(), "{scheme:?} {platform:?}: {:?} cannot be typed", b.keys);
            for step in b.keys.iter().filter(|c| sign(c)) {
                // Option types the signs that have no key of their own on a Mac …
                let taken = platform == MAC && held(step) == (false, true, false);
                assert!(!taken || scheme == KeyScheme::VsCode && known.contains(step), "{scheme:?}: {step} types a character");
                // … and so does AltGr, which is Ctrl and Alt to Windows.
                let taken = platform == WINDOWS && held(step) == (true, true, false);
                assert!(!taken, "{scheme:?}: {step} types a character");
            }
        }
    }
}

/// Bindings that never arrive where the system keeps `kept`, and have no other key.
fn lost(kept: &str, platform: Platform, all: &[Binding]) -> Vec<String> {
    let kept: Vec<Chord> = kept.split_whitespace().map(chord).collect();
    let taken = |b: &Binding| b.keys.iter().any(|step| kept.iter().any(|k| k.same_press(step)));
    let instead = |b: &Binding, o: &Binding| o.command == b.command && o.args == b.args && o.when.iter().all(|c| b.when.contains(c));
    let lost = all.iter().filter(|b| taken(b) && !all.iter().any(|o| instead(b, o) && !taken(o)));
    lost.map(|b| Keymap::label(b, platform)).collect()
}

#[test]
fn what_the_system_keeps_for_itself_is_no_key_of_ours() {
    // Programs, Spotlight, the Dock, pictures of the screen, Mission Control, the keyboard layouts, and the
    // keyboard in the menu bar.
    let mac = "super+space super+tab super+` super+h super+m super+alt+h super+alt+m super+alt+space super+alt+d super+alt+escape super+shift+q \
        super+shift+3 super+shift+4 super+shift+5 ctrl+super+q ctrl+super+d ctrl+super+space ctrl+up ctrl+down ctrl+left ctrl+right \
        ctrl+shift+up ctrl+shift+down ctrl+shift+left ctrl+shift+right f11 shift+f11 \
        ctrl+space ctrl+f1 ctrl+f2 ctrl+f3 ctrl+f4 ctrl+f5 ctrl+f6 ctrl+f7 ctrl+f8 ctrl+shift+f6";
    // Windows, and input methods for Chinese.
    let windows = "alt+tab alt+shift+tab alt+escape alt+space alt+f4 ctrl+escape ctrl+shift+escape ctrl+alt+tab ctrl+alt+delete ctrl+space";
    // GNOME: windows and workspaces. KDE: desktops and windows. IBus and Fcitx: the input method, and a
    // character by its number.
    let linux = "alt+tab alt+shift+tab alt+` alt+escape alt+space alt+f1 alt+f2 alt+f4 alt+f5 alt+f6 alt+shift+f6 alt+f7 alt+f8 alt+f10 \
        ctrl+alt+up ctrl+alt+down ctrl+alt+left ctrl+alt+right ctrl+alt+tab ctrl+alt+escape ctrl+alt+delete ctrl+alt+t ctrl+alt+l \
        ctrl+alt+shift+up ctrl+alt+shift+down ctrl+alt+shift+left ctrl+alt+shift+right \
        alt+f3 ctrl+f1 ctrl+f2 ctrl+f3 ctrl+f4 ctrl+f7 ctrl+f9 ctrl+f10 ctrl+space ctrl+shift+u";
    for (scheme, platform, all) in every_scheme() {
        // Those who choose the keys of another editor look for them there. docs/keys.md names these.
        let known: &[&str] = match (scheme, platform) {
            (KeyScheme::VsCode, LINUX) => &["Ctrl+Alt+Shift+Down", "Alt+F5"],
            (KeyScheme::Sublime, MAC) => &["⌃⇧↑", "⌃⇧↓"],
            (KeyScheme::Sublime, WINDOWS) => &["Ctrl+Space"],
            (KeyScheme::Sublime, LINUX) => &["Alt+F3", "Ctrl+F2"],
            _ => &[],
        };
        let kept = if platform == MAC {
            mac
        } else if platform == WINDOWS {
            windows
        } else {
            linux
        };
        assert_eq!(lost(kept, platform, all), known, "{scheme:?} {platform:?}");
    }
}

#[test]
fn every_default_binding_can_be_reached() {
    for (scheme, platform, all) in every_scheme() {
        let mut map = Keymap::new(vec![all.to_vec()]);
        assert_eq!(map.in_force().count(), all.len());
        for (i, binding) in all.iter().enumerate() {
            // A caret where exactly this binding's conditions hold.
            let query = |c: &Condition| binding.when.contains(c);
            let mut last = Pressed::Nothing { pending: vec![] };
            for step in &binding.keys {
                last = map.press(*step, &query);
            }
            let Pressed::Run(ran) = last else { panic!("{scheme:?} {platform:?}: {binding:?} led to {last:?}") };
            assert!(ran == i || (all[ran].command == binding.command && all[ran].args == binding.args), "{binding:?} ran {:?}", all[ran]);
        }
    }
}

// ---------------------------------------------------------------- pressing keys

#[test]
fn the_last_binding_whose_conditions_hold_runs() {
    let mut m = map(&[r#"[
        {"keys": "tab", "run": "indent"},
        {"keys": "tab", "run": "field", "when": [{"ask": "snippet_has_next", "is": true}]},
        {"keys": "tab", "run": "accept", "when": [{"ask": "suggestions_open", "is": true}, {"ask": "setting.tab_expands_snippets", "is": true}]}
    ]"#]);
    assert_eq!(press(&mut m, "tab", NO), "indent");
    assert_eq!(press(&mut m, "tab", &|c| c.ask == "snippet_has_next"), "field");
    assert_eq!(press(&mut m, "tab", &|c| c.ask == "suggestions_open"), "indent", "every condition has to hold");
    assert_eq!(press(&mut m, "tab", YES), "accept");
}

#[test]
fn a_chain_waits_for_its_steps() {
    let mut m = map(&[r#"[
        {"keys": "super+k", "run": "short"},
        {"keys": "super+k super+b", "run": "side bar"},
        {"keys": "super+k super+b c", "run": "three"},
        {"keys": "super+j x", "run": "only there", "when": [{"ask": "read_only", "is": true}]}
    ]"#]);
    assert_eq!(press(&mut m, "super+k", YES), "waiting after super+k");
    assert_eq!(m.pending(), [chord("super+k")]);
    assert_eq!(press(&mut m, "super+b", YES), "waiting after super+k super+b");
    assert_eq!(press(&mut m, "c", YES), "three");
    assert!(m.pending().is_empty());
    assert_eq!(press(&mut m, "super+j", NO), "nothing, gave up 0", "its condition does not hold");
    assert_eq!(press(&mut m, "super+j x", YES), "only there");
}

#[test]
fn a_step_that_fits_nothing_gives_up_the_chain_and_escape_too() {
    let mut m = map(&[r#"[
        {"keys": "super+k super+b", "run": "side bar"},
        {"keys": "super+x", "run": "cut"},
        {"keys": "escape", "run": "one caret"}
    ]"#]);
    assert_eq!(press(&mut m, "super+k super+x", YES), "nothing, gave up 1", "cut does not run in the middle of a chain");
    assert!(m.pending().is_empty());
    assert_eq!(press(&mut m, "super+x", YES), "cut");
    assert_eq!(press(&mut m, "super+k escape", YES), "nothing, gave up 1");
    assert_eq!(press(&mut m, "escape", YES), "one caret");
    m.press(chord("super+k"), YES);
    m.cancel();
    assert_eq!(press(&mut m, "super+b", YES), "nothing, gave up 0");
}

#[test]
fn conditions_are_asked_again_at_every_step() {
    let mut m = map(&[r#"[{"keys": "super+k x", "run": "x", "when": [{"ask": "read_only", "is": true}]}]"#]);
    assert_eq!(press(&mut m, "super+k", YES), "waiting after super+k");
    assert_eq!(press(&mut m, "x", NO), "nothing, gave up 1");
}

#[test]
fn the_users_file_wins_over_the_defaults() {
    let defaults = r#"[
        {"keys": "super+d", "run": "add next", "when": [{"ask": "panel_open", "is": true}]},
        {"keys": "super+k super+b", "run": "side bar"},
        {"keys": "super+j", "run": "join"}
    ]"#;
    let mut m = map(&[
        defaults,
        r#"[{"keys": "super+d", "run": "duplicate"}, {"keys": "super+j super+j", "run": "jump"}, {"keys": "super+k", "run": "kill"}]"#,
    ]);
    assert_eq!(press(&mut m, "super+d", YES), "duplicate");
    assert_eq!(press(&mut m, "super+j super+j", YES), "jump");
    assert_eq!(press(&mut m, "super+k", YES), "kill", "a key the user bound does not wait for a default chain");
    assert_eq!(m.shortcut("side bar", &Value::Null), None);
    assert_eq!(m.shortcut("join", &Value::Null), None);
    assert_eq!(m.shortcut("add next", &Value::Null), None);
}

#[test]
fn a_key_can_be_asked_for_before_it_is_pressed() {
    let defaults = r#"[{"keys": "enter", "run": "open", "when": [{"ask": "read_only", "is": true}]}, {"keys": "super+j", "run": "join"}]"#;
    let own = r#"[{"keys": "space w", "run": "save"}, {"keys": "x", "run": ""}]"#;
    let m = map(&[defaults, own]);
    let any: fn(&Binding, bool) -> bool = |_, _| true;
    for (key, query, wanted, leads) in [
        ("space", YES, (|_, own| own) as fn(&Binding, bool) -> bool, true),
        ("w", YES, any, false),
        ("x", YES, any, false),
        ("super+j", YES, |_, own| own, false),
        ("super+j", YES, any, true),
        ("enter", YES, |b, _| b.command == "open", true),
        ("enter", NO, any, false),
    ] {
        assert_eq!(m.leads(chord(key), query, &wanted), leads, "{key}");
    }
}

#[test]
fn a_longer_binding_waits_unless_a_shorter_one_comes_from_a_later_layer() {
    let long = r#"{"keys": "super+k super+b", "run": "long", "when": [{"ask": "panel_open", "is": true}]}"#;
    let short = r#"{"keys": "super+k", "run": "short", "when": [{"ask": "carets", "is": 1}]}"#;
    let both = format!("[{long}, {short}]");
    assert_eq!(press(&mut map(&[&both]), "super+k", YES), "waiting after super+k");
    assert_eq!(press(&mut map(&[&both]), "super+k super+b", YES), "long");
    let (long, short) = (format!("[{long}]"), format!("[{short}]"));
    assert_eq!(press(&mut map(&[&short, &long]), "super+k", YES), "waiting after super+k");
    let mut m = map(&[&long, &short]);
    assert_eq!(press(&mut m, "super+k", YES), "short");
    assert_eq!(press(&mut m, "super+k", &|c| c.ask == "panel_open"), "waiting after super+k", "only the long one fits");
}

#[test]
fn an_empty_command_takes_a_key_away() {
    let defaults = r#"[
        {"keys": "super+q", "run": "quit"}, {"keys": "super+k a", "run": "a"}, {"keys": "super+k b", "run": "b"}
    ]"#;
    let mut m = map(&[defaults, r#"[{"keys": "super+q", "run": ""}, {"keys": "super+k a", "run": ""}]"#]);
    assert_eq!(press(&mut m, "super+q", YES), "nothing, gave up 0");
    assert_eq!(press(&mut m, "super+k a", YES), "nothing, gave up 1");
    assert_eq!(press(&mut m, "super+k b", YES), "b");
    assert_eq!(m.shortcut("quit", &Value::Null), None);
    assert_eq!(m.shortcut("", &Value::Null), None);
    assert_eq!(m.in_force().map(|b| b.command.as_str()).collect::<Vec<_>>(), ["b"]);
    let mut all = map(&[defaults, r#"[{"keys": "super+k a", "run": ""}, {"keys": "super+k b", "run": ""}]"#]);
    assert_eq!(press(&mut all, "super+k", YES), "nothing, gave up 0", "nothing is left to wait for");
}

#[test]
fn a_press_fits_whichever_way_its_key_is_written() {
    let mut m = map(&[r#"[{"keys": "super++", "run": "larger"}, {"keys": "super+shift+[", "run": "left"}, {"keys": "(", "run": "pair"}]"#]);
    for (step, command) in [
        ("super++", "larger"),
        ("super+shift++", "larger"),
        ("super+shift+=", "larger"),
        ("super+{", "left"),
        ("super+shift+{", "left"),
        ("(", "pair"),
    ] {
        assert_eq!(press(&mut m, step, YES), command, "{step}");
    }
    assert_eq!(press(&mut m, "super+=", YES), "nothing, gave up 0");
}

#[test]
fn menus_show_a_key_that_always_works() {
    let m = map(&[
        r#"[
        {"keys": "f1", "run": "a", "when": [{"ask": "read_only", "is": true}]}, {"keys": "f2", "run": "a"}, {"keys": "f3", "run": "a"},
        {"keys": "f4", "run": "b", "when": [{"ask": "read_only", "is": true}]}, {"keys": "f5", "run": "c", "with": {"by": 1, "to": 2}},
        {"keys": "f6", "run": "c", "with": {}}, {"keys": "f7", "run": "d"}, {"keys": "f8", "run": "d"}
    ]"#,
        r#"[{"keys": "f9", "run": "b"}, {"keys": "f7", "run": "e"}]"#,
    ]);
    let shown = |command: &str, args: Value| m.shortcut(command, &args).map(|b| b.keys[0].to_string());
    assert_eq!(shown("a", Value::Null).as_deref(), Some("f2"));
    assert_eq!(shown("b", Value::Null).as_deref(), Some("f9"));
    assert_eq!(shown("c", json!({"to": 2, "by": 1})).as_deref(), Some("f5"));
    assert_eq!(shown("c", Value::Null).as_deref(), Some("f6"));
    assert_eq!(shown("c", json!({})).as_deref(), Some("f6"));
    assert_eq!(shown("c", json!({"by": 1})), None);
    assert_eq!(shown("d", Value::Null).as_deref(), Some("f8"), "f7 was given away");
    let in_force: Vec<&str> = m.in_force().map(|b| b.command.as_str()).collect();
    assert_eq!(in_force, ["a", "a", "a", "b", "c", "c", "d", "b", "e"]);
}

#[test]
fn a_keymap_of_odd_bindings_stays_calm() {
    let nothing = Binding { keys: vec![], command: "x".into(), args: Value::Null, when: vec![] };
    let mut m = Keymap::new(vec![vec![], vec![nothing.clone()], vec![nothing]]);
    assert_eq!(press(&mut m, "a", YES), "nothing, gave up 0");
    assert_eq!(m.shortcut("x", &Value::Null), None);
    assert_eq!(press(&mut Keymap::default(), "a", YES), "nothing, gave up 0");
    let chain = |n: usize| format!("[{{\"keys\": \"{}\", \"run\": \"x\"}}]", vec!["a"; n].join(" "));
    assert_eq!(press(&mut map(&[&chain(8)]), &"a ".repeat(8), YES), "x");
    assert_eq!(keys::parse(&chain(9), MAC), (vec![], vec!["line 1: \"keys\" has 9 steps; a binding can have 8".to_owned()]));
}

// ---------------------------------------------------------------- conditions

fn condition(text: &str) -> Condition {
    let (mut bindings, problems) = keys::parse(&format!("[{{\"keys\": \"a\", \"run\": \"x\", \"when\": [{text}]}}]"), MAC);
    assert!(problems.is_empty(), "{problems:?}");
    bindings.remove(0).when.remove(0)
}

#[test]
fn conditions_compare_the_way_their_test_says() {
    for (text, answer, holds) in [
        (r#"{"ask": "nothing_selected", "is": true}"#, json!(true), true),
        (r#"{"ask": "nothing_selected", "is": false}"#, json!(true), false),
        (r#"{"ask": "carets", "is": 1}"#, json!(1.0), true),
        (r#"{"ask": "carets", "is_not": 1}"#, json!(3), true),
        (r#"{"ask": "language", "is": "rust"}"#, json!("rust"), true),
        (r#"{"ask": "scope", "is": "string"}"#, json!("string.escape"), true),
        (r#"{"ask": "scope", "is": "string"}"#, json!("stringy"), false),
        (r#"{"ask": "scope", "is": "comment, string"}"#, json!("string"), true),
        (r#"{"ask": "scope", "is_not": "comment, string"}"#, json!("string"), false),
        (r#"{"ask": "scope", "is": ""}"#, json!("string"), false),
        (r#"{"ask": "selected_text", "matches": "a|bc"}"#, json!("bc"), true),
        (r#"{"ask": "selected_text", "matches": "a|bc"}"#, json!("abc"), false),
        (r#"{"ask": "selected_text", "does_not_match": "a|bc"}"#, json!("abc"), true),
        (r#"{"ask": "selected_text", "contains": "b$"}"#, json!("ab"), true),
        (r#"{"ask": "selected_text", "lacks": "b$"}"#, json!("ab"), false),
        (r#"{"ask": "selected_text", "contains": "1"}"#, json!(1), false),
    ] {
        assert_eq!(condition(text).holds(std::slice::from_ref(&answer)), holds, "{text} with {answer}");
    }
}

#[test]
fn a_condition_can_ask_every_caret() {
    let any = condition(r#"{"ask": "nothing_selected", "is": true}"#);
    let all = Condition { every_caret: true, ..any.clone() };
    let mixed = [json!(true), json!(false)];
    assert!(any.holds(&mixed) && !all.holds(&mixed));
    assert!(all.holds(&[json!(true), json!(true)]));
    assert!(!any.holds(&[]) && !all.holds(&[]), "no answer never holds");
    let none = Condition { test: Test::IsNot, ..all };
    assert!(!none.holds(&[]));
}

#[test]
fn a_condition_made_by_hand_with_a_bad_pattern_never_holds() {
    for (test, value) in [(Test::Matches, json!("(")), (Test::Lacks, json!("(")), (Test::DoesNotMatch, json!(3))] {
        let c = Condition { ask: "selected_text".into(), test, value, every_caret: false };
        assert!(!c.holds(&[json!("a")]), "{c:?}");
    }
}

#[test]
fn conditions_stay_right_however_many_patterns_there_are() {
    let word = |i: usize| Condition { ask: "selected_text".into(), test: Test::Matches, value: json!(format!("w{i}")), every_caret: false };
    for _ in 0..2 {
        assert!((0..600).all(|i| word(i).holds(&[json!(format!("w{i}"))]) && !word(i).holds(&[json!("other")])));
    }
}

// ---------------------------------------------------------------- what the defaults do

/// An editor in miniature: text with carets, answering the questions.
struct Scene<'a> {
    before: &'a str,
    selected: &'a str,
    after: &'a str,
    /// Answers that differ from "nothing is open and every setting has its default".
    with: &'a [(&'a str, Value)],
}

impl Scene<'_> {
    fn press(&self, scheme: KeyScheme, platform: Platform, key: Chord) -> String {
        let settings = notebrace_config::Settings::default();
        let with: HashMap<&str, &Value> = self.with.iter().map(|(k, v)| (*k, v)).collect();
        let query = |c: &Condition| {
            let answer = match (with.get(c.ask.as_str()), c.setting()) {
                (Some(value), _) => (*value).clone(),
                (None, Some(name)) => settings.get(name).unwrap(),
                _ => match c.ask.as_str() {
                    "nothing_selected" => json!(self.selected.is_empty()),
                    "before_caret" => json!(self.before),
                    "after_caret" => json!(self.after),
                    "selected_text" => json!(self.selected),
                    "scope" => json!("text"),
                    "language" => json!("plain"),
                    "carets" => json!(1),
                    "panel" => return false,
                    _ => json!(false),
                },
            };
            c.holds(&[answer])
        };
        let mut map = Keymap::new(vec![keys::defaults(scheme, platform).to_vec()]);
        match map.press(key, &query) {
            Pressed::Run(i) => {
                let b = &map.bindings()[i];
                let args = b
                    .args
                    .as_object()
                    .map(|a| a.values().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect::<Vec<_>>().join(""));
                format!("{} {}", b.command, args.unwrap_or_default()).trim_end().to_owned()
            }
            other => format!("{other:?}"),
        }
    }
}

const TYPED: &str = "Nothing { pending: [] }";

fn typing(before: &str, selected: &str, after: &str, c: char, with: &[(&str, Value)]) -> String {
    let scene = Scene { before, selected, after, with };
    let mut led_to: Vec<String> = every_scheme().map(|(scheme, platform, _)| scene.press(scheme, platform, Chord::character(c))).collect();
    led_to.dedup();
    assert_eq!(led_to.len(), 1, "every scheme does the same: {led_to:?}");
    led_to.remove(0)
}

#[test]
fn an_opening_character_brings_its_partner() {
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')] {
        let pair = format!("text.insertPair {open}{close}");
        for after in ["", " x", "\tx", ")", "]", "}"] {
            assert_eq!(typing("x = ", "", after, open, &[]), pair, "{open} before {after:?}");
        }
        for after in ["x", "_", "1", ".", "<"] {
            assert_eq!(typing("x = ", "", after, open, &[]), TYPED, "{open} before {after:?}");
        }
        for after in ["", "x"] {
            assert_eq!(typing("x = ", "word", after, open, &[]), pair, "around a selection");
        }
        let off = [("setting.close_brackets", json!(false))];
        assert_eq!(typing("", "", "", open, &off), TYPED);
        assert_eq!(typing("", "word", "", open, &off), TYPED);
    }
}

#[test]
fn quotes_stay_single_where_a_pair_would_be_in_the_way() {
    for quote in ['"', '\'', '`'] {
        assert_eq!(typing("it", "", "", quote, &[]), TYPED, "after a letter");
        assert_eq!(typing("7", "", "", quote, &[]), TYPED);
        assert_eq!(typing("é", "", "", quote, &[]), TYPED);
        assert_eq!(typing(&format!("{quote}{quote}"), "", "", quote, &[]), TYPED, "the third of three quotes");
        assert_eq!(typing("a ", "", "", quote, &[("scope", json!("string.quoted"))]), TYPED, "inside a string");
        assert_eq!(typing("a ", "", "", quote, &[("scope", json!("comment"))]), format!("text.insertPair {quote}{quote}"));
    }
    let rust = [("language", json!("rust"))];
    for before in ["&", "<", "Box<dyn Any + "] {
        assert_eq!(typing(before, "", "", '\'', &rust), TYPED, "a lifetime after {before}");
        assert_eq!(typing(before, "", "", '\'', &[]), "text.insertPair ''");
    }
    assert_eq!(typing("let c = ", "", "", '\'', &rust), "text.insertPair ''");
}

#[test]
fn a_closing_character_that_is_there_is_stepped_over() {
    for close in [')', ']', '}', '"', '\'', '`'] {
        assert_eq!(typing("a", "", &format!("{close} b"), close, &[]), format!("text.stepOver {close}"));
        assert!(!typing("a", "x", &format!("{close} b"), close, &[]).starts_with("text.stepOver"), "not with a selection");
    }
    assert_eq!(typing("a", "", " )", ')', &[]), TYPED);
    for quote in ['"', '\'', '`'] {
        let next = quote.to_string();
        assert_eq!(typing("say \\", "", &next, quote, &[]), TYPED, "an escaped quote is part of the string");
        assert_eq!(typing("say \\\\", "", &next, quote, &[]), format!("text.stepOver {quote}"), "after an escaped backslash it is not");
    }
}

#[test]
fn backspace_and_enter_know_pairs() {
    for (scheme, platform, _) in every_scheme() {
        let go = |before, after, key: &str| Scene { before, selected: "", after, with: &[] }.press(scheme, platform, chord(key));
        for (before, after) in [("f(", ")"), ("[", "] x"), ("{", "}"), ("\"", "\""), ("'", "'"), ("`", "`")] {
            assert_eq!(go(before, after, "backspace"), "text.deletePair", "{before}{after}");
        }
        for (before, after) in [("f(", "]"), ("f(x", ")"), ("f(", " )"), ("", "")] {
            assert_eq!(go(before, after, "backspace"), "edit.delete charactersfalse", "{before}{after}");
        }
        for (before, after, command) in [
            ("if x {", "}", "text.openBraces"),
            ("f(", ")", "text.openBraces"),
            ("[", "]", "text.openBraces"),
            ("{", "", "edit.newline"),
            ("\"", "\"", "edit.newline"),
        ] {
            assert_eq!(go(before, after, "enter"), command, "{before}{after}");
        }
        assert_eq!(go("{", "}", "shift+enter"), "edit.newline");
    }
}

#[test]
fn tab_enter_and_escape_go_through_their_chains() {
    let on = |name| (name, json!(true));
    let (list, next, prev, snippet, panel) =
        (on("suggestions_open"), on("snippet_has_next"), on("snippet_has_previous"), on("snippet_before_caret"), on("panel_open"));
    for (scheme, platform, _) in every_scheme() {
        let go = |key: &str, with: &[(&str, Value)]| Scene { before: "fo", selected: "", after: "", with }.press(scheme, platform, chord(key));
        let meant = on("suggestion_is_meant");
        assert_eq!(go("tab", &[list.clone(), next.clone(), snippet.clone()]), "snippet.nextField", "nobody asked for a suggestion");
        assert_eq!(go("tab", &[list.clone(), next.clone(), meant.clone()]), "suggestion.accept");
        assert_eq!(go("tab", std::slice::from_ref(&list)), "suggestion.accept");
        assert_eq!(go("tab", &[next.clone(), snippet.clone()]), "snippet.nextField");
        assert_eq!(go("tab", std::slice::from_ref(&snippet)), "snippet.expand");
        assert_eq!(go("tab", &[]), "edit.tab");
        assert_eq!(go("tab", &[list.clone(), ("setting.tab_takes_suggestion", json!(false))]), "edit.tab");
        assert_eq!(go("tab", &[snippet.clone(), ("setting.tab_expands_snippets", json!(false))]), "edit.tab");
        assert_eq!(go("shift+tab", std::slice::from_ref(&prev)), "snippet.previousField");
        assert_eq!(go("shift+tab", &[]), "edit.untab");
        assert_eq!(go("enter", std::slice::from_ref(&list)), "edit.newline");
        assert_eq!(go("enter", &[list.clone(), meant.clone()]), "suggestion.accept");
        assert_eq!(go("enter", &[list.clone(), meant.clone(), ("setting.enter_takes_suggestion", json!(false))]), "edit.newline");
        assert_eq!(go("escape", &[list.clone(), next.clone(), panel.clone()]), "suggestion.cancel");
        assert_eq!(go("escape", &[next.clone(), panel.clone()]), "snippet.leave");
        let several = ("carets", json!(3));
        assert_eq!(go("escape", &[several.clone(), next.clone()]), "snippet.leave");
        assert_eq!(go("escape", &[several.clone(), panel.clone()]), "select.single", "one caret again before the panel closes");
        assert_eq!(go("escape", std::slice::from_ref(&panel)), "view.closePanel");
        assert_eq!(go("escape", &[several, panel.clone(), next.clone(), on("panel_focused")]), "view.closePanel", "from the panel");
        assert_eq!(go("escape", &[]), "select.single");
        let results = ("language", json!("found-in-files"));
        assert_eq!(go("enter", std::slice::from_ref(&results)), "find.openResult");
        assert_eq!(go("enter", &[results, list.clone(), meant]), "suggestion.accept");
        assert_eq!(
            (go("down", std::slice::from_ref(&list)), go("up", std::slice::from_ref(&list))),
            ("suggestion.next".into(), "suggestion.previous".into())
        );
        assert_eq!(go("down", &[]), "caret.move linestrue");
    }
}

#[test]
fn panel_keys_rest_while_the_panel_is_closed() {
    for (scheme, platform, _) in every_scheme().filter(|(scheme, ..)| *scheme != KeyScheme::Vim) {
        let alt = |key: &str| format!("{}alt+{key}", if platform == MAC { "super+" } else { "" });
        let everything = if platform == MAC && scheme != KeyScheme::Sublime { "super+alt+enter" } else { "ctrl+alt+enter" };
        let go = |key: &str, panel: Option<&str>, focused: bool| {
            let mut with: Vec<(&str, Value)> = panel.map(|p| ("panel", json!(p))).into_iter().collect();
            with.push(("panel_focused", json!(focused)));
            Scene { before: "", selected: "", after: "", with: &with }.press(scheme, platform, chord(key))
        };
        for (panel, key, command) in [
            (Some("find"), alt("r"), "find.toggle regex"),
            (Some("live"), alt("c"), "find.toggle case"),
            (Some("files"), alt("w"), "find.toggle word"),
            (Some("output"), alt("r"), TYPED),
            (None, alt("r"), TYPED),
            (Some("replace"), everything.into(), "find.replaceAll"),
            (Some("files"), everything.into(), "find.replaceInFiles"),
            (Some("find"), everything.into(), TYPED),
            (None, everything.into(), TYPED),
        ] {
            assert_eq!(go(&key, panel, false), command, "{scheme:?} {platform:?}: {key} with {panel:?}");
        }
        // In that editor it is enough that the panel is open.
        let from_the_text = if scheme == KeyScheme::VsCode { "find.selectAll" } else { TYPED };
        assert_eq!(go("alt+enter", Some("find"), false), from_the_text, "{scheme:?}");
        assert_eq!(go("alt+enter", Some("find"), true), "find.selectAll");
        assert_eq!(go("alt+enter", Some("files"), true), TYPED);
    }
}

#[test]
fn growing_the_selection_goes_by_elements_where_there_are_some() {
    for (scheme, mac, other) in [
        (KeyScheme::NoteBrace, "super+shift+e", "ctrl+shift+e"),
        (KeyScheme::VsCode, "ctrl+super+shift+right", "alt+shift+right"),
        (KeyScheme::Sublime, "super+shift+a", "ctrl+shift+a"),
    ] {
        for platform in ALL {
            let key = chord(if platform == MAC { mac } else { other });
            let go =
                |language: &str| Scene { before: "", selected: "", after: "", with: &[("language", json!(language))] }.press(scheme, platform, key);
            for language in ["html", "xml", "vue", "svelte"] {
                assert_eq!(go(language), "select.tag");
            }
            for language in ["rust", "javascript", "css", "plain"] {
                assert_eq!(go(language), "select.expand");
            }
        }
    }
}

/// What a key or several lead to where nothing is open and nothing is selected.
fn leads_to(scheme: KeyScheme, platform: Platform, steps: &str) -> String {
    let mut map = Keymap::new(vec![keys::defaults(scheme, platform).to_vec()]);
    let steps: Vec<_> = steps.split_whitespace().map(|step| map.press(chord(step), NO)).collect();
    match steps.last() {
        Some(Pressed::Run(i)) => map.bindings()[*i].command.clone(),
        _ => "nothing".into(),
    }
}

#[test]
fn the_keys_people_know_do_what_they_expect() {
    use KeyScheme::{NoteBrace, Sublime, Vim, VsCode};
    for (scheme, mac, other, command) in [
        (NoteBrace, "super+alt+u", "alt+u", "text.lower"),
        (NoteBrace, "super+k", "ctrl+k", "select.skipNext"),
        (NoteBrace, "alt+up", "alt+up", "lines.moveUp"),
        (NoteBrace, "super+b", "ctrl+b", "view.sideBar"),
        (NoteBrace, "super+shift+m", "ctrl+shift+m", "bookmark.toggle"),
        (NoteBrace, "f12", "f12", "go.definition"),
        (VsCode, "super+b", "ctrl+b", "view.sideBar"),
        (VsCode, "super+shift+k", "ctrl+shift+k", "lines.delete"),
        (VsCode, "super+k super+0", "ctrl+k ctrl+0", "fold.all"),
        (VsCode, "super+t", "ctrl+t", "go.symbolInProject"),
        (VsCode, "f1", "f1", "tools.commands"),
        (VsCode, "super+shift+e", "ctrl+shift+e", "view.focusSideBar"),
        (VsCode, "super+2", "ctrl+2", "pane.focus"),
        (VsCode, "f8", "f8", "go.nextFound"),
        (VsCode, "ctrl+super+shift+left", "alt+shift+left", "select.earlier"),
        (Sublime, "super+b", "ctrl+b", "tools.build"),
        (Sublime, "super+k super+b", "ctrl+k ctrl+b", "view.sideBar"),
        (Sublime, "super+k super+u", "ctrl+k ctrl+u", "text.upper"),
        (Sublime, "super+k super+0", "ctrl+k ctrl+0", "fold.unfoldAll"),
        (Sublime, "super+r", "ctrl+r", "go.symbol"),
        (Sublime, "ctrl+2", "ctrl+2", "pane.focus"),
        (Vim, "super+p", "ctrl+shift+e", "go.byName"),
        (Vim, "super+c", "ctrl+shift+c", "edit.copy"),
        (Vim, "super+shift+p", "ctrl+shift+p", "tools.commands"),
        (Vim, "super+d", "ctrl+d", "nothing"),
    ] {
        assert_eq!(leads_to(scheme, MAC, mac), command, "{scheme:?} on a Mac: {mac}");
        assert_eq!(leads_to(scheme, LINUX, other), command, "{scheme:?} on Linux: {other}");
    }
}

#[test]
fn some_keys_differ_between_windows_and_linux() {
    use KeyScheme::{NoteBrace, Sublime, VsCode};
    for (scheme, key, windows, linux) in [
        (NoteBrace, "ctrl+y", "edit.redo", "nothing"),
        (NoteBrace, "ctrl+q", "nothing", "app.quit"),
        (VsCode, "alt+shift+a", "lines.blockComment", "nothing"),
        (VsCode, "ctrl+shift+a", "nothing", "lines.blockComment"),
        (VsCode, "alt+left", "go.back", "nothing"),
        (Sublime, "ctrl+q", "tools.recordMacro", "app.quit"),
        (Sublime, "ctrl+alt+up", "select.addLine", "nothing"),
        (Sublime, "alt+shift+up", "nothing", "select.addLine"),
        (Sublime, "ctrl+s", "file.save", "file.save"),
    ] {
        assert_eq!((leads_to(scheme, WINDOWS, key).as_str(), leads_to(scheme, LINUX, key).as_str()), (windows, linux), "{scheme:?}: {key}");
    }
    // Windows closes the window with Alt+F4 itself. A binding would close the next one as well.
    assert!(every_scheme().all(|(scheme, platform, _)| leads_to(scheme, platform, "alt+f4") == "nothing"));
}
