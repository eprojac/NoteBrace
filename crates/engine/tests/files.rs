//! Opening, saving, tabs, groups, projects, builds and what is kept between runs.
#![allow(clippy::unwrap_used)]
mod common;
use std::path::PathBuf;

use common::Ed;
use notebrace_engine::Request;
use notebrace_engine::files::canonical;
use serde_json::json;

fn file(dir: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = canonical(dir.path()).unwrap().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn titles(ed: &Ed) -> Vec<String> {
    ed.s.tabs().map(|v| ed.s.doc_of(v).unwrap().title()).collect()
}

#[test]
fn open_change_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.rs", "fn a() {}\r\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    assert_eq!(ed.text(), "fn a() {}\n");
    assert_eq!(ed.s.current().unwrap().1.language().key, "rust");
    ed.type_("x").cmd("file.save");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xfn a() {}\r\n");
    assert!(!ed.s.current().unwrap().1.is_dirty());
}

#[test]
fn saving_never_overwrites_what_another_program_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("x");
    std::fs::write(&path, "theirs, longer").unwrap();
    ed.s.requests.clear();
    ed.cmd("file.save");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmOverwrite(_))));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs, longer");
    ed.run("file.save", json!({"overwrite": true}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xone");
}

#[test]
fn a_changed_file_is_read_again_unless_the_text_was_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one\ntwo\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    std::thread::sleep(std::time::Duration::from_millis(300));
    std::fs::write(&path, "one\n2\n").unwrap();
    ed.wait(|s| s.current().unwrap().1.buffer.text().as_ref() == "one\n2\n");
    ed.keys("super+z");
    assert_eq!(ed.text(), "one\ntwo\n");
    std::fs::write(&path, "three").unwrap();
    ed.wait(|s| s.current().unwrap().1.changed_on_disk);
    assert_eq!(ed.text(), "one\ntwo\n");
    ed.cmd("file.revert");
    assert_eq!(ed.text(), "three");
}

#[test]
fn unsaved_text_is_asked_about() {
    let mut ed = Ed::new("|");
    ed.type_("x").cmd("file.close");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmClose { .. })));
    assert!(ed.s.active_view().is_some());
    ed.run("file.close", json!({"force": true}));
    assert!(ed.s.active_view().is_none());
}

#[test]
fn previews_share_one_tab_and_closed_files_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(&dir, "a.txt", "a\nb\nc"), file(&dir, "b.txt", ""));
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": a, "preview": true})).run("file.open", json!({"path": b, "preview": true}));
    assert_eq!(titles(&ed), ["b.txt"]);
    ed.type_("x").run("file.open", json!({"path": a, "line": 3, "preview": true}));
    assert_eq!(titles(&ed), ["b.txt", "a.txt"]);
    ed.run("file.open", json!({"path": a}));
    let view = ed.view();
    ed.s.views.get_mut(&view).unwrap().scroll_row = 1.5;
    ed.cmd("file.close").cmd("file.reopenClosed").is("a\nb\n|c");
    assert_eq!(ed.s.views[&ed.view()].scroll_row, 1.5);
}

#[test]
fn tabs_groups_and_layouts() {
    let mut ed = Ed::empty();
    for t in ["a", "b", "c"] {
        ed.run("file.new", json!({"text": t}));
    }
    let text = |ed: &Ed| ed.text();
    assert_eq!(text(&ed), "c");
    ed.cmd("tab.next");
    assert_eq!(text(&ed), "a");
    ed.run("tab.recent", json!({"forward": true}));
    assert_eq!(text(&ed), "c");
    ed.run("tab.select", json!({"index": 1}));
    assert_eq!(text(&ed), "b");
    ed.run("view.panes", json!({"panes": "two-beside"})).run("pane.moveTab", json!({"index": 1}));
    assert_eq!((ed.s.groups[0].tabs.len(), ed.s.groups[1].tabs.len(), ed.s.focused), (2, 1, 1));
    ed.run("pane.focus", json!({"index": 0}));
    ed.cmd("pane.new").cmd("pane.close").run("view.panes", json!({"panes": "one"}));
    assert_eq!(ed.s.groups.len(), 1);
    assert_eq!(ed.s.groups[0].tabs.len(), 3);
    ed.cmd("tab.secondView");
    assert_eq!(ed.s.groups[0].shown.len(), 2);
    ed.type_("z");
    assert_eq!(ed.s.docs.len(), 3);
}

