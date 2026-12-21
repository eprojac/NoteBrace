//! What happens without being asked for: saving when a tab is left, following the files on the disk, laying
//! out data, and a command that goes wrong.
mod common;

use std::sync::Arc;

use common::{Ed, folder};
use notebrace_engine::request::AfterClose;
use notebrace_engine::text::Selections;
use notebrace_engine::tools::transform::data::Dialect;
use notebrace_engine::{CommandSpec, Panel, Registry, Request, Session};
use serde_json::{Value, json};

/// Waits until the window knows that `name` changed on the disk.
fn notice(ed: &mut Ed, name: &str, done: impl Fn(&notebrace_engine::Document) -> bool) {
    ed.wait(|s| s.docs.values().any(|d| d.title() == name && done(d)));
}

#[test]
fn a_tab_that_is_left_is_saved_or_says_why_not() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b")]);
    let mut ed = Ed::empty();
    ed.set("save_when_leaving", json!(true));
    ed.run("file.open", json!({"path": root.join("b.txt")})).run("file.open", json!({"path": root.join("a.txt")}));
    ed.type_("x").cmd("tab.next");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "xa");
    ed.cmd("tab.next").type_("y");
    std::fs::remove_file(root.join("a.txt")).unwrap();
    std::fs::create_dir(root.join("a.txt")).unwrap();
    ed.messages();
    ed.cmd("tab.next");
    let messages = ed.messages();
    assert!(messages.len() == 1 && ed.s.docs.values().any(|d| &*d.buffer.text() == "xya"), "{messages:?}");
}

#[test]
fn a_file_is_followed_only_when_the_settings_say_so() {
    let (_dir, root) = folder(&[("a.txt", "one\n")]);
    let path = root.join("a.txt");
    let mut ed = Ed::empty();
    ed.set("follow_changes_on_disk", json!(false)).run("file.open", json!({"path": path}));
    ed.s.prefs.window.insert("follow_changes_on_disk".into(), json!(false));
    std::fs::write(&path, "two\n").unwrap();
    notice(&mut ed, "a.txt", |d| d.changed_on_disk);
    assert_eq!(ed.text(), "one\n");
    ed.run("file.save", json!({"overwrite": true}));
    ed.set("follow_changes_on_disk", json!(true));
    std::fs::write(&path, "three\n").unwrap();
    notice(&mut ed, "a.txt", |d| &*d.buffer.text() == "three\n");
}

#[test]
fn leaving_for_good_keeps_the_tabs_that_the_next_start_can_open() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let mut ed = Ed::empty();
    for name in ["a.txt", "b.txt", "c.txt"] {
        ed.run("file.open", json!({"path": root.join(name)}));
    }
    // Changes that are thrown away: the file says what comes back, and one that is gone says nothing.
    ed.type_("x").cmd("tab.previous").type_("y");
    std::fs::remove_file(root.join("b.txt")).unwrap();
    let all: Vec<_> = ed.s.tabs().collect();
    ed.s.close(&all, true, AfterClose::Quit);
    assert_eq!((ed.tabs(), ed.asked()), (vec!["a.txt".into(), "c.txt".into()], vec![Request::Quit]));
    ed.s.activate(*all.last().unwrap());
    assert_eq!(ed.text(), "c");
}

#[test]
fn a_long_text_is_listed_after_it_is_saved() {
    let (_dir, root) = folder(&[("a.rs", "fn one() {}\n")]);
    let mut ed = Ed::empty();
    ed.s.open_folder(&root, false).unwrap();
    ed.run("file.open", json!({"path": root.join("a.rs")}));
    ed.run("edit.paste", json!({"text": format!("{}fn far_below() {{}}\n", "// a line of words\n".repeat(8_000))}));
    ed.cmd("file.save");
    ed.wait(|s| {
        let mut found = false;
        s.bg.symbols.each(|_, sym| found |= sym.name == "far_below");
        found
    });
    assert_eq!(std::fs::read_to_string(root.join("a.rs")).unwrap(), ed.text());
}

#[test]
fn a_command_that_goes_wrong_is_told_about_and_the_rest_goes_on() {
    let mut ed = Ed::new("a|");
    let mut specs: Vec<CommandSpec> = vec![CommandSpec::edit("text.breaks", "Break", "Text", |_, _| panic!("a mistake in the program"))];
    specs.extend(notebrace_engine::cmd::all());
    ed.s.registry = Arc::new(Registry::new(specs));
    assert_eq!(ed.refused("text.breaks", json!({})), "Break could not finish");
    ed.type_("b").is("ab|");
}

