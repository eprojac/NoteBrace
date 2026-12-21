//! The list at the top of the window: what it says when it is empty, what it shows while one looks, and
//! what choosing does.
mod common;

use common::{Ed, folder};
use notebrace_engine::palette::{How, home};
use notebrace_engine::symbols::Place;
use notebrace_engine::{PaletteKind, Session};
use serde_json::json;

fn labels(ed: &Ed) -> Vec<String> {
    ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect()
}

fn front(ed: &Ed) -> String {
    ed.s.current().map(|(_, d)| d.title()).unwrap_or_default()
}

fn has_found(files: usize) -> impl Fn(&Session) -> bool {
    move |s| s.bg.files().len() == files && s.bg.symbols.progress() == (files, files)
}

/// A window with a folder open, all of it read.
fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, std::path::PathBuf, Ed) {
    let (dir, root) = folder(files);
    let mut ed = Ed::empty();
    ed.s.open_folder(&root, false).unwrap();
    ed.wait(has_found(files.len()));
    (dir, root, ed)
}

const CODE: &[(&str, &str)] =
    &[("main.rs", "fn main() {}\n\nfn other() {}\n"), ("tree.rs", "struct Tree;\n\nfn grow() {}\n"), ("notes.md", "# Plan\n")];

#[test]
fn an_empty_list_says_what_to_do() {
    let by_name = |text: &str| PaletteKind::ByName(text.into());
    let places = PaletteKind::Places { title: "Uses of it".into(), places: Vec::new() };
    let names = "File name, then :line, @symbol or #text";
    let table = [
        (by_name(""), "", names, "Open a folder to find its files here"),
        (by_name(""), "qqq", names, "Nothing matches"),
        (by_name(""), "qqq@a", names, "Nothing matches"),
        (by_name(""), ":", names, "Type a line number"),
        (by_name(""), "#", names, "Type a word from this file"),
        (by_name(""), "#qqq", names, "Nothing matches"),
        (by_name(""), "@", names, "No symbols in this file"),
        (by_name(""), "@qqq", names, "Nothing matches"),
        (PaletteKind::ProjectSymbols, "", "Symbol in the project", "Type the name of a function, type or heading"),
        (PaletteKind::ProjectSymbols, "qqq", "Symbol in the project", "Nothing matches"),
        (PaletteKind::ClipboardHistory, "", "Earlier copies", "Nothing was copied yet"),
        (PaletteKind::Recent, "", "Recent folder, project or file", "Nothing was opened yet"),
        (PaletteKind::Builds, "", "Build", "No build fits this file"),
        (PaletteKind::Commands, "qqqq", "Run a command", "Nothing matches"),
        (PaletteKind::Language, "qqqq", "Language", "Nothing matches"),
        (PaletteKind::Theme, "qqqq", "Colours", "Nothing matches"),
        (PaletteKind::KeyScheme, "qqqq", "Key scheme", "Nothing matches"),
        (PaletteKind::Snippets, "qqqq", "Snippet", "Nothing matches"),
        (PaletteKind::Encoding { save: true }, "qqqq", "Save with encoding", "Nothing matches"),
        (PaletteKind::Encoding { save: false }, "qqqq", "Open again with encoding", "Nothing matches"),
        (places, "", "Uses of it", "Nothing matches"),
    ];
    for (kind, query, placeholder, note) in table {
        let mut ed = Ed::new("some words|");
        ed.s.show_palette(kind.clone());
        ed.s.palette_type(query);
        // There is nothing to move to.
        ed.s.palette_move(1);
        let p = ed.s.palette.as_ref().unwrap();
        assert!(p.items.is_empty(), "{kind:?} {query}: {:?}", p.items);
        assert_eq!((p.placeholder(), p.empty_note()), (placeholder, note), "{kind:?} {query}");
        // Enter closes it and changes nothing. The list that stays open stays as it is.
        ed.s.palette_accept(How::Keep);
        assert!(ed.s.palette.is_some());
        ed.s.palette_accept(How::Here);
        assert!(ed.s.palette.is_none());
        ed.is("some words|");
    }
    // Without a text there are no lines to go to, whatever number it is.
    let mut ed = Ed::empty();
    ed.run("go.byName", json!({"text": ":3"}));
    assert_eq!((labels(&ed).len(), ed.s.palette.as_ref().unwrap().empty_note()), (0, "Nothing matches"));
}

