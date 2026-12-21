//! Narrow groups, long lists, long lines and the keyboard in questions and in the panel of find.
mod common;

use common::{END, Win};
use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, pos2, vec2};
use notebrace_engine::Request;
use serde_json::json;

fn at(w: &mut Win, row: usize, column: f32) -> Pos2 {
    let caret = w.ui().place_of(row, column).expect("the text shows");
    pos2(caret.x, caret.y)
}

fn text(content: &str) -> Win {
    let mut w = Win::project(&[("a.txt", content)]);
    w.open("a.txt");
    w
}

fn wheel(w: &mut Win, pos: Pos2, rows: f32) {
    w.hover(pos);
    let delta = vec2(0.0, -rows);
    w.h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta,
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    w.steps(8);
}

#[test]
fn many_narrow_groups_and_short_tabs() {
    let mut w = Win::sized(vec2(640.0, 400.0), 1.0).with_files(&[("one.txt", "1\n"), ("two.txt", "2\n"), ("three.txt", "3\n")]);
    for f in ["one.txt", "two.txt", "three.txt"] {
        w.open(f);
    }
    w.run("view.panes", json!({"panes": "four-beside"}));
    w.steps(3);
    for width in [40, 60, 400] {
        w.set("tab_width", json!(width));
        w.steps(3);
    }
    assert_eq!(w.s().tabs().count(), 3);
}

#[test]
fn the_look_follows_the_system_until_a_scheme_is_chosen() {
    let mut w = text("a\n");
    let mut ground = |system: egui::Theme, scheme: Option<&str>| {
        if let Some(name) = scheme {
            w.set("theme", json!(name));
        }
        w.h.input_mut().system_theme = Some(system);
        w.steps(2);
        (w.ui().is_dark(), w.ui().ground().to_hex())
    };
    let (dark, light) = ((true, "#262624ff".to_owned()), (false, "#faf9f5ff".to_owned()));
    assert_eq!(ground(egui::Theme::Dark, None), dark);
    assert_eq!(ground(egui::Theme::Light, None), light);
    assert_eq!(ground(egui::Theme::Dark, None), dark);
    assert!(!ground(egui::Theme::Dark, Some("Key Lime Light")).0);
    assert!(ground(egui::Theme::Light, Some("Key Lime Dark")).0);
    assert_eq!(ground(egui::Theme::Light, Some("auto")), light);
}

#[test]
fn two_windows_with_different_looks_keep_their_own_menus() {
    common::home();
    let window = |scheme: &str| {
        let mut session = notebrace_engine::Session::new(std::sync::Arc::new(|| {}));
        session.run("settings.set", &json!({"name": "theme", "value": scheme, "window": true})).unwrap();
        notebrace_ui::Ui::new(session)
    };
    // The two share egui's widgets, as the windows of the app do.
    let draw = |ui: &mut egui::Ui, state: &mut ([notebrace_ui::Ui; 2], usize, String)| {
        let win = &mut state.0[state.1];
        win.logic(ui.ctx());
        ui.scope(|ui| win.show(ui));
        state.2 = ui.ctx().global_style().visuals.window_fill.to_hex();
    };
    let both = ([window("Clay Dark"), window("Clay Light")], 0, String::new());
    common::wait_for_turn();
    let mut h = egui_kittest::Harness::builder().with_context_setup(notebrace_ui::Ui::install).build_ui_state(draw, both);
    for front in [0, 1, 0, 0, 1] {
        h.state_mut().1 = front;
        h.step();
        assert_eq!(h.state().2, ["#323230ff", "#fdfdfbff"][front]);
    }
}

#[test]
fn files_of_one_name_show_their_folders() {
    let mut w = Win::project(&[("here/mod.rs", "1\n"), ("there/mod.rs", "2\n")]);
    w.open("here/mod.rs");
    w.open("there/mod.rs");
    w.steps(2);
    assert!(w.find("here/mod.rs").is_some() && w.find("there/mod.rs").is_some());
}

