//! Beautify and Minify, and the offer to lay out data that comes on one line.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use notebrace_engine::Session;
use notebrace_engine::tools::transform::data::Dialect;
use serde_json::json;

fn long_json() -> String {
    format!("{{{}\"z\":1}}", (0..20).map(|i| format!("\"k{i}\":[1,2],")).collect::<String>())
}

fn offered(s: &Session) -> Option<Dialect> {
    s.offer(s.active_view()?).map(|o| o.dialect)
}

#[test]
fn the_whole_text_is_laid_out_and_the_caret_stays_at_its_character() {
    let mut ed = Ed::new("{'a': [1,|2], 'b': None}");
    ed.keys("super+alt+j").is("{\n  'a': [\n    1,|\n    2\n  ],\n  'b': None\n}");
    assert_eq!(ed.messages(), ["Beautified Python data"]);
    assert_eq!(ed.s.current().unwrap().1.language().key, "python");
    assert_eq!(ed.s.current().unwrap().1.indent.unit(), "  ");
    ed.keys("super+alt+j");
    assert_eq!(ed.messages(), ["It is laid out already"]);
    ed.cmd("text.minify").is("{'a':[1,|2],'b':None}");
    assert_eq!(ed.messages(), ["Minified Python data"]);
    ed.keys("super+z super+z").is("{'a': [1,|2], 'b': None}");
}

#[test]
fn only_a_text_without_a_language_takes_the_one_of_its_data() {
    let json = Ed::with("json", "{'a': None}|");
    let mut chosen = Ed::new("{'a': None}|");
    chosen.run("view.language", json!({"language": "Plain Text"}));
    for (mut ed, after) in [(Ed::new("{'a': None}|"), "python"), (json, "json"), (chosen, "plain")] {
        ed.cmd("text.beautify").is("{\n  'a': None\n}|");
        assert_eq!(ed.s.current().unwrap().1.language().key, after);
    }
}

#[test]
fn the_indentation_is_what_the_text_or_the_user_says() {
    let mut ed = Ed::new("{\n\t\"a\": [1, 2]\n}|");
    ed.cmd("text.beautify").is("{\n\t\"a\": [\n\t\t1,\n\t\t2\n\t]\n}|");
    let mut ed = Ed::new("[1]|");
    ed.run("view.indentation", json!({"tabs": false, "width": 3}));
    ed.cmd("text.beautify").is("[\n   1\n]|");
}

#[test]
fn a_selection_is_laid_out_in_its_place() {
    let mut ed = Ed::with("javascript", "if (a) {\n    const x = «{a: 1, b: [2]}|»;\n}");
    ed.cmd("text.beautify").is("if (a) {\n    const x = «{\n        a: 1,\n        b: [\n            2\n        ]\n    }|»;\n}");
    assert_eq!(ed.s.current().unwrap().1.language().key, "javascript");
    ed.cmd("text.minify").is("if (a) {\n    const x = «{a:1,b:[2]}|»;\n}");
    // Whole lines, and several at once.
    Ed::new("x:\n«    [1]\n|»y z").cmd("text.beautify").is("x:\n    «[\n        1\n    ]|»\ny z");
    Ed::new("a «[1]|» b «{}|» c «[2]|»").cmd("text.beautify").is("a «[\n  1\n]|» b «{}|» c «[\n  2\n]|»");
}

#[test]
fn what_is_no_data_stays_and_the_message_says_where() {
    let mut ed = Ed::new("{\"a\": 1\n \"b\": 2}|");
    let e = ed.s.run("text.beautify", &json!({})).unwrap_err().to_string();
    assert_eq!(
        e,
        "Not JSON or anything like it: line 2, column 2: a comma is missing before this. To beautify a part, select it. For code, choose its language first"
    );
    let mut ed = Ed::new("words «{a b}|»");
    let e = ed.s.run("text.beautify", &json!({})).unwrap_err().to_string();
    assert_eq!(e, "In the selection, line 1, column 4: a comma is missing before this");
    ed.is("words «{a b}|»");
}

