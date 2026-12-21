//! What the search side owes someone who works in a real project: other programs write to its files,
//! patterns are slow, lists are looked through before anything is chosen.
#![allow(clippy::unwrap_used)]
mod common;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::Ed;
use notebrace_engine::files::canonical;
use notebrace_engine::palette::{Action, How};
use notebrace_engine::{Panel, Session};
use serde_json::json;

struct Folder(tempfile::TempDir);

impl Folder {
    fn new(files: &[(&str, &str)]) -> Self {
        let this = Self(tempfile::tempdir().unwrap());
        files.iter().for_each(|(name, text)| this.write(name, text));
        this
    }
    fn path(&self, name: &str) -> PathBuf {
        let root = canonical(self.0.path()).unwrap();
        if name.is_empty() { root } else { root.join(name) }
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn open(&self) -> Ed {
        let mut ed = Ed::empty();
        ed.run("file.openFolder", json!({"path": self.path("")}));
        ed.wait(|s| !s.bg.files().is_empty() && s.bg.symbols.progress().0 == s.bg.files().len());
        ed
    }
    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.path(""))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }
}

fn pause() {
    std::thread::sleep(std::time::Duration::from_millis(30));
}

fn find(ed: &mut Ed, pattern: &str) {
    ed.s.find.pattern = pattern.into();
    ed.s.find_changed(true);
}

fn listed(s: &Session) -> Vec<String> {
    s.palette.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect()
}

fn title(ed: &Ed) -> String {
    ed.s.current().unwrap().1.title()
}

#[test]
fn looking_through_files_leaves_the_list_and_the_tabs_alone() {
    let dir = Folder::new(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c"), ("d.txt", "d")]);
    let mut ed = dir.open();
    for name in ["a.txt", "b.txt", "c.txt"] {
        ed.run("file.open", json!({"path": dir.path(name)}));
    }
    let used = ed.s.groups[0].recent.clone();
    ed.cmd("go.byName");
    let list = listed(&ed.s);
    assert_eq!(list, ["b.txt", "a.txt", "c.txt", "d.txt"]);
    for (by, expected) in [(1, "a.txt"), (1, "c.txt"), (1, "d.txt"), (-1, "c.txt"), (-1, "a.txt"), (-1, "b.txt")] {
        ed.s.palette_move(by);
        ed.s.palette_preview();
        ed.s.palette_refresh();
        assert_eq!(listed(&ed.s), list);
        assert_eq!(title(&ed), expected);
    }
    ed.s.palette_cancel();
    assert_eq!(title(&ed), "c.txt");
    assert_eq!(ed.s.groups[0].recent, used);
    assert_eq!(ed.s.tabs().count(), 3);
}

#[test]
fn files_other_programs_make_and_take_away_are_noticed() {
    let dir = Folder::new(&[("src/deep/a.txt", "a"), ("src/deep/old.txt", "old")]);
    let mut ed = dir.open();
    dir.write("src/deep/new.txt", "new");
    std::fs::remove_file(dir.path("src/deep/old.txt")).unwrap();
    let has = |s: &Session, name: &str| s.bg.files().iter().any(|f| f.rel.ends_with(name));
    ed.wait(|s| has(s, "new.txt") && !has(s, "old.txt"));
}

#[test]
fn a_file_that_is_gone_is_not_opened_as_an_empty_one() {
    let dir = Folder::new(&[("a.txt", "a"), ("old.txt", "old")]);
    let mut ed = dir.open();
    ed.run("go.byName", json!({"text": "old"}));
    std::fs::remove_file(dir.path("old.txt")).unwrap();
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.s.tabs().count(), 0);
    assert!(ed.messages().iter().any(|m| m.contains("old.txt")));
}

