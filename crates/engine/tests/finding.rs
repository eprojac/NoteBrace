//! Find, replace, Open by Name and the list of commands.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use notebrace_engine::palette::{Action, How};
use notebrace_engine::{Panel, Request, Session};
use serde_json::json;

fn find(ed: &mut Ed, pattern: &str) {
    ed.s.find.pattern = pattern.into();
    ed.s.find_changed(true);
}

#[test]
fn finding_while_typing_starts_at_the_caret() {
    let mut ed = Ed::new("one |two one two");
    ed.run("find.show", json!({"panel": "find"}));
    find(&mut ed, "t");
    ed.is("one «t|»wo one two");
    find(&mut ed, "two");
    ed.is("one «two|» one two")
        .cmd("find.next")
        .is("one two one «two|»")
        .cmd("find.next")
        .is("one «two|» one two")
        .cmd("find.previous")
        .is("one two one «two|»");
    let view = ed.view();
    assert_eq!(ed.s.match_position(view), (Some(2), 2));
    find(&mut ed, "nothing");
    assert_eq!(ed.s.match_position(view).1, 0);
}

#[test]
fn replacing_with_the_case_kept() {
    let mut ed = Ed::new("|Foo foo FOO");
    find(&mut ed, "foo");
    ed.s.find.replacement = "bar".into();
    ed.s.find.options.preserve_case = true;
    ed.cmd("find.replaceAll");
    assert_eq!(ed.text(), "Bar bar BAR");
    ed.keys("super+z");
    assert_eq!(ed.text(), "Foo foo FOO");
}

#[test]
fn replacing_one_by_one() {
    let mut ed = Ed::new("|a b a b a");
    find(&mut ed, "a");
    ed.s.find.replacement = "xy".into();
    ed.cmd("find.replaceNext");
    ed.cmd("find.replaceNext");
    assert_eq!(ed.text(), "xy b xy b a");
    ed.is("xy b xy b «a|»");
}

#[test]
fn patterns() {
    let mut ed = Ed::new("|ab cd");
    ed.s.find.options.regex = true;
    find(&mut ed, r"(\w+) (\w+)");
    ed.s.find.replacement = r"\U$1\E $2".into();
    ed.cmd("find.replaceAll");
    assert_eq!(ed.text(), "AB cd");
    let mut ed = Ed::new("|a\nb\nc");
    ed.s.find.options.regex = true;
    find(&mut ed, "^");
    ed.s.find.replacement = "# ".into();
    ed.cmd("find.replaceAll");
    assert_eq!(ed.text(), "# a\n# b\n# c");
    find(&mut ed, "(");
    assert!(ed.s.find.error.is_some());
}

#[test]
fn a_selection_over_lines_limits_the_search() {
    let mut ed = Ed::new("a\n«a\na|»\na");
    ed.run("find.show", json!({"panel": "replace"})).run("find.toggle", json!({"option": "selection"}));
    find(&mut ed, "a");
    ed.s.find.replacement = "b".into();
    ed.cmd("find.replaceAll");
    assert_eq!(ed.text(), "a\nb\nb\na");
}

#[test]
fn the_word_at_the_caret() {
    let mut ed = Ed::new("a|b x ab ab");
    ed.run("find.sameWord", json!({"forward": true})).is("ab x «ab|» ab").run("find.sameWord", json!({"forward": true})).is("ab x ab «ab|»");
    let mut ed = Ed::new("a «b|» b");
    ed.cmd("find.useSelection").cmd("find.next").is("a b «b|»");
    ed.cmd("find.selectAll").is("a «b|» «b|»");
}

fn project() -> (tempfile::TempDir, Ed) {
    let dir = tempfile::tempdir().unwrap();
    let write = |p: &str, t: &str| {
        let path = dir.path().join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    };
    write("src/main.rs", "mod tree;\n\nfn main() {\n    tree::grow(3);\n}\n");
    write("src/tree.rs", "pub struct Tree;\n\npub fn grow(n: u32) -> Tree {\n    Tree\n}\n\npub fn shrink() {}\n");
    write("notes.md", "# Plan\n\ngrow the tree\n\n## Later\n");
    let mut ed = Ed::empty();
    ed.s.open_folder(dir.path(), false).unwrap();
    ed.wait(|s: &Session| s.bg.files().len() == 3 && s.bg.symbols.progress() == (3, 3));
    (dir, ed)
}

fn labels(ed: &Ed) -> Vec<String> {
    ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect()
}

