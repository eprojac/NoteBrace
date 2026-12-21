//! What a window is like after the next start, and what its tabs do beside each other.
mod common;

use common::{Ed, folder, home};
use notebrace_engine::files::dirs;
use notebrace_engine::unsaved::{self, Saved};
use serde_json::{Value, json};

/// The window that comes back from `saved`.
fn back(saved: Saved) -> Ed {
    let mut ed = Ed::empty();
    ed.s.restore_saved(saved);
    ed
}

/// What the window wrote about itself, after `change`.
fn altered(ed: &Ed, change: impl FnOnce(&mut Value)) -> Saved {
    let mut saved = serde_json::to_value(ed.s.snapshot()).unwrap();
    change(&mut saved);
    serde_json::from_value(saved).unwrap()
}

#[test]
fn a_window_is_written_down_and_read_again() {
    home();
    assert!(unsaved::read("never written").is_none());
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let mut ed = Ed::empty();
    for name in ["a.txt", "b.txt", "c.txt"] {
        ed.run("file.open", json!({"path": root.join(name)}));
    }
    ed.run("view.indentation", json!({"tabs": true, "width": 3}));
    let first = ed.s.tabs().next().unwrap();
    ed.run("tab.toggleShown", json!({"view": first.0}));
    let file = unsaved::file("window-9");
    assert!(file.starts_with(dirs::session()));
    unsaved::write(&file, &ed.s.snapshot()).unwrap();
    let mut again = back(unsaved::read("window-9").unwrap());
    assert_eq!((again.tabs(), again.text()), (ed.tabs(), "a".into()));
    let beside = |ed: &Ed| ed.s.groups[0].shown.iter().map(|v| ed.s.doc_of(*v).unwrap().title()).collect::<Vec<_>>();
    assert_eq!((beside(&again), beside(&ed)), (vec!["a.txt".into(), "c.txt".into()], vec!["a.txt".into(), "c.txt".into()]));
    again.keys("super+9");
    let indent = again.s.current().unwrap().1.indent;
    assert_eq!((again.text(), indent.tabs, indent.width), ("c".into(), true, 3));
    // Where it cannot be written, the window is told.
    assert!(unsaved::write(&root.join("a.txt").join("state.json"), &ed.s.snapshot()).is_err());
}

#[test]
fn a_damaged_state_is_kept_aside_and_told_about() {
    home();
    let file = unsaved::file("window-8");
    std::fs::create_dir_all(dirs::session()).unwrap();
    std::fs::write(&file, "{\"docs\": [").unwrap();
    let saved = unsaved::read("window-8").unwrap();
    let aside = saved.damaged.clone().unwrap();
    assert!(!file.exists());
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{\"docs\": [");
    assert_eq!(back(saved).messages(), [format!("What was open could not be read again. It is kept in {}", aside.display())]);
}

#[test]
fn what_makes_no_sense_in_a_state_costs_only_itself() {
    let mut ed = Ed::with("rust", "fn a() {\n    x\n    y\n}\n|");
    ed.type_("precious").run("fold.toggleLine", json!({"line": 0}));
    // Not a text at all, and folds in no order, one around another, and one behind the end.
    let mut again = back(altered(&ed, |saved| {
        saved["docs"].as_array_mut().unwrap().push(json!(7));
        saved["groups"][0]["tabs"][0]["folds"] = json!([[20, 22], [8, 20], [10, 12], [900, 901], [5, 5]]);
    }));
    assert!(again.text().ends_with("precious"));
    assert_eq!(again.s.current().unwrap().0.folds, [8..20, 20..22]);
    again.cmd("fold.unfoldAll");
}

#[test]
fn typed_text_stays_beside_a_file_that_went_on() {
    let (_dir, root) = folder(&[("a.txt", "one\n")]);
    let path = root.join("a.txt");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("my ");
    let saved = ed.s.snapshot();
    std::fs::write(&path, "another program wrote this\n").unwrap();
    let mut again = back(saved);
    assert_eq!(again.text(), "my one\n");
    let doc = again.s.current().unwrap().1;
    assert!(doc.is_dirty() && doc.changed_on_disk);
    // Nothing is written over before the user says so.
    _ = again.s.run("file.save", &json!({}));
    assert_eq!((std::fs::read_to_string(&path).unwrap().as_str(), again.asked().len()), ("another program wrote this\n", 1));
    again.run("file.save", json!({"overwrite": true}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "my one\n");
}

#[test]
fn a_project_with_a_wrong_setting_says_so_at_the_start() {
    let (_dir, root) = folder(&[("p.notebrace-project", "{\"folders\": [], \"settings\": {\"tab_width\": \"wide\"}}")]);
    let mut ed = Ed::empty();
    let saved = altered(ed.cmd("file.new"), |saved| saved["project"] = json!(root.join("p.notebrace-project")));
    let messages = back(saved).messages();
    assert!(messages.len() == 1 && messages[0].starts_with("p.notebrace-project: ") && messages[0].contains("tab_width"), "{messages:?}");
}

#[test]
fn tabs_stand_beside_each_other_and_panes_take_theirs_over() {
    let mut ed = Ed::new("one");
    let one = ed.view();
    ed.run("file.new", json!({"text": "two"}));
    let two = ed.view();
    let toggle = |ed: &mut Ed, tab: notebrace_engine::ViewId| {
        ed.run("tab.toggleShown", json!({"view": tab.0}));
        (ed.s.groups[0].shown.clone(), ed.view())
    };
    // The only one shown stays.
    assert_eq!(toggle(&mut ed, two), (vec![two], two));
    assert_eq!(toggle(&mut ed, one), (vec![one, two], one));
    assert_eq!(toggle(&mut ed, two), (vec![one], one));
    assert_eq!(toggle(&mut ed, two), (vec![one, two], two));
    assert_eq!(toggle(&mut ed, two), (vec![one], one));
    // The tabs of a pane that closes go to the one beside it, which shows the one that was active.
    ed.run("pane.new", json!({"moveTab": true})).cmd("pane.close");
    assert_eq!((ed.s.groups.len(), ed.view(), ed.s.groups[0].tabs.len()), (1, one, 2));
    // The key for the fifth tab does nothing while there are two, the one for the ninth goes to the last.
    assert_eq!(ed.keys("super+5").view(), one);
    assert_eq!(ed.keys("super+1").view(), two);
    assert_eq!(ed.keys("super+9").view(), one);
}