#[test]
fn both_views_of_a_text_follow_changes() {
    let mut ed = Ed::new("abc|def");
    let first = ed.view();
    ed.cmd("tab.duplicate").run("caret.set", json!({"offset": 0})).type_("xx");
    assert_eq!(ed.s.view(first).unwrap().sels.newest().head, 5);
}

#[test]
fn everything_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.rs", "fn a() {\n    1\n}\n");
    let mut ed = Ed::empty();
    ed.s.open_folder(dir.path(), false).unwrap();
    ed.run("file.open", json!({"path": path, "line": 2, "column": 5})).type_("x").run("fold.toggleLine", json!({"line": 0})).cmd("bookmark.toggle");
    ed.run("file.new", json!({"text": "never saved"})).run("view.language", json!({"language": "markdown"}));
    let saved = ed.s.snapshot();
    let json = serde_json::to_string(&saved).unwrap();
    let mut again = Ed::empty();
    again.s.restore_saved(serde_json::from_str(&json).unwrap());
    assert_eq!(titles(&again), titles(&ed));
    assert_eq!(again.text(), "never saved");
    assert_eq!(again.s.current().unwrap().1.language().key, "markdown");
    assert!(again.s.current().unwrap().1.is_dirty());
    again.cmd("tab.next");
    assert_eq!(again.text(), "fn a() {\n    x1\n}\n");
    assert!(again.s.current().unwrap().1.is_dirty());
    let (view, _) = again.s.current().unwrap();
    assert_eq!((view.folds.len(), view.bookmarks.len()), (1, 1));
    // Undo leads back to what the file holds.
    again.keys("super+z");
    assert_eq!(again.text(), "fn a() {\n    1\n}\n");
    assert!(!again.s.current().unwrap().1.is_dirty());
}

#[test]
fn projects_are_kept_in_a_file() {
    let dir = tempfile::tempdir().unwrap();
    file(&dir, "src/a.txt", "");
    let mut ed = Ed::empty();
    ed.s.open_folder(dir.path(), false).unwrap();
    let project = dir.path().join("my.notebrace-project");
    ed.run("project.save", json!({"path": project}));
    let mut again = Ed::empty();
    again.run("project.open", json!({"path": project}));
    assert_eq!(again.s.project.folders[0].path, canonical(dir.path()).unwrap());
    assert_eq!(again.s.project.name().unwrap(), "my");
}

#[test]
fn builds_show_their_output_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one\ntwo\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    let line = if cfg!(windows) { "echo a.txt:2:1: bad word& exit 3" } else { "echo a.txt:2:1: bad word; exit 3" };
    ed.s.project.builds = vec![
        serde_json::from_value(json!({
            "name": "Check", "shell": line, "start_in": "$file_folder", "problem_pattern": "^(.+?):(\\d+):(\\d+): (.*)$"
        }))
        .unwrap(),
    ];
    ed.run("tools.build", json!({"name": "Check"})).wait(|s| s.bg.build.is_none());
    let out = ed.s.output_text();
    assert!(out.contains("a.txt:2:1: bad word") && out.contains('3'), "{out}");
    assert_eq!(ed.s.bg.problems.len(), 1);
    ed.keys("f4").is("one\n|two\n");
    assert_eq!(ed.s.current().unwrap().1.problems.len(), 1);
}

#[test]
fn changes_since_the_file_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "1\n2\n3\n4\n5\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path, "line": 3})).type_("x").wait(|s| s.current().unwrap().1.hunks.len() == 1);
    ed.cmd("diff.revertHunk");
    assert_eq!(ed.text(), "1\n2\n3\n4\n5\n");
    ed.cmd("lines.delete").wait(|s| s.current().unwrap().1.hunks.len() == 1);
    ed.run("caret.set", json!({"offset": 0})).cmd("go.nextChange").cmd("diff.revertHunk");
    assert_eq!(ed.text(), "1\n2\n3\n4\n5\n");
}

