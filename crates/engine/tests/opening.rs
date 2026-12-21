//! Opening and closing files, folders and projects, and what a window asks before it does something.
mod common;

use std::path::Path;

use common::{Ed, folder};
use notebrace_engine::open::{difference, differences};
use notebrace_engine::request::AfterClose;
use notebrace_engine::text::Edit;
use notebrace_engine::{Layout, PaletteKind, Request, ViewId};
use serde_json::json;

/// A window with these files open, the last one in front.
fn with_tabs(root: &Path, names: &[&str]) -> Ed {
    let mut ed = Ed::empty();
    for name in names {
        ed.run("file.open", json!({"path": root.join(name)}));
    }
    ed.s.requests.clear();
    ed
}

fn id(ed: &Ed, title: &str) -> ViewId {
    ed.s.tabs().find(|v| ed.s.doc_of(*v).unwrap().title() == title).expect("a tab")
}

fn front(ed: &Ed) -> String {
    ed.s.current().unwrap().1.title()
}

/// The names of the tabs that show side by side in the focused pane.
fn shown(ed: &Ed) -> Vec<String> {
    ed.s.groups[ed.s.focused].shown.iter().map(|v| ed.s.doc_of(*v).unwrap().title()).collect()
}

#[test]
fn a_path_opens_as_what_it_is() {
    let (_dir, root) = folder(&[("one/a.txt", "a\nb"), ("two/b.txt", "b"), ("two.notebrace-project", r#"{"folders": [{"path": "two"}]}"#)]);
    let project = root.join("two.notebrace-project");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": root.join("one")}));
    assert_eq!(ed.s.project.roots(), [root.join("one")]);
    ed.run("file.open", json!({"path": root.join("two"), "add": true})).run("file.open", json!({"path": root.join("two"), "add": true}));
    assert_eq!(ed.s.project.roots(), [root.join("one"), root.join("two")], "a folder that is there already is not added once more");
    ed.run("file.open", json!({"path": project}));
    assert_eq!((ed.s.project.roots(), ed.tabs().len()), (vec![root.join("two")], 0));
    // What is dropped on the window joins what is there.
    let mut ed = Ed::empty();
    for name in ["one", "two", "one/a.txt"] {
        ed.s.open_any(&root.join(name), false).unwrap();
    }
    assert_eq!((ed.s.project.roots(), ed.tabs()), (vec![root.join("one"), root.join("two")], vec!["a.txt".to_owned()]));
    ed.s.open_any(&project, false).unwrap();
    assert_eq!(ed.s.project.roots(), [root.join("two")]);
    assert!(ed.s.open_folder(&root.join("one/a.txt"), false).unwrap_err().contains("is not a folder"));
}

#[test]
fn a_file_opens_beside_the_one_in_front_and_a_preview_never_takes_a_tab_away() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let mut ed = with_tabs(&root, &["a.txt", "c.txt"]);
    ed.run("file.open", json!({"path": root.join("b.txt"), "beside": true}));
    assert_eq!((shown(&ed), front(&ed)), (vec!["c.txt".into(), "b.txt".into()], "b.txt".into()));
    // Asking for it once more leaves both in sight.
    ed.s.show_beside(id(&ed, "c.txt"), id(&ed, "b.txt"));
    assert_eq!((shown(&ed).len(), front(&ed)), (2, "b.txt".into()));
    // A tab shown beside itself, or in another pane, is nothing to show.
    ed.s.show_beside(id(&ed, "a.txt"), id(&ed, "a.txt"));
    assert_eq!(front(&ed), "b.txt");
    // Looking at a file that is open goes to its tab, which stays a tab of its own.
    ed.run("file.open", json!({"path": root.join("a.txt"), "preview": true}));
    assert!(front(&ed) == "a.txt" && !ed.s.current().unwrap().0.preview);
    assert_eq!(ed.tabs().len(), 3);
}

#[test]
fn a_command_without_its_answer_asks_for_it() {
    let (_dir, root) = folder(&[("a.txt", "a")]);
    let mut ed = with_tabs(&root, &["a.txt"]);
    let view = ed.view();
    let file = root.join("a.txt");
    let prompt = Request::Prompt { title: "New name".into(), value: "a.txt".into(), command: "file.rename", param: "to", file: Some(file.clone()) };
    let table = [
        ("file.open", json!({}), Request::OpenFiles),
        ("file.openFolder", json!({}), Request::OpenFolder { add: false }),
        ("project.addFolder", json!({}), Request::OpenFolder { add: true }),
        ("project.open", json!({}), Request::OpenProject),
        ("project.save", json!({}), Request::SaveProjectAs),
        ("file.saveAs", json!({}), Request::SaveAs(view)),
        ("file.rename", json!({}), prompt),
        ("file.trash", json!({"path": file}), Request::ConfirmDelete(file.clone())),
        ("file.reveal", json!({}), Request::Reveal(file.clone())),
        ("file.reveal", json!({"path": root}), Request::Reveal(root.clone())),
        ("settings.folder", json!({}), Request::Reveal(notebrace_engine::files::dirs::user())),
        ("window.new", json!({}), Request::NewWindow),
        ("window.close", json!({}), Request::CloseWindow),
        ("app.about", json!({}), Request::About),
        ("app.quit", json!({}), Request::Quit),
        ("view.fullScreen", json!({}), Request::FullScreen),
    ];
    for (command, args, request) in table {
        assert_eq!(ed.run(command, args).asked(), [request], "{command}");
    }
    ed.cmd("file.reopenWithEncoding");
    assert_eq!(ed.s.palette.take().unwrap().kind, PaletteKind::Encoding { save: false });
    // A text without a file has no name to change and no place to show, and saving it asks where to.
    let mut ed = Ed::new("new|");
    let view = ed.view();
    assert_eq!(ed.cmd("file.save").asked(), [Request::SaveAs(view)]);
    for command in ["file.rename", "file.reveal", "file.copyPath", "file.switchHeader", "view.revealInSideBar"] {
        let why = ed.refused(command, json!({}));
        assert!(["save the text first", "the text has no file", "this text has no file yet"].contains(&why.as_str()), "{command}: {why}");
    }
}

#[test]
fn header_and_source_lead_to_each_other() {
    let (_dir, root) = folder(&[("part.h", ""), ("part.cpp", ""), ("part.txt", ""), ("alone.c", "")]);
    let mut ed = with_tabs(&root, &["part.h"]);
    ed.cmd("file.switchHeader");
    assert_eq!(front(&ed), "part.cpp");
    ed.cmd("file.switchHeader");
    assert_eq!((front(&ed), ed.tabs().len()), ("part.h".into(), 2));
    for name in ["alone.c", "part.txt"] {
        ed.run("file.open", json!({"path": root.join(name)}));
        assert_eq!(ed.refused("file.switchHeader", json!({})), "no other file with this name");
    }
}

#[test]
fn files_and_folders_are_made_copied_and_forgotten_from_the_side_bar() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("sub/b.txt", "b"), ("sub/c.txt", "c")]);
    let mut ed = with_tabs(&root, &["a.txt", "sub/b.txt", "sub/c.txt"]);
    ed.run("file.createFolder", json!({"path": root.join("new")}));
    assert!(root.join("new").is_dir());
    let copy = ed.s.run("file.duplicate", &json!({"path": root.join("a.txt")})).unwrap();
    assert_eq!(std::fs::read_to_string(copy.as_str().unwrap()).unwrap(), "a");
    for command in ["file.createFolder", "file.create"] {
        assert!(ed.s.run(command, &json!({"path": root.join("a.txt")})).is_err(), "{command}: the name is taken");
    }
    assert_eq!(ed.run("file.copyPath", json!({"path": "/some/where"})).asked(), [Request::SetClipboard("/some/where".into())]);
    ed.cmd("file.copyPath");
    assert_eq!(ed.asked(), [Request::SetClipboard(root.join("sub").join("c.txt").display().to_string())]);
    // What is not there cannot go to the Trash, and nothing closes for it.
    assert!(ed.s.run("file.trash", &json!({"path": root.join("missing"), "confirmed": true})).is_err());
    assert_eq!(ed.tabs().len(), 3);
    // A folder that went takes its tabs along. A text with changes is the only copy now and stays.
    ed.type_("mine ").s.path_gone(&root.join("sub"));
    assert_eq!(ed.tabs(), ["a.txt", "c.txt"]);
}

