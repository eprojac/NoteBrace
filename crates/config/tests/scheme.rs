//! Colour schemes: legibility, scopes, files.

use notebrace_config::scheme::{self, Chrome, Rgba, Scheme, Style};
use std::fs;

/// Every scope the highlighter has, by its dotted name.
const SCOPES: &[&str] = &[
    "text",
    "comment",
    "comment.doc",
    "keyword",
    "keyword.control",
    "keyword.operator",
    "storage",
    "storage.modifier",
    "string",
    "string.escape",
    "string.regex",
    "string.interpolation",
    "number",
    "constant",
    "variable",
    "variable.parameter",
    "variable.language",
    "function.call",
    "entity.function",
    "type",
    "entity.type",
    "namespace",
    "macro",
    "attribute",
    "property",
    "tag",
    "tag.attribute",
    "punctuation",
    "punctuation.bracket",
    "operator",
    "markup.heading",
    "markup.bold",
    "markup.italic",
    "markup.strike",
    "markup.link",
    "markup.code",
    "markup.quote",
    "markup.list",
    "diff.inserted",
    "diff.deleted",
    "diff.changed",
    "invalid",
    "label",
];

fn is_high(scheme: &Scheme) -> bool {
    scheme.name.ends_with("Contrast")
}

/// The least contrast of code and of quiet text.
fn least(scheme: &Scheme) -> (f32, f32) {
    if is_high(scheme) { (7.0, 7.0) } else { (4.5, 3.0) }
}

fn named(name: &str) -> &'static Scheme {
    scheme::find(&[], name).unwrap_or_else(|| panic!("no scheme {name}"))
}

#[track_caller]
fn assert_readable(scheme: &Scheme, what: &str, text: Rgba, ground: Rgba, at_least: f32) {
    assert_eq!(ground.3, 255, "{}: the ground of {what} is see-through", scheme.name);
    let contrast = text.over(ground).contrast(ground);
    assert!(contrast >= at_least, "{}: {what} {text} on {ground} has a contrast of only {contrast:.2}", scheme.name);
}

#[test]
fn there_are_nineteen_schemes_and_the_defaults_come_first() {
    let all = scheme::builtin();
    assert_eq!(all.len(), 19);
    assert_eq!((all[0].id.as_str(), all[0].name.as_str(), all[0].dark), ("clay-dark", "Clay Dark", true));
    assert_eq!((all[1].id.as_str(), all[1].name.as_str(), all[1].dark), ("clay-light", "Clay Light", false));
    assert_eq!(all.iter().filter(|s| !s.dark).count(), 6);
    for (i, s) in all.iter().enumerate() {
        assert!(all[..i].iter().all(|o| o.id != s.id && o.name != s.name), "{} is there twice", s.name);
        assert!(!s.about.is_empty());
        assert_eq!(s.dark, s.background.luminance() < s.foreground.luminance(), "{}", s.name);
        assert_eq!(named(&s.name.to_uppercase()).id, s.id);
        assert_eq!(named(&s.id).id, s.id);
    }
}

#[test]
fn code_can_be_read_in_every_scheme() {
    for s in scheme::builtin() {
        let (code, quiet) = least(s);
        for scope in SCOPES {
            let Style { color, background, .. } = s.style(scope);
            let least = if scope.starts_with("comment") || *scope == "markup.strike" { quiet } else { code };
            for ground in background.map_or(vec![s.background, s.line_highlight], |b| vec![b]) {
                assert_readable(s, scope, color, ground, least);
            }
        }
        assert_readable(s, "a line number", s.gutter_foreground, s.gutter_background, quiet);
        assert_readable(s, "the caret's line number", s.gutter_active, s.gutter_background, code);
        assert_readable(s, "the caret's line number", s.gutter_active, s.line_highlight, code);
        assert_readable(s, "a fold sign", s.fold_marker, s.background, quiet);
        assert_readable(s, "an error", s.error, s.background, code);
        assert_readable(s, "a warning", s.warning, s.background, code);
    }
}

#[test]
fn plain_text_can_be_read_on_every_mark() {
    for s in scheme::builtin() {
        for (what, ground) in [("the selection", s.selection), ("a selection without the keyboard", s.inactive_selection), ("a match", s.find_match)]
        {
            assert_readable(s, what, s.foreground, ground, least(s).0);
            assert!(ground.contrast(s.background) > 1.08, "{}: {what} {ground} cannot be told from {}", s.name, s.background);
        }
        for ground in [s.background, s.selection, s.inactive_selection] {
            assert_readable(s, "the frame of the current match", s.find_current, ground, 3.0);
        }
    }
}

