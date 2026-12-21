//! Settings: the default file, layers, messages and edits.

use notebrace_config::settings::{self, CaretMotion, IndentLine, VisibleBlanks, WrapLines};
use notebrace_config::{Settings, scheme};
use serde_json::{Value, json};

#[test]
fn the_default_file_says_the_same_as_the_default_struct() {
    let value = settings::parse(settings::DEFAULT_TEXT).unwrap();
    let mut read = Settings::default();
    assert_eq!(read.apply(&value), Vec::<String>::new());
    assert_eq!(read, Settings::default());
    // Same names in the same order, none missing and none twice.
    let names: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(names, Settings::NAMES);
    assert_eq!(value, Settings::default().to_value());
    for name in Settings::NAMES {
        assert_eq!(settings::DEFAULT_TEXT.matches(&format!("\n  \"{name}\": ")).count(), 1, "{name}");
    }
}

#[test]
fn every_default_really_comes_from_the_file() {
    // Starting from other values, the file alone brings every default back.
    let changed = |value: &Value| match value {
        Value::Bool(b) => json!(!b),
        Value::Number(n) => json!(n.as_f64().unwrap() as u64 + 30),
        Value::String(_) => json!("other"),
        _ => json!([]),
    };
    let default = Settings::default().to_value();
    let mut other = Settings::default();
    for (name, value) in default.as_object().unwrap() {
        other.apply(&json!({ name.as_str(): changed(value) }));
    }
    assert_ne!(other, Settings::default());
    other.apply(&settings::parse(settings::DEFAULT_TEXT).unwrap());
    assert_eq!(other, Settings::default());
}

#[test]
fn every_setting_has_a_comment() {
    let lines: Vec<&str> = settings::DEFAULT_TEXT.lines().collect();
    for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.starts_with("  \"")) {
        // A comment above it, or above the block of settings it belongs to.
        let above = lines[..i].iter().rev().find(|l| !l.starts_with("  \""));
        assert!(above.unwrap().starts_with("  //"), "{line}");
    }
}

#[test]
fn the_default_scheme_names_exist() {
    let s = Settings::default();
    assert_eq!((s.scheme_name(true), s.scheme_name(false)), ("Clay Dark", "Clay Light"), "the system decides");
    assert!(scheme::find(&[], s.scheme_name(true)).unwrap().dark);
    assert!(!scheme::find(&[], s.scheme_name(false)).unwrap().dark);
    let one = Settings { theme: "Key Lime Dark".into(), ..s };
    assert_eq!((one.scheme_name(true), one.scheme_name(false)), ("Key Lime Dark", "Key Lime Dark"), "a name counts in both");
}

#[test]
fn later_layers_win() {
    let user = json!({"indent_width": 2, "text_size": 15, "wrap_lines": true});
    let project = json!({"indent_width": 8, "column_guides": [80, 120]});
    let (s, problems) = Settings::from_layers(&[&user, &Value::Null, &project]);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!((s.indent_width, s.text_size, s.wrap_lines, s.column_guides), (8, 15.0, WrapLines::On, vec![80, 120]));
}

#[test]
fn mistakes_are_explained_and_the_rest_still_counts() {
    let layer = json!({
        "indent_width": "four", "caret_motion": "wobbly", "column_guides": [80, "wide"], "wrap_lines": "maybe", "minimap": null,
        "visible_blanks": "always", "indentwidth": 2, "colour": 1, "text_size": -3, "tab_bar": [], "wrap_column": 1.5, "tab_width": -1,
    });
    let (s, problems) = Settings::from_layers(&[&layer]);
    assert_eq!(s, Settings { visible_blanks: VisibleBlanks::Always, text_size: 4.0, ..Settings::default() });
    assert_eq!(
        problems,
        [
            "\"indent_width\" must be a whole number, 0 or more, but it is the text \"four\"; it is not used",
            "\"caret_motion\" must be one of \"fade\", \"blink\", \"pulse\" or \"steady\", but it is the text \"wobbly\"; it is not used",
            "\"column_guides\" has a wrong entry: number 2 must be a whole number, 0 or more, but it is the text \"wide\"; it is not used",
            "\"wrap_lines\" must be true, false or \"auto\", but it is the text \"maybe\"; it is not used",
            "\"minimap\" must be true or false, but it is null; it is not used",
            "there is no setting called \"indentwidth\"; did you mean \"indent_width\"?",
            "there is no setting called \"colour\"",
            "\"text_size\" is -3, but it must be from 4 to 144; 4 is used",
            "\"tab_bar\" must be true or false, but it is a list; it is not used",
            "\"wrap_column\" must be a whole number, 0 or more, but it is the number 1.5; it is not used",
            "\"tab_width\" must be a whole number, 0 or more, but it is the number -1; it is not used",
        ]
    );
}