#[test]
fn reading_a_file_again_keeps_carets_and_bookmarks_in_their_lines() {
    let dir = Folder::new(&[("a.txt", "one\ntwo\nthree\nfour\nfive\nsix\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("a.txt")}));
    ed.run("caret.set", json!({"line": 4, "column": 3})).cmd("bookmark.toggle");
    pause();
    dir.write("a.txt", "zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\n");
    ed.wait(|s| s.current().unwrap().1.buffer.text().ends_with("seven\n"));
    ed.is("zero\none\ntwo\nthree\nfo|ur\nfive\nsix\nseven\n");
    ed.run("caret.set", json!({"line": 1, "column": 1})).cmd("bookmark.next");
    assert_eq!(ed.s.current().unwrap().0.sels.newest().head, "zero\none\ntwo\nthree\n".len());
}

#[test]
fn replacing_in_files_keeps_the_caret_of_an_open_one() {
    let dir = Folder::new(&[("a.txt", "x 1\nmiddle\nx 2\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("a.txt")}));
    ed.run("caret.set", json!({"line": 2, "column": 4}));
    ed.run("find.show", json!({"panel": "files"}));
    ed.s.find.pattern = "x".into();
    ed.s.find.replacement = "long".into();
    ed.cmd("find.replaceInFiles").wait(|s| !s.bg.is_searching());
    ed.run("find.replaceInFiles", json!({"confirmed": true}));
    ed.wait(|s| s.docs.values().any(|d| d.buffer.text().starts_with("long 1")));
    let view = ed.s.tabs().find(|v| ed.s.doc_of(*v).unwrap().title() == "a.txt").unwrap();
    ed.s.activate(view);
    ed.is("long 1\nmid|dle\nlong 2\n");
}

#[test]
fn what_find_in_files_leaves_out_stands_in_its_results() {
    let dir = Folder::new(&[("a.txt", "needle\n"), ("b.bin", "needle\0\0"), ("c.pdf", "needle\n"), ("large.log", "needle\n")]);
    let mut ed = dir.open();
    let search = |ed: &mut Ed| {
        ed.run("find.set", json!({"pattern": "needle"})).cmd("find.inFiles");
        ed.wait(|s| !s.bg.is_searching()).text().lines().take(2).map(str::to_owned).collect::<Vec<_>>()
    };
    let left_out = "Not searched: 1 file that is not text, 1 file left out by Settings > Project and Search";
    assert_eq!(search(&mut ed), ["\"needle\": 2 matches in 2 of 2 files", left_out]);
    assert_eq!(ed.s.bg.search.as_ref().unwrap().left_out().as_deref(), Some(left_out));
    // Larger than what opens as text: the file has that size, but nothing in it was written.
    let large = std::fs::File::options().write(true).open(dir.path("large.log")).unwrap();
    large.set_len(notebrace_engine::files::MAX_FILE_SIZE + 1).unwrap();
    ed.run("file.close", json!({"force": true}));
    let found = search(&mut ed);
    assert_eq!(found[0], "\"needle\": 1 match in 1 of 1 file");
    assert!(found[1].starts_with("Not searched: 1 file above 512 MB, 1 file that is not text, "), "{found:?}");
}

/// Backtracks for ever on a long row of `a`.
const SLOW: &str = r"(?:a|aa)+(?=b)(?<=b)";

#[test]
fn a_pattern_that_takes_too_long_says_so_and_changes_nothing() {
    let text = format!("ab\n{}\nab\n", "a".repeat(60));
    let mut ed = Ed::new(&format!("|{text}"));
    ed.s.find.options.regex = true;
    ed.run("find.show", json!({"panel": "replace"}));
    find(&mut ed, SLOW);
    let view = ed.view();
    ed.s.refresh_found(view);
    assert!(ed.s.find.slow.is_some(), "{:?}", ed.s.find.error);
    ed.s.find.replacement = "Z".into();
    assert!(ed.s.run("find.replaceAll", &json!({})).is_err());
    assert_eq!(ed.text(), text);
    assert!(ed.s.run("find.selectAll", &json!({})).is_err());
}

fn search(ed: &mut Ed, pattern: &str) {
    ed.s.find.pattern = pattern.into();
    ed.cmd("find.inFiles");
    ed.wait(|s| !s.bg.is_searching());
}

#[test]
fn next_result_stays_within_the_last_search() {
    let dir = Folder::new(&[("a.txt", "one\ntwo\n"), ("b.txt", "one\ntwo\n")]);
    let mut ed = dir.open();
    ed.run("find.show", json!({"panel": "files"}));
    search(&mut ed, "one");
    search(&mut ed, "two");
    for expected in ["a.txt", "b.txt", "a.txt"] {
        ed.cmd("go.nextFound");
        assert_eq!(title(&ed), expected);
        assert_eq!(ed.marked().trim_start_matches("one\n").replace(['|', '«', '»'], ""), "two\n");
    }
}

#[test]
fn undo_leaves_results_alone_that_were_written_after_the_typing() {
    let dir = Folder::new(&[("a.txt", "one\n")]);
    let mut ed = dir.open();
    ed.run("find.show", json!({"panel": "files"}));
    ed.s.find.pattern = "one".into();
    ed.cmd("find.inFiles");
    // Typed below the first lines, before the results come in.
    ed.keys("super+down").type_("\nmy own words");
    ed.wait(|s| !s.bg.is_searching());
    let text = ed.text();
    assert!(text.starts_with("\"one\": 1 match in 1 of 1 file") && text.contains("a.txt"), "{text}");
    for _ in 0..3 {
        ed.keys("super+z");
    }
    assert_eq!(ed.text(), text);
    // What is typed into the finished ones goes again.
    ed.type_("x").keys("super+z");
    assert_eq!(ed.text(), text);
}

#[test]
fn results_lead_to_the_same_places_after_the_results_are_edited() {
    let dir = Folder::new(&[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let mut ed = dir.open();
    ed.run("find.show", json!({"panel": "files"}));
    search(&mut ed, "one");
    let doc = ed.s.current().unwrap().1.id;
    let lines = |s: &Session| {
        let d = &s.docs[&doc];
        let places = d.jumps.iter().enumerate().filter_map(|(i, j)| Some((i, j.as_ref()?)));
        let all: Vec<(String, String)> = places
            .map(|(i, j)| (d.buffer.line(i).trim().to_owned(), format!("{}:{}", j.path.file_name().unwrap().to_string_lossy(), j.line)))
            .collect();
        all
    };
    let before = lines(&ed.s);
    assert!(before.len() >= 2, "{before:?}");
    // Two new lines on top, and the first one taken out again.
    ed.run("caret.set", json!({"line": 1, "column": 1})).run("text.insert", json!({"characters": "note\nmore\n"}));
    assert_eq!(lines(&ed.s), before);
    ed.run("caret.set", json!({"line": 1, "column": 1})).cmd("lines.delete");
    assert_eq!(lines(&ed.s), before);
    let marks: Vec<String> = ed.s.docs[&doc].match_spans.iter().map(|r| ed.s.docs[&doc].buffer.text()[r.clone()].to_owned()).collect();
    assert_eq!(marks, ["one", "one"]);
    // The next search lands under the edited text.
    search(&mut ed, "one");
    assert!(ed.text().starts_with("more\n"), "{}", ed.text());
}

#[test]
fn commits_made_elsewhere_take_the_marks_of_changes_away() {
    if cfg!(windows) && Command::new("git").arg("--version").output().is_err() {
        return eprintln!("Left out: there is no Git on this computer.");
    }
    let dir = Folder::new(&[("a.txt", "one\n")]);
    dir.git(&["init", "-q", "-b", "first"]);
    dir.git(&["add", "."]);
    dir.git(&["commit", "-q", "-m", "one"]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("a.txt")}));
    ed.wait(|s| s.bg.git.branch.as_deref() == Some("first"));
    ed.type_("x").cmd("file.save");
    let old = |s: &Session| s.current().unwrap().1.baseline_text().to_string();
    ed.wait(|s| old(s) == "one\n" && s.bg.git.changed() == 1);
    pause();
    dir.git(&["checkout", "-q", "-b", "second"]);
    dir.git(&["commit", "-q", "-a", "-m", "two"]);
    ed.wait(|s| old(s) == "xone\n" && s.bg.git.branch.as_deref() == Some("second") && s.bg.git.changed() == 0);
}

#[test]
fn open_by_name_with_a_file_that_does_not_exist() {
    let dir = Folder::new(&[("a.txt", "1\n2\n3\n"), ("sub/b.txt", "1\n2\n3\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("a.txt")}));
    ed.run("go.byName", json!({"text": "zzz"}));
    ed.s.palette_type("zzz:3");
    let p = ed.s.palette.as_ref().unwrap();
    assert!(p.items.is_empty());
    assert_eq!(p.empty_note(), "Nothing matches");
    // The text in front did not move.
    ed.is("|1\n2\n3\n");
    ed.s.palette_type("b:3");
    assert_eq!(title(&ed), "b.txt");
    ed.s.palette_type("bzz:3");
    assert_eq!(title(&ed), "a.txt");
    ed.s.palette_cancel();
    // A path in full finds its file, whatever else is like it.
    for named in [dir.path("sub/b.txt").to_string_lossy().into_owned(), "sub/b.txt".into()] {
        ed.cmd("go.byName");
        ed.s.palette_type(&format!("{named}:2"));
        ed.s.palette_accept(How::Here);
        assert_eq!(title(&ed), "b.txt");
        assert_eq!(ed.marked(), "1\n|2\n3\n");
        ed.cmd("file.close");
    }
}

#[test]
fn jumping_back_after_a_search_and_after_a_bookmark() {
    let text = format!("|start\n{}needle\n{}end\n", "x\n".repeat(30), "y\n".repeat(30));
    let mut ed = Ed::new(&text);
    ed.run("find.show", json!({"panel": "find"}));
    for part in ["n", "ne", "needle"] {
        find(&mut ed, part);
    }
    ed.cmd("view.closePanel");
    assert!(ed.marked().contains("needle"));
    assert!(ed.s.current().unwrap().0.sels.newest().head > 60);
    ed.cmd("go.back");
    ed.is(&text);
    // Without a panel as well.
    ed.cmd("find.next").cmd("go.back").is(&text);
    ed.run("caret.set", json!({"line": 60, "column": 1})).cmd("bookmark.toggle");
    ed.run("caret.set", json!({"line": 1, "column": 1})).cmd("bookmark.next").cmd("go.back").is(&text);
}

#[test]
fn quick_find_stays_at_what_it_shows() {
    let mut ed = Ed::new("|one two one two");
    ed.run("find.show", json!({"panel": "live"}));
    find(&mut ed, "two");
    ed.is("one «two|» one two").run("find.next", json!({"stay": true})).is("one «two|» one two");
    assert!(ed.s.panel.is_none());
    ed.cmd("find.next").is("one two one «two|»");
}

#[test]
fn symbols_follow_what_is_typed_and_what_others_write() {
    let dir = Folder::new(&[("a.rs", "fn alpha() {}\n"), ("b.rs", "fn beta() {}\nfn user() { alpha(); beta(); gamma(); }\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("a.rs")}));
    ed.run("text.insert", json!({"characters": "// one\n// two\n"}));
    ed.run("file.open", json!({"path": dir.path("b.rs")}));
    // Unsaved lines above it count.
    let place = |ed: &Ed, name: &str| ed.s.bg.symbols.definitions(name).first().map(|(p, s)| (p.clone(), s.line));
    ed.run("go.definition", json!({"symbol": "alpha"}));
    assert_eq!((title(&ed), place(&ed, "alpha")), ("a.rs".into(), Some((dir.path("a.rs"), 2))));
    // Closed without saving, and then written by someone else.
    let view = ed.view();
    ed.s.close(&[view], true, notebrace_engine::request::AfterClose::Nothing);
    assert_eq!(place(&ed, "alpha"), Some((dir.path("a.rs"), 0)), "the lines above it are gone");
    pause();
    dir.write("a.rs", "\n\n\n\nfn alpha() {}\nfn gamma() {}\n");
    assert_eq!(place(&ed, "alpha"), Some((dir.path("a.rs"), 4)));
    ed.run("go.definition", json!({"symbol": "gamma"}));
    assert_eq!(title(&ed), "a.rs");
    assert!(ed.marked().contains("|gamma") || ed.marked().contains("«gamma"), "{}", ed.marked());
}

#[test]
fn matches_are_counted_when_they_are_not_marked() {
    let mut ed = Ed::new("|one two one");
    ed.run("find.show", json!({"panel": "find"}));
    ed.s.find.highlight = false;
    find(&mut ed, "one");
    let view = ed.view();
    ed.s.refresh_found(view);
    assert_eq!(ed.s.match_position(view).1, 2);
}

#[test]
fn replacing_the_start_of_lines_one_by_one() {
    let mut ed = Ed::new("|a\nb\nc\n");
    ed.s.find.options.regex = true;
    ed.run("find.show", json!({"panel": "replace"}));
    ed.s.find.pattern = "^".into();
    ed.s.find.replacement = "> ".into();
    // The caret only happens to be there: the first step goes to a match, the next replace it.
    ed.cmd("find.replaceNext");
    assert_eq!(ed.text(), "a\nb\nc\n");
    ed.cmd("find.replaceNext").cmd("find.replaceNext");
    let changed = ed.text().lines().filter(|l| l.starts_with("> ")).count();
    assert_eq!(changed, 2, "{}", ed.text());
    assert!(!ed.text().contains("> > "));
}

#[test]
fn search_in_files_also_looks_at_open_files_from_elsewhere() {
    let dir = Folder::new(&[("a.txt", "needle\n")]);
    let other = Folder::new(&[("far.txt", "needle\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": other.path("far.txt")}));
    ed.run("find.show", json!({"panel": "files"}));
    search(&mut ed, "needle");
    assert!(ed.text().contains("far.txt") && ed.text().contains("a.txt"), "{}", ed.text());
}

#[test]
fn a_project_file_keeps_what_someone_wrote_into_it() {
    let dir = Folder::new(&[("a/x.txt", ""), ("b/x.txt", "")]);
    let file = "{\n    // mine\n    \"folders\": [{\"path\": \"a\", \"name\": \"First\", \"own\": 1}],\n    \"settings\": {\"indent_width\": 3},\n    \"other_tool\": [1, 2]\n}\n";
    dir.write("my.notebrace-project", file);
    let mut ed = Ed::empty();
    ed.run("project.open", json!({"path": dir.path("my.notebrace-project")}));
    ed.run("project.addFolder", json!({"path": dir.path("b")}));
    let now = std::fs::read_to_string(dir.path("my.notebrace-project")).unwrap();
    for part in ["// mine", "\"other_tool\": [1, 2]", "\"own\"", "\"indent_width\": 3", "\"First\""] {
        assert!(now.contains(part), "{part} is gone from {now}");
    }
    let roots = |p: &Path| notebrace_engine::project::Project::load(p).unwrap().roots();
    assert_eq!(roots(&dir.path("my.notebrace-project")), [dir.path("a"), dir.path("b")]);
}

#[test]
fn choosing_an_entry_while_the_list_stays_open_renews_it() {
    let dir = Folder::new(&[("a.txt", "a"), ("b.txt", "b")]);
    let mut ed = dir.open();
    ed.cmd("go.byName");
    let first = ed.s.palette.as_ref().unwrap().current().unwrap().action.clone();
    ed.s.palette_accept(How::Keep);
    assert!(ed.s.palette.is_some());
    assert!(matches!(first, Action::File(_)));
    assert_eq!(ed.s.tabs().count(), 1);
    ed.s.palette_cancel();
    assert_eq!(ed.s.panel, None::<Panel>);
    assert_eq!(ed.s.tabs().count(), 1);
}

#[test]
fn opening_from_goto_keeps_the_places_in_the_file() {
    let dir = Folder::new(&[("alpha.rs", "fn one() {}\nfn two() {}\n"), ("beta.txt", "x\n")]);
    let mut ed = dir.open();
    for (query, label) in [("alpha@", "one"), ("alpha@two", "two"), ("alpha:2", "Line 2"), ("alpha:99", "Line 3"), ("alpha", "alpha.rs")] {
        ed.cmd("go.byName");
        ed.s.palette_type(query);
        ed.s.palette_accept(How::Keep);
        let first = ed.s.palette.as_ref().unwrap().current().map(|i| i.label.clone());
        assert_eq!(first.as_deref(), Some(label), "{query}");
        assert_eq!(ed.s.current().unwrap().1.title(), "alpha.rs");
        ed.s.palette_cancel();
    }
}

#[test]
fn a_colon_alone_waits_for_the_number() {
    let dir = Folder::new(&[("alpha.rs", "a\nb\n"), ("notes.txt", "1\n2\n3\n4\n")]);
    let mut ed = dir.open();
    ed.run("file.open", json!({"path": dir.path("notes.txt")})).cmd("go.line");
    ed.s.palette_type(":");
    let shown = |ed: &Ed| ed.s.palette.as_ref().map(|p| (p.items.len(), p.empty_note())).unwrap();
    assert_eq!(shown(&ed), (0, "Type a line number"));
    ed.s.palette_type(":3");
    assert!(ed.marked().contains("2\n|3"), "{}", ed.marked());
    ed.s.palette_type(":");
    assert_eq!(shown(&ed), (0, "Type a line number"));
    assert!(ed.marked().starts_with("|1"), "{}", ed.marked());
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.s.current().unwrap().1.title(), "notes.txt");
    assert!(ed.s.palette.is_none());
}
