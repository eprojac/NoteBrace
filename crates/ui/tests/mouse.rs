//! The mouse in the text: dragging, the gutter, the bars and the minimap, and other buttons than the first.
mod common;

use common::{Win, main_key};
use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use notebrace_engine::DocKind;
use serde_json::json;

const LINES: &str = "one two three\nfour five six\nseven eight nine\nten eleven\n";

fn long(lines: usize) -> String {
    (0..lines).map(|i| format!("line {i}\n")).collect()
}

/// Presses and drags without letting go.
fn pull(w: &mut Win, from: Pos2, to: Pos2, modifiers: Modifiers) {
    w.hover(from);
    w.button(from, PointerButton::Primary, true, modifiers);
    w.hover(from.lerp(to, 0.5));
    w.hover(to);
}

fn let_go(w: &mut Win, at: Pos2) {
    w.button(at, PointerButton::Primary, false, Modifiers::NONE);
    w.steps(2);
}

#[test]
fn whole_words_and_lines_are_selected_both_ways() {
    let mut w = Win::on("a.txt", LINES);
    let (middle, before, after) = (w.at(1, 6.0), w.at(0, 5.0), w.at(2, 7.0));
    // Two clicks and a drag take whole words, from the word of the first click on.
    w.clicks(middle, 1);
    w.button(middle, PointerButton::Primary, true, Modifiers::NONE);
    w.hover(before);
    assert_eq!(w.marked(), "one [two three\nfour five] six\nseven eight nine\nten eleven\n");
    w.hover(after);
    assert_eq!(w.marked(), "one two three\nfour [five six\nseven eight] nine\nten eleven\n");
    let_go(&mut w, after);
    // In the gutter it is lines.
    let number = |w: &mut Win, row: usize| w.at(row, 0.0) - vec2(24.0, 0.0);
    let (second, first, third) = (number(&mut w, 1), number(&mut w, 0), number(&mut w, 2));
    w.drag(second, first, Modifiers::NONE);
    assert_eq!(w.marked(), "[one two three\nfour five six\n]seven eight nine\nten eleven\n");
    w.drag(second, third, Modifiers::NONE);
    assert_eq!(w.marked(), "one two three\n[four five six\nseven eight nine\n]ten eleven\n");
    w.click_with(first, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(w.marked(), "[one two three\nfour five six\n]seven eight nine\nten eleven\n");
}

#[test]
fn a_double_click_with_the_key_for_more_carets_adds_a_word() {
    let mut w = Win::on("a.txt", LINES);
    let (first, word) = (w.at(0, 1.0), w.at(1, 6.0));
    w.click(first);
    w.clicks_with(word, 2, main_key());
    assert_eq!(w.marked(), "o|ne two three\nfour [five] six\nseven eight nine\nten eleven\n");
}

#[test]
fn text_is_taken_out_of_the_selection() {
    let mut w = Win::on("a.txt", LINES);
    let minus = main_key() | if common::MAC { Modifiers::SHIFT } else { Modifiers::ALT };
    w.run("select.all", json!({}));
    let (a, b) = (w.at(1, 5.0), w.at(1, 9.0));
    w.drag(a, b, minus);
    assert_eq!(w.marked(), "[one two three\nfour ]five[ six\nseven eight nine\nten eleven\n]");
    // A caret goes when the pointer passes over it, and the others stay.
    let (c, d) = (w.at(3, 4.0), w.at(0, 3.0));
    w.click(d);
    w.click_with(c, PointerButton::Primary, main_key());
    let (from, to) = (w.at(3, 2.0), w.at(3, 6.0));
    w.drag(from, to, minus);
    assert_eq!(w.marked(), "one| two three\nfour five six\nseven eight nine\nten eleven\n");
    // Something is always left: there is no text without a caret.
    w.drag(a, d - vec2(20.0, 0.0), minus);
    assert_eq!(w.marked(), "one| two three\nfour five six\nseven eight nine\nten eleven\n");
}

#[test]
fn a_block_is_dragged_upwards_or_with_the_right_button() {
    let mut w = Win::on("a.txt", "abcdef\nghijkl\nmnopqr\n");
    let (a, b) = (w.at(2, 4.0), w.at(0, 1.0));
    let keys = if common::MAC { Modifiers::ALT } else { Modifiers::ALT | Modifiers::SHIFT };
    w.drag(a, b, keys);
    assert_eq!(w.marked(), "a[bcd]ef\ng[hij]kl\nm[nop]qr\n");
    w.type_("-");
    assert_eq!(w.marked(), "a-|ef\ng-|kl\nm-|qr\n");
    if common::MAC {
        return;
    }
    // Shift and the right button do the same, and then no menu opens.
    w.run("edit.undo", json!({}));
    w.hover(b);
    w.button(b, PointerButton::Secondary, true, Modifiers::SHIFT);
    w.hover(a);
    w.button(a, PointerButton::Secondary, false, Modifiers::SHIFT);
    w.steps(2);
    assert_eq!(w.marked(), "a[bcd]ef\ng[hij]kl\nm[nop]qr\n");
    assert!(!w.shows("Select All"));
}

#[test]
fn selected_text_is_moved_copied_or_left() {
    let mut w = Win::on("a.txt", "one two three\nfour\n");
    let (inside, left, end, word) = (w.at(0, 5.0), w.at(0, 4.0), w.at(1, 4.0), "one [two] three\nfour\n");
    let select = |w: &mut Win| {
        w.run("caret.set", json!({"offset": 7, "anchor": 4}));
        assert_eq!(w.marked(), word);
    };
    select(&mut w);
    // The key counts when the button is let go. Held before, it does something else on a Mac.
    pull(&mut w, inside, end, Modifiers::NONE);
    w.button(end, PointerButton::Primary, false, if common::MAC { Modifiers::ALT } else { Modifiers::CTRL });
    w.held(Modifiers::NONE);
    w.steps(2);
    assert_eq!(w.marked(), "one two three\nfour[two]\n", "with the key held it is a copy");
    w.run("edit.undo", json!({}));
    select(&mut w);
    // Dropped where it is, given up with Escape, or only clicked on, it stays.
    w.drag(inside, left, Modifiers::NONE);
    assert_eq!(w.marked(), word);
    pull(&mut w, inside, end, Modifiers::NONE);
    w.press("escape");
    let_go(&mut w, end);
    assert_eq!(w.marked(), word);
    w.click(inside);
    assert_eq!(w.marked(), "one t|wo three\nfour\n");
    // Without the setting a drag from the selected text selects.
    w.set("drag_selection", json!(false));
    select(&mut w);
    w.drag(inside, end, Modifiers::NONE);
    assert_eq!(w.marked(), "one t[wo three\nfour]\n");
}

#[test]
fn the_text_scrolls_along_with_a_drag_past_its_edge() {
    let mut w = Win::on("a.txt", &long(300));
    let from = w.at(3, 2.0);
    let below = pos2(from.x, 780.0);
    pull(&mut w, from, below, Modifiers::NONE);
    w.steps(60);
    let down = w.current().0.scroll_row;
    assert!(down > 5.0, "at row {down}");
    let end = w.current().0.sels.newest().head;
    assert!(end > 300, "the selection went along to {end}");
    // Out of the window there is no pointer, and the selection waits for it.
    w.send(Event::PointerGone);
    w.steps(3);
    assert_eq!(w.current().0.sels.newest().anchor, "line 0\nline 1\nline 2\nli".len());
    let above = pos2(from.x, 2.0);
    w.hover(above);
    w.steps(120);
    assert!(w.current().0.scroll_row < down);
    let_go(&mut w, above);
}

#[test]
fn the_bar_at_the_right_is_dragged() {
    let mut w = Win::on("a.txt", &long(1000));
    let x = 1280.0 - 5.0;
    let row = |w: &mut Win| w.current().0.scroll_row;
    // A press beside the handle brings it there, and then it goes along.
    w.drag(pos2(x, 400.0), pos2(x, 600.0), Modifiers::NONE);
    let there = row(&mut w);
    assert!((700.0..900.0).contains(&there), "at row {there}");
    // Taken hold of, it does not jump.
    w.hover(pos2(x, 600.0));
    w.button(pos2(x, 600.0), PointerButton::Primary, true, Modifiers::NONE);
    assert!((row(&mut w) - there).abs() < 2.0);
    w.hover(pos2(x, 0.0));
    assert_eq!(row(&mut w), 0.0);
    let_go(&mut w, pos2(x, 0.0));
    w.drag(pos2(x, 40.0), pos2(x, 2000.0), Modifiers::NONE);
    assert_eq!(row(&mut w), 1000.0, "the last line at the top");
}

#[test]
fn the_minimap_is_clicked_and_dragged() {
    let x = 1280.0 - 11.0 - 50.0;
    // One that fits in the window, and one that has to move along itself.
    for (lines, goes_to) in [(250, 140.0..165.0), (5000, 1900.0..2600.0)] {
        let mut w = Win::on("a.txt", &long(lines));
        let top = w.at(0, 0.0).y - 10.0;
        let row = |w: &mut Win| w.current().0.scroll_row;
        w.hover(pos2(x, top + 400.0));
        w.click(pos2(x, top + 400.0));
        let clicked = row(&mut w);
        assert!((100.0..300.0).contains(&clicked), "{lines}: the row under the pointer comes to the middle, at {clicked}");
        w.button(pos2(x, top + 600.0), PointerButton::Primary, true, Modifiers::NONE);
        let pressed = row(&mut w);
        w.steps(5);
        assert_eq!(row(&mut w), pressed, "{lines}: it stays while the button is held");
        w.button(pos2(x, top + 600.0), PointerButton::Primary, false, Modifiers::NONE);
        // What is on screen, taken hold of and pulled down.
        w.run("caret.moveTo", json!({"to": "fileStart"}));
        let hold = pos2(x, top + 20.0);
        w.hover(hold);
        w.button(hold, PointerButton::Primary, true, Modifiers::NONE);
        assert_eq!(row(&mut w), 0.0, "{lines}: it stays where it was taken hold of");
        for down in [100.0, 200.0, 300.0] {
            let before = row(&mut w);
            w.hover(hold + vec2(0.0, down));
            assert!(row(&mut w) > before, "{lines}");
        }
        assert!(goes_to.contains(&row(&mut w)), "{lines}: at {}", row(&mut w));
        w.button(hold + vec2(0.0, 300.0), PointerButton::Primary, false, Modifiers::NONE);
    }
}

#[test]
fn a_fold_opens_with_a_click_on_its_marker() {
    let mut w = Win::on("a.txt", "top\n    in\n    in\nend\n");
    w.run("fold.toggleLine", json!({"line": 0}));
    assert_eq!(w.current().0.folds.len(), 1);
    let marker = w.at(0, 4.0);
    w.click(marker);
    assert!(w.current().0.folds.is_empty());
}

#[test]
fn a_double_click_opens_what_a_line_tells_of() {
    let mut w = Win::project(&[("a.txt", "one\ntwo cats\n"), ("b.txt", "a cat\n")]);
    w.run("find.set", json!({"pattern": "two"}));
    w.run("find.inFiles", json!({}));
    w.until("the search ends", |s| {
        !s.bg.is_searching() && s.current().is_ok_and(|(_, d)| d.kind == DocKind::FindResults && d.jumps.iter().any(Option::is_some))
    });
    let row = w.text().lines().position(|l| l.contains("two cats")).unwrap();
    let at = w.at(row, 8.0);
    w.clicks(at, 2);
    w.steps(2);
    assert_eq!(w.text(), "one\ntwo cats\n");
    assert_eq!(w.marked(), "one\n|two cats\n");

    // In the output of a build it is the problem.
    let file = w.root.join("b.txt");
    let built = w.root.join("built.log");
    std::fs::write(&built, format!("{}:1:3: no cats here\n", file.display())).unwrap();
    let show = if cfg!(windows) { "type" } else { "cat" };
    let build = json!({"name": "Check", "shell": format!("{show} \"{}\"", built.display()), "problem_pattern": "^(.+?):(\\d+):(\\d+): (.*)$"});
    w.s().project.builds = vec![serde_json::from_value(build).unwrap()];
    w.run("tools.build", json!({}));
    w.until("the build ends", |s| s.bg.build.is_none() && s.bg.problems.len() == 1);
    let at = w.sign(&format!("{}:1:3: no cats here", file.display())).rect.left_center() + vec2(20.0, 0.0);
    w.clicks(at, 2);
    w.steps(2);
    assert_eq!(w.marked(), "a |cat\n");
}

#[test]
fn words_that_are_wrong_have_a_menu_of_their_own() {
    let mut w = Win::on("a.txt", "a sentense and flimbergastophlyx here\n");
    w.set("check_spelling", json!(true));
    let wrong = w.at(0, 5.0);
    w.click_with(wrong, PointerButton::Secondary, Modifiers::NONE);
    assert!(w.shows("sentence"));
    w.pick("Ignore in This Window");
    w.click_with(wrong, PointerButton::Secondary, Modifiers::NONE);
    assert!(!w.shows("sentence") && w.shows("Select All"));
    w.press("escape");
    // Nothing is like this one, but it can be added.
    let odd = w.at(0, 18.0);
    w.click_with(odd, PointerButton::Secondary, Modifiers::NONE);
    assert!(w.shows("Add \u{201c}flimbergastophlyx\u{201d} to Dictionary"));
    w.press("escape");
    // The right button leaves what is selected as it is, when it is pressed there.
    w.run("caret.set", json!({"offset": 10, "anchor": 2}));
    w.click_with(wrong, PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(w.marked(), "a [sentense] and flimbergastophlyx here\n");
}

#[test]
fn other_buttons_do_nothing_to_the_text() {
    let mut w = Win::on("a.txt", LINES);
    let at = w.at(2, 3.0);
    let before = w.marked();
    for button in [PointerButton::Extra1, PointerButton::Extra2] {
        w.click_with(at, button, Modifiers::NONE);
        assert_eq!(w.marked(), before, "{button:?}");
    }
}