#[test]
fn tabs_are_shown_kept_and_moved_by_their_id() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c"), ("d.txt", "d")]);
    let mut ed = with_tabs(&root, &["a.txt", "b.txt", "c.txt"]);
    let (a, b) = (id(&ed, "a.txt").0, id(&ed, "b.txt").0);
    ed.run("tab.toggleShown", json!({"view": a}));
    assert_eq!((shown(&ed), front(&ed)), (vec!["a.txt".into(), "c.txt".into()], "a.txt".into()));
    ed.run("tab.toggleShown", json!({"view": a}));
    assert_eq!((shown(&ed), front(&ed)), (vec!["c.txt".to_owned()], "c.txt".into()));
    // The only one that shows goes on showing.
    let c = id(&ed, "c.txt").0;
    ed.run("tab.toggleShown", json!({"view": c})).run("tab.toggleShown", json!({"view": a})).run("tab.activate", json!({"view": b}));
    assert_eq!(shown(&ed), ["b.txt"], "a plain click shows one tab alone");
    assert!(ed.refused("tab.activate", json!({"view": 9999})).contains("no such tab"));
    ed.run("file.open", json!({"path": root.join("d.txt"), "preview": true}));
    let d = id(&ed, "d.txt").0;
    ed.run("tab.keep", json!({"view": d}));
    assert!(!ed.s.current().unwrap().0.preview);
    for (tab, index, after) in [(a, 3, "b.txt c.txt a.txt d.txt"), (d, 0, "d.txt b.txt c.txt a.txt"), (b, 99, "d.txt c.txt a.txt b.txt")] {
        ed.run("tab.move", json!({"view": tab, "group": 0, "index": index}));
        assert_eq!(ed.tabs().join(" "), after);
    }
    ed.run("tab.move", json!({"view": a, "group": 5})).run("tab.move", json!({"view": 9999, "group": 0}));
    assert_eq!(ed.tabs().len(), 4, "to a pane that is not there, or a tab that is not there");
    ed.s.requests.clear();
    ed.run("tab.toNewWindow", json!({"view": a}));
    let asked = ed.asked();
    let [Request::TabToNewWindow(moved)] = asked.as_slice() else { panic!("{asked:?}") };
    assert_eq!(moved, &moved.clone());
    assert_eq!(ed.tabs(), ["d.txt", "c.txt", "b.txt"]);
    // With a key held down they come in the order they were used.
    ed.run("tab.select", json!({"index": 8}));
    for next in ["d.txt", "c.txt", "b.txt"] {
        ed.run("tab.recent", json!({"forward": true}));
        assert_eq!(front(&ed), next);
    }
    assert_eq!(Ed::empty().refused("tab.recent", json!({})), "no tab is open");
}

