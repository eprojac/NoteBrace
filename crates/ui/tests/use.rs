//! What the keyboard and the mouse do in the real window.
mod common;
#[cfg(unix)]
#[path = "../../servers/tests/fake/mod.rs"]
mod fake;

use common::{END, Win, main_key};
use egui::{Modifiers, PointerButton, Pos2, pos2, vec2};
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::{self, Keymap};
use serde_json::json;

/// Where a character of the text in front is: the left edge of `column` on `row`, both from 0.
fn at(w: &mut Win, row: usize, column: f32) -> Pos2 {
    let caret = w.ui().place_of(row, column).expect("the text shows");
    pos2(caret.x, caret.y)
}

fn text(content: &str) -> Win {
    let mut w = Win::project(&[("a.txt", content)]);
    w.open("a.txt");
    w
}

#[test]
fn typing_and_keys() {
    let mut w = text("");
    w.type_("hello (world");
    assert_eq!(w.marked(), "hello (world|)");
    w.type_(")");
    assert_eq!(w.marked(), "hello (world)|");
    w.press("enter");
    w.type_("x");
    w.press("backspace");
    assert_eq!(w.marked(), "hello (world)\n|");
    w.press(if common::MAC { "super+z" } else { "ctrl+z" });
    assert!(w.text().starts_with("hello"));
    w.press(if common::MAC { "super+a" } else { "ctrl+a" });
    w.press(if common::MAC { "super+c" } else { "ctrl+c" });
    assert!(matches!(w.ui().host_requests().as_slice(), [notebrace_engine::Request::SetClipboard(t)] if t.starts_with("hello")));
}

#[test]
fn keys_arrive_from_other_keyboards_and_systems() {
    let mut w = Win::project(&[("a.rs", "one two\n")]);
    w.open("a.rs");
    // A German keyboard has / above the 7.
    let modifiers = Modifiers { shift: true, ..main_key() };
    w.held(modifiers);
    w.send(egui::Event::Key { key: egui::Key::Slash, physical_key: Some(egui::Key::Num7), pressed: true, repeat: false, modifiers });
    assert_eq!(w.text(), "// one two\n");
    if !common::MAC {
        // Windows sends this for Ctrl+Shift+Delete.
        w.send(egui::Event::Cut);
        assert_eq!(w.marked(), "// |\n");
    }
}