#[test]
fn a_layer_that_is_no_group_is_reported() {
    let (s, problems) = Settings::from_layers(&[&json!([1]), &json!({"indent_width": 3})]);
    assert_eq!((s.indent_width, problems), (3, vec!["settings must be a group in { }, but these are a list".to_owned()]));
    assert!(settings::parse("[1]").unwrap_err().contains("one group in { }"));
    assert!(settings::parse("\"x\"").unwrap_err().contains("the text \"x\""));
}

#[test]
fn other_files_of_the_editor_can_hold_any_value() {
    assert_eq!(settings::parse_any("// snippets\n[1, {\"a\": true},]"), Ok(Some(json!([1, {"a": true}]))));
    assert_eq!(settings::parse_any("3"), Ok(Some(json!(3))));
    assert_eq!(settings::parse_any("// nothing yet"), Ok(None));
    assert!(settings::parse_any("[1").is_err_and(|error| error.contains("too early")));
}

#[test]
fn numbers_that_fit_no_field_do_no_harm() {
    for value in [json!(1e300), json!(-1e300), json!(u64::MAX), json!(i64::MIN), json!(0.1), json!(1e18)] {
        for name in Settings::NAMES {
            let (s, _) = Settings::from_layers(&[&json!({ *name: value })]);
            assert!(s.text_size >= 4.0 && s.text_size <= 144.0 && s.indent_width >= 1 && s.indent_width <= 32 && s.interface_scale.is_finite());
        }
    }
}

#[test]
fn single_settings_can_be_asked_for_by_name() {
    let s = Settings { text_size: 13.1, indent_lines: vec![IndentLine::Current], caret_motion: CaretMotion::Steady, ..Settings::default() };
    assert_eq!(s.get("text_size"), Some(json!(13.1)));
    assert_eq!(s.get("indent_lines"), Some(json!(["current"])));
    assert_eq!(s.get("caret_motion"), Some(json!("steady")));
    assert_eq!(s.get("wrap_lines"), Some(json!(true)));
    assert_eq!(s.get("no_such"), None);
    assert_eq!(Settings::from_layers(&[&s.to_value()]), (s, vec![]));
}

#[test]
fn serde_reads_and_writes_the_same_words() {
    let s = Settings { wrap_lines: WrapLines::Off, text_size: 12.5, ..Settings::default() };
    let text = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), s.to_value());
    assert_eq!(serde_json::from_str::<Settings>("{\"indent_width\": 3}").unwrap().indent_width, 3);
    for (wrap, word) in [(WrapLines::On, json!(true)), (WrapLines::Off, json!(false)), (WrapLines::Auto, json!("auto"))] {
        assert_eq!(serde_json::to_value(wrap).unwrap(), word);
        assert_eq!(serde_json::from_value::<WrapLines>(word).unwrap(), wrap);
    }
}

#[test]
fn an_edit_changes_one_value_and_nothing_else() {
    let text = "// mine\n{\n  // big letters\n  \"text_size\": 18, // at home\n  \"indent_width\": 2\n  /* end */\n}\n";
    assert_eq!(settings::set(text, "text_size", &json!(20)).unwrap(), text.replace("18", "20"));
    let added = settings::set(text, "minimap", &json!(false)).unwrap();
    assert!(added.starts_with(text.split("\n  /* end").next().unwrap()), "{added}");
    assert!(added.contains("/* end */") && added.contains("\"indent_width\": 2,"), "{added}");
    assert_eq!(settings::parse(&added).unwrap(), json!({"text_size": 18, "indent_width": 2, "minimap": false}));
    assert_eq!(settings::remove(&added, "minimap").map(|t| settings::parse(&t)), Ok(settings::parse(text)));
    assert_eq!(settings::remove(text, "minimap").as_deref(), Ok(text));
}

#[test]
fn an_edit_works_wherever_the_file_starts_from() {
    let starts = [
        "",
        "\n",
        "// only a note",
        "/* a */",
        "{}",
        "{ }\n",
        "{\n}\n",
        "{ // note\n}",
        "{\"a\": 1}",
        "{\"a\": 1,}",
        "{\r\n  \"a\": 1\r\n}\r\n",
        "\u{feff}{}",
        "\u{feff}",
    ];
    for start in starts {
        let mut text = start.to_owned();
        for (key, value) in
            [("indent_width", json!(2)), ("column_guides", json!([80, 100])), ("indent_width", json!(3)), ("odd \"key\".x", json!({"b": null}))]
        {
            text = settings::set(&text, key, &value).unwrap_or_else(|e| panic!("{start:?} {key}: {e}"));
            assert_eq!(settings::parse(&text).unwrap()[key], value, "{start:?} became {text:?}");
        }
        for comment in ["// only a note", "/* a */", "// note"] {
            assert_eq!(text.contains(comment), start.contains(comment), "{text}");
        }
        assert_eq!(start.contains("\r\n"), text.contains("\r\n"), "{text:?}");
        assert!(!start.contains("\r\n") || text.matches('\n').count() == text.matches("\r\n").count(), "{text:?}");
    }
}

