//! What is around the text: panes and their tabs, the status bar, the menus, and the window itself.
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{END, Win, main_key, with_main};
use egui::{Event, ImeEvent, Modifiers, OutputCommand, PointerButton, Pos2, ViewportCommand, pos2, vec2};
use notebrace_engine::config::{Platform, keys::Chord};
use notebrace_engine::request::PaletteKind;
use notebrace_engine::{Layout, Request};
use serde_json::json;

const FILES: [(&str, &str); 3] = [("one.txt", "1\n"), ("two.txt", "2\n"), ("three.txt", "3\n")];

/// A window without a side bar and with these files open, the last one in front.
fn window(files: &[&str]) -> Win {
    let mut w = Win::project(&FILES);
    w.set("side_bar", json!(false));
    files.iter().for_each(|f| w.open(f));
    w
}

fn tab(i: usize) -> Pos2 {
    pos2(180.0 * i as f32 + 60.0, 17.0)
}

fn send(w: &mut Win, event: Event) {
    w.send(event);
    w.steps(1);
}

/// Presses `keys` the way the menu bar of a Mac does.
fn from_the_host(w: &mut Win, keys: &str) {
    let platform = if common::MAC { Platform::Mac } else { Platform::Linux };
    let keys = if common::MAC { keys.to_owned() } else { keys.replace("super", "ctrl") };
    w.ui().press(Chord::parse_for(&keys, platform).unwrap());
    w.steps(2);
}

#[test]
fn the_lines_between_panes_are_dragged() {
    let mut w = window(&["one.txt"]);
    for (panes, from, to) in [("two-beside", pos2(640.0, 300.0), pos2(900.0, 310.0)), ("two-stacked", pos2(300.0, 387.0), pos2(310.0, 600.0))] {
        w.run("view.panes", json!({"panes": panes}));
        let place = |w: &mut Win| {
            let layout = &w.s().layout;
            if panes == "two-beside" { layout.columns[1] } else { layout.rows[1] }
        };
        w.hover(from);
        w.shot(panes);
        w.drag(from, to, Modifiers::NONE);
        let size = if panes == "two-beside" { vec2(1280.0, 1.0) } else { vec2(1.0, 774.0) };
        let wanted = if panes == "two-beside" { to.x / size.x } else { to.y / size.y };
        assert!((place(&mut w) - wanted).abs() < 0.01, "{panes}: {} and not {wanted}", place(&mut w));
        // Not out of the window, however far one pulls.
        w.drag(to, to + vec2(2000.0, 2000.0), Modifiers::NONE);
        assert!((place(&mut w) - 0.94).abs() < 0.001);
        let edge = if panes == "two-beside" { pos2(1280.0 * 0.94, 300.0) } else { pos2(300.0, 774.0 * 0.94) };
        w.clicks(edge, 2);
        w.steps(2);
        assert_eq!(place(&mut w), 0.5, "{panes}: a double click makes them even");
    }
}

/// A wide pane in the middle cuts the line in two, and both parts are the same line.
#[test]
fn a_line_in_two_parts_moves_as_one() {
    let mut w = window(&[]);
    let cells = vec![[0, 0, 1, 1], [1, 0, 2, 1], [0, 1, 2, 2], [0, 2, 1, 3], [1, 2, 2, 3]];
    w.s().set_layout(Layout { columns: vec![0.0, 0.5, 1.0], rows: vec![0.0, 0.3, 0.6, 1.0], cells });
    w.steps(2);
    w.drag(pos2(640.0, 350.0), pos2(800.0, 350.0), Modifiers::NONE);
    assert_eq!(w.s().layout.columns[1], 0.5, "there is no line in the middle");
    w.drag(pos2(640.0, 700.0), pos2(800.0, 700.0), Modifiers::NONE);
    assert_eq!(w.s().layout.columns[1], 800.0 / 1280.0);
    w.drag(pos2(800.0, 100.0), pos2(400.0, 100.0), Modifiers::NONE);
    assert_eq!(w.s().layout.columns[1], 400.0 / 1280.0);
}

#[test]
fn an_empty_pane_is_chosen_and_filled_with_the_mouse() {
    let mut w = window(&["one.txt"]);
    w.run("view.panes", json!({"panes": "two-beside"}));
    let there = pos2(1000.0, 700.0);
    w.click(there);
    assert_eq!(w.s().focused, 1);
    w.clicks(there, 2);
    w.steps(2);
    assert_eq!(w.s().groups[1].tabs.len(), 1);
    w.type_("new");
    assert_eq!(w.text(), "new");
    // A click into the other text goes back to it.
    let first = w.s().groups[0].active.unwrap();
    let at = w.ui().place_in(first, 0, 1.0).unwrap();
    w.click(at);
    w.type_("!");
    assert_eq!((w.text().as_str(), w.s().focused), ("1!\n", 0));
}