#[test]
fn the_wheel_scrolls_the_list_under_it() {
    let lines: String = (0..400).map(|i| format!("line {i}\n")).collect();
    let mut w = text(&lines);
    w.run("tools.commands", json!({}));
    let row = w.s().palette.as_ref().map(|p| p.items[2].label.clone()).unwrap_or_default();
    let place = w.find(&row).expect("a row of the list");
    let before = w.current().0.scroll_row;
    wheel(&mut w, place, 12.0);
    assert!((w.current().0.scroll_row - before).abs() < 0.01, "the text behind the list stays");
    assert_ne!(w.find(&row).map(|p| p.y.round()), Some(place.y.round()), "the list went on");
}

#[test]
fn a_question_is_answered_with_the_keyboard() {
    let mut w = text("one\n");
    w.type_("x");
    w.run("file.close", json!({}));
    w.steps(2);
    // Save, Cancel, Don't Save.
    w.press("tab");
    w.press("enter");
    w.steps(2);
    assert!(w.find("Save").is_none());
    assert_eq!(w.text(), "xone\n", "Cancel was chosen");
    w.run("file.close", json!({}));
    w.steps(2);
    w.press("shift+tab");
    w.press("space");
    w.steps(2);
    assert!(w.s().active_view().is_none(), "Don't Save was chosen");
    assert_eq!(std::fs::read_to_string(w.root.join("a.txt")).unwrap_or_default(), "one\n");
}

#[test]
fn tab_goes_round_the_fields_of_find() {
    let mut w = text("one\n");
    w.run("find.show", json!({"panel": "replace"}));
    w.type_("a");
    w.press("tab");
    w.type_("b");
    w.press("tab");
    w.type_("c");
    w.press("shift+tab");
    w.type_("d");
    w.steps(2);
    let f = &w.s().find;
    assert!(f.pattern.contains('c') && f.replacement.contains('d'), "{} / {}", f.pattern, f.replacement);
    assert_eq!(w.text(), "one\n");
}

#[test]
fn a_long_line_scrolls_to_its_end() {
    let mut w = text(&format!("{}END\n", "word ".repeat(400)));
    w.set("wrap_lines", json!(false));
    w.steps(2);
    let root = w.h.ctx.content_rect();
    // The bar under the text, dragged all the way.
    w.shot("long");
    let y = root.bottom() - 26.0 - 6.0;
    let x = at(&mut w, 0, 4.0).x;
    w.drag(pos2(x, y), pos2(root.right() - 10.0, y), Modifiers::NONE);
    let cell = at(&mut w, 0, 1.0).x - at(&mut w, 0, 0.0).x;
    let seen = w.current().0.scroll_x / cell + (root.right() - x) / cell;
    assert!(seen > 2003.0, "the end is {seen} columns in");
    assert_eq!(w.marked(), format!("|{}END\n", "word ".repeat(400)), "the caret stayed");
}

#[test]
fn escape_gives_a_dragged_tab_up() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    w.open("one.txt");
    w.open("two.txt");
    w.steps(2);
    let (one, two) = (w.find("one.txt").expect("a tab"), w.find("two.txt").expect("a tab"));
    let order = |w: &mut Win| w.s().tabs().collect::<Vec<_>>();
    let before = order(&mut w);
    w.hover(one);
    w.button(one, PointerButton::Primary, true, Modifiers::NONE);
    for i in 1..=4 {
        w.h.input_mut().events.push(Event::PointerMoved(one + (two - one) * (i as f32 / 3.0)));
        w.steps(1);
    }
    w.press("escape");
    w.button(two, PointerButton::Primary, false, Modifiers::NONE);
    w.steps(2);
    assert_eq!(order(&mut w), before);
}

