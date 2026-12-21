//! Files made to cause trouble: nothing panics, nothing takes long, the good parts still count.

use notebrace_config::keys::{self, Chord, Condition, KeyScheme, Keymap, Test};
use notebrace_config::{Platform, Settings, scheme, settings};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Runs every reader over a text and returns how long that took.
fn read_everything(text: &str) -> Duration {
    let start = Instant::now();
    if let Ok(value) = settings::parse(text) {
        assert!(value.is_object());
        let (read, _) = Settings::from_layers(&[&value]);
        assert_eq!(Settings::from_layers(&[&read.to_value()]), (read, vec![]), "what was read can be read again");
        let set = settings::set(text, "indent_width", &json!(3)).unwrap();
        let changed = settings::parse(&set).unwrap_or_else(|e| panic!("{e} in {set:?}, made from {text:?}"));
        assert_eq!(changed["indent_width"], json!(3));
        let others =
            |v: &Value| v.as_object().unwrap().iter().filter(|(k, _)| *k != "indent_width").map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
        assert_eq!(others(&changed), others(&value), "nothing else changed");
        let without = settings::remove(&set, "indent_width").unwrap();
        assert_eq!(others(&settings::parse(&without).unwrap()), others(&value));
        assert!(settings::parse(&without).unwrap().get("indent_width").is_none());
    }
    for platform in [Platform::Mac, Platform::Windows] {
        let (bindings, problems) = keys::parse(text, platform);
        assert!(problems.len() <= 51);
        assert!(bindings.iter().all(|b| !b.keys.is_empty() && b.keys.len() <= 8));
        let mut map = Keymap::new(vec![keys::defaults(KeyScheme::Sublime, platform).to_vec(), bindings]);
        for step in ["super+k", "super+b", "tab", "("] {
            let _ = map.press(Chord::parse(step).unwrap(), &|c| c.holds(&[json!("text"), json!(true)]));
        }
        assert!(map.shortcut("file.save", &Value::Null).is_some() || text.contains("+s"));
    }
    if let Ok(scheme) = scheme::parse(text) {
        let _ = (scheme.style("string.escape"), scheme.chrome());
    }
    start.elapsed()
}

#[test]
fn malformed_files_are_refused_calmly() {
    for text in [
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"",
        "\"\\",
        "\"\\u12",
        "\"\\ud800\"",
        "/",
        "/*",
        "/**",
        "//",
        "{\"a\"",
        "{\"a\":",
        "{\"a\":1,,}",
        "[,]",
        "{,}",
        "{\"a\":1 2}",
        "[1 2]",
        "{'a': 1}",
        "{a: 1}",
        "\0",
        "\u{feff}\u{feff}{}",
        "nul",
        "truefalse",
        "+1",
        "01",
        "1e999",
        "-",
        "0x10",
        "{\"a\":\u{2028}1}",
        "{\"a\": \"\t\"}",
        "{}{}",
        "[]\n[]",
        "{\"\": {\"\": []}}",
        "{\"a\":1}//",
        "{\"a\":1}/*",
        "é",
        "\u{1f34b}",
        "[\"\u{1f34b}\", ]",
        "{\"\\u0000\": \"\\u0000\"}",
    ] {
        read_everything(text);
        read_everything(&format!("[{{\"keys\": {text}, \"run\": {text}, \"with\": {text}, \"when\": {text}}}]"));
        read_everything(&format!(
            "[{{\"keys\": \"a\", \"run\": \"x\", \"when\": [{{\"ask\": {text}, \"matches\": {text}, \"every_caret\": {text}}}]}}]"
        ));
        read_everything(&format!("{{\"indent_width\": {text}, \"column_guides\": [{text}], \"text_font\": {text}}}"));
        read_everything(&format!("{{\"name\": \"x\", \"colors\": {{\"bg\": {text}, \"fg\": \"#fff\"}}, \"rules\": [{text}]}}"));
    }
}

/// A small generator with a fixed start, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