#[test]
fn mouse_puts_the_caret_and_selects() {
    let mut w = text("one two three\nfour five six\nseven eight nine\n");
    let p = at(&mut w, 1, 5.2);
    w.click(p);
    assert_eq!(w.marked(), "one two three\nfour |five six\nseven eight nine\n");
    // Two at the same place take the word, three the line.
    w.clicks(p, 2);
    assert_eq!(w.marked(), "one two three\nfour [five] six\nseven eight nine\n");
    w.clicks(p, 3);
    assert_eq!(w.marked(), "one two three\n[four five six\n]seven eight nine\n");
    // Then it starts again.
    w.clicks(p, 5);
    assert_eq!(w.marked(), "one two three\nfour [five] six\nseven eight nine\n");
    let (a, b) = (at(&mut w, 0, 4.0), at(&mut w, 2, 5.0));
    w.drag(a, b, Modifiers::NONE);
    assert_eq!(w.marked(), "one [two three\nfour five six\nseven] eight nine\n");
    let c = at(&mut w, 0, 2.0);
    w.click_with(c, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(w.marked(), "on[e ]two three\nfour five six\nseven eight nine\n");
}

#[test]
fn several_carets_with_the_mouse() {
    let mut w = text("aaa bbb\nccc ddd\neee fff\n");
    let (a, b) = (at(&mut w, 0, 1.0), at(&mut w, 2, 2.0));
    w.click(a);
    w.click_with(b, PointerButton::Primary, main_key());
    assert_eq!(w.marked(), "a|aa bbb\nccc ddd\nee|e fff\n");
    w.type_("X");
    assert_eq!(w.marked(), "aX|aa bbb\nccc ddd\neeX|e fff\n");
    // On a caret it takes that one away.
    let b = at(&mut w, 2, 3.0);
    w.click_with(b, PointerButton::Primary, main_key());
    assert_eq!(w.marked(), "aX|aa bbb\nccc ddd\neeXe fff\n");
}

#[test]
fn a_block_with_the_mouse() {
    let mut w = text("abcdef\nghijkl\nmn\nopqrst\n");
    let (a, b) = (at(&mut w, 0, 2.0), at(&mut w, 3, 4.0));
    let held = if common::MAC { Modifiers::ALT } else { Modifiers::ALT | Modifiers::SHIFT };
    w.drag(a, b, held);
    assert_eq!(w.marked(), "ab[cd]ef\ngh[ij]kl\nmn\nop[qr]st\n");
}

/// What was selected last is on offer to other programs, and the middle button pastes it.
#[cfg(target_os = "linux")]
#[test]
fn the_middle_button_pastes_or_selects_a_block() {
    let offered = |w: &Win| {
        let commands = &w.h.output().platform_output.commands;
        commands.iter().find_map(|c| if let egui::OutputCommand::TextSelectionSettled(t) = c { Some(t.clone()) } else { None })
    };
    let mut w = text("abcdef\nghijkl\n");
    let (a, b, e) = (at(&mut w, 0, 2.0), at(&mut w, 1, 4.0), at(&mut w, 0, 5.0));
    w.button(a, PointerButton::Primary, true, Modifiers::NONE);
    w.hover(e);
    assert_eq!(offered(&w), None, "not while it grows");
    w.button(e, PointerButton::Primary, false, Modifiers::NONE);
    assert_eq!((w.marked().as_str(), offered(&w).as_deref()), ("ab[cde]f\nghijkl\n", Some("cde")));
    w.steps(1);
    assert_eq!(offered(&w), None, "once is enough");

    // The text may come before the button is up, or after.
    let comes = |w: &mut Win| w.h.input_mut().events.push(egui::Event::MiddleClickPaste { pos: b, text: "1\r\n2".into() });
    w.button(b, PointerButton::Middle, true, Modifiers::NONE);
    comes(&mut w);
    w.steps(1);
    assert_eq!(w.text(), "abcdef\nghijkl\n", "it may still become a drag");
    w.button(b, PointerButton::Middle, false, Modifiers::NONE);
    w.steps(1);
    assert_eq!(w.marked(), "abcdef\nghij1\n2|kl\n");
    assert!(w.s().clipboard.history().is_empty(), "the clipboard is another matter");
    w.press("ctrl+z");
    w.click_with(b, PointerButton::Middle, Modifiers::NONE);
    comes(&mut w);
    w.steps(2);
    assert_eq!(w.marked(), "abcdef\nghij1\n2|kl\n");
    w.press("ctrl+z");

    w.hover(a);
    w.button(a, PointerButton::Middle, true, Modifiers::NONE);
    comes(&mut w);
    w.hover(b);
    w.button(b, PointerButton::Middle, false, Modifiers::NONE);
    w.steps(2);
    assert_eq!(w.marked(), "ab[cd]ef\ngh[ij]kl\n");
    w.press("shift+right");
    assert_eq!(w.text(), "abcdef\nghijkl\n");
}

/// Nothing has to be selected anywhere, and then no text comes for a click.
#[cfg(target_os = "linux")]
#[test]
fn a_middle_click_without_text_is_over_with_the_next_press() {
    let mut w = text("abcdef\nghijkl\n");
    let a = at(&mut w, 0, 2.0);
    w.click_with(a, PointerButton::Middle, Modifiers::NONE);
    let elsewhere = pos2(a.x, 790.0);
    w.hover(elsewhere);
    w.button(elsewhere, PointerButton::Middle, true, Modifiers::NONE);
    w.h.input_mut().events.push(egui::Event::MiddleClickPaste { pos: elsewhere, text: "not here".into() });
    w.button(elsewhere, PointerButton::Middle, false, Modifiers::NONE);
    assert_eq!(w.text(), "abcdef\nghijkl\n");
}

/// The window system takes the keys for pasting and brings the text instead.
#[test]
fn pasted_text_comes_with_its_key() {
    let mut w = text("");
    let main = if common::MAC { "super" } else { "ctrl" };
    w.h.input_mut().events.push(egui::Event::Paste("from elsewhere".into()));
    w.steps(2);
    assert_eq!(w.marked(), "from elsewhere|");
    // As the second of two keys it is another command.
    let own = format!(r#"[{{"keys": "{main}+k {main}+v", "run": "edit.pasteFromHistory"}}]"#);
    w.s().prefs.keymap = Keymap::new(vec![keys::parse(&own, Platform::current()).0]);
    w.press(&format!("{main}+k"));
    w.h.input_mut().events.push(egui::Event::Paste("more".into()));
    w.steps(2);
    assert_eq!(w.text(), "from elsewhere");
    assert!(w.s().palette.is_some(), "the history of the clipboard is open");
}

#[test]
fn the_host_may_know_whether_the_system_is_dark() {
    let mut w = text("");
    for dark in [false, true] {
        w.ui().system_dark = Some(dark);
        w.steps(2);
        assert_eq!(w.ui().is_dark(), dark);
    }
}

#[test]
fn dragging_words_lines_and_text() {
    let mut w = text("one two three four\nfive six\nseven\n");
    let a = at(&mut w, 0, 5.0);
    w.clicks(a, 1);
    w.button(a, PointerButton::Primary, true, Modifiers::NONE);
    let b = at(&mut w, 0, 10.0);
    w.hover(b);
    w.button(b, PointerButton::Primary, false, Modifiers::NONE);
    w.steps(1);
    assert_eq!(w.marked(), "one [two three] four\nfive six\nseven\n");
    // The gutter selects lines.
    let g = at(&mut w, 1, 0.0) - vec2(24.0, 0.0);
    w.click(g);
    assert_eq!(w.marked(), "one two three four\n[five six\n]seven\n");
    // Moving the selected text.
    w.run("go.line", json!({"line": 1}));
    let p = at(&mut w, 0, 1.0);
    w.clicks(p, 2);
    assert_eq!(w.marked(), "[one] two three four\nfive six\nseven\n");
    let end = at(&mut w, 2, 5.0);
    w.drag(p, end, Modifiers::NONE);
    assert_eq!(w.marked(), " two three four\nfive six\nseven[one]\n");
}

#[test]
fn wheel_scrolls_and_jumps_show() {
    let body: String = (1..=400).map(|i| format!("line {i}\n")).collect();
    let mut w = text(&body);
    let p = at(&mut w, 3, 2.0);
    w.hover(p);
    w.h.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -300.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    w.steps(30);
    let row = w.current().0.scroll_row;
    assert!(row > 10.0, "scrolled to {row}");
    w.run("go.line", json!({"line": 300}));
    let row = w.current().0.scroll_row;
    assert!((250.0..300.0).contains(&row), "the line shows: {row}");
    let (view, doc) = w.current();
    assert_eq!(doc.buffer.line_of(view.sels.newest().head), 299);
}

#[test]
fn palette_opens_files_and_runs_commands() {
    let mut w = Win::project(&[("src/apple.rs", "fn main() {}\n"), ("src/banana.rs", "x\n"), ("readme.md", "# Hi\n")]);
    let main = if common::MAC { "super" } else { "ctrl" };
    w.press(&format!("{main}+p"));
    w.type_("ban");
    w.press("enter");
    assert!(w.s().palette.is_none());
    assert_eq!(w.text(), "x\n");
    w.type_("y");
    assert_eq!(w.text(), "yx\n", "the text has the keyboard again");
    w.press(&format!("{main}+shift+p"));
    w.type_("upper case");
    w.press("escape");
    assert!(w.s().palette.is_none());
    w.press("ctrl+g");
    assert!(w.s().palette.is_some());
    w.press("escape");
}

#[test]
fn find_replace_with_the_keyboard() {
    let mut w = text("cat dog cat\nbird cat\n");
    let main = if common::MAC { "super" } else { "ctrl" };
    w.press(&format!("{main}+f"));
    w.type_("cat");
    assert_eq!(w.marked(), "[cat] dog cat\nbird cat\n");
    w.press("enter");
    assert_eq!(w.marked(), "cat dog [cat]\nbird cat\n");
    w.press("shift+enter");
    assert_eq!(w.marked(), "[cat] dog cat\nbird cat\n");
    w.press("escape");
    assert!(w.s().panel.is_none());
    w.type_("X");
    assert_eq!(w.text(), "X dog cat\nbird cat\n");
    w.run("find.show", json!({"panel": "replace"}));
    w.press("tab");
    w.type_("cow");
    w.click_on("Replace All");
    assert_eq!(w.text(), "X dog cow\nbird cow\n");
}

#[test]
fn closing_asks_about_unsaved_text() {
    let mut w = text("a\n");
    w.type_("b");
    w.run("file.close", json!({}));
    assert!(w.find("Save").is_some());
    w.press("escape");
    assert_eq!(w.text(), "ba\n");
    w.run("file.close", json!({}));
    w.click_on("Don't Save");
    assert!(w.s().active_view().is_none());
    assert_eq!(std::fs::read_to_string(w.root.join("a.txt")).unwrap(), "a\n");
    w.open("a.txt");
    w.type_("c");
    w.run("file.close", json!({}));
    w.press("enter");
    w.steps(3);
    assert!(w.s().active_view().is_none(), "{:?}", w.ui().message());
    assert_eq!(std::fs::read_to_string(w.root.join("a.txt")).unwrap(), "ca\n");
}

#[test]
fn side_bar_opens_files() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    w.shot("side");
    // Heading, the folder, then its files.
    let row = |i: usize| pos2(80.0, 4.0 + 25.0 * (i as f32 + 0.5));
    w.click(row(2));
    assert_eq!(w.text(), "1\n");
    assert!(w.current().0.preview);
    let next = {
        let open = 2.0; // "Open files" and one tab above
        pos2(80.0, 4.0 + 25.0 * (3.0 + open + 0.5))
    };
    w.click(next);
    assert_eq!(w.text(), "2\n");
    assert_eq!(w.s().tabs().count(), 1, "the next preview takes the place of the one before");
}

#[test]
fn tabs_activate_close_and_move() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n"), ("three.txt", "3\n")]);
    for f in ["one.txt", "two.txt", "three.txt"] {
        w.open(f);
    }
    let tab = |i: usize| pos2(232.0 + 180.0 * (i as f32) + 40.0, 17.0);
    w.click(tab(0));
    assert_eq!(w.text(), "1\n");
    w.drag(tab(0), tab(2) + vec2(120.0, 0.0), Modifiers::NONE);
    w.click(tab(0));
    assert_eq!(w.text(), "2\n", "the first tab was moved to the end");
    w.click_with(tab(0), PointerButton::Middle, Modifiers::NONE);
    assert_eq!(w.s().tabs().count(), 2);
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.run("pane.moveTab", json!({"index": 1}));
    assert_eq!(w.s().groups[1].tabs.len(), 1);
}

