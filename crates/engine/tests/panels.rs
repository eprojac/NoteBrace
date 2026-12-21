//! The options of the Find panels, how far they reach, and what they say when there is nothing to do.
mod common;

use common::{Ed, folder};
use notebrace_engine::find::{MARKED, SELECTED};
use notebrace_engine::{Request, ViewId};
use serde_json::json;

fn set(ed: &mut Ed, pattern: &str) {
    ed.run("find.set", json!({"pattern": pattern}));
}

#[test]
fn every_option_is_switched_by_its_name() {
    let mut ed = Ed::new("|Aa aa");
    let state = |ed: &Ed| {
        let (f, o) = (&ed.s.find, &ed.s.find.options);
        [o.regex, o.case_sensitive, o.whole_word, o.preserve_case, f.wrap, f.highlight, f.context]
    };
    for (i, name) in ["regex", "case", "word", "preserveCase", "wrap", "highlight", "context"].into_iter().enumerate() {
        let mut wanted = state(&ed);
        wanted[i] = !wanted[i];
        assert_eq!(state(ed.run("find.toggle", json!({"option": name}))), wanted, "{name}");
        wanted[i] = !wanted[i];
        assert_eq!(state(ed.run("find.set", json!({name: wanted[i]}))), wanted, "{name}");
    }
    assert_eq!(ed.refused("find.toggle", json!({"option": "colour"})), "bad parameters: there is no option `colour`");
    // With the marks on, an option counts at once.
    ed.run("find.show", json!({"panel": "replace", "where": "src"}));
    set(&mut ed, "aa");
    let view = ed.view();
    assert_eq!((ed.s.match_position(view).1, ed.s.find.filter.as_str()), (2, "src"));
    ed.run("find.toggle", json!({"option": "case"}));
    assert_eq!(ed.s.match_position(view).1, 1);
    // Limited to a selection without one, it looks at everything.
    let mut none = Ed::empty();
    none.run("find.toggle", json!({"option": "selection"}));
    assert!(none.s.find.in_selection);
}

#[test]
fn a_pattern_that_is_wrong_or_empty_is_refused() {
    let mut ed = Ed::new("|one");
    for id in ["find.next", "find.replaceNext", "find.replaceAll", "find.selectAll"] {
        ed.s.find.pattern.clear();
        assert_eq!(ed.refused(id, json!({})), "nothing to find yet", "{id}");
        let view = ed.view();
        assert!(ed.s.find_step(view, true).is_err_and(|e| e == "nothing to find yet"));
    }
    ed.run("find.show", json!({"panel": "find"}));
    let why = ed.refused("find.set", json!({"pattern": "(", "regex": true}));
    assert!(!why.is_empty());
    for id in ["find.next", "find.replaceNext", "find.replaceAll", "find.selectAll"] {
        assert_eq!(ed.refused(id, json!({})), why, "{id}");
    }
    assert_eq!(ed.refused("find.show", json!({"panel": "quick"})), "bad parameters: there is no panel `quick`");
    let mut ed = Ed::new("| ");
    assert_eq!(ed.refused("find.useSelection", json!({})), "there is no word at the caret");
    // What is hidden in the text would show in the field.
    let mut ed = Ed::with("ini", "password=hunter2|\n");
    assert_eq!(ed.cmd("find.useSelection").s.find.pattern, "hunter2");
    ed.set("hide_secrets", json!(true));
    assert_eq!(ed.refused("find.useSelection", json!({})), "there is no word at the caret");
}

#[test]
fn a_search_within_lines_goes_round_in_them() {
    let mut ed = Ed::new("a\n«a b a\na|»\na");
    ed.set("find_inside_selected_lines", json!(true)).run("find.show", json!({"panel": "find"}));
    assert!(ed.s.find.in_selection);
    set(&mut ed, "a");
    let view = ed.view();
    assert_eq!(ed.s.match_position(view).1, 3);
    for after in ["a\na b a\n«a|»\na", "a\na b «a|»\na\na", "a\n«a|» b a\na\na", "a\na b a\n«a|»\na"] {
        ed.cmd("find.previous").is(after);
    }
    ed.cmd("find.next").is("a\n«a|» b a\na\na").s.find.wrap = false;
    assert_eq!(ed.refused("find.previous", json!({})), "no match");
}