#[test]
fn symbols_of_the_project_come_best_first_and_lead_to_their_file() {
    let files = [("a.rs", "fn grow_up() {}\nfn grow() {}\n"), ("b.rs", "\nfn grow() {}\nfn other() {}\n")];
    let (_dir, _root, mut ed) = project(&files);
    ed.cmd("go.symbolInProject");
    ed.s.palette_type("grow");
    let found: Vec<(String, String)> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| (i.label.clone(), i.detail.clone())).collect();
    let wanted = [("grow", "a.rs:2"), ("grow", "b.rs:2"), ("grow_up", "a.rs:1")].map(|(name, at)| (name.to_owned(), at.to_owned()));
    assert_eq!(found, wanted);
    ed.s.palette_move(1);
    ed.s.palette_accept(How::Here);
    assert_eq!((front(&ed), ed.marked()), ("b.rs".into(), "\nfn |grow() {}\nfn other() {}\n".into()));
}

#[test]
fn a_list_that_is_closed_takes_no_keys() {
    let mut ed = Ed::new("a|b");
    ed.s.palette_type("main");
    ed.s.palette_move(1);
    ed.s.palette_select(3);
    ed.s.palette_preview();
    ed.s.palette_refresh();
    ed.s.palette_accept(How::Here);
    ed.s.palette_accept(How::Keep);
    ed.s.palette_cancel();
    assert!(ed.s.palette.is_none() && ed.tabs().len() == 1);
    ed.is("a|b");
}

#[test]
fn what_is_looked_at_leaves_no_trace() {
    let (_dir, root, mut ed) = project(CODE);
    ed.run("file.open", json!({"path": root.join("main.rs"), "line": 3}));
    let before = ed.marked();
    ed.run("go.byName", json!({"text": ""}));
    // Symbols and lines of another file, then the other file alone, and then nothing.
    for (query, shown) in [("tree@gro", "tree.rs"), ("tree:1", "tree.rs"), ("tree", "tree.rs"), ("notes", "notes.md"), ("", "main.rs")] {
        ed.s.palette_type(query);
        ed.s.palette_type(query);
        assert_eq!(front(&ed), shown, "{query}");
        assert!(ed.tabs().len() <= 2, "one tab at most to look at: {:?}", ed.tabs());
    }
    ed.is(&before);
    ed.s.palette_type("tree@");
    assert_eq!(labels(&ed), ["Tree", "grow"]);
    ed.s.palette_type("@");
    assert_eq!((labels(&ed), front(&ed)), (vec!["main".into(), "other".into()], "main.rs".into()));
    ed.s.palette_type("no-such-file@");
    assert!(labels(&ed).is_empty());
    ed.s.palette_type("tree");
    ed.s.palette_cancel();
    assert_eq!((ed.tabs(), front(&ed)), (vec!["main.rs".to_owned()], "main.rs".into()));
    ed.is(&before);
    // A file with a tab is shown there. One that is very large is only named.
    ed.run("file.open", json!({"path": root.join("tree.rs")})).run("go.byName", json!({"text": ""}));
    ed.s.palette_type("main");
    assert_eq!((front(&ed), ed.tabs().len()), ("main.rs".into(), 2));
    ed.s.palette_cancel();
    assert_eq!(front(&ed), "tree.rs");
    std::fs::File::create(root.join("large.txt")).unwrap().set_len(9_000_000).unwrap();
    ed.s.show_palette(PaletteKind::ByName(String::new()));
    ed.s.palette_type(&root.join("large.txt").display().to_string());
    assert_eq!((labels(&ed), front(&ed)), (vec!["large.txt".into()], "tree.rs".into()));
}