#[test]
fn completion_list() {
    let mut w = text("alphabet alpine\n");
    w.press("down");
    w.type_("alp");
    w.run("tools.suggest", json!({}));
    assert!(w.s().completion.is_some());
    w.shot("completion");
    w.press("down");
    w.press("tab");
    let t = w.text();
    assert!(t.ends_with("\nalphabet") || t.ends_with("\nalpine"), "{t}");
}

#[test]
fn folding_with_the_gutter() {
    let mut w = text("top\n    in\n    in\nend\n");
    let g = at(&mut w, 0, 0.0) - vec2(11.0, 0.0);
    w.hover(g);
    w.click(g);
    assert_eq!(w.current().0.folds.len(), 1);
    w.shot("folded");
    w.click(g);
    assert_eq!(w.current().0.folds.len(), 0);
}

#[test]
fn context_menu_of_the_text() {
    let mut w = text("one two\n");
    let p = at(&mut w, 0, 5.0);
    w.click_with(p, PointerButton::Secondary, Modifiers::NONE);
    w.steps(2);
    w.shot("context");
    w.click_on("Select All");
    assert_eq!(w.marked(), "[one two\n]");
}

#[test]
fn spelling_menu() {
    let mut w = text("a sentense here\n");
    w.set("check_spelling", json!(true));
    let p = at(&mut w, 0, 4.0);
    w.click_with(p, PointerButton::Secondary, Modifiers::NONE);
    w.shot("spelling");
    w.click_on("sentence");
    assert_eq!(w.text(), "a sentence here\n");
    let p = at(&mut w, 0, 12.0);
    w.type_("teh");
    let _ = p;
}