#[test]
fn panes_keep_the_tabs_of_those_that_go() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let mut ed = with_tabs(&root, &["a.txt", "b.txt", "c.txt"]);
    ed.run("view.panes", json!({"panes": "three-beside"})).run("pane.moveTab", json!({"index": 2})).run("pane.focus", json!({"index": 1}));
    assert!(ed.s.current().is_err(), "an empty pane has no text");
    assert_eq!(ed.s.title(), "NoteBrace");
    ed.run("pane.focus", json!({"index": 9}));
    assert_eq!(ed.s.focused, 1, "there is no tenth pane");
    ed.run("pane.focusNext", json!({"forward": true}));
    assert_eq!(front(&ed), "c.txt");
    ed.run("pane.moveTabNext", json!({"forward": true}));
    assert_eq!(ed.s.focused, 0);
    ed.run("pane.focus", json!({"index": 2})).cmd("pane.close");
    assert_eq!((ed.s.groups.len(), ed.s.focused), (2, 1), "the pane before it has the keyboard now");
    ed.cmd("pane.close");
    assert_eq!((ed.s.groups.len(), ed.tabs().len()), (1, 3));
    assert_eq!(ed.refused("pane.close", json!({})), "there is only one pane");
    // The tab of a pane that goes comes to the front when the last one left is empty.
    ed.run("view.panes", json!({"panes": "three-beside"})).run("pane.moveTab", json!({"index": 2})).run("view.panes", json!({"panes": "two-beside"}));
    assert_eq!(ed.s.groups[1].active, Some(id(&ed, "c.txt")));
    assert!(ed.refused("view.panes", json!({"panes": "a-spiral"})).contains("no such arrangement"));
}

