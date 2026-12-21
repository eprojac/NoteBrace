//! Questions over the window, and lines to type.
mod common;

use common::{Win, with_main};
use egui::pos2;
use notebrace_engine::Request;
use serde_json::json;

fn read(w: &Win, name: &str) -> String {
    std::fs::read_to_string(w.root.join(name)).unwrap()
}

#[test]
fn closing_the_window_saves_every_file() {
    let mut w = Win::project(&[("one.txt", "1\n"), ("two.txt", "2\n"), ("same.txt", "\n")]);
    for name in ["one.txt", "two.txt"] {
        w.open(name);
        w.type_("new ");
    }
    w.open("same.txt");
    w.set("keep_unsaved_text", json!(false));
    w.run("window.close", json!({}));
    assert!(w.shows("Save changes to 2 files?"));
    assert!(w.shows("one.txt, two.txt") || w.shows("two.txt, one.txt"));
    // Another question waits for its turn, and does not count as the same one.
    w.run("app.about", json!({}));
    assert!(!w.shows("NoteBrace"));
    w.click_on("Save All");
    assert!(w.shows("NoteBrace"));
    w.press("enter");
    assert_eq!((read(&w, "one.txt").as_str(), read(&w, "two.txt").as_str()), ("new 1\n", "new 2\n"));
    assert_eq!(w.ui().host_requests(), [Request::CloseWindow]);
}

#[test]
fn what_cannot_be_saved_stays_open() {
    let mut w = Win::project(&[("in/one.txt", "1\n")]);
    w.open("in/one.txt");
    w.type_("new ");
    w.set("keep_unsaved_text", json!(false));
    std::fs::remove_dir_all(w.root.join("in")).unwrap();
    // A file where the folder was: there is no place to write to.
    std::fs::write(w.root.join("in"), "").unwrap();
    w.run("window.close", json!({}));
    w.press("enter");
    w.steps(2);
    assert_eq!(w.text(), "new 1\n");
    assert!(w.ui().message().is_some() && w.ui().host_requests().is_empty(), "{:?}", w.ui().message());
}

#[test]
fn another_program_changed_the_file() {
    let mut w = Win::project(&[("a.txt", "mine\n")]);
    let path = w.root.join("a.txt");
    w.open("a.txt");
    w.type_("new ");
    std::fs::write(&path, "theirs, and longer\n").unwrap();
    w.run("file.save", json!({}));
    assert!(w.shows("Write over a.txt?"));
    w.press("enter");
    assert_eq!(read(&w, "a.txt"), "new mine\n");
    // When even that fails, one is told why.
    w.type_("more ");
    std::fs::write(&path, "theirs again, longer still\n").unwrap();
    w.run("file.save", json!({}));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    w.press("enter");
    w.steps(1);
    assert!(w.ui().message().is_some());
    assert_eq!(w.text(), "new more mine\n");
}

#[test]
fn saving_what_could_not_be_read_is_asked_about() {
    let mut w = Win::project(&[]);
    std::fs::write(w.root.join("old.txt"), b"caf\xe9 one\n").unwrap();
    w.open("old.txt");
    w.run("file.reopenWithEncoding", json!({"encoding": "UTF-8"}));
    w.type_("x");
    w.run("file.save", json!({}));
    assert!(w.shows("Save old.txt without the unreadable parts?"));
    w.press("escape");
    assert_eq!(std::fs::read(w.root.join("old.txt")).unwrap(), b"caf\xe9 one\n");
    w.run("file.save", json!({}));
    w.click_on("Save Anyway");
    assert_eq!(read(&w, "old.txt"), "xcaf\u{fffd} one\n");
    // Once is enough.
    w.type_("y");
    w.run("file.save", json!({}));
    assert_eq!(read(&w, "old.txt"), "xycaf\u{fffd} one\n");
}

/// Nothing is ever put in the Trash here: what was to go is gone already.
#[test]
fn deleting_says_what_goes() {
    let mut w = Win::project(&[("in/one.txt", "1\n"), ("two.txt", "2\n")]);
    for (name, says) in [("in", "The folder and everything in it go to the "), ("two.txt", "The file goes to the ")] {
        let path = w.root.join(name);
        w.run("file.trash", json!({"path": path}));
        assert!(w.shows(&format!("Delete {name}?")));
        assert!(w.written().iter().any(|t| t.text.starts_with(says)), "{name}");
        if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) }.unwrap();
        w.press("enter");
        assert!(w.ui().message().is_some(), "{name} was not there any more");
    }
}

#[test]
fn replacing_in_files_is_counted_first() {
    let mut w = Win::project(&[("one.txt", "cat and cat\n"), ("two.txt", "a cat\n"), ("three.txt", "a dog\n")]);
    for (from, to, title) in [("cat", "cow", "Replace 3 matches in 2 files?"), ("dog", "fox", "Replace 1 match in 1 file?")] {
        w.run("find.show", json!({"panel": "files"}));
        w.run("find.set", json!({"pattern": from, "replacement": to}));
        w.run("find.replaceInFiles", json!({}));
        w.until("the matches are counted", |s| !s.bg.is_searching());
        assert!(w.shows(title), "{title}");
        w.press("enter");
    }
    assert_eq!([read(&w, "one.txt"), read(&w, "two.txt"), read(&w, "three.txt")], ["cow and cow\n", "a cow\n", "a fox\n"]);
}

#[test]
fn replacing_more_than_can_be_counted_says_that_there_is_more() {
    let many = "cat\n".repeat(200_001);
    let mut w = Win::project(&[("one.txt", &many)]);
    w.run("find.show", json!({"panel": "files"}));
    w.run("find.set", json!({"pattern": "cat", "replacement": "cow"}));
    w.run("find.replaceInFiles", json!({}));
    w.until("the matches are counted", |s| !s.bg.is_searching());
    assert!(w.shows("Replace at least 200000 matches in 1 file?"));
    assert!(w.written().iter().any(|t| t.text.ends_with("Other files may have more: do the same again for them.")));
}

#[test]
fn a_line_is_typed_or_left() {
    let mut w = Win::project(&[("a.txt", "a\n")]);
    w.open("a.txt");
    for leave in ["escape", "a click elsewhere"] {
        w.run("file.rename", json!({}));
        w.steps(1);
        assert!(w.shows("New name") && w.shows("a.txt"));
        if leave == "escape" {
            w.press(leave)
        } else {
            w.click(pos2(700.0, 600.0))
        }
        assert!(!w.shows("New name"), "{leave}");
    }
    // Only the name is selected, without its ending. Nothing at all is no name.
    w.run("file.rename", json!({}));
    w.type_("b");
    w.press(&with_main("a"));
    w.press("backspace enter");
    assert!(w.shows("New name"));
    w.type_("  c.txt ");
    w.press("enter");
    assert!(w.root.join("c.txt").exists() && !w.root.join("a.txt").exists());
    w.type_("!");
    assert_eq!(w.text(), "a\n!", "and the text has the keyboard again");
}