#[test]
fn pasted_data_on_one_line_is_offered() {
    let json = long_json();
    let mut ed = Ed::new("|");
    ed.run("edit.paste", json!({"text": json}));
    assert_eq!(offered(&ed.s), Some(Dialect::Json));
    assert_eq!(ed.text(), json, "nothing changes by itself");
    ed.type_(" ");
    assert_eq!(offered(&ed.s), None, "the text went on");

    // Between other text only what was pasted is laid out.
    let mut ed = Ed::new("one\n  a = |\ntwo");
    ed.run("edit.paste", json!({"text": json}));
    ed.cmd("text.beautify");
    let text = ed.text();
    assert!(text.starts_with("one\n  a = {\n") && text.ends_with("\n  }\ntwo"), "{text}");
    assert_eq!(offered(&ed.s), None);
    ed.keys("super+z");
    assert_eq!(ed.text(), format!("one\n  a = {json}\ntwo"), "back to what was pasted");

    for other in ["{\"a\":1}", &"words and more words ".repeat(20)] {
        ed.run("edit.paste", json!({"text": other}));
        assert_eq!(offered(&ed.s), None, "{other}");
    }
}

#[test]
fn an_opened_file_on_one_line_is_offered_and_does_not_change_by_itself() {
    let mut ed = Ed::new("|");
    let dir = tempfile::tempdir().unwrap();
    let json = long_json();
    let file = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    for (name, text, dialect) in [
        ("a.json", json.clone(), Some(Dialect::Json)),
        ("b.txt", json.replace("[1,2]", "None"), Some(Dialect::Python)),
        ("c", json.replace("[1,2]", "undefined"), Some(Dialect::JavaScript)),
        ("d.jsonl", json.clone(), None),
        ("e.js", json.clone(), None),
        ("f.json", "{\n  \"a\": 1\n}\n".into(), None),
    ] {
        let path = file(name, &text);
        ed.s.open_file(&path, false).unwrap();
        assert_eq!(offered(&ed.s), dialect, "{name}");
        assert!(ed.text() == text && !ed.s.current().unwrap().1.is_dirty(), "{name}");
    }

    let mut ed = Ed::new("|");
    ed.s.project.settings.insert("beautify_data".into(), json!("always"));
    let path = file("g.json", &json);
    ed.s.open_file(&path, false).unwrap();
    assert!(ed.text().starts_with("{\n  \"k0\": [\n    1,"), "{}", ed.text());
    assert!(ed.s.current().unwrap().1.is_dirty() && std::fs::read_to_string(&path).unwrap() == json, "written only when it is saved");
}

#[test]
fn a_long_text_is_laid_out_in_the_background() {
    let line = "{\"a\":[1,2],\"b\":\"some text to make it longer\"}\n";
    let text = line.repeat(120_000);
    let mut ed = Ed::new("|");
    ed.run("edit.paste", json!({"text": text}));
    ed.cmd("text.beautify");
    assert!(ed.s.bg.beautifying && ed.text() == text);
    assert_eq!(ed.s.run("text.minify", &json!({})).unwrap_err().to_string(), "another text is being beautified");
    ed.wait(|s| !s.bg.beautifying);
    let laid = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": \"some text to make it longer\"\n}\n";
    assert!(ed.text() == laid.repeat(120_000));
    ed.cmd("text.minify").wait(|s| !s.bg.beautifying);
    assert!(ed.text() == text);
    ed.messages();

    // What is typed meanwhile is not lost.
    ed.cmd("text.beautify").type_("x").wait(|s| !s.bg.beautifying);
    assert!(ed.text() == text.clone() + "x" && ed.messages() == ["The text changed while it was being beautified, so it stays as it is"]);
}

fn file(ed: &mut Ed, dir: &tempfile::TempDir, name: &str, text: &str) {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    ed.s.open_file(&path, false).unwrap();
}