#[test]
fn the_grid_of_panes_says_where_its_lines_run() {
    for (name, cells) in [("one", 1), ("two-stacked", 2), ("three-stacked", 3), ("two-by-two", 4), ("four-beside", 4)] {
        assert_eq!(Layout::named(name).unwrap().len(), cells, "{name}");
    }
    assert_eq!(Layout::with_groups(9).len(), 9);
    // Five panes: three above, and below them one and a wide one. The second line between the columns
    // stops at the wide pane.
    let five = Layout::with_groups(5);
    assert_eq!((five.len(), five.runs(true, 1), five.runs(true, 2)), (5, vec![(0, 2)], vec![(0, 1)]));
    assert_eq!(five.runs(false, 1), [(0, 3)]);
    assert!(Layout { cells: Vec::new(), ..Layout::default() }.checked().is_none() && five.checked().is_some());
    // A pane in the middle column that reaches from top to bottom splits the line between the rows.
    let split = Layout { cells: vec![[0, 0, 1, 1], [0, 1, 1, 2], [1, 0, 2, 2], [2, 0, 3, 1], [2, 1, 3, 2]], ..Layout::grid(3, 2) };
    assert_eq!(split.runs(false, 1), [(0, 1), (2, 3)]);
}

#[test]
fn the_window_goes_with_its_last_tab_only_when_nothing_else_is_open() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b")]);
    let closes = |ed: &mut Ed| ed.asked().contains(&Request::CloseWindow);
    let mut ed = with_tabs(&root, &["a.txt", "b.txt"]);
    ed.set("last_tab_closes_window", json!(true));
    let b = id(&ed, "b.txt").0;
    assert!(!closes(ed.run("file.close", json!({"view": b}))), "another tab is left");
    assert!(closes(ed.cmd("file.close")));
    ed.set("last_tab_closes_window", json!(false)).run("file.open", json!({"path": root.join("a.txt")})).cmd("pane.new");
    assert!(!closes(ed.cmd("file.close")), "this pane is empty, the other one is not");
    ed.run("pane.focus", json!({"index": 0}));
    assert!(!closes(ed.cmd("file.close")), "the tab went, the window stays");
    assert!(closes(ed.cmd("file.close")), "asked once more there is only the window to close");
    ed.run("file.openFolder", json!({"path": root}));
    assert!(!closes(ed.cmd("file.close")), "a folder is open");
    ed.set("last_tab_closes_window", json!(true)).run("file.open", json!({"path": root.join("a.txt")}));
    assert!(!closes(ed.cmd("file.close")), "the folder is still open");
    assert!(closes(ed.cmd("file.close")));
    // Text that would be lost is asked about, and the window goes when that is answered.
    let mut ed = Ed::new("|");
    ed.set("keep_unsaved_text", json!(false)).type_("x").cmd("window.close");
    let views = vec![ed.view()];
    assert_eq!(ed.asked(), [Request::ConfirmClose { views: views.clone(), then: AfterClose::CloseWindow }]);
    ed.s.close(&views, true, AfterClose::CloseWindow);
    assert_eq!((ed.asked(), ed.tabs().len()), (vec![Request::CloseWindow], 0));
}

#[test]
fn closed_files_come_back_until_none_is_left() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let mut ed = with_tabs(&root, &["a.txt", "b.txt", "c.txt"]);
    ed.cmd("tab.closeAll").run("file.open", json!({"path": root.join("c.txt")}));
    std::fs::remove_file(root.join("b.txt")).unwrap();
    // One is open again and one is gone, so the third is next.
    ed.cmd("file.reopenClosed");
    assert_eq!(ed.tabs(), ["c.txt", "a.txt"]);
    assert_eq!(ed.refused("file.reopenClosed", json!({})), "no closed file to open again");
    ed.cmd("tab.closeAll");
    std::fs::remove_file(root.join("a.txt")).unwrap();
    std::fs::remove_file(root.join("c.txt")).unwrap();
    assert_eq!(ed.s.reopen_closed().unwrap_err(), "no closed file to open again");
}