#[test]
fn the_first_steps_are_listed_in_an_empty_window() {
    let cases = [("Open a file", Request::OpenFiles), ("Open a folder", Request::OpenFolder { add: false })];
    let mut w = Win::empty();
    for (label, asked) in cases {
        w.click_on(label);
        assert_eq!(w.ui().host_requests(), [asked]);
    }
    w.click_on("Run a command");
    assert_eq!(w.s().palette.as_ref().map(|p| p.kind.clone()), Some(PaletteKind::Commands));
    w.press("escape");
    w.click_on("New file");
    w.type_("first");
    assert_eq!(w.text(), "first");
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn files_are_dropped_on_the_window() {
    let mut w = window(&["one.txt"]);
    w.h.input_mut().hovered_files = vec![egui::HoveredFile::default()];
    w.steps(1);
    assert!(w.shows("Drop to open"));
    let files = ["two.txt", "three.txt"].map(|n| Arc::new(Dropped(w.root.join(n))) as egui::DroppedFileHandle);
    w.h.input_mut().hovered_files.clear();
    w.h.input_mut().dropped_files = files.into();
    w.steps(2);
    assert!(!w.shows("Drop to open"));
    assert_eq!((w.text().as_str(), w.s().tabs().count()), ("3\n", 3));
}

#[test]
fn two_fingers_change_the_size_of_the_text() {
    let mut w = window(&["one.txt"]);
    let size = |w: &mut Win| w.s().settings().text_size;
    let before = size(&mut w);
    // A little is nothing yet, but it adds up.
    send(&mut w, Event::Zoom(1.05));
    assert_eq!(size(&mut w), before);
    send(&mut w, Event::Zoom(1.05));
    assert_eq!(size(&mut w), before + 1.0);
    send(&mut w, Event::Zoom(0.9));
    assert_eq!(size(&mut w), before);
}

/// An input method shows what it has so far in the text before any of it is there.
#[test]
fn letters_are_composed_in_the_text() {
    let mut w = window(&["one.txt"]);
    let preedit = |text: &str| Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None });
    send(&mut w, preedit("e'"));
    assert!(w.shows("e'"));
    assert_eq!(w.text(), "1\n");
    w.shot("preedit");
    // The editor tells it nothing about the text around, so there is nothing to take away.
    send(&mut w, Event::Ime(ImeEvent::DeleteSurrounding { before_chars: 1, after_chars: 1 }));
    send(&mut w, Event::Ime(ImeEvent::Commit("\u{e9}".into())));
    assert!(!w.shows("e'"));
    assert_eq!(w.text(), "\u{e9}1\n");
    // What is composed goes when something else gets the keyboard.
    send(&mut w, preedit("hao"));
    w.run("go.byName", json!({}));
    w.press("escape");
    assert!(!w.shows("hao"));
}

#[test]
fn leaving_the_window_saves_and_coming_back_looks_again() {
    let mut w = window(&["one.txt"]);
    w.set("save_when_leaving", json!(true));
    w.type_("new ");
    w.h.input_mut().focused = false;
    w.steps(2);
    let path = w.root.join("one.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new 1\n");
    std::fs::write(&path, "written by another program\n").unwrap();
    w.h.input_mut().focused = true;
    w.until("the text is the file's", |s| s.current().is_ok_and(|(_, d)| d.buffer.text().to_string().starts_with("written")));
}

#[test]
fn a_font_that_is_not_there_is_told() {
    let mut w = window(&["one.txt"]);
    w.set("text_font", json!("No Such Font"));
    assert_eq!(w.ui().message(), Some("There is no font called No Such Font"));
}