#[test]
fn empty_matches_are_gone_through_one_by_one() {
    let mut ed = Ed::new("|a\nb\nc");
    ed.run("find.set", json!({"pattern": "^", "regex": true}));
    for after in ["a\n|b\nc", "a\nb\n|c", "|a\nb\nc"] {
        ed.cmd("find.next").is(after);
    }
    set(&mut ed, "$");
    for after in ["a|\nb\nc", "a\nb|\nc", "a\nb\nc|", "a|\nb\nc"] {
        ed.cmd("find.next").is(after);
    }
    assert_eq!(ed.messages().iter().filter(|m| *m == "Found from the top").count(), 2);
}

#[test]
fn the_start_of_a_line_is_a_match_that_the_next_search_leaves() {
    let mut ed = Ed::new("|a\nb");
    ed.cmd("find.show").run("find.set", json!({"regex": true}));
    set(&mut ed, "(?m)^");
    for then in ["a\n|b", "|a\nb", "a\n|b"] {
        ed.cmd("find.next").is(then);
    }
    // The only one there is stays where it is.
    let mut one = Ed::new("|a");
    one.run("find.set", json!({"regex": true, "pattern": "^"})).cmd("find.next").is("|a").cmd("find.previous").is("|a");
    // At the end of the text it goes on from the top, unless the search does not go round.
    set(&mut ed, "$");
    ed.keys("super+down").cmd("find.next").is("a|\nb").keys("super+down").run("find.set", json!({"wrap": false}));
    assert_eq!(ed.refused("find.next", json!({})), "no match");
    ed.is("a\nb|");
    // Within the lines that are selected as well.
    let mut ed = Ed::new("a\n«b\nc|»\nd");
    ed.run("find.set", json!({"regex": true, "pattern": "^", "wrap": true})).run("find.toggle", json!({"option": "selection"}));
    for (command, then) in [
        ("find.previous", "a\nb\n|c\nd"),
        ("find.previous", "a\n|b\nc\nd"),
        ("find.previous", "a\nb\n|c\nd"),
        ("find.next", "a\n|b\nc\nd"),
        ("find.next", "a\nb\n|c\nd"),
    ] {
        ed.cmd(command).is(then);
    }
}

#[test]
fn more_matches_than_are_counted_are_marked_where_one_looks() {
    let mut ed = Ed::new("|");
    let id = ed.view();
    ed.run("text.insert", json!({"characters": "ab ".repeat(MARKED + 1000)})).run("find.show", json!({"panel": "find"}));
    set(&mut ed, "a");
    assert_eq!(ed.s.match_position(id).1, MARKED);
    let end = 3 * (MARKED + 1000);
    let last: Vec<_> = (1..=10).rev().map(|i| end - 3 * i..end - 3 * i + 1).collect();
    assert!(ed.s.marks(id, end - 30..end).ends_with(&last));
    assert_eq!(ed.s.marks(id, 0..7), [0..1, 3..4, 6..7]);
    ed.s.find.pattern = "(".into();
    ed.s.find.options.regex = true;
    assert!(ed.s.marks(id, end - 30..end).is_empty(), "a pattern that is being typed");
    ed.s.find.highlight = false;
    assert!(ed.s.marks(id, 0..7).is_empty());
    // Parts of it, where the first has more than are counted.
    let mut ed = Ed::new(&format!("«{}|»\na\n«a|»", "a".repeat(MARKED + 5)));
    ed.run("find.show", json!({"panel": "find"})).run("find.toggle", json!({"option": "selection"}));
    set(&mut ed, "a");
    assert_eq!(ed.s.match_position(ed.view()).1, MARKED);
}