#[test]
fn the_output_is_read_with_the_keyboard_and_not_typed_into() {
    let mut ed = Ed::new("mine|");
    let recipe = json!({"name": "Say", "shell": if cfg!(windows) { "echo one& echo two" } else { "echo one; echo two" }});
    ed.s.project.builds = vec![serde_json::from_value(recipe).unwrap()];
    ed.run("tools.build", json!({"name": "Say"})).wait(|s| s.bg.build.is_none());
    assert_eq!(ed.s.panel, Some(Panel::Output));
    ed.s.output_focused = true;
    let output = ed.view();
    assert_ne!(Some(output), ed.s.tabs().next());
    ed.cmd("select.all").cmd("edit.copy");
    let copied = ed.s.clipboard.history()[0].text.clone();
    assert!(copied.contains("one") && copied.contains("two"), "{copied}");
    // Anything that is about the file goes there, and stays there.
    ed.cmd("edit.paste");
    assert!(!ed.s.output_focused && ed.text() == format!("mine{copied}"));
    assert_eq!(ed.s.view(output).unwrap().sels.len(), 1);
}

#[test]
fn data_is_laid_out_by_itself_never_always_or_when_asked() {
    let good = format!("{{{}}}", (0..40).map(|i| format!("\"k{i}\":[1,2]")).collect::<Vec<_>>().join(","));
    // As far as one looks it is data, and then it is not.
    let bad = format!("[{}1,,,]]", "{\"a\":1},".repeat(20_000));
    let pasted = |how: &str, text: &str| {
        let mut ed = Ed::new("|");
        ed.set("beautify_data", json!(how)).run("edit.paste", json!({"text": text}));
        let offer = ed.s.offer(ed.view()).map(|o| o.dialect);
        (offer, ed.text() == text, ed.messages())
    };
    assert_eq!(pasted("never", &good), (None, true, vec![]));
    assert_eq!(pasted("offer", &good), (Some(Dialect::Json), true, vec![]));
    assert_eq!(pasted("always", &good), (None, false, vec!["Beautified JSON".into()]));
    let (_, same, messages) = pasted("always", &bad);
    assert!(same && messages.len() == 1 && messages[0].starts_with("Not JSON or anything like it: "), "{messages:?}");
}

#[test]
fn the_message_names_the_odd_one_among_many_lines() {
    for (odd, name, language) in
        [("{'a': None}", "Python data", "python"), ("{a: undefined}", "JavaScript data", "javascript"), ("{'a': 1}", "JSON-like data", "javascript")]
    {
        let line = "{\"a\":[1,2],\"b\":\"some text to make it longer\"}\n";
        let mut ed = Ed::new(&format!("{}{odd}\n|", line.repeat(95_000)));
        ed.cmd("text.beautify").wait(|s| !s.bg.beautifying);
        assert_eq!(ed.messages(), [format!("Beautified {name}")]);
        // A text this long keeps its language; a short one takes the one of its data.
        let mut ed = Ed::new(&format!("{odd}|"));
        ed.cmd("text.beautify");
        assert_eq!(ed.s.current().unwrap().1.language().key, language, "{odd}");
    }
}

#[test]
fn pointing_at_a_file_while_the_list_is_open_keeps_both() {
    let (_dir, root) = folder(&[("a.txt", "a"), ("b.txt", "b")]);
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": root.join("a.txt")}));
    ed.s.set_sels(ed.view(), Selections::caret(1), None);
    ed.cmd("tools.commands");
    // One that was dropped on the window, for example.
    ed.s.open_file(&root.join("b.txt"), false).unwrap();
    ed.s.palette_cancel();
    assert_eq!((ed.tabs(), ed.marked()), (vec!["a.txt".into(), "b.txt".into()], "a|".into()));
    // A colour scheme that was only looked at goes, and the one of this window comes back.
    let first: Value = json!(ed.s.prefs.schemes[0].name);
    ed.set("theme", first.clone()).run("view.theme", json!({}));
    ed.s.palette_move(3);
    ed.s.palette_preview();
    ed.s.palette_cancel();
    assert_eq!(ed.s.prefs.window["theme"], first);
}

#[test]
fn a_folder_that_was_not_open_changes_nothing_in_the_project() {
    let text = "{\n    // mine\n    \"folders\": [{\"path\": \"src\"}]\n}\n";
    let (_dir, root) = folder(&[("p.notebrace-project", text), ("src/a.txt", ""), ("other/b.txt", "")]);
    let mut ed = Ed::empty();
    ed.s.open_project(&root.join("p.notebrace-project")).unwrap();
    ed.run("project.removeFolder", json!({"path": root.join("other")}));
    let on_disk = || std::fs::read_to_string(root.join("p.notebrace-project")).unwrap();
    assert_eq!(on_disk(), text);
    ed.run("project.removeFolder", json!({"path": root.join("src")}));
    assert!(on_disk().contains("// mine") && !on_disk().contains("src"), "{}", on_disk());
}

#[test]
fn the_samples_of_the_settings_go_with_their_window() {
    let mut ed = Ed::new("a|");
    let views = |s: &Session| s.views.len();
    let before = views(&ed.s);
    ed.s.open_settings(None, None).unwrap();
    let samples = ed.s.settings_window.as_ref().unwrap().samples().to_vec();
    assert!(!samples.is_empty() && samples.iter().all(|v| ed.s.doc_of(*v).is_some_and(|d| !d.buffer.is_empty())));
    ed.s.close_settings();
    assert_eq!(views(&ed.s), before);
}