#[test]
fn a_name_in_other_letters_is_the_same_tab() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "N\u{f6}tes.txt", "x");
    let other = path.with_file_name("n\u{d6}TES.TXT");
    if !other.exists() {
        return; // For this disk they are two names.
    }
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": other})).run("file.open", json!({"path": path}));
    assert_eq!(titles(&ed), ["N\u{f6}tes.txt"]);
    assert_eq!(ed.s.current().unwrap().1.path.as_deref(), Some(path.as_path()));
}

#[test]
fn files_move_and_go() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "x");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).run("file.rename", json!({"to": "b.rs"}));
    assert_eq!(titles(&ed), ["b.rs"]);
    assert_eq!(ed.s.current().unwrap().1.language().key, "rust");
    assert!(dir.path().join("b.rs").exists() && !path.exists());
    ed.run("file.create", json!({"path": dir.path().join("new.txt")}));
    assert!(dir.path().join("new.txt").exists());
}

#[test]
fn settings_files_open_beside_the_defaults_and_apply() {
    let mut ed = Ed::new("a|");
    ed.cmd("settings.text");
    let g = &ed.s.groups[0];
    assert_eq!(g.shown.len(), 2);
    assert_eq!(titles(&ed)[1..], ["Default settings", "settings.json"]);
    assert!(ed.s.run("text.insert", &json!({"characters": "\"indent_width\": 3"})).is_ok());
    ed.cmd("file.save");
    assert_eq!(ed.s.settings().indent_width, 3, "{}", ed.text());
    ed.run("settings.set", json!({"name": "indent_width", "value": 5}));
    assert_eq!(ed.s.settings().indent_width, 5);
    std::fs::remove_file(notebrace_engine::prefs::settings_file()).unwrap();
}

#[test]
fn a_file_that_is_no_text_shows_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.bin");
    std::fs::write(&path, [0u8, 1, 2, 255, 0, 0, b'h', b'i', 0, 200]).unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    let view = ed.view();
    let bytes = |ed: &Ed| ed.s.bytes(view).unwrap().1.source.bytes(0..20);
    assert_eq!(bytes(&ed), std::fs::read(&path).unwrap());
    assert!(ed.s.run("text.insert", &json!({"characters": "x"})).is_err());
    ed.cmd("file.revert");
    assert!(bytes(&ed).starts_with(&[0, 1, 2, 255]));
    assert_eq!(std::fs::read(&path).unwrap().len(), 10);
}

// ---- Nobody's text may be lost ----

/// What the next start has after this one.
fn restart(ed: &Ed) -> Ed {
    let saved = serde_json::to_string(&ed.s.snapshot()).unwrap();
    let mut next = Ed::empty();
    next.s.restore_saved(serde_json::from_str(&saved).unwrap());
    next
}

fn tab(ed: &mut Ed, title: &str) {
    let view = ed.s.tabs().find(|v| ed.s.doc_of(*v).unwrap().title() == title).unwrap();
    ed.s.activate(view);
}

#[test]
fn bytes_that_are_shown_are_never_saved() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13];
    let path = canonical(dir.path()).unwrap().join("logo.png");
    std::fs::write(&path, bytes).unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    for mut ed in [restart(&ed), ed] {
        let view = ed.view();
        assert_eq!(ed.s.bytes(view).unwrap().1.source.bytes(0..99), bytes);
        for overwrite in [false, true] {
            assert!(ed.s.run("file.save", &json!({"overwrite": overwrite})).is_err());
        }
        assert!(ed.s.save_to(view, &dir.path().join("other.png"), true).is_err());
        ed.cmd("file.saveAll");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn a_file_with_unreadable_bytes_is_not_saved_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let path = canonical(dir.path()).unwrap().join("a.txt");
    let bytes = b"\xef\xbb\xbfna\xefve\n";
    std::fs::write(&path, bytes).unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("x");
    ed.s.requests.clear();
    ed.cmd("file.save");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmLossy(_))));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_file_written_anew_between_runs_is_read_in_its_own_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "naïve café\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    std::fs::write(&path, b"na\xefve caf\xe9 again, and some more words\n").unwrap();
    let mut ed = restart(&ed);
    assert_eq!(ed.text(), "naïve café again, and some more words\n");
    ed.type_("x").cmd("file.save");
    assert_eq!(std::fs::read(&path).unwrap(), b"xna\xefve caf\xe9 again, and some more words\n");
}