#[test]
fn selected_text_is_as_strong_as_the_rest_in_the_contrast_schemes() {
    for s in scheme::builtin() {
        assert_eq!(s.selection_foreground.is_some(), is_high(s), "{}", s.name);
        for ground in [s.selection, s.inactive_selection] {
            assert_readable(s, "selected text", s.selection_foreground.unwrap_or(s.foreground), ground, least(s).0);
        }
    }
}

/// How far two colours are apart, all three channels added up.
fn apart(x: Rgba, y: Rgba) -> u32 {
    [(x.0, y.0), (x.1, y.1), (x.2, y.2)].iter().map(|(a, b)| u32::from(a.abs_diff(*b))).sum()
}

#[test]
fn coloured_words_of_the_window_keep_their_colour() {
    for s in scheme::builtin() {
        let c = s.chrome();
        let git = [
            ("modified", c.git_modified),
            ("added", c.git_added),
            ("untracked", c.git_untracked),
            ("conflict", c.git_conflict),
            ("plain", c.side_bar_text),
        ];
        for (i, (a, x)) in git.iter().enumerate() {
            for (b, y) in &git[..i] {
                assert!(apart(*x, *y) >= 30, "{}: {a} {x} and {b} {y} look the same", s.name);
            }
        }
        assert!(apart(c.text_match, c.popup_text) >= 60, "{}: matched letters {} in {}", s.name, c.text_match, c.popup_text);
    }
}

#[test]
fn marks_stand_out_from_the_ground() {
    for s in scheme::builtin() {
        for (what, mark) in [
            ("the caret", s.caret),
            ("matching brackets", s.bracket_match),
            ("an occurrence", s.occurrence),
            ("added lines", s.diff_added),
            ("changed lines", s.diff_modified),
            ("deleted lines", s.diff_deleted),
            ("a misspelling", s.misspelling),
        ] {
            assert_readable(s, what, mark, s.background, 3.0);
        }
        assert!(s.guide.contrast(s.background) > 1.1 && s.ruler.contrast(s.background) > 1.1, "{}", s.name);
        assert!(s.guide_active.contrast(s.background) > s.guide.contrast(s.background), "{}", s.name);
        assert!(s.whitespace.contrast(s.background) > s.guide.contrast(s.background), "{}", s.name);
        assert!(s.shadow.3 < 255 && s.minimap_viewport.3 < 255);
    }
}

#[test]
fn the_window_can_be_read_in_every_scheme() {
    for s in scheme::builtin() {
        let (code, quiet) = least(s);
        let c: Chrome = s.chrome();
        let rows = [c.side_bar, c.side_bar_selected, c.side_bar_hover];
        let everywhere =
            [c.title_bar, c.side_bar, c.tab_bar, c.tab_active, c.tab_inactive, c.panel, c.input, c.popup, c.popup_selected, c.status_bar];
        for ground in rows {
            for (what, text) in [
                ("a file name", c.side_bar_text),
                ("a changed file", c.git_modified),
                ("an added file", c.git_added),
                ("a new file", c.git_untracked),
                ("a conflict", c.git_conflict),
            ] {
                assert_readable(s, what, text, ground, code);
            }
        }
        assert_readable(s, "a heading", c.side_bar_heading, c.side_bar, code);
        assert_readable(s, "the tab in front", c.tab_text, c.tab_active, code);
        for ground in [c.tab_inactive, c.tab_hover, c.tab_bar] {
            assert_readable(s, "another tab", c.tab_text_inactive, ground, code);
        }
        assert_readable(s, "the panel", c.panel_text, c.panel, code);
        assert_readable(s, "a button", c.button_text, c.button, code);
        assert_readable(s, "a hovered button", c.button_text, c.button_hover, code);
        assert_readable(s, "the popup", c.popup_text, c.popup, code);
        assert_readable(s, "the popup's row", c.popup_text, c.popup_selected, code);
        assert_readable(s, "the status bar", c.status_text, c.status_bar, code);
        assert_readable(s, "the accent", c.on_accent, c.accent, code);
        for ground in everywhere {
            assert_readable(s, "text", c.text, ground, code);
            assert_readable(s, "soft text", c.text_soft, ground, code);
            assert_readable(s, "faint text", c.text_faint, ground, quiet);
            assert_readable(s, "a matched letter", c.text_match, ground, code);
        }
        for ground in [c.panel, c.popup] {
            assert_readable(s, "an error", c.error, ground, code);
            assert_readable(s, "a warning", c.warning, ground, code);
        }
        assert_readable(s, "the line of the tab in front", c.tab_accent, c.tab_active, 3.0);
        assert_readable(s, "the field with the keyboard", c.input_focus, c.panel, 3.0);
        for (a, b) in [
            (c.side_bar_selected, c.side_bar),
            (c.side_bar_hover, c.side_bar),
            (c.popup_selected, c.popup),
            (c.button_hover, c.button),
            (c.border, c.side_bar),
            (c.popup_border, c.popup),
            (c.scrollbar_hover, c.scrollbar),
        ] {
            assert!(a.contrast(b) > 1.05, "{}: {a} cannot be told from {b}", s.name);
        }
    }
}

