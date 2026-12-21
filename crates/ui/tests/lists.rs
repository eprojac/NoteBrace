//! The lists over the text: commands and files, completions, and where a name is defined.
mod common;

use common::{Win, main_key, with_main};
use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use notebrace_engine::request::PaletteKind;
use serde_json::json;

fn files() -> Win {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n"), ("three.txt", "3\n")]);
    w.open("one.txt");
    w
}

fn chosen(w: &mut Win) -> usize {
    w.s().palette.as_ref().unwrap().selected
}

#[test]
fn the_keys_go_through_the_list() {
    let mut w = files();
    w.run("tools.commands", json!({}));
    let last = w.s().palette.as_ref().unwrap().items.len() - 1;
    for (keys, at) in [("down", 1), ("down pagedown", 12), ("up", 11), ("pageup", 1), ("pageup", 0)] {
        w.press(keys);
        assert_eq!(chosen(&mut w), at, "{keys}");
    }
    for _ in 0..last / 10 + 1 {
        w.press("pagedown");
    }
    assert_eq!(chosen(&mut w), last, "and no further");
}

#[test]
fn a_file_of_the_list_is_opened_in_four_ways() {
    let open = |w: &mut Win| {
        w.run("go.byName", json!({}));
        w.type_("two");
    };
    let state = |w: &mut Win| (w.text(), w.s().tabs().count(), w.s().groups[0].shown.len(), w.s().palette.is_some());
    for (keys, expected) in [
        ("enter".to_owned(), ("2\n".to_owned(), 2, 1, false)),
        (with_main("enter"), ("2\n".into(), 2, 2, false)),
        ("shift+enter".into(), ("2\n".into(), 2, 2, false)),
        // Instead of the tab in front.
        ("alt+enter".into(), ("2\n".into(), 1, 1, false)),
        // And the list stays, to open more.
        ("right".into(), ("2\n".into(), 2, 1, true)),
    ] {
        let mut w = files();
        open(&mut w);
        w.press(&keys);
        assert_eq!(state(&mut w), expected, "{keys}");
    }
    // Inside of what is typed the arrow only moves the caret.
    let mut w = files();
    open(&mut w);
    w.press("left right");
    assert_eq!(w.s().palette.as_ref().unwrap().query, "two");
    w.press("escape");
    assert_eq!(state(&mut w), ("1\n".into(), 1, 1, false));
}

#[test]
fn an_entry_is_taken_with_a_click() {
    for (held, beside) in [(Modifiers::NONE, 1), (main_key(), 2)] {
        let mut w = files();
        w.run("go.byName", json!({}));
        w.type_("t");
        let at = w.written().into_iter().rfind(|t| t.text == "three.txt").unwrap().rect.center();
        w.click_with(at, PointerButton::Primary, held);
        assert!(w.s().palette.is_none());
        assert_eq!((w.text().as_str(), w.s().groups[0].shown.len()), ("3\n", beside));
    }
    let mut w = files();
    w.run("view.language", json!({}));
    assert_eq!(w.s().palette.as_ref().map(|p| p.kind.clone()), Some(PaletteKind::Language));
    w.click(pos2(900.0, 700.0));
    assert!(w.s().palette.is_none(), "a click elsewhere closes it");
}

#[test]
fn a_completion_is_taken_with_a_click() {
    let words: String = (0..30).map(|i| format!("alpha{i:02}\n")).collect();
    let mut w = Win::on("a.txt", &words);
    w.run("caret.moveTo", json!({"to": "fileEnd"}));
    w.type_("alp");
    w.run("tools.suggest", json!({}));
    let first = w.s().completion.as_ref().unwrap().shown[0].item.label.clone();
    let at = w.written().into_iter().rfind(|t| t.text == first).unwrap().rect.center();
    // The wheel turns the list under the pointer and not the text.
    let row = w.current().0.scroll_row;
    w.wheel(at, vec2(0.0, 25.0));
    assert_eq!(w.current().0.scroll_row, row);
    let third = w.s().completion.as_ref().unwrap().shown[2].item.label.clone();
    w.pick(&third);
    assert!(w.s().completion.is_none());
    assert!(w.text().ends_with(&format!("\n{third}")), "{third} and {}", w.text());
}

