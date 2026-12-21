//! The panel of find and replace, and the one with the output of a build.
mod common;

use common::{Win, with_main};
use egui::{Modifiers, pos2, vec2};
use serde_json::json;

const TEXT: &str = "cat dog\nCat cow\ncat\n";

fn panel(name: &str) -> Win {
    let mut w = Win::on("a.txt", TEXT);
    w.run("find.show", json!({"panel": name}));
    w
}

#[test]
fn enter_replaces_where_the_replacement_is_typed() {
    let mut w = panel("replace");
    w.type_("cat");
    w.press("tab");
    w.type_("cow");
    w.press("enter");
    assert_eq!(w.text(), "cow dog\nCat cow\ncat\n");
    // The case of what is replaced can stay.
    w.click_on("Keep the case of what is replaced");
    assert!(w.s().find.options.preserve_case);
    w.press("enter");
    assert_eq!(w.text(), "cow dog\nCow cow\ncat\n");
    w.hover(pos2(1262.0, 735.0));
    w.click_on("Close panel");
    assert_eq!(w.s().panel, None);
}

#[test]
fn what_is_wrong_with_a_pattern_stands_in_its_field() {
    let mut w = panel("find");
    w.type_("ca(");
    assert!(w.shows("No match"));
    let before = w.written();
    w.click_on("Regular expression");
    let error = w.s().find.error.clone().unwrap();
    assert!(w.shows(error.lines().next().unwrap()), "{error}");
    assert!(before.iter().all(|t| t.text != error.lines().next().unwrap()));
}

#[test]
fn finding_while_typing_ends_at_the_match() {
    let mut w = panel("live");
    w.type_("cow");
    w.press("enter");
    assert_eq!(w.s().panel, None);
    assert_eq!(w.marked(), "cat dog\nCat [cow]\ncat\n");
    w.run("find.show", json!({"panel": "live"}));
    w.type_("dog");
    w.press("escape");
    assert_eq!(w.marked(), "cat dog\nCat [cow]\ncat\n", "Escape goes back");
}

#[test]
fn the_arrows_bring_back_what_was_looked_for() {
    let mut w = panel("files");
    for (pattern, place, replacement) in [("one", "src/", "first"), ("two", "*.rs", "second")] {
        w.run("find.set", json!({"pattern": pattern, "where": place, "replacement": replacement}));
        w.run("find.replaceInFiles", json!({}));
        w.until("the search ends", |s| !s.bg.is_searching());
        w.press("escape");
        w.run("find.show", json!({"panel": "files"}));
    }
    let fields = |w: &mut Win| (w.s().find.pattern.clone(), w.s().find.filter.clone(), w.s().find.replacement.clone());
    let is = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
    assert_eq!(fields(&mut w), is("two", "*.rs", "second"));
    w.press("up tab up tab up");
    assert_eq!(fields(&mut w), is("one", "src/", "first"));
    // There is nothing before the first, and after the last the field is empty.
    w.press("up");
    assert_eq!(fields(&mut w), is("one", "src/", "first"));
    w.press("down");
    assert_eq!(fields(&mut w), is("one", "src/", "second"));
    w.press("down");
    assert_eq!(fields(&mut w), is("one", "src/", ""));
    // What is typed is not in the list, and the arrow still goes to the last one that is.
    w.type_("new");
    w.press("up");
    assert_eq!(fields(&mut w), is("one", "src/", "second"));
}

#[test]
fn what_was_not_searched_stands_behind_the_place_to_look_in() {
    let mut w = Win::project(&[("a.txt", TEXT), ("b.bin", "cat\0\0\0"), ("c.pdf", "cat\n")]);
    w.run("find.show", json!({"panel": "files"}));
    w.type_("cat");
    let left_out = "Not searched: 1 file that is not text, 1 file left out by Settings > Project and Search";
    let at = |w: &Win| w.written().into_iter().rfind(|t| t.text == left_out && t.rect.top() > 600.0).map(|t| t.rect.center());
    assert!(at(&w).is_none());
    w.press("enter");
    w.until("the search ends", |s| !s.bg.is_searching());
    assert!(w.written().iter().any(|t| t.text.contains(left_out)), "also in the results");
    let place = at(&w).unwrap();
    w.hover(place);
    w.steps(60);
    assert!(w.written().iter().filter(|t| t.text == left_out).count() > 1, "all of it, where the window is narrow");
}

#[test]
fn every_match_is_selected_or_replaced_at_once() {
    let mut w = panel("find");
    w.type_("cat");
    w.press("alt+enter");
    assert_eq!(w.marked(), "[cat] dog\n[Cat] cow\n[cat]\n");
    w.type_("x");
    assert_eq!(w.text(), "x dog\nx cow\nx\n");
    let mut w = panel("replace");
    w.run("find.set", json!({"pattern": "cat", "replacement": "cow"}));
    w.press("ctrl+alt+enter");
    assert_eq!(w.text(), "cow dog\ncow cow\ncow\n");
}

#[test]
fn only_the_selected_lines_are_looked_in() {
    let mut w = Win::on("a.txt", TEXT);
    w.run("caret.set", json!({"offset": 0, "anchor": 8}));
    w.run("find.show", json!({"panel": "find"}));
    w.run("find.set", json!({"pattern": "cat"}));
    let (looked_in, other) = (w.at(0, 5.5), w.at(1, 5.5));
    let before = (w.grounds(looked_in), w.grounds(other));
    w.click_on("Only in the selection");
    assert!(w.s().find.in_selection);
    assert_eq!((w.grounds(looked_in), w.grounds(other)), (before.0 + 1, before.1), "the lines looked in have a ground of their own");
    // The field still has the keyboard.
    w.press(&with_main("a"));
    w.press("alt+enter");
    assert_eq!(w.marked(), "[cat] dog\nCat cow\ncat\n");
}

#[test]
fn the_output_is_made_higher_and_closed() {
    let mut w = Win::on("a.txt", TEXT);
    w.run("view.panel", json!({}));
    let top = w.sign("Output").rect.center().y - 13.0;
    w.drag(pos2(500.0, top), pos2(500.0, top - 100.0), Modifiers::NONE);
    let now = w.sign("Output").rect.center().y - 13.0;
    assert!((top - now - 100.0).abs() < 8.0, "{top} and {now}");
    // It leaves room for the text, however far one pulls.
    w.drag(pos2(500.0, now), pos2(500.0, now) - vec2(0.0, 600.0), Modifiers::NONE);
    assert!(w.sign("Output").rect.top() > 100.0);
    w.click_on("Close output");
    assert_eq!(w.s().panel, None);
}

#[test]
fn tab_stays_in_a_panel_with_one_field() {
    let mut w = panel("find");
    w.type_("ca");
    for key in ["tab", "shift+tab"] {
        w.press(key);
        w.type_("t");
    }
    assert_eq!(w.s().find.pattern, "catt");
}