#[test]
fn saving_tidies_line_ends_as_the_settings_say() {
    let text = "a  \nb \t\nc ";
    for (trim, newline, after) in
        [("never", false, "a  \nb \t\nc "), ("never", true, "a  \nb \t\nc \n"), ("always", false, "a\nb\nc"), ("except_caret", true, "a\nb \t\nc\n")]
    {
        let (_dir, root) = folder(&[("a.txt", text)]);
        let mut ed = with_tabs(&root, &["a.txt"]);
        ed.set("trim_lines_on_save", json!(trim)).set("end_with_newline_on_save", json!(newline));
        ed.run("caret.set", json!({"offset": 6})).cmd("file.save");
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), after, "{trim} {newline}");
        assert_eq!(ed.messages(), ["Saved a.txt"]);
    }
}

#[test]
fn saving_everything_leaves_texts_without_a_file_to_a_question() {
    let (_dir, root) = folder(&[("a.txt", "a")]);
    let mut ed = with_tabs(&root, &["a.txt"]);
    ed.type_("x").run("file.new", json!({"text": "new"}));
    let new = ed.view();
    ed.s.requests.clear();
    ed.cmd("file.saveAll");
    assert!(ed.s.requests.contains(&Request::SaveAs(new)));
    assert_eq!(ed.messages(), ["Saved 1 file"]);
}

#[test]
fn line_endings_and_encodings_are_changes_until_they_are_saved() {
    let (_dir, root) = folder(&[("a.txt", "é\n")]);
    let mut ed = with_tabs(&root, &["a.txt"]);
    for (to, bytes, dirty) in [("unix", "é\n", false), ("mac", "é\r", true), ("windows", "é\r\n", true), ("unix", "é\n", true)] {
        ed.run("view.lineEnding", json!({"to": to}));
        assert_eq!(ed.s.current().unwrap().1.is_dirty(), dirty, "{to}");
        ed.cmd("file.save");
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), bytes, "{to}");
    }
    assert!(ed.refused("view.lineEnding", json!({"to": "other"})).starts_with("bad parameters"));
    // Another encoding is written at once, and one that cannot hold the text is not taken.
    ed.run("view.encoding", json!({"encoding": "Western (Windows 1252)"}));
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"\xe9\n");
    ed.run("caret.moveTo", json!({"to": "fileEnd"})).type_("\u{4e2d}");
    let why = ed.refused("view.encoding", json!({"encoding": "Western (DOS 850)"}));
    assert!(why.contains("a.txt"), "{why}");
    assert_eq!(ed.s.current().unwrap().1.encoding.name(), "Western (Windows 1252)");
    for command in ["view.encoding", "file.reopenWithEncoding"] {
        assert!(ed.refused(command, json!({"encoding": "Elvish"})).contains("no encoding `Elvish`"), "{command}");
    }
    assert_eq!(ed.refused("file.reopenWithEncoding", json!({"encoding": "UTF-8"})), "save the changes first");
    // A new text only notes it.
    let mut ed = Ed::new("new|");
    ed.run("view.encoding", json!({"encoding": "UTF-16 LE"})).run("view.encoding", json!({"encoding": "UTF-16 LE"})).cmd("view.encoding");
    assert_eq!(ed.s.current().unwrap().1.encoding.name(), "UTF-16 LE");
    assert_eq!(ed.s.palette.take().unwrap().kind, PaletteKind::Encoding { save: true });
}

#[test]
fn new_texts_get_the_line_ending_of_the_settings() {
    let mut ed = Ed::empty();
    for (setting, label) in [("windows", "Windows (CRLF)"), ("unix", "Unix (LF)")] {
        ed.set("new_file_line_ending", json!(setting)).cmd("file.new");
        assert_eq!(ed.s.current().unwrap().1.line_ending.label(), label);
    }
}