#[test]
fn output_takes_the_keyboard_and_gives_it_back() {
    let mut w = text("one\n");
    let view = w.s().output_view();
    w.s().run("view.panel", &json!({})).ok();
    w.steps(2);
    assert_eq!(w.s().panel, Some(notebrace_engine::Panel::Output));
    w.click(pos2(400.0, 700.0));
    assert!(w.s().output_focused);
    assert_eq!(w.s().active_view(), Some(view));
    let p = {
        let id = w.s().groups[0].active.unwrap();
        w.ui().place_in(id, 0, 1.0).unwrap()
    };
    w.click(p);
    assert!(!w.s().output_focused);
    w.type_("X");
    assert_eq!(w.text(), "oXne\n");
}

#[test]
fn the_host_presses_keys_for_fields() {
    use notebrace_engine::config::{Platform, keys::Chord};
    let mut w = text("one two\n");
    let platform = if common::MAC { Platform::Mac } else { Platform::Linux };
    let key = |k: &str| Chord::parse_for(if common::MAC { k.to_owned() } else { k.replace("super", "ctrl") }.as_str(), platform).unwrap();
    w.ui().press(key("super+f"));
    w.steps(2);
    w.type_("two");
    w.ui().press(key("super+a"));
    w.steps(2);
    w.type_("one");
    assert_eq!(w.s().find.pattern, "one", "select all went to the field");
    assert_eq!(w.text(), "one two\n");
    w.ui().press(key("escape"));
    w.steps(2);
    assert_eq!(w.s().panel, None);
    w.ui().press(key("super+shift+f"));
    w.steps(2);
    w.type_("two");
    w.ui().press(key("enter"));
    w.until("results", |s| s.title().contains("Found in Files"));
    w.ui().press(key("tab"));
    w.steps(2);
    w.run("find.show", json!({"panel": "replace"}));
    w.ui().press(key("tab"));
    w.steps(2);
    w.type_("three");
    assert_eq!(w.s().find.replacement, "three", "tab goes to the next field");
    w.ui().press(key("super+shift+p"));
    w.steps(2);
    w.ui().press(key("escape"));
    w.steps(2);
    assert!(w.s().palette.is_none() && w.s().panel.is_some(), "the list closes first");
}