#[test]
fn a_fold_opens_to_look_inside_and_closes_again() {
    let mut ed = Ed::with("rust", "|struct Tree;\n\nimpl Tree {\n    fn grow() {}\n}\n");
    ed.cmd("fold.all").run("go.byName", json!({"text": "@"}));
    let folds = |ed: &Ed| ed.s.views[&ed.view()].folds.clone();
    let before = folds(&ed);
    assert_eq!(before.len(), 1);
    ed.s.palette_type("@grow");
    assert!(folds(&ed).is_empty());
    ed.s.palette_cancel();
    assert_eq!(folds(&ed), before);
}

#[test]
fn a_file_opens_here_beside_or_instead_and_the_list_can_stay() {
    let (_dir, root, mut ed) = project(CODE);
    let choose = |ed: &mut Ed, query: &str, how: How| {
        if ed.s.palette.is_none() {
            ed.run("go.byName", json!({"text": ""}));
        }
        ed.s.palette_type(query);
        ed.s.palette_accept(how);
    };
    // Beside nothing is just here.
    choose(&mut ed, "main", How::Beside);
    choose(&mut ed, "tree", How::Beside);
    assert_eq!(ed.s.groups[0].shown.len(), 2);
    choose(&mut ed, "notes", How::Instead);
    assert_eq!((ed.tabs(), front(&ed)), (vec!["main.rs".into(), "notes.md".into()], "notes.md".into()));
    // A text with changes is never closed for another one.
    ed.type_("x");
    choose(&mut ed, "main", How::Instead);
    assert_eq!(ed.tabs().len(), 2);
    choose(&mut ed, "tree@grow", How::Keep);
    assert_eq!((front(&ed), labels(&ed)), ("tree.rs".into(), vec!["grow".into()]));
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("fn |grow"), "{}", ed.marked());
    // The place that is chosen in the text in front.
    choose(&mut ed, "#Tree", How::Here);
    assert!(ed.marked().contains("«Tree|»"), "{}", ed.marked());
    // Files that went, or became something else, since they were listed.
    for query in ["main", "main@main"] {
        ed.run("file.open", json!({"path": root.join("main.rs")})).cmd("file.close").run("go.byName", json!({"text": ""}));
        ed.s.palette_type(query);
        std::fs::remove_file(root.join("main.rs")).unwrap();
        ed.messages();
        ed.s.palette_accept(How::Here);
        assert_eq!(ed.messages(), ["main.rs is not there any more"], "{query}");
        std::fs::write(root.join("main.rs"), CODE[0].1).unwrap();
    }
    let place = Place { path: root.clone(), line: 0, column: 0, label: "a folder".into(), detail: String::new() };
    ed.s.show_palette(PaletteKind::Places { title: "Places".into(), places: vec![place] });
    ed.s.palette_select(7);
    ed.messages();
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.messages().len(), 1, "a folder cannot open as a text");
    assert!(ed.s.palette.is_none());
}

#[test]
fn the_list_follows_what_changes_under_it() {
    let (_dir, root, mut ed) = project(CODE);
    ed.run("go.byName", json!({"text": ""}));
    ed.s.palette_move(1);
    let chosen = ed.s.palette.as_ref().unwrap().current().unwrap().label.clone();
    std::fs::write(root.join("another.rs"), "").unwrap();
    ed.wait(has_found(4));
    ed.s.palette_refresh();
    assert!(labels(&ed).contains(&"another.rs".into()));
    assert_eq!(ed.s.palette.as_ref().unwrap().current().unwrap().label, chosen, "the same entry stays chosen");
    ed.s.palette_cancel();
    // Text that changes elsewhere has nothing to do with the place the list goes back to.
    let mut ed = Ed::new("one |two");
    let first = ed.view();
    ed.run("file.new", json!({"text": "other"})).cmd("go.byName");
    let edit = vec![notebrace_engine::text::Edit::insert(0, "more ")];
    ed.s.edit(first, edit, notebrace_engine::session::After::Follow, notebrace_engine::text::EditKind::Other);
    ed.s.palette_cancel();
    ed.is("other|");
    ed.s.activate(first);
    ed.is("more one |two");
}