#[test]
fn the_original_colours_are_kept_where_they_could_be_read() {
    // The comment is lighter than it was drawn, to be read on a selection too.
    let s = named("key-lime-dark");
    let color = |scope: &str| s.style(scope).color.to_string();
    assert_eq!((s.background.to_string().as_str(), s.foreground.to_string().as_str()), ("#1b2118", "#e4e9da"));
    assert_eq!([color("comment"), color("string"), color("keyword"), color("function.call")], ["#8f9984", "#e5c76b", "#8fd14f", "#6fcfb0"]);
    assert_eq!([color("type"), color("number"), color("tag"), color("markup.heading")], ["#f0a35e", "#e58fb0", "#b4e06a", "#a6d93a"]);
    let c = s.chrome();
    assert_eq!([c.side_bar, c.side_bar_hover, c.popup, c.border].map(|c| c.to_string()), ["#141911", "#272c23", "#272d24", "#2f342b"]);
    // Dark enough ink stays, the accent was too pale for letters and is darker there.
    let light = named("key-lime-light");
    assert!(apart(light.style("keyword").color, Rgba(0x3f, 0x7d, 0x0c, 255)) < 8);
    assert_ne!(light.chrome().text_match, light.accent);
}

#[test]
fn the_default_schemes_are_warm_and_their_buttons_say_it_in_the_right_ink() {
    for (name, ground, accent, ink_is_dark) in [("Clay Dark", "#262624", "#d97757", true), ("Clay Light", "#faf9f5", "#bb5836", false)] {
        let s = named(name);
        let c = s.chrome();
        assert_eq!([s.background, c.accent].map(|c| c.to_string()), [ground, accent]);
        assert_eq!(c.on_accent.luminance() < 0.5, ink_is_dark, "{name}: {}", c.on_accent);
        for (what, Rgba(r, g, b, _)) in [("text", s.background), ("side bar", c.side_bar), ("popup", c.popup), ("row", c.side_bar_selected)] {
            assert!(r >= g && g >= b, "{name}: the ground of the {what} is colder than grey");
        }
    }
}

#[test]
fn kinds_of_code_look_different() {
    for s in scheme::builtin() {
        let c = |scope: &str| s.style(scope).color;
        for (a, b) in [
            ("comment", "text"),
            ("string", "text"),
            ("keyword", "text"),
            ("string", "string.escape"),
            ("function.call", "keyword"),
            ("type", "function.call"),
            ("number", "string"),
            ("diff.inserted", "diff.deleted"),
            ("comment", "string"),
        ] {
            let (x, y) = (c(a), c(b));
            assert!(apart(x, y) >= 45, "{}: {a} {x} and {b} {y} look the same", s.name);
        }
        assert!(s.style("markup.heading").bold && s.style("markup.bold").bold && s.style("markup.italic").italic);
        assert!(s.style("markup.strike").strike && s.style("markup.link").underline && s.style("invalid").underline);
    }
}

// ---------------------------------------------------------------- files

const SMALL: &str = r##"{"type": "notebrace-scheme", "id": "mine", "name": "Mine", "kind": "dark", "colors": {
    "bg": "#101010", "fg": "#f0f0f0", "chrome": "#080808", "accent": "#ffcc00", "comment": "#707070", "string": "#80ff80",
    "keyword": "#80c0ff", "func": "#c0ffff", "type": "#ffc080", "number": "#ff80c0", "tag": "#c0ff40", "selection": "#304050"}}"##;