#[test]
fn letters_that_come_with_enter_are_not_lost() {
    let mut w = text("one\n");
    w.press(END);
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    w.h.input_mut().events.extend([enter, egui::Event::Text("two".into())]);
    w.steps(2);
    assert_eq!(w.text(), "one\ntwo\n");
}

#[test]
fn nothing_happens_to_the_text_under_a_question() {
    let mut w = text("one\n");
    w.type_("x");
    w.run("file.close", json!({}));
    w.steps(2);
    assert!(w.find("Save").is_some());
    assert!(!w.ui().run("edit.undo", &json!({})));
    w.steps(1);
    assert_eq!(w.text(), "xone\n");
    w.press("escape");
    assert!(w.ui().run("edit.undo", &json!({})));
    assert_eq!(w.text(), "one\n");
}

#[test]
fn a_question_gets_the_keys_while_a_field_of_find_had_them() {
    let mut w = text("one\n");
    w.type_("x");
    w.press(if common::MAC { "super+f" } else { "ctrl+f" });
    w.steps(2);
    w.type_("on");
    w.run("file.close", json!({}));
    w.steps(2);
    assert!(w.find("Save").is_some());
    w.type_("zz");
    assert_eq!(w.s().find.pattern, "on");
    // Escape answers the question and leaves the panel alone.
    w.press("escape");
    w.steps(2);
    assert!(w.find("Save").is_none());
    assert!(w.s().panel.is_some());
    assert_eq!(w.text(), "xone\n");
}