#[test]
fn damaged_copies_of_our_own_files_never_panic() {
    let mini_keys = r#"[ // keys
  {"keys": "super+k super+d", "run": "a", "with": {"n": [1, 2]}, "when": [{"ask": "selected_text", "contains": "^(a|b)+$", "every_caret": true}]},
  {"keys": "(", "run": ""},
]"#;
    let mini_settings = "{\n  // size\n  \"indent_width\": 2, /* a */ \"column_guides\": [80, 1.5],\r\n  \"indent_width\": 4,\n  \"text_font\": \"a\\\"b\" // end\n}\n";
    let mini_scheme = r##"{"name": "x", "colors": {"bg": "#101010", "fg": "#eeeeee99", "caret": "#123"}, "rules": [{"scope": "a, b.c", "color": "#abc", "bold": true}]}"##;
    let pieces = [
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"",
        "\\",
        "/",
        "*",
        "//",
        "/*",
        "*/",
        "\n",
        "\r",
        "0",
        "-",
        "e",
        "é",
        "\u{1f34b}",
        "null",
        "true",
        "\"indent_width\"",
        " ",
    ];
    let mut dice = Dice(0x00C1_EA11_11E5);
    for file in [mini_keys, mini_settings, mini_scheme] {
        let mut readable = 0;
        for _ in 0..4000 {
            let mut text = file.to_owned();
            for _ in 0..=dice.roll(4) {
                let mut at = dice.roll(text.len() + 1);
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                match dice.roll(3) {
                    0 => text.insert_str(at, pieces[dice.roll(pieces.len())]),
                    1 if at < text.len() => drop(text.remove(at)),
                    _ => text.truncate(if dice.roll(8) == 0 { at } else { text.len() }),
                }
            }
            readable += usize::from(settings::parse(&text).is_ok() || keys::parse(&text, Platform::Mac).0.len() > 1);
            read_everything(&text);
        }
        assert!((300..3700).contains(&readable), "{readable} of the copies could still be read, which tests too little");
    }
}