#[test]
fn the_current_match_is_seen_on_its_selection() {
    let mut w = text("cat dog cat\n\n\n");
    w.h.input_mut().system_theme = Some(egui::Theme::Dark);
    w.run("find.show", json!({"panel": "find"}));
    w.type_("dog");
    w.press("enter");
    w.steps(2);
    assert_eq!(w.marked(), "cat [dog] cat\n\n\n");
    let (p, below) = (at(&mut w, 0, 5.5), at(&mut w, 1, 5.5));
    let image = w.h.render().expect("a picture");
    let light = |y: f32| image.get_pixel(p.x as u32, y as u32).0[..3].iter().map(|c| i32::from(*c)).sum::<i32>();
    // From above the line to its middle there is one row of pixels that stands out: the frame.
    let top = p.y - (below.y - p.y) / 2.0;
    let edge = (0..5).map(|i| light(top + i as f32)).max().unwrap_or(0);
    assert!(edge - light(top - 2.0) > 200, "{edge} against {}", light(top - 2.0));
}

#[test]
fn a_line_of_many_matches_costs_what_shows_of_it() {
    let items: Vec<String> = (0..3000).map(|i| format!(r#"{{"id":{i},"name":"item {i}","tags":["a","b"]}}"#)).collect();
    let line = items.join(",");
    let mut w = text(&line);
    let middle = line[line.len() / 2..].find("name").unwrap() + line.len() / 2;
    w.run("caret.set", json!({"offset": middle + 1}));
    w.run("select.word", json!({}));
    w.run("find.show", json!({"panel": "find"}));
    w.run("find.set", json!({"pattern": "na"}));
    w.run("find.selectAll", json!({}));
    w.steps(3);
    assert!(w.current().0.sels.len() >= 3000, "a caret at every match");
    let start = std::time::Instant::now();
    w.steps(5);
    let each = start.elapsed() / 5;
    assert!(each < std::time::Duration::from_millis(150), "{each:?} for a frame");
    w.shot("long-line-matches");
}

#[test]
fn only_the_key_files_say_what_quits() {
    let w = text("a\n");
    assert!(w.h.ctx.options(|o| o.quit_shortcuts.is_empty()));
}

#[test]
fn a_tab_is_dropped_on_the_strip_of_any_group() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n"), ("three.txt", "3\n")]);
    for name in ["one.txt", "two.txt", "three.txt"] {
        w.open(name);
    }
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.run("pane.moveTab", json!({"index": 1}));
    w.steps(2);
    let place = |w: &mut Win| {
        let s = w.s();
        s.groups.iter().map(|g| g.tabs.iter().map(|v| s.doc_of(*v).unwrap().title()).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    assert_eq!(place(&mut w), [vec!["one.txt", "two.txt"], vec!["three.txt"]]);
    // From the right group to the front of the left one, and back behind the text of the right one.
    let (three, one) = (w.find("three.txt").unwrap(), w.find("one.txt").unwrap());
    w.drag(three, one - vec2(40.0, 0.0), Modifiers::NONE);
    w.steps(2);
    assert_eq!(place(&mut w), [vec!["three.txt", "one.txt", "two.txt"], vec![]]);
    let (one, size) = (w.find("one.txt").unwrap(), w.h.ctx.content_rect().size());
    w.drag(one, pos2(size.x * 0.8, size.y * 0.6), Modifiers::NONE);
    w.steps(2);
    assert_eq!(place(&mut w), [vec!["three.txt", "two.txt"], vec!["one.txt"]]);
    // And on the strip of a group without any.
    w.run("file.close", json!({}));
    w.steps(2);
    let (two, width) = (w.find("two.txt").unwrap(), w.h.ctx.content_rect().width());
    assert_eq!(place(&mut w)[1], Vec::<String>::new());
    w.drag(two, pos2(width * 0.8, two.y), Modifiers::NONE);
    w.steps(2);
    assert_eq!(place(&mut w), [vec!["three.txt"], vec!["two.txt"]]);
}

#[test]
fn the_active_tab_stays_in_sight_when_the_strip_gets_narrow() {
    let names: Vec<String> = (0..6).map(|i| format!("file_{i}.txt")).collect();
    let list: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut w = Win::project(&list);
    w.set("side_bar", json!(false));
    for name in &names {
        w.open(name);
    }
    w.steps(2);
    w.run("view.panes", json!({"panes": "three-beside"}));
    w.steps(3);
    let tab = w.find("file_5.txt").expect("the tab of the text in front");
    let width = w.h.ctx.content_rect().width();
    assert!(tab.x > 0.0 && tab.x < width / 3.0, "{tab:?}");
}

#[test]
fn closing_in_an_empty_group_keeps_the_window() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    w.open("one.txt");
    w.open("two.txt");
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.run("pane.focus", json!({"index": 1}));
    // Nothing is in this group, and the files of the other are not meant.
    for _ in 0..3 {
        w.run("file.close", json!({}));
        assert_eq!(w.s().tabs().count(), 2);
    }
    w.run("pane.focus", json!({"index": 0}));
    for left in [1, 0, 0] {
        w.run("file.close", json!({}));
        assert_eq!(w.s().tabs().count(), left);
    }
    assert!(!w.ui().host_requests().iter().any(|r| matches!(r, Request::CloseWindow)), "a folder is open");
    // Without one the last key closes the window.
    let mut w = Win::empty();
    while w.s().tabs().next().is_some() {
        w.run("file.close", json!({"force": true}));
    }
    w.run("file.close", json!({}));
    w.steps(1);
    assert!(w.ui().host_requests().iter().any(|r| matches!(r, Request::CloseWindow)));
}

#[test]
fn keys_of_a_question_reach_nothing_behind_it() {
    let mut w = Win::project(&[("one.txt", "foo foo\n")]);
    w.open("one.txt");
    w.set("keep_unsaved_text", json!(false));
    w.type_("x");
    w.run("tools.commands", json!({}));
    w.steps(2);
    w.type_("close file");
    w.press("enter");
    w.steps(2);
    for _ in 0..5 {
        w.press("tab");
    }
    assert!(w.find("Cancel").is_some());
    for _ in 0..2 {
        w.press("tab");
    }
    w.press("escape");
    w.steps(2);
    assert!(w.find("Cancel").is_none() && w.s().palette.is_none());
    assert_eq!(w.s().tabs().count(), 1);
    // And the button with the ring around it is the one Enter presses.
    w.run("file.close", json!({}));
    w.steps(2);
    w.press("tab");
    w.press("enter");
    w.steps(2);
    assert!(w.find("Cancel").is_none() && w.s().palette.is_none() && w.s().tabs().count() == 1);
}

#[test]
fn the_keyboard_goes_back_to_where_it_was() {
    let mut w = Win::project(&[("one.txt", "foo one\n"), ("two.txt", "2\n")]);
    w.open("one.txt");
    w.set("keep_unsaved_text", json!(false));
    w.run("edit.setClipboard", json!({"text": ""}));
    w.run("find.show", json!({"panel": "find"}));
    w.steps(2);
    w.type_("foo");
    w.steps(1);
    // A list over the field.
    w.run("go.byName", json!({}));
    w.steps(2);
    w.type_("b");
    w.press("escape");
    w.steps(2);
    w.type_("Q");
    w.steps(1);
    assert_eq!((w.text().as_str(), w.s().find.pattern.as_str()), ("foo one\n", "fooQ"));
    // A question over it.
    w.run("text.insert", json!({"characters": "!"}));
    let text = w.text();
    w.run("file.close", json!({}));
    w.steps(2);
    w.press("escape");
    w.steps(2);
    w.type_("R");
    w.steps(1);
    assert_eq!((w.text(), w.s().find.pattern.clone()), (text.clone(), "fooQR".to_owned()));
    w.press("escape");
    w.steps(2);
    w.type_("S");
    assert_ne!(w.text(), text, "with the panel closed the text has it");
    // And one over the side bar.
    w.run("view.focusSideBar", json!({}));
    w.steps(2);
    let text = w.text();
    w.press("down");
    w.press("delete");
    w.steps(2);
    if w.find("Cancel").is_some() {
        w.press("escape");
        w.steps(2);
    }
    w.type_("S");
    assert_eq!(w.text(), text);
}

#[test]
fn quitting_twice_asks_once() {
    let mut w = text("one\n");
    w.set("keep_unsaved_text", json!(false));
    w.type_("x");
    w.run("app.quit", json!({}));
    w.steps(1);
    w.ui().run("app.quit", &json!({}));
    w.steps(2);
    assert!(w.find("Cancel").is_some());
    w.press("escape");
    w.steps(2);
    assert!(w.find("Cancel").is_none());
    // Two ways of closing are given up at once.
    w.run("window.close", json!({}));
    w.steps(1);
    w.ui().run("app.quit", &json!({}));
    w.steps(2);
    w.press("escape");
    w.steps(2);
    assert!(w.find("Cancel").is_none());
    // Closing the tab answers for the window too.
    w.run("file.close", json!({}));
    w.steps(2);
    w.ui().run("app.quit", &json!({}));
    w.steps(2);
    w.press(if common::MAC { "super+d" } else { "ctrl+d" });
    w.steps(3);
    assert!(w.find("Cancel").is_none());
    assert!(w.ui().host_requests().iter().any(|r| matches!(r, Request::Quit)));
}

#[test]
fn files_with_the_same_folder_too_show_one_more() {
    let mut w = Win::project(&[("crates/text/src/lib.rs", "a\n"), ("crates/ui/src/lib.rs", "b\n"), ("lib.rs", "c\n"), ("main.rs", "d\n")]);
    for name in ["crates/text/src/lib.rs", "crates/ui/src/lib.rs", "main.rs"] {
        w.open(name);
    }
    w.steps(2);
    assert!(w.find("text/src/lib.rs").is_some() && w.find("ui/src/lib.rs").is_some() && w.find("main.rs").is_some());
}

#[test]
fn typing_shows_the_best_completion_again() {
    let names: String = (0..32).map(|i| format!("alpha{}{i}\n", char::from(b'a' + i % 26))).collect();
    let mut w = text(&format!("{names}\n"));
    w.run("caret.set", json!({"line": 34}));
    w.type_("alph");
    w.run("tools.suggest", json!({}));
    w.steps(2);
    let first = w.s().completion.as_ref().expect("a list").current().unwrap().label.clone();
    let on = w.find(&first).expect("the marked entry");
    for _ in 0..3 {
        wheel(&mut w, on, 3.0);
    }
    assert!(w.find(&first).is_none(), "scrolled away");
    w.type_("a");
    w.steps(2);
    let first = w.s().completion.as_ref().expect("a list").current().unwrap().label.clone();
    assert!(w.find(&first).is_some(), "{first} is not in view");
}

#[test]
fn the_sideways_range_counts_characters() {
    let range = |line: &str| {
        let mut w = text(&format!("{line}\n"));
        w.set("wrap_lines", json!(false));
        w.set("shorten_long_values", json!(false));
        // The end is laid out once, as when one went there.
        w.press(END);
        w.steps(2);
        w.run("caret.set", json!({"offset": 0}));
        w.steps(2);
        let (x, root) = (at(&mut w, 0, 0.0).x, w.h.ctx.content_rect());
        // The bar under the text, dragged all the way.
        let y = root.bottom() - 26.0 - 6.0;
        w.drag(pos2(x + 4.0, y), pos2(root.right() - 4.0, y), Modifiers::NONE);
        w.current().0.scroll_x
    };
    let (latin, cyrillic) = (range(&"a".repeat(300)), range(&"α".repeat(300)));
    assert!(latin > 100.0 && (latin - cyrillic).abs() < 2.0, "{latin} {cyrillic}");
    let (spaced, tabs) = (range(&format!("{}END", " ".repeat(400))), range(&format!("{}END", "\t".repeat(100))));
    assert!((spaced - tabs).abs() < 2.0, "{spaced} {tabs}");
}

#[test]
fn a_selected_word_on_a_long_line_of_any_alphabet_is_quick() {
    let items: Vec<String> = (0..6000).map(|i| format!(r#"{{"ιμα":"κλοωο","κλύθ":{i}}}"#)).collect();
    let line = items.join(",");
    let mut w = text(&line);
    let middle = line[line.len() / 2..].find("κλοωο").unwrap() + line.len() / 2;
    w.run("caret.set", json!({"offset": middle + 2}));
    w.run("select.word", json!({}));
    w.steps(3);
    let start = std::time::Instant::now();
    w.steps(5);
    let each = start.elapsed() / 5;
    println!("{each:?} for a frame");
    assert!(each < std::time::Duration::from_millis(150), "{each:?} for a frame");
}

#[test]
fn a_new_file_gets_the_keyboard_from_the_field_of_find() {
    let mut w = text("one\n");
    w.run("find.show", json!({"panel": "files"}));
    w.type_("foo");
    w.run("tools.commands", json!({}));
    w.press("escape");
    w.type_("d");
    assert_eq!(w.s().find.pattern, "food");
    w.press(if common::MAC { "super+n" } else { "ctrl+n" });
    w.type_("new");
    assert_eq!((w.text().as_str(), w.s().find.pattern.as_str()), ("new", "food"));
    // The same for the side bar.
    w.run("find.show", json!({"panel": "find"}));
    w.steps(2);
    let pattern = w.s().find.pattern.clone();
    w.run("view.focusSideBar", json!({}));
    w.type_("x");
    assert_eq!((w.text(), w.s().find.pattern.clone()), ("new".to_owned(), pattern));
}

#[test]
fn a_side_bar_that_is_hidden_gives_the_keyboard_to_the_text() {
    let mut w = text("one\n");
    w.run("view.focusSideBar", json!({}));
    w.steps(1);
    w.run("view.sideBar", json!({}));
    w.type_("a");
    assert_eq!(w.text(), "aone\n");
    // Also when a question was asked from there meanwhile.
    w.run("view.focusSideBar", json!({}));
    w.set("keep_unsaved_text", json!(false));
    w.run("file.close", json!({}));
    w.steps(1);
    w.run("settings.set", json!({"name": "side_bar", "value": false, "window": true}));
    w.press("escape");
    w.type_("b");
    assert_eq!(w.text(), "abone\n");
}

#[test]
fn closing_goes_on_after_the_question_about_the_file_on_disk() {
    for (answer, left, on_disk) in [("Save Anyway", 0, "Done\n"), ("Load From Disk", 1, "theirs\n"), ("Cancel", 1, "theirs\n")] {
        let mut w = text("one\n");
        let path = w.current().1.path.clone().unwrap();
        w.set("keep_unsaved_text", json!(false));
        w.type_("D");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&path, "theirs\n").unwrap();
        w.run("file.close", json!({}));
        w.steps(1);
        w.press("enter");
        w.steps(2);
        assert!(w.find("Load From Disk").is_some());
        w.click_on(answer);
        w.steps(3);
        assert_eq!((w.s().tabs().count(), std::fs::read_to_string(&path).unwrap().as_str()), (left, on_disk), "{answer}");
    }
}

#[test]
fn no_line_runs_through_a_wide_group() {
    let mut w = Win::project(&[("a.txt", "goes on and on and on and on and on and on and on and on and on and on and on\n")]);
    for _ in 0..4 {
        w.run("pane.new", json!({}));
    }
    w.open("a.txt");
    w.steps(2);
    assert_eq!(w.s().groups.len(), 5);
    w.shot("five");
    // Where the second line between the columns would cross the fifth group.
    let columns = w.s().layout.columns.clone();
    let place = at(&mut w, 0, 0.0);
    w.set("side_bar", json!(false));
    w.steps(2);
    let x = w.h.ctx.content_rect().width() * columns[2];
    w.drag(pos2(x, place.y), pos2(x - 60.0, place.y), Modifiers::NONE);
    assert_eq!(w.s().layout.columns, columns);
    assert!(w.marked().contains('['), "the mouse selects text there");
}

#[test]
fn closing_old_tabs_leaves_the_strip_where_it_is() {
    let names: Vec<String> = (0..16).map(|i| format!("file_{i}.txt")).collect();
    let list: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut w = Win::project(&list);
    w.set("side_bar", json!(false));
    for name in &names {
        w.open(name);
    }
    w.steps(2);
    let strip = w.find("file_15.txt").expect("the tab of the text in front");
    assert!(w.find("file_0.txt").is_none());
    wheel(&mut w, strip, -100.0);
    let first = w.find("file_0.txt").expect("the first tab");
    for next in ["file_1.txt", "file_2.txt"] {
        w.hover(first);
        w.button(first, PointerButton::Middle, true, Modifiers::NONE);
        w.button(first, PointerButton::Middle, false, Modifiers::NONE);
        w.steps(3);
        assert_eq!(w.find(next).map(|p| p.x.round()), Some(first.x.round()), "{next}");
    }
    // Going to the text in front shows its tab again.
    w.run("tab.next", json!({}));
    w.run("tab.previous", json!({}));
    w.steps(2);
    assert!(w.find("file_15.txt").is_some());
}

#[test]
fn the_active_tab_shows_in_a_strip_narrower_than_a_tab() {
    let names: Vec<String> = (0..6).map(|i| format!("file_{i}.txt")).collect();
    let list: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut w = Win::project(&list);
    w.set("side_bar_width", json!(540));
    w.run("view.panes", json!({"panes": "four-beside"}));
    for name in &names {
        w.open(name);
    }
    w.run("tab.previous", json!({}));
    w.run("tab.previous", json!({}));
    w.steps(2);
    assert!(w.find("file_4.txt").is_none(), "there is no room for a second one");
    for _ in 0..2 {
        // One to the left of it goes.
        let first = w.s().groups[0].tabs[0];
        w.run("file.close", json!({"view": first.0}));
        w.steps(2);
        assert!(w.find("file_3.txt").is_some());
    }
}

#[test]
fn dragging_over_the_text_takes_the_keyboard_from_find() {
    let mut w = text("one two three\n");
    w.run("find.show", json!({"panel": "find"}));
    w.type_("zzz");
    w.run("tools.commands", json!({}));
    w.steps(2);
    let from = at(&mut w, 0, 0.0);
    let to = at(&mut w, 0, 3.0);
    w.drag(pos2(from.x + 1.0, from.y), pos2(to.x, to.y), Modifiers::NONE);
    w.type_("Q");
    assert_eq!((w.text().as_str(), w.s().find.pattern.as_str()), ("Q two three\n", "zzz"));
}

#[test]
fn enter_in_the_side_bar_opens_a_file_to_type_in() {
    let mut w = Win::project(&[("a.txt", "one\n")]);
    w.run("view.focusSideBar", json!({}));
    for key in ["down", "down", "enter"] {
        w.press(key);
        w.steps(1);
    }
    w.type_("x");
    assert_eq!(w.text(), "xone\n");
}

#[test]
fn the_fields_of_find_have_room_in_a_narrow_window() {
    use egui_kittest::kittest::{NodeT, Queryable};
    for width in [400.0, 699.0, 700.0, 1000.0] {
        let mut w = Win::sized(vec2(width, 500.0), 1.0).with_files(&[("a.txt", "one two one\n")]);
        w.open("a.txt");
        for (panel, fields) in [("live", 1), ("find", 1), ("replace", 2), ("files", 3)] {
            w.run("find.show", json!({"panel": panel}));
            let _ = w.h.root().accesskit_node();
            let labels = ["Regular expression", "Match case", "Whole words", "Find", "Previous", "All", "Replace", "Replace All", "Close panel"];
            let mut places: Vec<egui::Rect> = labels.iter().flat_map(|l| w.h.query_all_by_label(l)).map(|n| n.rect()).collect();
            for field in 0..fields {
                let id = egui::Id::unique(("panel field", field));
                let place = w.h.ctx.read_response(id).expect("the field is drawn").rect;
                assert!(place.width() > 170.0, "{panel}, {width} wide: field {field} has {}", place.width());
                places.push(place);
            }
            for (i, a) in places.iter().enumerate() {
                assert!(a.left() >= 0.0 && a.right() <= width && a.bottom() <= 500.0, "{panel}, {width} wide: {a} is outside");
                for b in &places[..i] {
                    assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{panel}, {width} wide: {a} over {b}");
                }
            }
        }
        w.shot(&format!("find-{width}"));
    }
}