/// `SMALL` with more members at the end of the file and of its colours.
fn file(colors: &str, rest: &str) -> String {
    SMALL.replace("\"#304050\"}}", &format!("\"#304050\"{colors}}}{rest}}}"))
}

#[test]
fn a_file_with_the_twelve_colours_is_read() {
    let s = scheme::parse(SMALL).unwrap();
    assert_eq!((s.id.as_str(), s.name.as_str(), s.dark), ("mine", "Mine", true));
    assert_eq!(s.style("string").color.to_string(), "#80ff80");
    assert_eq!(s.selection.to_string(), "#304050");
    assert_eq!(s.chrome().side_bar.to_string(), "#080808");
    // Comments and commas at the end are fine.
    assert_eq!(scheme::parse(&format!("// mine\n{}", SMALL.replace("}}", ",},}"))).unwrap(), s);
}

#[test]
fn every_editor_colour_can_be_set_and_is_used_as_written() {
    for name in Scheme::COLORS.iter().filter(|n| !["background", "foreground", "accent", "selection"].contains(*n)) {
        let s = scheme::parse(&file(&format!(", \"{name}\": \"#12345678\""), "")).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            format!("{s:?}").contains(&format!(
                "{name}: {}",
                if *name == "selection_foreground" { "Some(Rgba(18, 52, 86, 120))" } else { "Rgba(18, 52, 86, 120)" }
            )),
            "{name}"
        );
    }
    let in_high_contrast = |colors: &str| scheme::parse(&file(colors, ", \"contrast\": \"high\"")).unwrap().selection_foreground;
    assert!(in_high_contrast("").is_some());
    assert_eq!(in_high_contrast(", \"selection_foreground\": null"), None, "selected text can keep its own colours");
    // There is nothing behind the background that could be seen through it, and the selection is mixed with it.
    let given = ", \"background\": \"#20202080\", \"foreground\": \"#999999\", \"selection\": \"#ffffff80\"";
    let s = scheme::parse(&file(given, "")).unwrap();
    assert_eq!(s.selection.3, 255);
    assert_eq!(
        (s.background.to_string().as_str(), s.foreground.to_string().as_str(), s.gutter_background.to_string().as_str()),
        ("#202020", "#999999", "#202020")
    );
}

