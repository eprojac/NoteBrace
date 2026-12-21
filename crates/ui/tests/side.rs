//! The side bar: the open files and the folders, with the mouse and with the keyboard.
mod common;

use std::collections::BTreeMap;

use common::{Win, main_key, with_main};
use egui::{Modifiers, PointerButton, Pos2, ViewportCommand, pos2, vec2};
use notebrace_engine::tools::git::FileStatus;
use notebrace_engine::{Request, words};
use serde_json::json;

/// One folder and three files in the folder of the project.
const FILES: [(&str, &str); 4] = [("a/x.txt", "x\n"), ("b.txt", "b\n"), ("c.txt", "c\n"), ("d.txt", "d\n")];

/// A place on the row called `name`, left of the close button.
fn row(w: &Win, name: &str) -> Pos2 {
    w.sign(name).rect.center()
}

/// Where the cross of that row is.
fn cross(w: &Win, name: &str) -> Pos2 {
    pos2(232.0 - 19.0, row(w, name).y)
}

fn names(w: &mut Win) -> Vec<String> {
    let tabs: Vec<_> = w.s().tabs().collect();
    tabs.iter().map(|v| w.s().doc_of(*v).unwrap().path.as_ref().unwrap().file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
fn the_keys_go_through_the_tree() {
    let mut w = Win::project(&FILES);
    let cases = [
        ("home down down enter", "b"),
        ("end enter", "d"),
        ("end down up enter", "c"),
        ("home up pagedown enter", "d"),
        ("end pageup down down enter", "b"),
        // Right opens the folder, and on a file goes down.
        ("home down right down enter", "x"),
        ("home down right enter", "x"),
        // Left goes to the folder a file is in, and then closes it.
        ("home down down left left down enter", "b"),
        // The folder stays the place to go on from, also when Enter opened and closed it.
        ("home down enter down enter", "x"),
        ("home down enter down enter", "b"),
    ];
    for (keys, opened) in cases {
        w.run("view.focusSideBar", json!({}));
        w.press(keys);
        assert_eq!(w.text(), format!("{opened}\n"), "{keys}");
        w.type_("!");
        assert_eq!(w.text(), format!("!{opened}\n"), "the text has the keyboard after {keys}");
        w.run("edit.undo", json!({}));
        w.run("tab.closeAll", json!({}));
    }
    // With nothing to go to, the keys do nothing.
    w.run("project.close", json!({}));
    w.run("view.focusSideBar", json!({}));
    w.press("down enter");
    assert!(w.s().active_view().is_none() && w.ui().host_requests().is_empty());
}

#[test]
fn enter_on_an_open_file_goes_to_it() {
    let mut w = Win::project(&FILES);
    w.open("b.txt");
    w.open("c.txt");
    w.run("view.focusSideBar", json!({}));
    w.press("enter");
    assert_eq!(w.text(), "c\n", "nothing was chosen yet");
    w.press("down enter");
    w.type_("!");
    assert_eq!(w.text(), "!b\n");
    // Escape only gives the keyboard back.
    w.run("view.focusSideBar", json!({}));
    w.press("down escape");
    w.type_("?");
    assert_eq!(w.text(), "!?b\n");
}

#[test]
fn a_click_opens_previews_and_folds() {
    let mut w = Win::project(&FILES);
    let b = row(&w, "b.txt");
    w.click(b);
    assert!(w.current().0.preview);
    // The folder is open after one click, and the keyboard goes on from it.
    let a = row(&w, "a");
    w.click(a);
    assert!(w.shows("x.txt"));
    w.press("down enter");
    assert_eq!(w.text(), "x\n");
    let a = row(&w, "a");
    w.click(a);
    let folder = w.root.join("a");
    assert!(!w.s().open_folders.contains(&folder));

    // Twice, and the tab is there to stay. Its row moves after the first click, because the list of the
    // open files grows above it, and the others still mean the same file.
    for n in [2, 3] {
        w.run("tab.closeAll", json!({}));
        let d = row(&w, "d.txt");
        w.clicks(d, n);
        w.steps(2);
        assert_eq!((w.text().as_str(), w.current().0.preview), ("d\n", false), "{n} clicks");
    }
    // Below the rows there is nothing to open, whatever was clicked on before.
    w.run("tab.closeAll", json!({}));
    w.clicks(pos2(100.0, 700.0), 2);
    w.steps(2);
    assert!(w.s().active_view().is_none());
    // A tab that is only a preview stays after a double click on its row too.
    let b = row(&w, "b.txt");
    w.click(b);
    assert!(w.current().0.preview);
    let open = row(&w, "b.txt");
    w.clicks(open, 2);
    w.steps(2);
    assert!(!w.current().0.preview);

    w.set("click_previews_file", json!(false));
    let c = row(&w, "c.txt");
    w.click(c);
    assert_eq!(w.text(), "b\n", "one click does nothing then");
    w.clicks(c, 2);
    w.steps(2);
    assert_eq!(w.text(), "c\n");
}

#[test]
fn open_files_are_shown_and_closed_with_a_click() {
    let mut w = Win::project(&FILES);
    for f in ["b.txt", "c.txt", "d.txt"] {
        w.open(f);
    }
    // A heading is nothing to click on.
    let heading = row(&w, "Tabs");
    w.click(heading);
    w.click_with(heading, PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(w.text(), "d\n");
    assert!(!w.shows("Close"), "and it has no menu");

    let b = row(&w, "b.txt");
    w.click(b);
    assert_eq!(w.text(), "b\n");
    let c = row(&w, "c.txt");
    w.click_with(c, PointerButton::Primary, main_key());
    assert_eq!(w.s().groups[0].shown.len(), 2, "both show, side by side");
    let end = cross(&w, "d.txt");
    w.click(end);
    assert_eq!(names(&mut w), ["b.txt", "c.txt"]);
    w.click_with(b, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(names(&mut w), ["c.txt"]);
    // The middle button does nothing to a file that is not open.
    let d = row(&w, "d.txt");
    w.click_with(d, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(names(&mut w), ["c.txt"]);
}

#[test]
fn alt_opens_and_closes_everything_inside() {
    let mut w = Win::project(&[("a/b/c/deep.txt", ""), ("a/node_modules/no.txt", ""), ("z.txt", "")]);
    let a = row(&w, "a");
    w.click_with(a, PointerButton::Primary, Modifiers::ALT);
    assert!(w.shows("deep.txt"));
    assert!(!w.shows("node_modules"), "hidden folders stay hidden");
    w.click(a);
    w.click(a);
    assert!(w.shows("deep.txt"), "the folders inside are still open");
    w.click_with(a, PointerButton::Primary, Modifiers::ALT);
    w.click(a);
    assert!(w.shows("b") && !w.shows("c"), "now they were closed too");
}

/// A link can lead to a folder it is in, and then the tree would have no end.
#[test]
fn a_tree_is_shown_sixty_levels_deep() {
    let name = |n: usize| format!("f{n}");
    let path: Vec<String> = (1..=63).map(name).collect();
    let mut w = Win::project(&[(&format!("{}/end.txt", path.join("/")), "")]);
    let root = row(&w, "f1");
    w.click_with(root, PointerButton::Primary, Modifiers::ALT);
    // The last row is the sixtieth folder: Enter closes it.
    w.press("end enter");
    let open = |n: usize| path[..n].iter().fold(w.root.clone(), |all, name| all.join(name));
    let (closed, above, below) = (open(60), open(59), open(61));
    let folders = &w.s().open_folders;
    assert!(!folders.contains(&closed) && folders.contains(&above) && folders.contains(&below));
}

#[test]
fn a_file_far_down_is_brought_in_sight() {
    let names: Vec<String> = (1..=90).map(|n| format!("file {n}.txt")).collect();
    let list: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "text\n")).collect();
    let mut w = Win::project(&list);
    w.open("file 80.txt");
    // Its tab is called the same, so the one after it tells.
    assert!(w.shows("file 81.txt") && !w.shows("file 2.txt"));
    w.wheel(pos2(80.0, 400.0), vec2(0.0, -5000.0));
    assert!(!w.shows("file 81.txt") && w.shows("file 2.txt"));
    w.set("side_bar", json!(false));
    w.run("view.revealInSideBar", json!({}));
    assert!(w.shows("file 81.txt"), "the side bar is back, with the file in it");
}

#[test]
fn files_are_renamed_and_deleted_after_a_question() {
    let mut w = Win::project(&FILES);
    w.open("b.txt");
    w.run("view.focusSideBar", json!({}));
    // Not the folder of the project itself.
    w.press("home down f2 delete");
    assert!(w.find("OK").is_none() && w.find("Cancel").is_none());
    w.press("down down f2");
    w.steps(1);
    assert!(w.shows("New name"));
    w.press(&with_main("a"));
    w.type_("e.txt");
    w.press("enter");
    assert!(w.root.join("e.txt").exists() && !w.root.join("b.txt").exists());
    assert_eq!(names(&mut w), ["e.txt"], "the open tab goes along");

    // Backspace alone is too easy to press by mistake.
    let renamed = w.root.join("e.txt");
    w.until("the new name is there", |s| s.bg.files().iter().any(|f| f.path == renamed));
    w.run("view.focusSideBar", json!({}));
    w.press("end backspace");
    w.steps(1);
    assert!(w.find("Cancel").is_none());
    for keys in ["delete", &with_main("backspace")] {
        w.press(keys);
        w.steps(1);
        assert!(w.find("Cancel").is_some(), "{keys}");
        w.press("escape");
    }
    assert!(w.root.join("d.txt").exists() && w.root.join("e.txt").exists(), "nothing goes without a yes");
}

#[test]
fn a_file_in_the_tree_has_a_menu() {
    let mut w = Win::project(&FILES);
    let path = w.root.join("c.txt");
    let c = row(&w, "c.txt");
    w.choose(c, "Copy Path");
    w.choose(c, words::REVEAL);
    assert_eq!(w.ui().host_requests(), [Request::SetClipboard(path.display().to_string()), Request::Reveal(path)]);
    w.choose(c, "Duplicate");
    assert_eq!(std::fs::read_to_string(w.root.join("c copy.txt")).unwrap(), "c\n");
    w.choose(c, "Rename\u{2026}");
    assert!(w.shows("New name"));
    w.press("escape");
    w.choose(c, words::MOVE_TO_TRASH);
    assert!(w.find("Cancel").is_some());
    w.press("escape");
    w.choose(c, "Open");
    assert_eq!(w.text(), "c\n");
    let b = row(&w, "b.txt");
    w.choose(b, "Open to the Side");
    assert_eq!((w.text().as_str(), w.s().groups[0].shown.len()), ("b\n", 2));
}

#[test]
fn a_folder_in_the_tree_has_a_menu() {
    let mut w = Win::project(&FILES);
    let a = row(&w, "a");
    w.choose(a, "New File\u{2026}");
    w.type_("new.txt");
    w.press("enter");
    assert!(w.root.join("a/new.txt").exists());
    assert_eq!(names(&mut w), ["new.txt"], "it is open to write in");
    w.run("file.close", json!({}));
    w.choose(a, "New Folder\u{2026}");
    w.type_("more");
    w.press("enter");
    assert!(w.root.join("a/more").is_dir());
    let folder = w.root.join("a");
    w.choose(a, "Copy Path");
    w.choose(a, words::REVEAL);
    assert_eq!(w.ui().host_requests(), [Request::SetClipboard(folder.display().to_string()), Request::Reveal(folder.clone())]);
    w.choose(a, "Find in Folder\u{2026}");
    assert_eq!(w.s().find.filter, format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR));
    w.run("view.closePanel", json!({}));
    w.choose(a, words::MOVE_TO_TRASH);
    assert!(w.find("Cancel").is_some());
    w.press("escape");
    w.choose(a, "Rename\u{2026}");
    w.press(&with_main("a"));
    w.type_("other");
    w.press("enter");
    assert!(w.root.join("other/new.txt").exists());
    // The folder of the project is only taken out of it.
    let root = row(&w, "sample");
    w.choose(root, "Take Out of Project");
    assert!(w.s().project.folders.is_empty() && w.root.exists());
}

#[test]
fn an_open_file_has_a_menu() {
    let mut w = Win::project(&FILES);
    w.open("b.txt");
    let path = w.root.join("b.txt");
    let tab = row(&w, "b.txt");
    w.choose(tab, "Copy Path");
    w.choose(tab, words::REVEAL);
    assert_eq!(w.ui().host_requests(), [Request::SetClipboard(path.display().to_string()), Request::Reveal(path)]);
    w.choose(tab, "Close");
    assert!(w.s().active_view().is_none());
    // A text without a file has no path to show or copy.
    w.run("file.new", json!({}));
    let tab = row(&w, "untitled");
    w.click_with(tab, PointerButton::Secondary, Modifiers::NONE);
    assert!(w.shows("Close") && !w.shows("Copy Path"));
}

#[test]
fn without_a_folder_there_is_a_button_to_open_one() {
    let mut w = Win::empty();
    assert!(w.shows("No folder is open"));
    w.click_on("Open Folder");
    assert_eq!(w.ui().host_requests(), [Request::OpenFolder { add: false }]);
}

/// On a Mac the strip at the top belongs to the title bar, which moves and zooms the window.
#[test]
fn the_strip_above_the_side_bar_moves_the_window() {
    let mut w = Win::project(&FILES);
    w.ui().title_inset = 78.0;
    w.steps(2);
    let strip = pos2(120.0, 12.0);
    w.hover(strip);
    w.button(strip, PointerButton::Primary, true, Modifiers::NONE);
    w.send(egui::Event::PointerMoved(strip + vec2(20.0, 0.0)));
    assert_eq!(w.window_commands(), [ViewportCommand::StartDrag]);
    w.button(strip, PointerButton::Primary, false, Modifiers::NONE);
    w.clicks(strip, 2);
    assert_eq!(w.window_commands(), [ViewportCommand::Maximized(true)]);
}

#[test]
fn what_git_says_is_seen_in_the_tree() {
    let files = [
        ("added", "A", FileStatus::Added),
        ("changed", "M", FileStatus::Modified),
        ("clash", "!", FileStatus::Conflicted),
        ("gone", "D", FileStatus::Deleted),
        ("ignored", "", FileStatus::Ignored),
        ("moved", "M", FileStatus::Renamed),
        ("unknown", "U", FileStatus::Untracked),
    ];
    let mut list: Vec<(String, &str)> = files.iter().map(|(name, ..)| ((*name).to_owned(), "")).collect();
    list.extend(["in/gone", "out/ignored", "plain/same", "same"].map(|n| (n.to_owned(), "")));
    let list: Vec<(&str, &str)> = list.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let mut w = Win::project(&list);
    let root = w.root.clone();
    let mut status: BTreeMap<_, _> = files.iter().map(|(name, _, status)| (root.join(name), *status)).collect();
    status.insert(root.join("in/gone"), FileStatus::Deleted);
    status.insert(root.join("out/ignored"), FileStatus::Ignored);
    w.s().bg.git.status = status;
    w.steps(2);
    let color = |name: &str| w.sign(name).color;
    for (name, letter, _) in files {
        let y = row(&w, name).y;
        let marks: Vec<String> = w
            .written()
            .into_iter()
            .filter(|t| t.rect.left() > 180.0 && t.rect.right() < 232.0 && t.rect.y_range().contains(y))
            .map(|t| t.text)
            .collect();
        assert_eq!(marks, [letter], "{name}");
        assert_ne!(color(name), color("same"), "{name}");
    }
    // A folder tells what is in it, but not that some of it is ignored.
    assert_eq!(color("in"), color("changed"));
    assert_eq!(color("out"), color("plain"));
}

#[test]
fn the_folder_of_the_project_folds_too() {
    let mut w = Win::project(&FILES);
    w.click(row(&w, "sample"));
    assert!(w.shows("sample") && !w.shows("b.txt") && !w.shows("a"));
    w.click(row(&w, "sample"));
    assert!(w.shows("b.txt"));
}