#[test]
fn open_by_name_finds_files_lines_symbols_and_text() {
    let (_dir, mut ed) = project();
    ed.cmd("go.byName");
    assert_eq!(labels(&ed).len(), 3);
    ed.s.palette_type("tree");
    assert_eq!(labels(&ed)[0], "tree.rs");
    // Only a look so far.
    assert!(ed.s.palette.as_ref().unwrap().peek.is_some());
    ed.s.palette_cancel();
    assert!(ed.s.active_view().is_none() && ed.s.docs.is_empty());

    ed.cmd("go.byName");
    ed.s.palette_type("tree@shr");
    assert_eq!(labels(&ed), ["shrink"]);
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("pub fn |shrink"), "{}", ed.marked());
    ed.cmd("go.byName");
    ed.s.palette_type("main:4");
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("|    tree::grow"), "{}", ed.marked());
    ed.cmd("go.back");
    assert!(ed.marked().contains("pub fn |shrink"));
    ed.cmd("go.symbol");
    assert_eq!(labels(&ed), ["Tree", "grow", "shrink"]);
    let selected = |ed: &Ed| ed.s.palette.as_ref().unwrap().selected;
    assert_eq!(selected(&ed), 2);
    ed.s.palette_move(1);
    assert_eq!(selected(&ed), 0, "the first comes after the last");
    ed.s.palette_move(-1);
    assert_eq!(selected(&ed), 2);
    ed.s.palette_move(-1);
    assert!(ed.marked().contains("pub fn «grow|»"));
    ed.s.palette_cancel();
    assert!(ed.marked().contains("pub fn |shrink"));
    ed.run("go.byName", json!({"text": "#"}));
    ed.s.palette_type("#Tree");
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("«Tree|»"), "{}", ed.marked());
}

#[test]
fn definitions_and_references() {
    let (dir, mut ed) = project();
    let path = dir.path().join("src/main.rs");
    ed.run("file.open", json!({"path": path, "line": 4, "column": 12}));
    ed.keys("f12");
    assert!(ed.marked().contains("pub fn |grow"), "{}", ed.marked());
    ed.cmd("go.uses");
    let found: Vec<String> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.detail.clone()).collect();
    assert_eq!(found, ["src/main.rs:4", "src/tree.rs:3"]);
    ed.s.palette_cancel();
    ed.cmd("go.symbolInProject");
    ed.s.palette_type("later");
    assert_eq!(labels(&ed), ["Later"]);
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("## |Later"), "{}", ed.marked());
}

#[test]
fn find_in_files_shows_and_replaces() {
    let (dir, mut ed) = project();
    ed.run("find.show", json!({"panel": "files"}));
    ed.s.find.pattern = "grow".into();
    ed.cmd("find.inFiles");
    ed.wait(|s| !s.bg.is_searching());
    let text = ed.text();
    assert!(text.replace('\\', "/").contains("src/main.rs") && text.contains("notes.md"), "{text}");
    assert!(text.contains("3 matches"), "{text}");
    ed.keys("f4");
    let (_, doc) = ed.s.current().unwrap();
    assert_eq!(doc.title(), "notes.md");
    ed.keys("f4");
    assert!(ed.s.current().unwrap().1.title() == "main.rs" && ed.marked().contains("tree::|grow"), "{}", ed.marked());
    ed.type_("x");
    ed.s.find.replacement = "plant".into();
    ed.s.find.pattern = "grow".into();
    ed.s.requests.clear();
    ed.cmd("find.replaceInFiles").wait(|s| s.requests.iter().any(|r| matches!(r, Request::ConfirmReplace { .. })));
    ed.run("find.replaceInFiles", json!({"confirmed": true}));
    ed.wait(|s| !s.bg.is_searching());
    // Open files changed in the editor and not on disk, the others on disk.
    assert!(std::fs::read_to_string(dir.path().join("src/tree.rs")).unwrap().contains("pub fn plant(n: u32)"));
    assert!(std::fs::read_to_string(dir.path().join("src/main.rs")).unwrap().contains("tree::grow"));
    let notes = ed.s.docs.values().find(|d| d.title() == "notes.md").unwrap();
    assert!(notes.is_dirty() && notes.buffer.text().contains("plant the tree"));
    let open = ed.s.docs.values().find(|d| d.title() == "main.rs").unwrap();
    assert!(open.buffer.text().contains("tree::xplant"), "{}", open.buffer.text());
}

#[test]
fn the_command_palette_lists_and_runs() {
    let mut ed = Ed::new("b|b");
    ed.cmd("tools.commands");
    let all = labels(&ed);
    assert!(all.len() > 200, "{}", all.len());
    for name in ["Language: Rust", "Settings: Settings", "Panes: Two Side by Side"] {
        assert!(all.iter().any(|l| l == name), "{name}");
    }
    ed.s.palette_type("upper");
    assert_eq!(ed.s.palette.as_ref().unwrap().current().unwrap().hint, "⌘K ⌘U");
    ed.s.palette_accept(How::Here);
    ed.is("B|B");
    ed.cmd("tools.commands");
    assert_eq!(ed.s.palette.as_ref().unwrap().query, "upper");
    ed.s.palette_type("");
    assert!(labels(&ed)[0].contains("Upper"));
}