#[test]
fn a_kept_text_is_not_asked_about_the_other_version_again() {
    let (_dir, root) = folder(&[("a.txt", "a")]);
    let mut ed = with_tabs(&root, &["a.txt"]);
    ed.type_("mine ");
    std::fs::write(root.join("a.txt"), "theirs").unwrap();
    ed.wait(|s| s.current().unwrap().1.changed_on_disk);
    assert!(ed.messages().concat().contains("a.txt has changed on the disk"));
    ed.cmd("file.keepMine");
    assert!(!ed.s.current().unwrap().1.changed_on_disk && ed.s.current().unwrap().1.is_dirty());
    ed.cmd("file.save");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "mine a");
    assert_eq!(ed.asked(), []);
    ed = Ed::new("no file|");
    ed.cmd("file.keepMine").is("no file|");
}

#[test]
fn files_open_with_a_word_about_what_is_unusual() {
    let (_dir, root) = folder(&[("long.rs", "fn a() {}\n"), ("mixed.txt", "a\r\nb\n")]);
    let mut ed = Ed::empty();
    ed.set("large_file_limit", json!(5)).run("file.open", json!({"path": root.join("long.rs")}));
    assert!(ed.messages().concat().contains("long.rs is large"));
    ed.run("file.open", json!({"path": root.join("mixed.txt")}));
    assert!(ed.messages().concat().contains("mixed line endings"));
    // More than can be read as text: the file has that size, but nothing in it was written.
    let path = root.join("huge.txt");
    std::fs::write(&path, "text\n".repeat(20_000)).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_len(notebrace_engine::files::MAX_FILE_SIZE + 1).unwrap();
    ed.run("file.open", json!({"path": path}));
    assert!(ed.messages().concat().contains("huge.txt is too large to open as text"));
    assert!(ed.s.shows_bytes(ed.view()));
    ed.s.go_to_line(ed.view(), 3, 0);
    assert!(ed.s.shows_bytes(ed.view()), "there are no lines to go to");
    assert!(ed.s.open_file(&root.join("no/such/folder/a.txt"), false).unwrap_err().starts_with("a.txt: "));
}

#[cfg(unix)]
#[test]
fn a_link_keeps_its_own_name() {
    let (_dir, root) = folder(&[("real.txt", "text")]);
    std::os::unix::fs::symlink(root.join("real.txt"), root.join("link.txt")).unwrap();
    assert_eq!(with_tabs(&root, &["real.txt", "link.txt"]).tabs(), ["real.txt", "link.txt"]);
}

#[test]
fn two_texts_differ_only_where_they_do() {
    assert_eq!(difference("\u{e9}", "\u{169}"), Some(Edit::replace(0..2, "\u{169}")), "their last bytes are the same, the letters are not");
    assert_eq!(differences("a\nb\nc\n", "x\nb\ny\n"), [Edit::replace(0..1, "x"), Edit::replace(4..5, "y")]);
    assert_eq!(differences("a\n", "a\n"), []);
    // With very long texts everything between the first and the last difference is one edit.
    let long = "line\n".repeat(4_000_001);
    assert_eq!(differences(&format!("a\n{long}b"), &format!("x\n{long}y")).len(), 1);
}

#[test]
fn a_page_the_app_writes_is_used_again() {
    let mut ed = Ed::empty();
    ed.cmd("app.keyList").cmd("file.new").cmd("app.keyList");
    assert_eq!(ed.tabs(), ["Keys", "untitled"]);
    let first = ed.text();
    let keys = vec![
        notebrace_engine::config::keys::defaults(notebrace_engine::config::keys::KeyScheme::Sublime, notebrace_engine::config::Platform::Linux)
            .to_vec(),
    ];
    ed.s.prefs.keymap = notebrace_engine::config::keys::Keymap::new(keys);
    ed.cmd("app.keyList");
    assert!(ed.text() != first && ed.tabs().len() == 2, "the same page with the keys there are now");
    assert_eq!(ed.refused("edit.undo", json!({})), "this text cannot be changed");
}