#[test]
fn every_default_can_be_set_in_the_default_file() {
    let mut text = settings::DEFAULT_TEXT.to_owned();
    for name in Settings::NAMES {
        text = settings::set(&text, name, &Settings::default().get(name).unwrap()).unwrap();
    }
    assert_eq!(settings::parse(&text).unwrap(), Settings::default().to_value());
    assert_eq!(text.matches("//").count(), settings::DEFAULT_TEXT.matches("//").count());
}

#[test]
fn a_broken_file_is_not_edited() {
    for text in ["{", "{\"a\": }", "[]", "{\"a\": 1 \"b\": 2}", "{\"a\": 1}}", "nonsense"] {
        assert!(settings::set(text, "indent_width", &json!(2)).is_err(), "{text}");
        assert!(settings::remove(text, "indent_width").is_err(), "{text}");
    }
}

#[test]
fn when_a_name_is_there_twice_the_last_one_counts_and_is_edited() {
    let text = "{\"indent_width\": 2, /* again */ \"indent_width\": 6}";
    assert_eq!(settings::parse(text).unwrap(), json!({"indent_width": 6}));
    let edited = settings::set(text, "indent_width", &json!(7)).unwrap();
    assert_eq!(settings::parse(&edited).unwrap(), json!({"indent_width": 7}));
    assert_eq!(settings::parse(&settings::remove(text, "indent_width").unwrap()).unwrap(), json!({}));
}

#[test]
fn entries_of_a_list_come_and_go_between_comments() {
    let (a, b, c) = (json!({"path": "a"}), json!({"path": "b", "name": "B"}), json!({"path": "c"}));
    let text = "{\n    \"folders\": [\n        // main code\n        {\"path\": \"a\"},\n        {\"path\": \"b\", \"name\": \"B\"} // trailing note\n    ], // end\n    \"x\": 1\n}\n";
    let more = settings::add_entry(text, "folders", &c).unwrap();
    assert_eq!(
        more,
        text.replace("\"B\"} // trailing note\n", "\"B\"}, // trailing note\n        {\"path\": \"c\"}\n"),
        "on a line of its own, after the remark"
    );
    let folders = |text: &str| settings::parse(text).unwrap()["folders"].clone();
    assert_eq!(folders(&more), json!([a, b, c]));
    assert_eq!(settings::take_entry(&more, "folders", 2).unwrap(), text);
    let less = settings::take_entry(&more, "folders", 0).unwrap();
    assert_eq!(less, more.replace("        {\"path\": \"a\"},\n", ""));
    assert_eq!(folders(&less), json!([b, c]));
    // On one line, with a comma at the end, and down to nothing.
    // A list with only comments keeps them.
    for (text, new) in [
        (
            "{\n  \"folders\": [\n    // {\"path\": \"z\"}\n  ],\n  \"x\": 1\n}\n",
            "{\n  \"folders\": [\n    // {\"path\": \"z\"}\n    {\"path\": \"b\"}\n  ],\n  \"x\": 1\n}\n",
        ),
        ("{\n  \"folders\": [ // none\n  ]\n}\n", "{\n  \"folders\": [ // none\n    {\"path\": \"b\"}\n  ]\n}\n"),
        ("{\"folders\": [ /* none */ ]}", "{\"folders\": [ /* none */ {\"path\": \"b\"} ]}"),
        ("{\"folders\": [/* none */]}", "{\"folders\": [/* none */ {\"path\": \"b\"}]}"),
    ] {
        assert_eq!(settings::add_entry(text, "folders", &json!({"path": "b"})).unwrap(), new);
    }
    // An entry stays on one line, whatever it holds. A list may be empty.
    let deep = json!({"path": "b", "hide": ["*.o", {"in": []}]});
    assert_eq!(folders(&settings::add_entry("{\"folders\": []}", "folders", &deep).unwrap()), json!([deep]));
    assert_eq!(
        settings::add_entry("{\"folders\": [1]}", "folders", &deep).unwrap(),
        "{\"folders\": [1, {\"path\": \"b\", \"hide\": [\"*.o\", {\"in\": []}]}]}"
    );
    let mut text = "{\"folders\": [{\"path\": \"a\"}, /* why */ {\"path\": \"c\"},]}".to_owned();
    text = settings::add_entry(&text, "folders", &b).unwrap();
    assert_eq!(folders(&text), json!([a, c, b]), "{text}");
    for left in [json!([a, c]), json!([c]), json!([])] {
        let at = if left == json!([c]) { 0 } else { folders(&text).as_array().unwrap().len() - 1 };
        text = settings::take_entry(&text, "folders", at).unwrap();
        assert_eq!(folders(&text), left, "{text}");
    }
    assert!(text.contains("/* why */"), "{text}");
    text = settings::add_entry(&text, "folders", &a).unwrap();
    assert_eq!(folders(&text), json!([a]));
    // Without such a list, and with nothing to take.
    assert_eq!(folders(&settings::add_entry("", "folders", &a).unwrap()), json!([a]));
    assert_eq!(settings::take_entry("{\"folders\": 3}", "folders", 0).unwrap(), "{\"folders\": 3}");
    assert!(settings::add_entry("{ broken", "folders", &a).is_err());
}