#[test]
fn large_files_do_not_take_long() {
    let many = |one: &str, n: usize| vec![one; n].join(",\n");
    let binding = r#"{"keys": "super+k super+x", "run": "a", "when": [{"ask": "selected_text", "is": true}]}"#;
    let numbered: String = (0..60_000).map(|i| format!("\"unknown{i}\": {i},\n")).collect();
    for (what, text) in [
        ("good bindings", format!("[{}]", many(binding, 30_000))),
        ("bad bindings", format!("[{}]", many("{\"keys\": \"ctrl+\", \"run\": 1, \"x\": 2}", 60_000))),
        ("steps", format!("[{{\"run\": \"x\", \"keys\": \"{}\"}}]", "a ".repeat(500_000))),
        ("a long key", format!("[{{\"run\": \"x\", \"keys\": \"{}a\"}}]", "ctrl+".repeat(400_000))),
        ("unknown settings", format!("{{{numbered}}}")),
        ("one name many times", format!("{{{}}}", many("\"indent_width\": 2", 100_000))),
        ("a long list", format!("{{\"column_guides\": [{}]}}", many("80", 400_000))),
        (
            "rules",
            format!(
                r##"{{"name": "x", "colors": {{"bg": "#000", "fg": "#fff"}}, "rules": [{}]}}"##,
                many(r##"{"scope": "string", "color": "#123456"}"##, 60_000)
            ),
        ),
        ("brackets", "[".repeat(4_000_000)),
        ("groups", "{\"a\":".repeat(1_000_000)),
        ("open comment", format!("/*{}", "* ".repeat(2_000_000))),
        ("quotes", "\"".repeat(4_000_000)),
        ("lines", "\n".repeat(8_000_000)),
        ("too much", " ".repeat(50_000_000)),
    ] {
        let took = read_everything(&text);
        println!("{what}: {took:?}");
        assert!(took < Duration::from_secs(30), "{what} took {took:?}");
    }
}

#[test]
fn a_file_full_of_mistakes_gets_a_short_answer() {
    let (_, problems) = keys::parse(&format!("[{}]", vec!["1"; 500].join(",")), Platform::Mac);
    assert_eq!((problems.len(), problems.last().map(String::as_str)), (51, Some("and 450 more mistakes")));
    let long = format!("{{\"{}\": 1, \"text_font\": [\"{}\"]}}", "x".repeat(100_000), "y".repeat(100_000));
    let (_, problems) = Settings::from_layers(&[&settings::parse(&long).unwrap()]);
    assert!(problems.iter().all(|p| p.len() < 200 && !p.contains('\n')), "{problems:?}");
}

#[test]
fn patterns_that_would_eat_memory_or_time_are_harmless() {
    for pattern in ["(a{1000}){1000}", "((((((a*)*)*)*)*)*)*b", "(", "(?P<x>a)(?P<x>b)", "\\1", "(?=a)", "(?x) a # comment", "[[:alpha:]", ""] {
        let quoted = serde_json::to_string(pattern).unwrap();
        for test in Test::ALL.iter().filter(|test| test.takes_pattern()) {
            let text = format!("[{{\"keys\": \"a\", \"run\": \"x\", \"when\": [{{\"ask\": \"selected_text\", \"{}\": {quoted}}}]}}]", test.word());
            let (bindings, problems) = keys::parse(&text, Platform::Mac);
            assert_eq!(bindings.len() + problems.len(), 1, "{pattern}: {problems:?}");
            assert!(problems.iter().all(|p| !p.contains('\n')), "{problems:?}");
            let condition = Condition { ask: "selected_text".into(), test: *test, value: json!(pattern), every_caret: false };
            let start = Instant::now();
            let _ = condition.holds(&[json!("a".repeat(100_000))]);
            assert!(start.elapsed() < Duration::from_secs(30), "{pattern}");
        }
    }
}

#[test]
fn values_of_every_kind_in_every_place_are_survived() {
    let values = ["null", "true", "false", "0", "-1", "1.5", "1e30", "\"\"", "\"text\"", "[]", "[null]", "{}", "{\"a\": {}}"];
    for value in values {
        for name in Settings::NAMES {
            read_everything(&format!("{{\"{name}\": {value}}}"));
            read_everything(&format!("{{\"{name}\": [{value}, {value}]}}"));
        }
        for part in ["type", "id", "name", "about", "author", "kind", "contrast", "colors", "rules"] {
            read_everything(&format!(r##"{{"name": "x", "colors": {{"bg": "#000", "fg": "#fff"}}, "{part}": {value}}}"##));
        }
        for part in ["scope", "color", "background", "bold", "italic", "underline", "strike"] {
            read_everything(&format!(
                r##"{{"name": "x", "colors": {{"bg": "#000", "fg": "#fff"}}, "rules": [{{"scope": "a", "{part}": {value}}}]}}"##
            ));
        }
        for part in ["ask", "every_caret", "is", "matches", "lacks"] {
            read_everything(&format!("[{{\"keys\": \"a\", \"run\": \"x\", \"when\": [{{\"ask\": \"selected_text\", \"{part}\": {value}}}]}}]"));
        }
    }
}

#[test]
fn colours_at_the_edges_still_make_a_scheme() {
    for (bg, fg) in
        [("#000", "#000"), ("#fff", "#fff"), ("#808080", "#808080"), ("#00000000", "#ffffff00"), ("#ff0000", "#00ff00"), ("#777777", "#767676")]
    {
        for kind in ["dark", "light"] {
            for contrast in ["normal", "high"] {
                let s = scheme::parse(&format!(
                    r#"{{"name": "x", "kind": "{kind}", "contrast": "{contrast}", "colors": {{"bg": "{bg}", "fg": "{fg}"}}}}"#
                ))
                .unwrap();
                assert_eq!(s.background.3, 255);
                // Grey in the middle allows no more than about 5 to 1.
                assert!(s.style("keyword").color.contrast(s.background) > 4.0, "{bg} {fg} {kind} {contrast}");
                assert!(s.chrome().text.contrast(s.chrome().panel) > 4.0, "{bg} {fg} {kind} {contrast}");
            }
        }
    }
}