#[test]
fn the_host_presses_copy_cut_paste_and_tab() {
    let mut w = window(&["one.txt"]);
    let copied =
        |w: &Win| w.h.output().platform_output.commands.iter().find_map(|c| if let OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None });
    w.run("find.show", json!({"panel": "find"}));
    w.type_("two");
    from_the_host(&mut w, "super+a");
    let platform = if common::MAC { Platform::Mac } else { Platform::Linux };
    for (key, left) in [("c", "two"), ("x", "")] {
        w.ui().press(Chord::parse_for(&with_main(key), platform).unwrap());
        w.steps(1);
        assert_eq!(copied(&w).as_deref(), Some("two"), "{key}");
        w.steps(1);
        assert_eq!(w.s().find.pattern, left, "{key}");
    }
    // Without a clipboard there is nothing to paste.
    from_the_host(&mut w, "super+v");
    assert_eq!(w.s().find.pattern, "");
    w.s().system_clipboard = Some(Arc::new(|| Some("pasted".into())));
    from_the_host(&mut w, "super+v");
    assert_eq!(w.s().find.pattern, "pasted");
    from_the_host(&mut w, "escape");

    w.run("settings.open", json!({}));
    let focused = |w: &Win| w.h.ctx.memory(|m| m.focused());
    let search = focused(&w);
    from_the_host(&mut w, "tab");
    assert_ne!(focused(&w), search);
    from_the_host(&mut w, "shift+tab");
    assert_eq!(focused(&w), search);
    from_the_host(&mut w, "escape");
    from_the_host(&mut w, "escape");

    // F2 marks a line in the text, and in the side bar it renames.
    w.set("side_bar", json!(true));
    w.run("view.focusSideBar", json!({}));
    w.press(END);
    from_the_host(&mut w, "f2");
    w.steps(1);
    assert!(w.shows("New name"));
}

#[test]
fn the_host_says_something() {
    let mut w = window(&["one.txt"]);
    w.ui().say("All is well", false);
    w.steps(1);
    let calm = w.sign("All is well").color;
    w.ui().say("Nothing works", true);
    w.steps(1);
    assert_ne!(w.sign("Nothing works").color, calm);
    w.ui().say("", false);
    w.steps(1);
    assert_eq!(w.ui().message(), None);
    // It goes by itself. What went wrong stays longer. A pass is a quarter of a second.
    for (bad, seconds) in [(false, 5), (true, 9)] {
        w.ui().say("Something", bad);
        w.steps(4 * seconds);
        assert!(w.shows("Something"), "{seconds} seconds are not over");
        w.steps(1);
        assert!(!w.shows("Something") && w.ui().message().is_none());
    }
}

#[test]
fn a_window_without_tabs_is_moved_by_its_title() {
    let mut w = window(&["one.txt"]);
    w.set("tab_bar", json!(false));
    let title = "one.txt \u{2014} sample";
    assert!(!w.shows(title), "the system's own title bar says it");
    w.ui().title_inset = 78.0;
    w.steps(1);
    let at = w.sign(title).rect.center();
    w.button(at, PointerButton::Primary, true, Modifiers::NONE);
    w.send(Event::PointerMoved(at + vec2(30.0, 0.0)));
    assert_eq!(w.window_commands(), [ViewportCommand::StartDrag]);
}

#[test]
fn the_room_beside_the_tabs_starts_a_text_or_moves_the_window() {
    let mut w = window(&["one.txt"]);
    let room = pos2(700.0, 17.0);
    w.hover(room);
    w.button(room, PointerButton::Primary, true, Modifiers::NONE);
    w.send(Event::PointerMoved(room + vec2(30.0, 0.0)));
    assert_eq!(w.window_commands(), [ViewportCommand::StartDrag]);
    w.button(room, PointerButton::Primary, false, Modifiers::NONE);
    w.clicks(room, 2);
    w.steps(2);
    w.click_on("New file");
    assert_eq!((w.s().tabs().count(), w.text().as_str()), (3, ""));
}

#[test]
fn tabs_are_kept_shown_beside_and_tinted() {
    let mut w = window(&["one.txt"]);
    w.run("file.open", json!({"path": w.root.join("two.txt"), "preview": true}));
    assert!(w.current().0.preview);
    w.clicks(tab(1), 2);
    w.steps(2);
    assert!(!w.current().0.preview);
    w.click_with(tab(0), PointerButton::Primary, main_key());
    assert_eq!(w.s().groups[0].shown.len(), 2);
    let plain = w.sign("one.txt").color;
    w.type_("new ");
    assert_eq!(w.sign("one.txt").color, plain);
    w.set("tint_unsaved_tabs", json!(true));
    assert_ne!(w.sign("one.txt").color, plain);
}

#[test]
fn a_tab_has_a_menu() {
    let mut w = window(&["one.txt", "two.txt", "three.txt"]);
    w.choose(tab(1), "Close Other Tabs");
    assert_eq!((w.s().tabs().count(), w.text().as_str()), (1, "2\n"));
}

#[test]
fn the_open_files_are_listed_at_the_end_of_the_strip() {
    let mut w = window(&["one.txt", "two.txt"]);
    w.type_("new ");
    w.click_on("Open files");
    assert!(w.shows("two.txt  \u{2022}"), "the dot says that it is not saved");
    w.pick("one.txt");
    w.type_("!");
    assert_eq!(w.text(), "!1\n");
}