#[cfg(unix)]
#[test]
fn unsaved_text_survives_a_file_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (a, b, c) = (file(&dir, "a.txt", "a\n"), file(&dir, "b.txt", "b\n"), file(&dir, "c.txt", "c\n"));
    let mut ed = Ed::empty();
    for path in [&a, &b, &c] {
        ed.run("file.open", json!({"path": path})).type_("mine ");
    }
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::remove_file(&b).unwrap();
    std::fs::create_dir(&b).unwrap();
    std::fs::remove_file(&c).unwrap();
    let ed = restart(&ed);
    let mut ed = restart(&ed);
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o644)).unwrap();
    for (name, text) in [("a.txt", "mine a\n"), ("b.txt", "mine b\n"), ("c.txt", "mine c\n")] {
        tab(&mut ed, name);
        assert_eq!(ed.text(), text);
        assert!(ed.s.current().unwrap().1.is_dirty());
    }
    ed.cmd("file.save");
    assert_eq!(std::fs::read_to_string(&c).unwrap(), "mine c\n");
}

#[test]
fn undo_goes_on_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "file\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    ed.type_("one ").type_("two ").cmd("file.save").type_("three ");
    let mut ed = restart(&ed);
    ed.is("one two three |file\n").cmd("edit.undo").is("one two |file\n");
    assert!(!ed.s.current().unwrap().1.is_dirty());
    ed.cmd("edit.undo").is("one |file\n");
    assert!(ed.s.current().unwrap().1.is_dirty());
    ed.cmd("edit.redo").cmd("edit.redo").is("one two three |file\n");
    // A new text is not emptied by one Undo.
    let mut ed = Ed::new("|");
    ed.type_("first").keys("enter").type_("second");
    let mut ed = restart(&ed);
    ed.cmd("edit.undo").is("first\n|");
    assert!(ed.s.current().unwrap().1.is_dirty());
}

#[test]
fn another_line_ending_is_a_change_after_a_restart_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "a\nb\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).run("view.lineEnding", json!({"to": "windows"}));
    let mut ed = restart(&ed);
    assert!(ed.s.current().unwrap().1.is_dirty());
    ed.cmd("file.save");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\r\nb\r\n");
}

#[test]
fn a_file_that_goes_and_comes_back_follows_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path, "preview": true}));
    let dirty = |s: &notebrace_engine::Session| s.current().unwrap().1.is_dirty();
    std::fs::remove_file(&path).unwrap();
    ed.wait(dirty);
    // It is not a passing look any more.
    let other = file(&dir, "b.txt", "");
    ed.run("file.open", json!({"path": other, "preview": true}));
    assert_eq!(titles(&ed), ["a.txt", "b.txt"]);
    tab(&mut ed, "a.txt");
    std::fs::write(&path, "one\n").unwrap();
    ed.wait(|s| !dirty(s));
    std::fs::remove_file(&path).unwrap();
    ed.wait(dirty);
    std::fs::write(&path, "two\n").unwrap();
    ed.wait(|s| !dirty(s));
    assert_eq!(ed.text(), "two\n");
}

#[test]
fn a_new_name_keeps_the_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("mine ");
    std::fs::write(&path, "theirs\n").unwrap();
    ed.wait(|s| s.current().unwrap().1.changed_on_disk);
    ed.run("file.rename", json!({"path": path, "to": "b.txt"}));
    ed.s.requests.clear();
    ed.cmd("file.save");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmOverwrite(_))));
    assert_eq!(std::fs::read_to_string(path.with_file_name("b.txt")).unwrap(), "theirs\n");
}