#[test]
fn a_million_carets_are_too_many() {
    let mut ed = Ed::new(&format!("|{}", "a".repeat(SELECTED + 1)));
    set(&mut ed, "a");
    assert_eq!(ed.refused("find.selectAll", json!({})), "there are over a million matches, too many to select");
    let mut ed = Ed::new("|a b a");
    ed.run("find.show", json!({"panel": "find"}));
    set(&mut ed, "a");
    ed.cmd("find.selectAll").is("«a|» b «a|»");
    assert_eq!((ed.s.panel, ed.messages()), (None, vec!["2 matches".to_owned()]));
}

#[test]
fn enter_in_the_field_stays_at_what_typing_found() {
    let mut ed = Ed::new("|x a b a");
    ed.run("find.show", json!({"panel": "live"})).run("find.set", json!({"pattern": "a", "go": true})).is("x «a|» b a");
    ed.run("find.next", json!({"stay": true})).is("x «a|» b a");
    assert_eq!(ed.s.panel, None);
    // When the caret went elsewhere, Enter goes to the next one and closes as well.
    ed.run("find.show", json!({"panel": "live"})).run("find.set", json!({"pattern": "a", "go": true}));
    ed.keys("super+right").run("find.next", json!({"stay": true})).is("x «a|» b a");
    assert_eq!(ed.s.panel, None);
}

#[test]
fn a_search_in_files_can_be_stopped_and_its_results_lead_to_their_lines() {
    let (_dir, root) = folder(&[("a.txt", "one\ntwo\n"), ("b.txt", "two\n")]);
    let mut ed = Ed::empty();
    assert_eq!(ed.refused("find.inFiles", json!({})), "nothing to find yet");
    ed.s.find.pattern = "two".into();
    assert_eq!(ed.refused("find.inFiles", json!({})), "open a folder, or say where to look");
    ed.run("file.openFolder", json!({"path": root}));
    assert_eq!(ed.refused("find.cancel", json!({})), "no search is running");
    ed.cmd("find.inFiles").cmd("find.cancel");
    ed.wait(|s| !s.bg.is_searching());
    assert!(ed.text().contains("two"), "{}", ed.text());
    ed.cmd("find.inFiles");
    ed.wait(|s| !s.bg.is_searching());
    let results = ed.view();
    assert_eq!(ed.refused("find.openResult", json!({})), "there is no result on this line");
    let lines = ed.text().lines().filter(|l| l.ends_with(" two")).count();
    assert!(lines >= 2, "{}", ed.text());
    let last = ed.text().rfind(" two").unwrap();
    ed.s.set_sels(results, notebrace_text::Selections::caret(last), None);
    ed.asked();
    ed.run("find.openResult", json!({"beside": true}));
    assert!(ed.s.current().unwrap().1.path == Some(root.join("b.txt")) && ed.asked() == [Request::FocusEditor]);
    let shown: Vec<ViewId> = ed.s.groups[0].shown.clone();
    assert!(shown.len() == 2 && shown.contains(&results), "the list stays in sight");
    ed.s.activate(results);
    ed.cmd("find.openResult");
    assert_ne!(ed.view(), results);
}

#[test]
fn where_to_look_is_written_with_words_too() {
    let (_dir, root) = folder(&[("a.txt", "two\n"), ("b.txt", "two\n"), ("sub/c.txt", "two\n")]);
    let mut ed = Ed::empty();
    ed.run("file.openFolder", json!({"path": root}));
    ed.s.find.pattern = "two".into();
    ed.s.find.filter = "@this".into();
    assert_eq!(ed.refused("find.inFiles", json!({})), "the current text has no file");
    ed.cmd("file.new");
    assert_eq!(ed.refused("find.inFiles", json!({})), "the current text has no file");
    ed.run("file.open", json!({"path": root.join("a.txt")})).run("file.open", json!({"path": root.join("b.txt")}));
    for (filter, found) in
        [("@this", "1 match in 1 file"), ("@tabs", "2 matches in 2 files"), ("@project, sub", "1 match in 1 file"), ("", "3 matches in 3 files")]
    {
        ed.run("file.open", json!({"path": root.join("b.txt")})).messages();
        ed.run("find.set", json!({"where": filter})).cmd("find.inFiles");
        ed.wait(|s| !s.bg.is_searching());
        assert_eq!(ed.messages(), [found], "{filter}");
    }
}
