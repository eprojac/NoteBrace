//! What the text area draws. It is told from what a pass hands over to be painted.
mod common;

use common::Win;
use egui::{Modifiers, PointerButton, pos2, vec2};
use notebrace_config::scheme;
use notebrace_text::{Sel, Selections};
use serde_json::{Value, json};

const CODE: &str = "fn main() {\n\tlet  wide = (1, 2);\n    if wide {\n        call(wide); // and so foorth\n    }\n}\n\nfn next() {}\n";

/// A window in which only what is changed looks different.
fn calm(name: &str, text: &str) -> Win {
    let mut w = Win::on(name, text);
    w.calm();
    w
}

fn select(w: &mut Win, sels: Vec<Sel>) {
    let id = w.s().active_view().unwrap();
    let newest = sels.len() - 1;
    w.s().set_sels(id, Selections::with_newest(sels, newest), None);
    w.steps(2);
}

#[test]
fn every_setting_of_the_look_is_seen() {
    let mut w = calm("a.rs", CODE);
    let bracket = CODE.find("(1").unwrap();
    select(&mut w, vec![Sel::new(0, 7), Sel::caret(bracket)]);
    let cases: Vec<(&str, Vec<Value>)> = vec![
        ("line_numbers", vec![json!(false)]),
        ("count_from_caret", vec![json!(true)]),
        ("strong_caret_number", vec![json!(false)]),
        ("tint_caret_line", vec![json!(false)]),
        ("show_gutter", vec![json!(false)]),
        ("fold_arrows_on_hover", vec![json!(false)]),
        ("column_guides", vec![json!([20]), json!([20, 40])]),
        ("visible_blanks", vec![json!("always"), json!("never")]),
        ("indent_lines", vec![json!([]), json!(["current"])]),
        ("minimap", vec![json!(false)]),
        ("minimap_outline", vec![json!(true)]),
        ("mark_brackets", vec![json!(false)]),
        ("caret_thick", vec![json!(true)]),
        ("caret_block", vec![json!(true)]),
        ("ligatures", vec![json!(true)]),
        ("text_margin", vec![json!(40)]),
        ("text_size", vec![json!(20)]),
        ("space_above_lines", vec![json!(5)]),
        ("check_spelling", vec![json!(true)]),
    ];
    let before = w.drawn();
    for (setting, values) in cases {
        let usual = w.s().settings().get(setting).unwrap();
        for value in values {
            w.set(setting, value.clone());
            w.steps(2);
            assert!(w.drawn() != before, "{setting} {value} looks the same");
        }
        w.set(setting, usual);
        w.steps(2);
        assert!(w.drawn() == before, "{setting} does not go back");
    }
    // Typing over text has the wide caret too.
    w.run("view.overwrite", json!({}));
    assert!(w.drawn() != before);
}

#[test]
fn the_tag_that_belongs_to_the_one_at_the_caret_is_marked() {
    let mut w = calm("a.html", "<ul>\n  <li>one</li>\n</ul>\n");
    select(&mut w, vec![Sel::caret(2)]);
    let marked = w.drawn();
    w.set("mark_tags", json!(false));
    w.steps(1);
    assert!(w.drawn() != marked);
}