#[cfg(unix)]
#[test]
fn save_all_goes_on_after_a_failure() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("locked")).unwrap();
    let mut ed = Ed::empty();
    let paths = [file(&dir, "a.txt", "a"), file(&dir, "locked/b.txt", "b"), file(&dir, "c.txt", "c")];
    for path in &paths {
        ed.run("file.open", json!({"path": path})).type_("x");
    }
    let mode = |m: u32| {
        std::fs::set_permissions(&paths[1], std::fs::Permissions::from_mode(0o444 & m)).unwrap();
        std::fs::set_permissions(dir.path().join("locked"), std::fs::Permissions::from_mode(m)).unwrap();
    };
    mode(0o555);
    let failed = ed.s.run("file.saveAll", &json!({})).unwrap_err().to_string();
    mode(0o755);
    assert!(failed.contains("b.txt"), "{failed}");
    assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "xa");
    assert_eq!(std::fs::read_to_string(&paths[2]).unwrap(), "xc");
}

#[test]
fn leaving_without_keeping_text_asks_and_keeps_the_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(&dir, "a.txt", "a"), file(&dir, "b.txt", "b"));
    let mut ed = Ed::empty();
    ed.set("keep_unsaved_text", json!(false));
    ed.run("file.open", json!({"path": a})).run("file.open", json!({"path": b})).type_("x");
    ed.s.requests.clear();
    ed.cmd("app.quit");
    let asked = ed.s.requests.iter().find_map(|r| match r {
        Request::ConfirmClose { views, then } => Some((views.clone(), *then)),
        _ => None,
    });
    let (views, then) = asked.unwrap();
    assert_eq!(views.len(), 1);
    assert!(!ed.s.requests.contains(&Request::Quit));
    ed.s.close(&views, true, then);
    assert!(ed.s.requests.contains(&Request::Quit));
    let ed = restart(&ed);
    assert_eq!(titles(&ed), ["a.txt", "b.txt"]);
    assert!(ed.s.dirty_docs().is_empty());
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
}

#[test]
fn leaving_a_tab_saves_when_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(&dir, "a.txt", "a"), file(&dir, "b.txt", "b"));
    let mut ed = Ed::empty();
    ed.set("save_when_leaving", json!(true));
    ed.run("file.open", json!({"path": a})).type_("x").run("file.open", json!({"path": b})).type_("y");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "xa");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
    ed.s.left();
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "yb");
}

