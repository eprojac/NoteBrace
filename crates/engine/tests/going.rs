//! Going to places: results, uses, changes, mistakes in spelling, bookmarks, and back again.
mod common;

use common::{Ed, folder};
use notebrace_engine::jobs::Source;
use notebrace_engine::tools::build::Problem;
use notebrace_engine::{Request, Session};
use serde_json::json;

#[test]
fn places_found_by_a_build_are_stepped_through_both_ways() {
    let (_dir, root) = folder(&[("a.txt", "1\n2\n3\n"), ("b.txt", "1\n2\n3\n")]);
    let mut ed = Ed::empty();
    assert_eq!(ed.refused("go.nextFound", json!({})), "nothing to step through: search or build first");
    ed.s.print("a.txt:2: wrong\nb.txt:3: wrong too\n");
    let found = |name: &str, line, output_line| Problem { path: root.join(name), line, column: 1, message: "wrong".into(), output_line };
    ed.s.bg.problems = vec![found("a.txt", 2, 0), found("b.txt", 3, 1)];
    ed.s.bg.source = Source::Build;
    let at = |ed: &Ed| {
        let (view, doc) = ed.s.current().unwrap();
        (doc.title(), doc.buffer.line_of(view.sels.newest().head) + 1)
    };
    let output = ed.s.output_view();
    let marked = |s: &Session| {
        let (view, doc) = s.pair(output).unwrap();
        doc.buffer.slice(view.sels.newest().range())
    };
    for (command, place, line) in [
        ("go.previousFound", ("b.txt", 3), "b.txt:3: wrong too"),
        ("go.previousFound", ("a.txt", 2), "a.txt:2: wrong"),
        ("go.previousFound", ("b.txt", 3), "b.txt:3: wrong too"),
        ("go.nextFound", ("a.txt", 2), "a.txt:2: wrong"),
    ] {
        ed.cmd(command);
        assert_eq!((at(&ed), marked(&ed.s).as_str()), ((place.0.to_owned(), place.1), line));
    }
    // A line of the output that is clicked.
    for (line, place) in [(1, ("b.txt", 3)), (0, ("a.txt", 2))] {
        ed.run("go.problemAt", json!({"line": line}));
        assert_eq!(at(&ed), (place.0.to_owned(), place.1));
    }
    assert_eq!(ed.refused("go.problemAt", json!({"line": 5})), "this line names no place");
    ed.s.bg.problems.clear();
    assert_eq!(ed.refused("go.nextFound", json!({})), "there are no results");
}

#[test]
fn uses_are_found_until_there_are_too_many() {
    let many = format!("{}\n", "grow grow").repeat(1100);
    let (_dir, root) = folder(&[("a.rs", &many), ("b.rs", "fn grow() { grow() }\n"), ("notes.md", "# grow\n")]);
    let mut ed = Ed::empty();
    ed.run("file.openFolder", json!({"path": root}));
    ed.wait(|s| s.bg.symbols.progress() == (3, 3));
    ed.run("file.open", json!({"path": root.join("a.rs")})).messages();
    ed.run("go.uses", json!({"symbol": "grow"}));
    assert_eq!(ed.messages(), ["There are more uses of grow than these"]);
    ed.s.palette_cancel();
    // What code defines stands before a heading of that name.
    ed.run("go.definition", json!({"symbol": "grow"}));
    let labels: Vec<String> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.detail.clone()).collect();
    assert!(labels.len() == 2 && labels[0].contains("b.rs") && labels[1].contains("notes.md"), "{labels:?}");
    ed.s.palette_cancel();
    assert_eq!(ed.refused("go.definition", json!({"symbol": "nobody"})), "nobody was not found");
    assert_eq!(Ed::new("a | b").refused("go.uses", json!({})), "there is no name at the caret");
}

#[test]
fn a_place_is_named_by_path_line_and_column() {
    let (_dir, root) = folder(&[("a.txt", "one\ntwo\n")]);
    let mut ed = Ed::new("here|");
    ed.run("go.place", json!({"path": root.join("a.txt"), "line": 2, "column": 3, "preview": true})).is("one\ntw|o\n");
    assert!(ed.s.current().unwrap().0.preview);
    ed.run("go.place", json!({"line": 1})).is("|one\ntwo\n").cmd("go.back").is("here|");
    ed.set("large_file_limit", json!(1));
    assert_eq!(ed.refused("go.symbol", json!({})), "this text is too large to list what is in it");
    assert!(ed.s.docs.values_mut().all(|d| d.symbols().is_empty() && d.known_symbols().is_empty() && d.highlight_to(1)));
}

#[test]
fn going_back_ends_after_two_hundred_places() {
    let mut ed = Ed::new(&format!("|{}", "line\n".repeat(300)));
    for line in 1..=250 {
        ed.run("go.line", json!({"line": line}));
    }
    let mut steps = 0;
    while ed.s.run("go.back", &json!({})).is_ok() {
        steps += 1;
    }
    assert_eq!(steps, 200);
    assert_eq!(ed.refused("go.back", json!({})), "no earlier place");
    ed.cmd("go.forward");
    let (view, doc) = ed.s.current().unwrap();
    assert_eq!(doc.buffer.line_of(view.sels.newest().head), 50);
}

#[test]
fn mistakes_in_spelling_are_gone_through_around_the_text() {
    let mut ed = Ed::new("teh good|\nspeling of teh\npassword=speling\n");
    ed.set("hide_secrets", json!(true));
    let id = ed.s.current().unwrap().1.id;
    while !ed.s.docs.get_mut(&id).unwrap().highlight_to(9) {}
    for after in ["teh good\n«speling|» of teh\n", "teh good\nspeling of «teh|»\n", "«teh|» good\nspeling of teh\n"] {
        ed.cmd("go.nextMisspelling");
        assert!(ed.marked().starts_with(after), "{}", ed.marked());
    }
    for after in ["teh good\nspeling of «teh|»\n", "teh good\n«speling|» of teh\n", "«teh|» good\nspeling of teh\n"] {
        ed.cmd("go.previousMisspelling");
        assert!(ed.marked().starts_with(after), "{}", ed.marked());
    }
    assert_eq!(Ed::new("all good|").refused("go.nextMisspelling", json!({})), "no misspelt words");
}

#[test]
fn changes_and_bookmarks_that_are_not_there_are_told() {
    let mut ed = Ed::new("one\ntwo|\n");
    for command in ["go.nextChange", "go.previousChange"] {
        assert_eq!(ed.refused(command, json!({})), "there are no changes");
    }
    for command in ["bookmark.next", "bookmark.previous", "bookmark.selectAll"] {
        assert_eq!(ed.refused(command, json!({})), "there is no bookmark in this text");
    }
    ed.run("bookmark.toggle", json!({"line": 0})).run("bookmark.toggle", json!({})).cmd("bookmark.selectAll").is("|one\n|two\n");
    ed.asked();
    ed.cmd("go.centre");
    assert!(ed.s.current().unwrap().0.reveal.is_some() && ed.asked() == [] as [Request; 0]);
}
