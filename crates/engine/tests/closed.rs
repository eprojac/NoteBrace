//! A tab can be closed while something is still on its way to it: a key, a list, a search. Nothing
//! happens then, and nothing breaks.
mod common;

use common::{Ed, folder};
use notebrace_engine::bytes::Shown;
use notebrace_engine::bytes::raw::form::Form;
use notebrace_engine::request::AfterClose;
use notebrace_engine::session::After;
use notebrace_engine::text::{Edit, EditKind, Selections};
use serde_json::json;

#[test]
fn what_is_asked_of_a_closed_tab_does_nothing() {
    let (_dir, root) = folder(&[("a.txt", "one two")]);
    let mut ed = Ed::new("stays|");
    let left = ed.view();
    ed.run("file.open", json!({"path": root.join("a.txt")}));
    let (view, doc) = (ed.view(), ed.s.current().unwrap().1.id);
    ed.s.close(&[view], true, AfterClose::Nothing);
    ed.s.find.pattern = "one".into();
    ed.messages();
    let s = &mut ed.s;
    let caret = || Selections::caret(0);
    // To change it, or to undo that.
    assert!(!s.edit(view, vec![Edit::insert(0, "x")], After::Follow, EditKind::Other));
    assert!(!s.undo(view) && !s.redo(view));
    // To go somewhere in it, or to show it.
    s.set_sels(view, caret(), None);
    s.select_by_mouse(view, caret(), true);
    s.jump_to(view, caret());
    s.go_to_line(view, 1, 1);
    s.show_range(view, 0..1);
    s.activate(view);
    s.close_view(view);
    s.close(&[view], false, AfterClose::Nothing);
    s.sync_view(view);
    s.show_beside(view, left);
    assert_eq!((s.active_view(), s.wrap_columns(view), s.tab_of(doc)), (Some(left), None, None));
    // To find something in it.
    s.refresh_found(view);
    assert_eq!((s.marks(view, 0..9), s.match_position(view), s.text_to_find(view)), (vec![], (None, 0), None));
    assert_eq!(s.find_step(view, true).unwrap_err(), "no match");
    assert_eq!(s.find_all(view).unwrap_err(), "no match");
    for error in [s.replace_step(view).map(drop), s.replace_all(view).map(drop)] {
        assert_eq!(error.unwrap_err(), "no file is open");
    }
    // To write it, or to read it again.
    assert_eq!(s.save(view, false).unwrap_err(), "no file is open");
    assert_eq!(s.save_to(view, &root.join("b.txt"), false).unwrap_err(), "no file is open");
    assert_eq!(s.revert(doc, None).unwrap_err(), "the file is closed");
    assert!(s.tab_alone(view).is_none() && !root.join("b.txt").exists());
    // To lay it out, or to show its bytes.
    assert!(s.offer(view).is_none() && s.beautify(view, false).is_err());
    assert_eq!(s.show_as_bytes(view).unwrap_err(), "no file is open");
    assert_eq!(s.show_as_text(view).unwrap_err(), "no file is open");
    s.sync_bytes(view);
    s.select_bytes(view, 0, 1, false, None);
    s.go_to_byte(view, 1);
    s.show_bytes_as(view, Shown::Map);
    for error in [s.go_to_offset(view, "1"), s.copy_bytes(view, Form::Hex).map(drop)] {
        assert_eq!(error.unwrap_err(), "this tab shows no bytes");
    }
    assert!(!s.shows_bytes(view) && !s.hides_bytes(view) && s.rows_of_bytes(view) == 1);
    assert_eq!(ed.tabs(), ["stays"]);
    assert!(ed.is("stays|").messages().is_empty());
}

#[test]
fn without_a_tab_in_front_no_command_breaks() {
    let mut ed = Ed::empty();
    let commands: Vec<&str> = ed.s.registry.all().iter().map(|c| c.id).collect();
    for id in commands {
        // These write the settings of this test program.
        if id.starts_with("settings.") || id == "view.hideSecrets" {
            continue;
        }
        let mut ed = Ed::empty();
        let enabled = ed.s.is_enabled(id);
        let result = ed.s.run(id, &json!({}));
        let why = result.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(!why.contains("could not finish"), "{id}: {why}");
        assert!(enabled || !why.is_empty(), "{id} cannot run and does not say why");
    }
    assert!(ed.refused("no.such", json!({})).contains("unknown command") && !ed.s.is_enabled("no.such"));
    // The panels open all the same, and going back opens the file that was closed.
    let (_dir, root) = folder(&[("a.txt", "one\ntwo\n")]);
    ed.run("find.show", json!({"panel": "find"})).run("find.set", json!({"inSelection": true, "pattern": "x"})).cmd("view.closePanel");
    ed.run("file.open", json!({"path": root.join("a.txt")})).run("go.line", json!({"line": 2})).cmd("file.close");
    assert!(ed.s.active_view().is_none());
    ed.cmd("go.back").is("|one\ntwo\n");
}