#[test]
fn code_is_laid_out_in_one_step_and_the_carets_stay() {
    let mut ed = Ed::with("javascript", "if(a){\n    foo( a,b| );\n}");
    ed.keys("super+alt+j").is("if (a) {\n    foo(a, b|);\n}");
    assert_eq!(ed.messages(), ["Beautified JavaScript"]);
    ed.keys("super+alt+j");
    assert_eq!(ed.messages(), ["It is laid out already"]);
    ed.keys("super+z").is("if(a){\n    foo( a,b| );\n}");
    // The longest line is the first one that the settings draw.
    let call = "first(argument_number_one, argument_number_two, three)\n";
    let mut ed = Ed::with("python", call);
    ed.cmd("text.beautify").is(&format!("|{call}"));
    ed.run("view.guides", json!({"columns": [50, 80]})).cmd("text.beautify");
    assert_eq!(ed.text().lines().count(), 5, "{}", ed.text());
    // Only the lines that differ are written.
    let mut ed = Ed::with("css", "a {\n  b: c;\n}\n|\nd{e:f}\n");
    ed.cmd("text.beautify").is("a {\n  b: c;\n}\n|\nd {\n  e: f;\n}\n");
}

/// Every language that the message names is known by the name it has in the editor. Where a program of
/// the computer can do it, the message names that one too.
#[test]
fn every_language_that_can_be_beautified_is_found_by_its_name() {
    for (language, text, laid, name) in [
        ("html", "<p  class=\"a\">b</p>", "<p class=\"a\">b</p>", "HTML"),
        ("css", "a{}", "a {}", "CSS"),
        ("scss", "$a:1;", "$a: 1;", "SCSS"),
        ("less", "@a:1;", "@a: 1;", "Less"),
        ("javascript", "a=1", "a = 1", "JavaScript"),
        ("jsx", "a=<b/>", "a = <b />", "JavaScript"),
        ("typescript", "let a:b", "let a: b;", "TypeScript"),
        ("tsx", "a=<b/> as c", "a = (<b />) as c", "TypeScript"),
        ("xml", "<?xml version='1.0'?><a/>", "<?xml version='1.0'?>\n<a/>", "XML"),
        ("python", "a=1", "a = 1", "Python"),
        ("c", "int  a=1;", "int a = 1;", "C"),
        ("cpp", "int  a=1;", "int a = 1;", "C++"),
        ("csharp", "int  a=1;", "int a = 1;", "C#"),
        ("java", "int  a=1;", "int a = 1;", "Java"),
        ("qsharp", "let  a=1;", "let a = 1;", "Q#"),
        ("rust", "fn  a(){}", "fn a() {}", "Rust"),
    ] {
        let mut ed = Ed::with(language, text);
        ed.cmd("text.beautify").wait(|s| !s.bg.beautifying);
        let said = ed.messages();
        assert_eq!((ed.text(), said.len()), (laid.to_string(), 1), "{language} {said:?}");
        let message = &said[0];
        assert!(*message == format!("Beautified {name}") || message.starts_with(&format!("Beautified {name} with ")), "{message}");
    }
}

#[test]
fn only_the_selected_lines_change() {
    let mut ed = Ed::with("python", "a = { 1:2 }\nif  a :\n    «b( 1 )|»\nc = [ 3 ]\n");
    ed.cmd("text.beautify").is("a = { 1:2 }\nif  a :\n    «b(1)|»\nc = [ 3 ]\n");
    let mut ed = Ed::with("xml", "<a>\n<b/>\n«<c>\n<d/>\n</c>\n|»<e/>\n</a>\n");
    ed.run("view.indentation", json!({"tabs": false, "width": 2}));
    ed.cmd("text.beautify").is("<a>\n<b/>\n  «<c>\n    <d/>\n  </c>\n|»<e/>\n</a>\n");
}