#[test]
fn a_file_needs_only_a_name_and_two_colours() {
    for (bg, fg, dark) in [("#101010", "#eeeeee", true), ("#ffffff", "#222222", false)] {
        let s = scheme::parse(&format!(r#"{{"name": "Über Bare! 2", "colors": {{"bg": "{bg}", "fg": "{fg}"}}}}"#)).unwrap();
        assert_eq!((s.id.as_str(), s.dark), ("über-bare-2", dark));
        for scope in SCOPES {
            assert_readable(&s, scope, s.style(scope).color, s.style(scope).background.unwrap_or(s.background), 3.0);
        }
        assert!(s.chrome().text.contrast(s.chrome().panel) >= 4.5);
    }
}

#[test]
fn rules_change_what_they_name_and_everything_inside() {
    let s = scheme::parse(&file(
        "",
        r##", "rules": [
            {"scope": "comment, string.escape", "color": "#8899aa", "italic": true},
            {"scope": "keyword", "bold": true},
            {"scope": "comment.doc", "color": "#abcdef", "background": "#000", "strike": true},
            {"scope": "type", "color": "#111111", "underline": true},
            {"scope": "type", "underline": false}
        ]"##,
    ))
    .unwrap();
    let plain = scheme::parse(SMALL).unwrap();
    let grey = Rgba(0x88, 0x99, 0xaa, 255);
    assert_eq!(s.style("comment"), Style { color: grey, italic: true, ..plain.style("comment") });
    assert_eq!(s.style("comment.line.shebang").color, grey, "what a rule does not know is inside its parent");
    assert_eq!(s.style("string.escape").color, grey);
    assert_eq!(s.style("string"), plain.style("string"));
    let doc = s.style("comment.doc");
    assert_eq!((doc.color.to_string().as_str(), doc.background, doc.italic, doc.strike), ("#abcdef", Some(Rgba::BLACK), true, true));
    assert_eq!(s.style("keyword.control"), Style { bold: true, ..plain.style("keyword.control") }, "a rule without a colour keeps it");
    assert_eq!(
        (s.style("type").color.to_string().as_str(), s.style("type").underline),
        ("#111111", false),
        "the last rule counts, hard to read or not"
    );
    for nowhere in ["", ".", "commentary", "..comment", "zzz"] {
        assert_eq!(s.style(nowhere).color, s.foreground, "{nowhere:?}");
    }
}

#[test]
fn a_wrong_file_says_what_is_wrong() {
    for (text, says) in [
        (String::new(), "empty"),
        ("[]".into(), "a colour scheme must be a group in { }"),
        ("{\"name\": \"x\"".into(), "ends too early"),
        (SMALL.replace("notebrace-scheme", "theme"), "not a NoteBrace scheme"),
        (r#"{"colors": {}}"#.into(), "needs a \"name\""),
        (r#"{"name": "x"}"#.into(), "no \"colors\""),
        (r#"{"name": "x", "colors": []}"#.into(), "\"colors\" must be a group"),
        (r##"{"name": "x", "colors": {"fg": "#fff"}}"##.into(), "needs \"bg\""),
        (r##"{"name": "x", "colors": {"bg": "#fff"}}"##.into(), "needs \"fg\""),
        (SMALL.replace("#707070", "grey"), "\"comment\": \"grey\" is not a colour"),
        (SMALL.replace("\"#707070\"", "7"), "\"comment\" must be a colour such as \"#1b2118\", but it is the number 7"),
        (SMALL.replace("\"dark\"", "\"dusk\""), "must be \"dark\" or \"light\", not \"dusk\""),
        (file(", \"carret\": \"#fff\"", ""), "\"carret\" means nothing in \"colors\""),
        (file("", ", \"rule\": []"), "\"rule\" means nothing in a scheme"),
        (file("", ", \"rules\": {}"), "\"rules\" must be a list"),
        (file("", r#", "rules": [{"scope": "x"}, {"color": "red"}]"#), "rule 2: \"color\": \"red\" is not a colour"),
        (file("", r#", "rules": [{"bold": true}]"#), "rule 1: \"scope\" must name"),
        (file("", r#", "rules": [{"scope": " , "}]"#), "rule 1: \"scope\" must name"),
        (file("", r#", "rules": [{"scope": "x", "bold": 1}]"#), "rule 1: \"bold\" must be true or false, but it is the number 1"),
        (file("", r#", "contrast": "low""#), "\"contrast\" must be"),
    ] {
        let error = scheme::parse(&text).expect_err(&text);
        assert!(error.contains(says), "{error}\ndoes not say\n{says}");
    }
}

#[test]
fn a_folder_of_schemes_is_read_file_by_file() {
    let dir = tempfile::tempdir().unwrap();
    let put = |name: &str, text: &[u8]| fs::write(dir.path().join(name), text).unwrap();
    put("b.json", SMALL.as_bytes());
    put("a.JSONC", SMALL.replace("\"mine\"", "\"first\"").as_bytes());
    put("c.json", SMALL.as_bytes());
    put("broken.json", b"{");
    put("binary.json", &[0xff, 0xfe, 0x00]);
    put("huge.json", " ".repeat(8 * 1024 * 1024 + 1).as_bytes());
    put(".hidden.json", b"{");
    put("notes.txt", b"not a scheme");
    fs::create_dir(dir.path().join("folder.json")).unwrap();
    let (schemes, problems) = scheme::load_dir(dir.path());
    assert_eq!(schemes.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["first", "mine"]);
    assert_eq!(problems.len(), 4, "{problems:?}");
    for (problem, says) in problems.iter().zip([
        "binary.json: the file is not UTF-8",
        "broken.json: the file ends too early",
        "c.json: another file already has the id \"mine\"",
        "huge.json: the file is too large to be a colour scheme",
    ]) {
        assert!(problem.contains(says), "{problem}");
    }
    let (none, problems) = scheme::load_dir(&dir.path().join("b.json"));
    assert!(none.is_empty() && problems.len() == 1 && problems[0].contains("b.json: the folder cannot be read"), "{problems:?}");
    assert_eq!(scheme::load_dir(&dir.path().join("missing")), (vec![], vec![]));
    assert_eq!(scheme::find(&schemes, "MINE").map(|s| s.name.as_str()), Some("Mine"));
    assert!(scheme::find(&schemes, "Harbor Night").is_some());
    assert!(scheme::find(&schemes, "nowhere").is_none());
}