#[test]
fn colour_schemes_are_tried_on() {
    let mut ed = Ed::new("|");
    let before = ed.s.settings().theme.clone();
    ed.cmd("view.theme");
    ed.s.palette_move(1);
    ed.s.palette_move(1);
    assert_ne!(ed.s.settings().theme, before);
    ed.s.palette_cancel();
    assert_eq!(ed.s.settings().theme, before);
}

#[test]
fn choosing_a_syntax() {
    let mut ed = Ed::new("|fn a() {}");
    ed.cmd("view.language");
    ed.s.palette_type("rust");
    assert!(matches!(ed.s.palette.as_ref().unwrap().current().unwrap().action, Action::Command { .. }));
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.s.current().unwrap().1.language().key, "rust");
}

#[test]
fn escape_closes_the_panel() {
    let mut ed = Ed::new("a|");
    ed.keys("super+f");
    assert_eq!(ed.s.panel, Some(Panel::Find));
    ed.keys("escape");
    assert_eq!(ed.s.panel, None);
}

#[test]
fn a_definition_opens_beside() {
    let (dir, mut ed) = project();
    ed.run("file.open", json!({"path": dir.path().join("src/main.rs"), "line": 4, "column": 12}));
    ed.run("go.definition", json!({"beside": true}));
    assert_eq!(ed.s.groups[0].shown.len(), 2);
    assert!(ed.marked().contains("pub fn |grow"), "{}", ed.marked());
}

#[test]
fn finding_while_typing_goes_both_ways() {
    let mut ed = Ed::new("ab ab |ab ab");
    ed.run("find.show", json!({"panel": "live", "backwards": true}));
    ed.s.find.pattern = "ab".into();
    ed.s.find_changed(true);
    ed.is("ab «ab|» ab ab").cmd("find.next").is("«ab|» ab ab ab");
    let mut ed = Ed::new("ab ab |ab ab");
    ed.run("find.show", json!({"panel": "live"}));
    ed.s.find.pattern = "ab".into();
    ed.s.find_changed(true);
    ed.is("ab ab «ab|» ab").cmd("find.next").is("ab ab ab «ab|»");
}

#[test]
fn a_file_is_shown_in_the_side_bar() {
    let (dir, mut ed) = project();
    ed.run("file.open", json!({"path": dir.path().join("src/main.rs")}));
    ed.s.open_folders.clear();
    ed.cmd("view.revealInSideBar");
    assert_eq!(ed.s.open_folders.len(), 2);
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::RevealInSideBar(p) if p.ends_with("src/main.rs"))));
}

#[test]
fn escape_goes_back_to_where_finding_while_typing_began() {
    let text: String = (1..=50).map(|i| format!("l{i}\n")).collect();
    let mut ed = Ed::new(&text.replace("l30\n", "l3|0\n"));
    let look = |ed: &mut Ed| {
        ed.run("find.show", json!({"panel": "live"}));
        ed.s.find.pattern = "l45".into();
        ed.s.find_changed(true);
        assert!(ed.marked().contains("«l45|»"));
    };
    look(&mut ed);
    ed.cmd("view.closePanel");
    assert!(ed.marked().contains("l3|0\n"), "{}", ed.marked());
    // Enter stays, and so does Escape for someone who went on from there.
    look(&mut ed);
    ed.run("find.next", json!({"stay": true}));
    assert!(ed.s.panel.is_none() && ed.marked().contains("«l45|»"));
    ed.run("go.line", json!({"line": 30}));
    look(&mut ed);
    ed.run("caret.set", json!({"line": 10})).cmd("view.closePanel");
    assert!(ed.marked().contains("|l10\n"), "{}", ed.marked());
    // Looking again from another place goes back to that one, whatever was open before.
    ed.run("find.show", json!({"panel": "find"}));
    ed.s.find_changed(true);
    ed.s.panel_focused = false;
    ed.run("caret.set", json!({"line": 20}));
    look(&mut ed);
    ed.cmd("view.closePanel");
    assert!(ed.marked().contains("|l20\n"), "{}", ed.marked());
    look(&mut ed);
    ed.run("caret.set", json!({"line": 5}));
    ed.s.find_changed(true);
    ed.cmd("view.closePanel");
    assert!(ed.marked().contains("|l5\n"), "{}", ed.marked());
    // Asking for it again goes on with the same search.
    ed.run("go.line", json!({"line": 12}));
    look(&mut ed);
    ed.s.panel_focused = true;
    look(&mut ed);
    ed.cmd("view.closePanel");
    assert!(ed.marked().contains("|l12\n"), "{}", ed.marked());
    // In the larger panel a match is a place one went to.
    ed.run("find.show", json!({"panel": "find"})).run("find.next", json!({})).cmd("view.closePanel");
    assert!(ed.marked().contains("«l45|»"));
}