#[test]
fn code_with_a_mistake_stays_and_the_message_says_where() {
    let mut ed = Ed::with("css", "a { b: c; }\nd { e: (f; }|");
    let e = ed.s.run("text.beautify", &json!({})).unwrap_err().to_string();
    assert_eq!(e, "Not beautified: line 2, column 8: this bracket is closed by another kind of bracket");
    ed.is("a { b: c; }\nd { e: (f; }|");
    let mut ed = Ed::with("go", "a  :=  1|");
    let e = ed.s.run("text.beautify", &json!({})).unwrap_err().to_string();
    assert!(e.starts_with("Go cannot be beautified. These can: HTML, CSS,") && e.ends_with("Rust and JSON"), "{e}");
    let mut ed = Ed::with("go", "«a  :=  1|»");
    assert!(ed.s.run("text.beautify", &json!({})).unwrap_err().to_string().starts_with("Go cannot be beautified"));
    Ed::with("go", "a := «[1]|»").cmd("text.beautify").is("a := «[\n\t1\n]|»");
    // An attribute is no list of one.
    Ed::with("csharp", "«[Test]|»\nvoid  A(){}").cmd("text.beautify").wait(|s| !s.bg.beautifying).is("«[Test]|»\nvoid  A(){}");
    // Data that a program printed into a file of a language.
    Ed::with("javascript", "{'a': [1]}|").cmd("text.beautify").is("{\n\t'a': [\n\t\t1\n\t]\n}|");
}

#[test]
fn every_language_of_the_message_is_laid_out() {
    let table = [
        ("html", "HTML", "<p><b>a</b>  b</p>", "<p><b>a</b> b</p>"),
        ("scss", "SCSS", "a{b{c:$d}}", "a {\n  b {\n    c: $d;\n  }\n}"),
        ("less", "Less", "a{b{c:@d}}", "a {\n  b {\n    c: @d;\n  }\n}"),
        ("jsx", "JavaScript", "let a=<b  c={1}/>", "let a = <b c={1} />;"),
        ("typescript", "TypeScript", "let a:number=1", "let a: number = 1;"),
        ("tsx", "TypeScript", "let a:B=<b  c={1}/>", "let a: B = <b c={1} />;"),
        // A program may do these, where there is one. Blanks at the end of a line are nobody's style.
        ("c", "C", "int a;  \n", "int a;\n"),
        ("cpp", "C++", "int a;  \n", "int a;\n"),
        ("java", "Java", "int a;  \n", "int a;\n"),
        ("qsharp", "Q#", "let a = 1;  \n", "let a = 1;\n"),
        ("rust", "Rust", "fn a() {}  \n", "fn a() {}\n"),
    ];
    for (key, name, before, after) in table {
        let mut ed = Ed::with(key, before);
        ed.cmd("text.beautify").wait(|s| !s.bg.beautifying);
        assert_eq!(ed.text(), after, "{key}");
        let said = ed.messages().concat();
        assert!(said == format!("Beautified {name}") || said.starts_with(&format!("Beautified {name} with ")), "{said}");
    }
}

#[test]
fn programs_and_long_texts_run_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = Ed::new("|");
    file(&mut ed, &dir, "a.cs", "class A\r\n{\r\nint  a=1;\r\n}");
    ed.cmd("text.beautify");
    assert!(ed.s.bg.beautifying);
    ed.wait(|s| !s.bg.beautifying);
    let text = ed.text();
    assert!(text.starts_with("class A\n{\n    int a = 1;") && !text.ends_with('\n'), "{text}");
    assert!(ed.messages().iter().any(|m| m.starts_with("Beautified C#")));
    // A caret that went on meanwhile is not taken back, and what is typed is not lost.
    let long = "a { b: c }\n".repeat(20_000);
    file(&mut ed, &dir, "a.css", &long);
    ed.cmd("text.beautify").keys("super+down").wait(|s| !s.bg.beautifying);
    let text = ed.text();
    assert!(text.len() > long.len() && ed.s.current().unwrap().0.sels.newest().head == text.len());
    ed.messages();
    ed.cmd("edit.undo").cmd("text.beautify").type_("x").wait(|s| !s.bg.beautifying);
    assert!(ed.text().len() == long.len() + 1 && ed.messages() == ["The text changed while it was being beautified, so it stays as it is"]);
}