#[test]
fn a_whole_path_finds_its_file_wherever_it_is() {
    let (_dir, root, mut ed) = project(&[("src/a.rs", ""), ("src/b.rs", ""), ("a.txt", "")]);
    let (_other, elsewhere) = folder(&[("far.txt", "")]);
    for (query, first) in [
        ("src/a.rs".to_owned(), Some("a.rs")),
        (root.join("a.txt").display().to_string(), Some("a.txt")),
        (elsewhere.join("far.txt").display().to_string(), Some("far.txt")),
        (elsewhere.join("near.txt").display().to_string(), None),
        ("~/no such file of anyone".to_owned(), None),
    ] {
        ed.run("go.byName", json!({"text": ""}));
        ed.s.palette_type(&query);
        assert_eq!(labels(&ed).first().map(String::as_str), first, "{query}");
        ed.s.palette_cancel();
    }
    // What lies below the home folder is written short.
    let user = std::env::home_dir().unwrap();
    assert_eq!(home(&user.join("a.txt")), format!("~{}a.txt", std::path::MAIN_SEPARATOR));
    assert_eq!(ed.s.project.relative(&user.join("a.txt")), home(&user.join("a.txt")));
    assert_eq!(ed.s.project.relative(&root.join("src/a.rs")), "src/a.rs");
}

#[test]
fn words_are_found_on_very_long_lines_too() {
    let mut ed = Ed::new(&format!("|first needle needle\n{}needle{}\n", "x ".repeat(400_000), " y".repeat(400_000)));
    ed.run("go.byName", json!({"text": ""}));
    ed.s.palette_type("#needle");
    let found = labels(&ed);
    assert_eq!((found.len(), found[0].as_str()), (2, "first needle needle"), "each line once");
    assert!(found[1].len() <= 200 && found[1].contains("needle"), "the part of it with the word: {}", found[1]);
    ed.s.palette_move(1);
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.s.current().unwrap().0.sels.newest().start(), 20 + 800_000);
}

#[test]
fn the_choices_a_list_offers() {
    let mut ed = Ed::with("rust", "|fn a() {}");
    ed.run("edit.setClipboard", json!({"text": "two\nlines"})).run("edit.setClipboard", json!({"text": " \n"}));
    ed.s.show_palette(PaletteKind::ClipboardHistory);
    let hints: Vec<&str> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.hint.as_str()).collect();
    assert_eq!((labels(&ed), hints), (vec!["(white space)".into(), "two".into()], vec!["", "2 lines"]));
    ed.s.palette_select(1);
    ed.s.palette_accept(How::Here);
    ed.is("two\nlines|fn a() {}");
    // It starts at what is set now.
    for kind in [PaletteKind::Language, PaletteKind::Encoding { save: true }] {
        ed.s.show_palette(kind);
        let chosen = ed.s.palette.as_ref().unwrap().current().unwrap().label.clone();
        assert!(["Rust", "UTF-8"].contains(&chosen.as_str()), "{chosen}");
    }
    // The scheme that was tried on last stays chosen when the field is empty again.
    ed.s.show_palette(PaletteKind::Theme);
    ed.s.palette_type("light");
    let tried = ed.s.palette.as_ref().unwrap().current().unwrap().label.clone();
    ed.s.palette_type("");
    let p = ed.s.palette.as_ref().unwrap();
    assert!(p.current().unwrap().label == tried && p.selected > 0, "{tried}");
    ed.s.palette_cancel();
    // The folders and projects come before the files.
    let (_dir, root) = folder(&[("a.txt", ""), ("sub/b.txt", ""), ("p.notebrace-project", r#"{"folders": [{"path": "sub"}]}"#)]);
    ed.run("file.open", json!({"path": root.join("a.txt")})).run("file.openFolder", json!({"path": root.join("sub")}));
    ed.run("project.open", json!({"path": root.join("p.notebrace-project")})).cmd("file.openRecent");
    let recent: Vec<(String, String)> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| (i.label.clone(), i.hint.clone())).collect();
    let expected = [("p.notebrace-project", "project"), ("sub", "folder"), ("a.txt", "file")];
    assert_eq!(recent, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
    ed.s.palette_cancel();
    ed.cmd("file.clearRecent").cmd("project.switch");
    assert!(labels(&ed).is_empty());
}