/// A scheme can give a part of the code a ground of its own, and the gutter another one.
#[test]
fn grounds_of_a_scheme_are_painted() {
    let mut w = calm("a.rs", "// one two\nfn main() {}\n");
    let own = |name: &str, more: &str, rules: &str| {
        let text = format!(r##"{{"name": "{name}", "kind": "dark", "colors": {{"bg": "#101010", "fg": "#e0e0e0"{more}}}, "rules": [{rules}]}}"##);
        scheme::parse(&text).unwrap()
    };
    let schemes = [
        own("plain", "", ""),
        own("gutter", r##", "gutter_background": "#203040""##, ""),
        own("comments", "", r##"{"scope": "comment", "background": "#405060"}"##),
    ];
    w.s().prefs.schemes.extend(schemes);
    let mut filled = |name: &str| {
        w.run("view.theme", json!({"id": name, "preview": true}));
        w.steps(1);
        w.filled()
    };
    let (gutter, comment) = (egui::Color32::from_rgb(0x20, 0x30, 0x40), egui::Color32::from_rgb(0x40, 0x50, 0x60));
    assert!(filled("plain").iter().all(|(color, _)| *color != gutter && *color != comment));
    assert_eq!(filled("gutter").iter().filter(|(color, _)| *color == gutter).count(), 1);
    // The whole comment is one stretch, not one for each letter.
    let grounds: Vec<_> = filled("comments").into_iter().filter(|(color, _)| *color == comment).collect();
    assert_eq!(grounds.len(), 1);
    assert!(grounds[0].1.width() > grounds[0].1.height() * 3.0);
}

/// The font has one weight: what is bold is drawn a second time, a little beside the first.
#[test]
fn bold_code_is_drawn_twice() {
    let mut w = calm("a.rs", "// bold or not\nmain();\n");
    for (bold, times) in [(false, 1), (true, 2)] {
        let rule = format!(r#"{{"scope": "comment", "bold": {bold}}}"#);
        let colors = r##"{"bg": "#101010", "fg": "#e0e0e0"}"##;
        let text = format!(r#"{{"name": "bold {bold}", "kind": "dark", "colors": {colors}, "rules": [{rule}]}}"#);
        let own = scheme::parse(&text).unwrap();
        let id = own.id.clone();
        w.s().prefs.schemes.push(own);
        w.run("view.theme", json!({"id": id, "preview": true}));
        w.steps(1);
        let places = |text: &str| -> Vec<f32> { w.written().iter().filter(|t| t.text == text).map(|t| t.rect.left()).collect() };
        let comment = places("// bold or not");
        assert_eq!((comment.len(), places("main();").len()), (times, 1));
        assert!(comment.windows(2).all(|two| (0.1..1.0).contains(&(two[1] - two[0]))), "{comment:?}");
    }
}

#[test]
fn errors_stand_beside_their_lines_when_there_is_room() {
    let long = "word ".repeat(60);
    let mut w = Win::project(&[("a.txt", &format!("one\ntwo {long}\nthree\n"))]);
    let (file, built) = (w.root.join("a.txt"), w.root.join("built.txt"));
    let wrong = ["1:1: this is wrong", "2:1: there is no room for this", "3:2: so is this"].map(|line| format!("{}:{line}\n", file.display()));
    std::fs::write(&built, wrong.concat()).unwrap();
    w.open("a.txt");
    w.set("wrap_lines", json!(false));
    let show = if cfg!(windows) { "type" } else { "cat" };
    let build = json!({"name": "Check", "shell": format!("{show} \"{}\"", built.display()), "problem_pattern": "^(.+?):(\\d+):(\\d+): (.*)$"});
    w.s().project.builds = vec![serde_json::from_value(build).unwrap()];
    w.run("tools.build", json!({}));
    w.until("the build ends", |s| s.bg.build.is_none() && s.bg.problems.len() == 3);
    let beside = |w: &Win| ["this is wrong", "there is no room for this", "so is this"].map(|text| w.shows(text));
    w.run("view.closePanel", json!({}));
    assert_eq!(beside(&w), [true, false, true]);
    w.set("errors_beside_lines", json!(false));
    assert_eq!(beside(&w), [false; 3]);
}

#[test]
fn changed_lines_open_their_old_text_with_a_click() {
    let mut w = calm("a.txt", "one\ntwo\nthree\nfour\n");
    let delete = |w: &mut Win, row: usize| {
        w.run("go.line", json!({"line": row + 1}));
        w.run("lines.delete", json!({}));
    };
    let hunks = |w: &mut Win, at: &[usize]| {
        let at = at.to_vec();
        w.until("the changes are known", move |s| s.current().is_ok_and(|(_, d)| d.hunks.iter().map(|h| h.new.start).eq(at.clone())));
    };
    // How many marks there are for lines that say something else, and how many for lines that are gone.
    let marks = |w: &mut Win| {
        let scheme = w.s().prefs.scheme(true);
        let [other, gone] = [scheme.diff_modified, scheme.diff_deleted].map(|c| egui::Color32::from_rgba_unmultiplied(c.0, c.1, c.2, c.3));
        let between = w.drawn().iter().filter(|s| matches!(&s.shape, egui::Shape::Path(p) if p.fill == gone)).count();
        (w.filled().iter().filter(|(fill, _)| *fill == other).count(), between)
    };
    assert_eq!(marks(&mut w), (0, 0));
    // Gone in the middle: the mark is between the lines, and beside the line after it.
    delete(&mut w, 1);
    hunks(&mut w, &[1]);
    assert_eq!(marks(&mut w), (0, 1));
    assert!(!w.shows("two"));
    let mark = w.at(1, 0.0) - vec2(8.0, 0.0);
    w.click(mark);
    assert!(w.shows("two"));
    assert_eq!(w.text(), "one\nthree\nfour\n");
    let mark = w.at(1, 0.0) - vec2(8.0, 0.0);
    w.click(mark);
    assert!(!w.shows("two"));
    // On a line without a change nothing opens.
    let plain = w.at(0, 0.0) - vec2(8.0, 0.0);
    w.click(plain);
    assert!(w.current().0.open_hunks.is_empty());
    w.run("edit.undo", json!({}));
    hunks(&mut w, &[]);

    // Gone at the end: the mark is after the last line. And then one that says something else.
    delete(&mut w, 3);
    hunks(&mut w, &[3]);
    assert_eq!(marks(&mut w), (0, 1));
    w.run("edit.undo", json!({}));
    w.run("go.line", json!({"line": 1}));
    w.type_("not ");
    hunks(&mut w, &[0]);
    assert_eq!(marks(&mut w), (1, 0));
    let mark = w.at(0, 0.0) - vec2(8.0, 0.0);
    w.click(mark);
    assert!(w.shows("one") && w.shows("not one"));
}

#[test]
fn bookmarks_are_set_in_the_gutter() {
    let mut w = calm("a.txt", "one\ntwo\n");
    let before = w.drawn();
    let at = pos2(232.0 + 7.0, w.at(1, 0.0).y);
    w.click(at);
    assert_eq!(w.current().0.bookmarks, [4]);
    w.hover(pos2(900.0, 700.0));
    assert!(w.drawn() != before);
    w.click(at);
    assert!(w.current().0.bookmarks.is_empty());
    // The right button is for the menu.
    w.click_with(at, PointerButton::Secondary, Modifiers::NONE);
    assert!(w.current().0.bookmarks.is_empty());
}

/// The window of an input method goes where the caret is, when that shows.
#[test]
fn a_caret_out_of_sight_is_not_drawn() {
    let lines: String = (0..300).map(|i| format!("line {i}\n")).collect();
    let mut w = calm("a.txt", &lines);
    let place = |w: &Win| w.h.output().platform_output.ime.as_ref().map(|ime| ime.cursor_rect);
    assert!(place(&w).is_some());
    // The other end of the selection is far below.
    select(&mut w, vec![Sel::new(5, lines.len())]);
    assert_eq!(place(&w), None);
    w.run("go.line", json!({"line": 150}));
    w.run("go.centre", json!({}));
    let middle = w.at(149, 0.0).y;
    assert!((middle - 400.0).abs() < 40.0, "the line is in the middle of the window, at {middle}");
    // Among the folded lines the caret stands on the line that shows.
    let start = lines.find("line 150").unwrap();
    let view = w.s().active_view().unwrap();
    w.s().view_mut(view).unwrap().folds.push(start - 1..start + 8);
    select(&mut w, vec![Sel::caret(start + 3)]);
    assert!(place(&w).is_some_and(|r| (r.center().y - middle).abs() < 2.0));
}

#[test]
fn what_is_far_to_the_side_is_left_out() {
    let words = "word ".repeat(2000);
    let mut w = calm("a.txt", &format!("{words}\nshort\n"));
    w.set("wrap_lines", json!(false));
    select(&mut w, vec![Sel::new(0, 4), Sel::caret(9000), Sel::caret(2)]);
    let here = w.drawn();
    // The word at the caret is marked where it shows, and no mark is drawn for the 1900 others.
    assert!(here.len() < 2000, "{}", here.len());
    w.run("caret.moveTo", json!({"to": "lineEnd"}));
    assert!(w.current().0.scroll_x > 10_000.0);
    w.press("left left left");
    let was = w.current().0.scroll_x;
    w.press("right");
    assert_eq!(w.current().0.scroll_x, was, "a caret well inside the window moves nothing");
}

/// All of a long text is coloured at once only as far as there is time, and the rest as it comes.
#[test]
fn colours_catch_up_after_a_jump_to_the_end() {
    let text = format!("{}/* the end */\n", "fn name(a: &str) -> usize { a.len() + 1 } // what it does\n".repeat(60_000));
    let mut w = calm("a.rs", &text);
    w.run("caret.moveTo", json!({"to": "fileEnd"}));
    w.run("go.line", json!({"line": 60_001}));
    let comment = |w: &Win| w.written().iter().find(|t| t.text.contains("the end")).map(|t| t.color);
    let plain = comment(&w);
    w.until("the end has its colours", |s| s.current().is_ok_and(|(_, d)| d.highlighter.valid_to() >= 60_000));
    w.steps(2);
    assert_ne!(comment(&w), plain);
}