#[test]
fn a_project_file_follows_its_folders_and_survives_a_mistake() {
    let dir = tempfile::tempdir().unwrap();
    let root = canonical(dir.path()).unwrap();
    for name in ["a", "b"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let project = root.join("my.notebrace-project");
    let mut ed = Ed::empty();
    ed.run("file.openFolder", json!({"path": root.join("a")})).run("project.save", json!({"path": project}));
    ed.run("project.addFolder", json!({"path": root.join("b")}));
    let mut ed = restart(&ed);
    assert_eq!(ed.s.project.roots(), [root.join("a"), root.join("b")]);
    let good = std::fs::read_to_string(&project).unwrap();
    std::fs::write(&project, "{ broken").unwrap();
    ed = restart(&ed);
    assert_eq!(ed.s.project.roots(), [root.join("a"), root.join("b")]);
    assert!(ed.messages().iter().any(|m| m.contains("my.notebrace-project")));
    ed.run("project.removeFolder", json!({"path": root.join("b")}));
    assert_eq!(std::fs::read_to_string(&project).unwrap(), "{ broken");
    std::fs::write(&project, good).unwrap();
    assert_eq!(restart(&ed).s.project.roots().len(), 2);
}

#[test]
fn a_changed_project_file_keeps_its_line_ends_and_closed_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = canonical(dir.path()).unwrap();
    for name in ["a", "b", "c"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let project = root.join("my.notebrace-project");
    std::fs::write(&project, "\u{feff}{\"folders\": [{\"path\": \"a\"}, {\"path\": \"b\"}]}\r\n// end\r\n").unwrap();
    let mut ed = Ed::empty();
    ed.run("project.open", json!({"path": project}));
    ed.s.open_folders.clear();
    ed.run("project.addFolder", json!({"path": root.join("c")}));
    let text = std::fs::read_to_string(&project).unwrap();
    assert_eq!(text, "\u{feff}{\"folders\": [{\"path\": \"a\"}, {\"path\": \"b\"}, {\"path\": \"c\"}]}\r\n// end\r\n");
    let open = |ed: &Ed| ed.s.open_folders.iter().cloned().collect::<Vec<_>>();
    assert_eq!(open(&ed), [root.join("c")]);
    ed.s.open_project(&project).unwrap();
    assert_eq!(open(&ed), [root.join("c")]);
}

#[test]
fn goto_finds_new_names_below_the_top_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = canonical(dir.path()).unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/old.txt"), "").unwrap();
    let mut ed = Ed::empty();
    ed.run("file.openFolder", json!({"path": root}));
    let has = |name: &'static str| move |s: &notebrace_engine::Session| s.bg.files().iter().any(|f| f.rel.ends_with(name));
    ed.wait(has("old.txt"));
    ed.run("file.rename", json!({"path": root.join("sub/old.txt"), "to": "renamed.txt"}));
    ed.wait(has("renamed.txt"));
    assert!(!has("old.txt")(&ed.s));
    std::fs::write(root.join("sub/zebra.rs"), "fn stripes() {}\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2100));
    ed.run("go.byName", json!({}));
    ed.wait(has("zebra.rs"));
    ed.wait(|s| {
        let mut found = false;
        s.bg.symbols.each(|_, symbol| found |= symbol.name == "stripes");
        found
    });
}

#[test]
fn one_bad_entry_costs_only_itself() {
    let mut ed = Ed::new("|");
    ed.type_("precious").run("file.new", json!({"text": "other"}));
    let mut saved = serde_json::to_value(ed.s.snapshot()).unwrap();
    saved["docs"][0]["encoding"] = json!("no such encoding");
    saved["docs"][0]["language"] = json!(7);
    let mut next = Ed::empty();
    next.s.restore_saved(serde_json::from_value(saved).unwrap());
    let texts: Vec<String> = next.s.docs.values().map(|d| d.buffer.text().to_string()).collect();
    assert!(texts.contains(&"precious".to_owned()) && texts.contains(&"other".to_owned()), "{texts:?}");
}

#[test]
fn unsaved_text_without_a_tab_gets_one() {
    let mut ed = Ed::new("one|");
    ed.type_(" two").run("file.new", json!({"text": "other"}));
    let mut saved = serde_json::to_value(ed.s.snapshot()).unwrap();
    // As after a mistake in the file, or a window that came back with fewer groups.
    saved["groups"][0]["tabs"].as_array_mut().unwrap().remove(0);
    let mut next = Ed::empty();
    next.s.restore_saved(serde_json::from_value(saved).unwrap());
    let texts: Vec<String> = next.s.tabs().map(|v| next.s.doc_of(v).unwrap().buffer.text().to_string()).collect();
    assert!(texts.contains(&"one two".to_owned()), "{texts:?}");
}

#[test]
fn saving_onto_a_file_that_is_open_leaves_one_tab_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(&dir, "a.txt", "a"), file(&dir, "b.txt", "b"));
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": a})).run("file.open", json!({"path": b})).type_("new ");
    let view = ed.view();
    ed.s.save_to(view, &a, true).unwrap();
    assert_eq!(titles(&ed), ["a.txt"]);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "new b");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
    // One with text of its own stays and is asked about.
    ed.type_("mine ").run("file.open", json!({"path": b}));
    let view = ed.view();
    ed.s.save_to(view, &a, true).unwrap();
    assert_eq!(titles(&ed), ["a.txt", "a.txt"]);
    tab(&mut ed, "a.txt");
    ed.s.requests.clear();
    ed.cmd("file.save");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmOverwrite(_))));
}

/// Another program writes to `path`, and the window hears of it.
fn elsewhere(ed: &mut Ed, path: &std::path::Path, bytes: &[u8]) {
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(path, bytes).unwrap();
    let want = notebrace_engine::files::stamp(path).unwrap();
    ed.wait(|s| s.docs.values().all(|d| d.path.as_deref() != Some(path) || d.stamp.as_ref().is_some_and(|s| s.same_content(&want))));
}