const MAIN: &str = "// target is not a name here\nfn main() {\n    target();\n    other();\n    unknown();\n}\n";

/// A window on a file that calls functions of others, with their names known.
fn names() -> Win {
    let mut w = Win::project(&[("main.rs", MAIN), ("one.rs", "pub fn target() {}\n"), ("two.rs", "fn other() {}\nmod a {\n    fn other() {}\n}\n")]);
    w.open("main.rs");
    w.until("the names are read", |s| s.bg.symbols.progress() == (3, 3));
    w
}

/// Rests the pointer there for as long as it takes, and tells whether the list opened.
fn rest(w: &mut Win, at: Pos2) -> bool {
    w.hover(at);
    w.steps(4);
    w.s().popup
}

#[test]
fn resting_on_a_name_tells_where_it_is_defined() {
    let mut w = names();
    let (target, other, unknown, comment) = (w.at(2, 6.5), w.at(3, 6.5), w.at(4, 6.5), w.at(0, 5.5));
    assert!(!rest(&mut w, unknown) && !rest(&mut w, comment));
    assert!(rest(&mut w, other));
    assert!(w.shows("other is defined in 2 places"));
    // It stays while the pointer is on the way to it, and goes when the pointer does.
    w.hover(other + vec2(5.0, 12.0));
    assert!(w.s().popup);
    w.hover(pos2(1000.0, 600.0));
    assert!(!w.s().popup);
    for leave in ["a key", "the wheel", "a click"] {
        assert!(rest(&mut w, other), "{leave}");
        match leave {
            "a key" => w.press("down"),
            "the wheel" => w.wheel(other, vec2(0.0, 1.0)),
            _ => w.button(other, PointerButton::Primary, true, Modifiers::NONE),
        }
        assert!(!w.s().popup, "{leave}");
        w.button(other, PointerButton::Primary, false, Modifiers::NONE);
        w.hover(pos2(1000.0, 600.0));
    }
    // The wheel brings another text under the pointer, and nobody asked about that.
    w.send(Event::PointerMoved(other));
    w.send(common::wheel(vec2(0.0, 1.0)));
    w.steps(6);
    assert!(!w.s().popup);
    // A click on a place goes there.
    assert!(rest(&mut w, target));
    let title = w.sign("target is defined in 1 place").rect;
    let place = title.left_bottom() + vec2(20.0, 18.0);
    w.hover(place);
    w.click(place);
    assert_eq!(w.marked(), "pub fn |target() {}\n");
    assert!(!w.s().popup);
    w.type_("my_");
    assert_eq!(w.text(), "pub fn my_target() {}\n", "and the text has the keyboard");
}

#[test]
fn resting_tells_nothing_when_it_is_switched_off() {
    let mut w = names();
    w.set("hover_shows_definitions", json!(false));
    let at = w.at(2, 6.5);
    assert!(!rest(&mut w, at));
}

/// The offer to lay out data on one line stands in a corner of its text, and only where it has room.
#[test]
fn a_small_text_area_gets_no_offer() {
    let data = format!("{{{}\"z\":1}}", (0..20).map(|i| format!("\"k{i}\":[1,2],")).collect::<String>());
    for (size, there) in [(vec2(900.0, 500.0), true), (vec2(400.0, 300.0), false)] {
        let mut w = Win::sized(size, 1.0).with_files(&[("a.json", &data)]);
        w.open("a.json");
        let view = w.s().active_view().unwrap();
        assert!(w.s().offer(view).is_some());
        assert_eq!(w.shows("Beautify"), there, "{size}");
    }
}

/// What has no room is left out, and the name ends in dots.
#[test]
fn a_long_name_leaves_no_room_for_the_rest() {
    let long = format!("a_function_{}", "with_a_long_name_".repeat(12));
    let mut w = Win::on("a.rs", &format!("fn short() {{}}\nfn {long}() {{}}\n"));
    w.run("go.symbolInProject", json!({}));
    w.type_("o");
    w.until("both are found", |s| s.palette.as_ref().is_some_and(|p| p.items.len() == 2));
    assert!(w.shows("short") && w.shows("a.rs:1") && !w.shows(&long) && !w.shows("a.rs:2"));
}