#[test]
fn a_click_behind_a_list_goes_to_the_text() {
    let mut w = window(&["one.txt", "two.txt"]);
    w.run("tools.commands", json!({}));
    w.click(tab(0));
    assert!(w.s().palette.is_none());
    w.type_("!");
    assert_eq!(w.text(), "!1\n");
}

#[test]
fn the_status_bar_is_clicked_and_tells_more() {
    let mut w = window(&["one.txt"]);
    let left = w.sign("1 : 1").rect;
    w.click(left.center());
    assert_eq!(w.s().palette.as_ref().map(|p| p.kind.clone()), Some(PaletteKind::ByName(":".into())));
    w.press("escape");
    w.run("tools.recordMacro", json!({}));
    assert!(w.sign("1 : 1").rect.left() > left.left() + 10.0, "there is a dot before it now");
    w.run("tools.recordMacro", json!({}));

    let kind = w.sign("Plain Text").rect.center();
    w.hover(kind);
    w.click(kind);
    assert_eq!(w.s().palette.as_ref().map(|p| p.kind.clone()), Some(PaletteKind::Language));
    w.press("escape");

    // A text too long for the bar is whole in its tip.
    let long = "what went wrong here takes many words to tell ".repeat(8);
    w.ui().say(long.trim_end(), true);
    w.steps(1);
    let at = w.sign(long.trim_end()).rect.left_center() + vec2(40.0, 0.0);
    w.hover(at);
    w.steps(8);
    assert_eq!(w.written().iter().filter(|t| t.text == long.trim_end()).count(), 2);
}

#[test]
fn the_status_bar_tells_what_goes_on() {
    let mut w = window(&["one.txt"]);
    w.s().bg.beautifying = true;
    w.steps(1);
    assert!(w.shows("Beautifying"));
    w.s().bg.beautifying = false;
    w.s().project.builds =
        vec![serde_json::from_value(json!({"name": "Wait", "shell": if cfg!(windows) { "ping -n 60 127.0.0.1" } else { "sleep 60" }})).unwrap()];
    w.run("tools.build", json!({}));
    assert!(w.shows("Building with Wait"));
    w.click_on("Stop the build");
    w.until("the build is stopped", |s| s.bg.build.is_none());
    assert!(!w.shows("Building with Wait"));
}

#[test]
fn the_menu_bar_has_menus_in_menus() {
    let mut w = window(&["one.txt"]);
    w.ui().in_window_menu = true;
    w.steps(2);
    let before = w.s().settings().text_size;
    w.click_on("View");
    w.pick("Text Size");
    w.steps(2);
    w.pick("Larger Text");
    assert_eq!(w.s().settings().text_size, before + 1.0);
}

#[test]
fn the_status_bar_shows_what_it_is_told_to() {
    let mut w = window(&["one.txt"]);
    for (setting, text) in
        [("status_language", "Plain Text"), ("status_line_ending", "Unix (LF)"), ("status_indent", "Tabs, 4 wide"), ("status_encoding", "UTF-8")]
    {
        for on in [true, false] {
            w.set(setting, json!(on));
            let texts: Vec<_> = w.written().into_iter().map(|t| t.text).collect();
            assert_eq!(texts.iter().any(|t| t == text), on, "{setting}: {texts:?}");
        }
    }
}

#[test]
fn a_line_between_panes_without_room_stays() {
    let mut w = window(&[]);
    let cells = (0..3).map(|i| [i, 0, i + 1, 1]).collect();
    let columns = vec![0.0, 0.05, 0.1, 1.0];
    w.s().set_layout(Layout { columns: columns.clone(), rows: vec![0.0, 1.0], cells });
    w.steps(2);
    w.drag(pos2(64.0, 300.0), pos2(90.0, 300.0), Modifiers::NONE);
    assert_eq!(w.s().layout.columns, columns);
    w.drag(pos2(128.0, 300.0), pos2(640.0, 300.0), Modifiers::NONE);
    assert_eq!(w.s().layout.columns, [0.0, 0.05, 0.5, 1.0]);
}

/// A screen reader clicks without a pointer.
#[test]
fn a_tab_is_chosen_by_its_name() {
    use egui_kittest::kittest::Queryable;
    let mut w = window(&["one.txt", "two.txt"]);
    w.run("tools.commands", json!({}));
    w.h.get_all_by_label("one.txt").next().unwrap().click_accesskit();
    w.steps(3);
    assert_eq!(w.text(), "1\n");
    assert!(w.s().palette.is_none(), "the list over the text goes away");
    w.type_("x");
    assert_eq!(w.text(), "x1\n", "the keyboard is in the text");
}