#[test]
fn a_file_read_again_keeps_its_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.bat", "");
    // "größe über" in DOS 850.
    let dos = b"gr\x94\xe1e \x81ber\n";
    std::fs::write(&path, dos).unwrap();
    let mut ed = Ed::empty();
    ed.set("older_file_encoding", json!("Western (DOS 850)")).run("file.open", json!({"path": path}));
    assert_eq!(ed.text(), "größe über\n");
    elsewhere(&mut ed, &path, &[dos, &b"neu\n"[..]].concat());
    assert_eq!(ed.text(), "größe über\nneu\n");
    ed.keys("super+up").type_("ü").cmd("file.save");
    assert_eq!(std::fs::read(&path).unwrap(), [&b"\x81"[..], dos, b"neu\n"].concat());
    ed.cmd("file.revert");
    assert_eq!(ed.text(), "ügröße über\nneu\n");

    // One the user chose: kept while it fits, also over a restart.
    let path = file(&dir, "c.py", "");
    let cyrillic =
        |text: &str| -> Vec<u8> { text.chars().map(|c| if c.is_ascii() { c as u8 } else { (c as u32 - '\u{430}' as u32) as u8 + 0xE0 }).collect() };
    std::fs::write(&path, cyrillic("x = 1  # \u{434}\u{430}\n")).unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).run("file.reopenWithEncoding", json!({"encoding": "Cyrillic (Windows 1251)"}));
    elsewhere(&mut ed, &path, &cyrillic("x = 2  # \u{434}\u{430}\n"));
    assert_eq!(ed.text(), "x = 2  # \u{434}\u{430}\n");
    let snapshot = restart(&ed);
    assert_eq!(snapshot.text(), "x = 2  # \u{434}\u{430}\n");
    std::fs::write(&path, cyrillic("x = 3  # \u{43d}\u{435}\u{442}\n")).unwrap();
    assert_eq!(restart(&ed).text(), "x = 3  # \u{43d}\u{435}\u{442}\n", "changed while the app was closed");
    // Unicode with a part that cannot be read, which the user knows.
    let broken = file(&dir, "log.txt", "");
    std::fs::write(&broken, b"caf\xc3\xa9 \xff\n").unwrap();
    let mut log = Ed::empty();
    log.run("file.open", json!({"path": broken})).run("file.reopenWithEncoding", json!({"encoding": "UTF-8"}));
    assert_eq!(log.text(), "café \u{fffd}\n");
    elsewhere(&mut log, &broken, b"caf\xc3\xa9 \xff\nmore\n");
    assert_eq!(log.text(), "café \u{fffd}\nmore\n");
    assert_eq!(log.cmd("file.revert").text(), "café \u{fffd}\nmore\n");
    // Somebody made it Unicode, or plain.
    elsewhere(&mut ed, &path, "x = 4  # \u{434}\u{430}\n".as_bytes());
    assert_eq!(ed.text(), "x = 4  # \u{434}\u{430}\n");
    assert_eq!(ed.s.current().unwrap().1.encoding.name(), "UTF-8");
}

#[test]
fn find_in_files_reads_the_encoding_of_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.bat", "");
    std::fs::write(&path, b"gr\x94\xe1e\n").unwrap();
    let mut ed = Ed::empty();
    ed.set("older_file_encoding", json!("Western (DOS 850)")).run("file.openFolder", json!({"path": dir.path()}));
    ed.run("find.set", json!({"pattern": "größe", "replacement": "maß"})).cmd("find.inFiles");
    ed.wait(|s| s.bg.search.as_ref().is_some_and(|s| s.matches() == 1));
    ed.cmd("find.replaceInFiles").wait(|s| s.bg.search.as_ref().is_some_and(|s| s.matches() == 1));
    ed.run("find.replaceInFiles", json!({"confirmed": true}));
    assert_eq!(std::fs::read(&path).unwrap(), b"ma\xe1\n");
}

#[test]
fn unreadable_bytes_are_asked_about_after_a_restart_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "u.txt", "");
    std::fs::write(&path, b"\xff\xfeo\0k\0\n\0\x00\xd8\n\0").unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("X");
    let mut ed = restart(&ed);
    assert!(ed.text().starts_with("Xok"));
    ed.s.requests.clear();
    ed.cmd("file.save");
    assert!(!ed.s.requests.iter().any(|r| matches!(r, Request::Message { .. })), "{:?}", ed.s.requests);
    assert!(std::fs::read(&path).unwrap().starts_with(b"\xff\xfeo\0"), "not written before the answer");
}