#[test]
fn data_on_one_line_is_laid_out_with_a_click_or_left_alone() {
    let json = format!("{{{}\"z\":1}}", (0..20).map(|i| format!("\"k{i}\":[1,2],")).collect::<String>());
    let mut w = text(&json);
    w.click_on("Leave it on one line");
    assert_eq!(w.text(), json);
    let offered = |w: &mut Win| w.s().active_view().is_some_and(|v| w.s().offer(v).is_some());
    assert!(!offered(&mut w));

    let mut w = text("");
    w.run("edit.paste", json!({"text": json}));
    w.steps(2);
    assert!(offered(&mut w));
    w.click_on("Beautify");
    assert!(w.text().starts_with("{\n  \"k0\": [\n    1,") && !offered(&mut w), "{}", w.text());
    w.type_("x");
    assert!(w.marked().ends_with("\n}x|"), "the keyboard is in the text: {}", w.marked());
}

#[cfg(unix)]
#[test]
fn a_right_click_on_a_name_leads_to_its_implementation() {
    let mut w = Win::project(&[("Cargo.toml", ""), ("main.rs", "fn main() {\n    made(1);\n}\n"), ("lib.rs", "make!(made);\n")]);
    let place = json!({"line": 0, "character": 6});
    let answer = json!({"uri": format!("file://{}/lib.rs", w.root.display()), "range": {"start": place, "end": place}});
    let server = fake::Fake::new("rust-analyzer", &json!({"reading": 1500, "answers": {"textDocument/implementation": answer}}));
    w.s().servers.look_in(vec![server.bin()]);
    w.open("main.rs");
    w.until("the look for servers", |s| s.servers.has_looked());
    let name = at(&mut w, 1, 6.0) + vec2(1.0, 4.0);
    w.click_with(name, PointerButton::Secondary, Modifiers::NONE);
    w.steps(3);
    w.shot("menu-implementation");
    w.click_on("Go to Implementation");
    let waiting = "Waiting for rust-analyzer, which is still reading the project";
    w.until("the server", |s| s.servers.waiting().as_deref() == Some(waiting));
    assert!(w.find(waiting).is_some(), "the status bar says it");
    w.until("the answer", |s| s.servers.waiting().is_none());
    assert_eq!(w.marked(), "make!(|made);\n");
}

/// A window with a question on its way: what `made` is. The server keeps the answer for now.
#[cfg(unix)]
fn waiting_for_an_answer() -> (Win, fake::Fake) {
    let mut w = Win::project(&[("Cargo.toml", ""), ("main.rs", "fn main() {\n    made(1);\n}\n"), ("lib.rs", "make!(made);\n")]);
    let place = json!({"line": 0, "character": 6});
    let answer = json!({"uri": format!("file://{}/lib.rs", w.root.display()), "range": {"start": place, "end": place}});
    let server = fake::Fake::new("rust-analyzer", &json!({"waits": true, "answers": {"textDocument/implementation": answer}}));
    w.s().servers.look_in(vec![server.bin()]);
    let path = w.root.join("main.rs");
    w.run("file.open", json!({"path": path, "line": 2, "column": 5}));
    w.until("the look for servers", |s| s.servers.has_looked());
    w.run("go.implementation", json!({}));
    w.until("the question", |_| !server.params("textDocument/implementation").is_empty());
    (w, server)
}

/// Lets the server answer, and says whether that led away from the text.
#[cfg(unix)]
fn has_moved(w: &mut Win, server: &fake::Fake) -> bool {
    w.until("somebody who notices", |s| s.servers.waiting().is_none());
    server.plan(&json!({}));
    // It hears this only after it has answered.
    w.until("the answer", |_| !server.params("$/cancelRequest").is_empty());
    w.steps(3);
    w.text() != "fn main() {\n    made(1);\n}\n"
}

#[cfg(unix)]
#[test]
fn an_answer_does_not_come_between_a_question_and_its_text() {
    let (mut w, server) = waiting_for_an_answer();
    w.run("file.rename", json!({}));
    w.type_("app");
    assert!(!has_moved(&mut w, &server), "main.rs is still in front");
    w.press("enter");
    let names: Vec<bool> = ["app.rs", "lib.rs", "main.rs"].iter().map(|name| w.root.join(name).exists()).collect();
    assert_eq!(names, [true, true, false]);
}

#[cfg(unix)]
#[test]
fn an_answer_leaves_those_alone_who_went_to_the_side_bar() {
    let (mut w, server) = waiting_for_an_answer();
    w.run("view.focusSideBar", json!({}));
    assert!(!has_moved(&mut w, &server));
}