#[test]
fn only_bytes_the_user_wanted_as_text_come_back_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.png", "");
    std::fs::write(&path, b"\x89PNG\0\0\x01\x02").unwrap();
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    // What an early version of the editor wrote.
    let mut saved = serde_json::to_value(ed.s.snapshot()).unwrap();
    saved["docs"][0]["encoding"] = serde_json::to_value(notebrace_engine::files::Encoding::WINDOWS_1252).unwrap();
    let mut old = Ed::empty();
    old.s.restore_saved(serde_json::from_value(saved).unwrap());
    assert!(old.s.current().unwrap().1.read_only);
    ed.run("file.reopenWithEncoding", json!({"encoding": "Western (Windows 1252)"}));
    let mut again = restart(&ed);
    assert!(again.text().contains("PNG") && !again.s.current().unwrap().1.read_only);
    elsewhere(&mut again, &path, b"\x89PNX\0\0\x01\x02");
    assert!(again.text().contains("PNX"), "still as text after a change");
}

#[test]
fn the_key_for_recent_tabs_reaches_every_tab_after_a_restart() {
    let mut ed = Ed::empty();
    for text in ["a", "b", "c"] {
        ed.run("file.new", json!({"text": text}));
    }
    let mut ed = restart(&ed);
    let mut seen = vec![ed.text()];
    for _ in 0..2 {
        ed.run("tab.recent", json!({"forward": true}));
        seen.push(ed.text());
    }
    seen.sort();
    assert_eq!(seen, ["a", "b", "c"]);
    // Tabs that moved when groups were joined.
    ed.s.end_walk();
    ed.run("pane.new", json!({"moveTab": true})).run("view.panes", json!({"panes": "one"}));
    let mut seen = vec![ed.text()];
    for _ in 0..2 {
        ed.run("tab.recent", json!({"forward": true}));
        seen.push(ed.text());
    }
    seen.sort();
    assert_eq!(seen, ["a", "b", "c"]);
}

#[test]
fn groups_come_and_go_one_by_one() {
    let mut ed = Ed::new("a");
    for n in 2..=9 {
        ed.cmd("pane.new");
        assert_eq!((ed.s.groups.len(), ed.s.layout.len()), (n, n));
        assert!(ed.s.layout.clone().checked().is_some());
    }
    assert!(ed.s.run("pane.new", &json!({})).is_err());
    for n in (1..=8).rev() {
        ed.cmd("pane.close");
        assert_eq!((ed.s.groups.len(), ed.s.layout.len()), (n, n));
    }
    assert_eq!(ed.s.tabs().count(), 1);
}

#[test]
fn folders_added_to_a_project_file_elsewhere_stay_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = canonical(dir.path()).unwrap();
    for name in ["src", "lib", "docs"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let project = file(&dir, "p.notebrace-project", "{\"folders\": [\n    // main code\n    {\"path\": \"src\"}\n]}\n");
    let mut ed = Ed::empty();
    ed.run("project.open", json!({"path": project}));
    // Taken over at once when the window hears of it …
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&project, "{\"folders\": [\n    // main code\n    {\"path\": \"src\"},\n    {\"path\": \"lib\", \"name\": \"Library\"}\n]}\n")
        .unwrap();
    ed.wait(|s| s.project.folders.len() == 2);
    assert_eq!(ed.s.project.folders[1].label(), "Library");
    // … and kept when it has not yet.
    ed.s.project = {
        let mut old = ed.s.project.clone();
        old.folders.pop();
        old.known.pop();
        old
    };
    ed.run("file.openFolder", json!({"path": root.join("docs"), "add": true}));
    let text = std::fs::read_to_string(&project).unwrap();
    for part in ["// main code", "{\"path\": \"src\"}", "\"Library\"", "{\"path\": \"docs\"}"] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    ed.run("project.open", json!({"path": project})).run("project.removeFolder", json!({"path": root.join("src")}));
    let roots = notebrace_engine::project::Project::load(&project).unwrap().roots();
    assert_eq!(roots, [root.join("lib"), root.join("docs")]);
    ed.cmd("project.removeFolders");
    assert!(notebrace_engine::project::Project::load(&project).unwrap().roots().is_empty());
    assert!(std::fs::read_to_string(&project).unwrap().contains("// main code"));
}
