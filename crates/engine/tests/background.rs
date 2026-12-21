//! What goes on beside the typing: builds, replacing in files, Git, the list of files and of symbols. And
//! what its results do when the text they are about has changed or gone meanwhile.
mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Ed, folder};
#[cfg(unix)]
use notebrace_engine::Panel;
use notebrace_engine::{Request, Session};
use serde_json::json;

/// Until something has come from a thread and was taken, or a file was seen to change.
fn next_result(ed: &mut Ed) {
    let start = Instant::now();
    while !ed.s.tick() {
        assert!(start.elapsed() < Duration::from_secs(10), "nothing came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn opened(path: &Path) -> Ed {
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    ed
}

fn git(dir: &Path, args: &[&str]) {
    let who = ["-c", "user.name=x", "-c", "user.email=x@x", "-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false"];
    let out = Command::new("git").current_dir(dir).args(who).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repository with these files in it. None on a Windows without git, as the one of a Linux computer is.
fn repository(files: &[(&str, &str)]) -> Option<(tempfile::TempDir, std::path::PathBuf)> {
    if cfg!(windows) && Command::new("git").arg("--version").output().is_err() {
        return None;
    }
    let (dir, root) = folder(files);
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "first"]);
    Some((dir, root))
}

#[test]
fn results_about_a_text_that_changed_or_went_are_left_out() {
    let Some((_dir, root)) = repository(&[("a.txt", "one\ntwo\nthree\n"), ("b.txt", "b\n")]) else { return };
    let mut ed = opened(&root.join("a.txt"));
    // Compared once typing has paused; what is typed while that goes on makes the result an old one.
    ed.keys("super+right").type_("!");
    let doc = ed.s.current().unwrap().1.id;
    ed.wait(|s| s.docs[&doc].hunks.len() == 1);
    ed.keys("super+down").type_("four");
    std::thread::sleep(Duration::from_millis(130));
    ed.s.tick();
    let known = ed.s.docs[&doc].hunks_rev;
    ed.type_(" five");
    ed.wait(|s| {
        let (compared, now) = (s.docs[&doc].hunks_rev, s.docs[&doc].buffer.rev());
        assert!(compared == known || compared == Some(now), "what was found out about an older text");
        compared == Some(now)
    });
    assert_eq!(ed.s.docs[&doc].hunks.len(), 2);
    // The tab is closed before its repository was asked about the file.
    ed.run("file.open", json!({"path": root.join("b.txt")})).run("file.close", json!({"force": true}));
    for _ in 0..50 {
        ed.s.tick();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ed.tabs(), ["a.txt"]);
}

#[test]
fn the_repository_of_the_file_in_front_is_followed() {
    let Some((_a, one)) = repository(&[("sub/a.txt", "a\n"), ("b.txt", "b\n")]) else { return };
    let Some((_b, two)) = repository(&[("c.txt", "c\n")]) else { return };
    git(&two, &["checkout", "-qb", "other"]);
    let mut ed = opened(&one.join("sub/a.txt"));
    // Another one comes to the front while the first is being asked.
    ed.s.tick();
    ed.run("file.open", json!({"path": two.join("c.txt")}));
    ed.wait(|s| s.bg.git.branch.as_deref() == Some("other"));
    ed.run("file.open", json!({"path": one.join("sub/a.txt")})).run("file.open", json!({"path": one.join("b.txt")}));
    ed.wait(|s| s.bg.git.branch.as_deref() == Some("main"));
    assert_eq!(ed.s.bg.git.changed(), 0);
    // Files deep in it are not watched, so it is asked again when the window is back in front.
    std::fs::write(one.join("sub/new.txt"), "new").unwrap();
    ed.s.came_back();
    ed.wait(|s| s.bg.git.changed() == 1);
    // Switched off, nothing of it shows.
    ed.set("git_colors", json!(false));
    assert_eq!((ed.s.bg.git.changed(), ed.s.bg.git.branch.as_deref()), (0, None));
    ed.set("git_colors", json!(true));
    ed.wait(|s| s.bg.git.changed() == 1 && s.bg.git.branch.is_some());
}

/// Builds run through the shell of a Unix system here; Windows has its own tests in the tools crate.
#[cfg(unix)]
fn build(ed: &mut Ed, command: &str) -> String {
    ed.messages();
    let recipe = serde_json::from_value(json!({"name": "Test", "shell": command, "problem_pattern": "^([^:]+):(\\d+): (.*)$"})).unwrap();
    ed.s.start_build(&recipe, None).unwrap();
    ed.wait(|s| s.bg.build.is_none());
    ed.messages().concat()
}

#[cfg(unix)]
#[test]
fn a_build_says_how_it_ended() {
    let (_dir, root) = folder(&[("a.txt", "1\n2\n3\n")]);
    let mut ed = opened(&root.join("a.txt"));
    let file = root.join("a.txt").display().to_string();
    for (command, how) in
        [("exit 3".to_owned(), "Failed with code 3"), ("kill -9 $$".to_owned(), "Ended by a signal"), (format!("echo '{file}:2: wrong'"), "Done in")]
    {
        let told = build(&mut ed, &command);
        let text = ed.s.output_text();
        assert!(told.starts_with(how), "{command}: {told}");
        // Only the last one is in the panel.
        assert!(text.matches("> ").count() == 1 && text.contains(&command) && text.contains(how), "{text}");
    }
    assert_eq!(ed.s.panel, Some(Panel::Output));
    // Its problem stays at its line when others come above it, also in the marks of changes.
    let doc = ed.s.current().unwrap().1.id;
    let line = |ed: &Ed| ed.s.docs[&doc].problems[0].line;
    let before = line(&ed);
    ed.keys("super+down").type_("4");
    ed.wait(|s| s.docs[&doc].hunks.len() == 1);
    let hunk = ed.s.docs[&doc].hunks[0].new.clone();
    ed.keys("super+up").type_("\n\n");
    assert_eq!(line(&ed), before + 2);
    assert_eq!(ed.s.docs[&doc].hunks[0].new, hunk.start + 2..hunk.end + 2);
    // Without the panel it only tells how it ended.
    ed.cmd("view.closePanel").set("build_opens_panel", json!(false));
    build(&mut ed, "true");
    assert_eq!(ed.s.panel, None);
    // A program that is not there.
    let recipe = serde_json::from_value(json!({"name": "Test", "run": ["no such program"]})).unwrap();
    let started = ed.s.start_build(&recipe, None);
    ed.wait(|s| s.bg.build.is_none());
    let told = ed.messages().concat() + &started.err().unwrap_or_default();
    assert!(told.contains("Could not run: "), "{told}");
}

#[test]
fn a_build_knows_the_folder_that_holds_its_file() {
    let (_dir, root) = folder(&[("a/x.txt", ""), ("b/y.txt", "")]);
    let mut ed = opened(&root.join("b/y.txt"));
    for name in ["a", "b"] {
        ed.run("project.addFolder", json!({"path": root.join(name)}));
    }
    let known = |ed: &Ed| PathBuf::from(&ed.s.build_variables()["folder"]);
    assert_eq!(known(&ed), root.join("b"));
    ed.cmd("file.new");
    assert_eq!(known(&ed), root.join("a"), "a text without a file is built in the first folder");
}

#[cfg(unix)]
#[test]
fn a_build_saves_first_what_the_settings_say_and_can_be_stopped() {
    let (_dir, root) = folder(&[("a.txt", ""), ("b.txt", "")]);
    let path = |name: &str| root.join(name);
    for (what, saved) in [("none", ["", ""]), ("file", ["x", ""]), ("all", ["x", "x"])] {
        let mut ed = Ed::empty();
        let recipe = json!({"name": "Mine", "shell": "true", "tasks": [{"name": "Wait", "shell": "echo begun; sleep 30"}]});
        ed.s.prefs.builds = vec![serde_json::from_value(recipe).unwrap()];
        ed.set("build_saves_first", json!(what)).type_("a text without a file");
        for name in ["b.txt", "a.txt"] {
            std::fs::write(path(name), "").unwrap();
            ed.run("file.open", json!({"path": path(name)})).type_("x");
        }
        ed.run("tools.build", json!({"name": "Mine"})).wait(|s| s.bg.build.is_none());
        assert_eq!(["a.txt", "b.txt"].map(|n| std::fs::read_to_string(path(n)).unwrap()), saved, "{what}");
        let why = "no build fits this file: add one with Build > New Build File";
        assert_eq!(ed.refused("tools.build", json!({"name": "Mine", "task": "Sleep"})), why);
        assert_eq!(ed.refused("tools.stopBuild", json!({})), "no build is running");
        // Its task, picked by hand for a file it is not for.
        ed.s.prefs.builds[0].languages = vec!["rust".into()];
        ed.run("tools.build", json!({"name": "Mine", "task": "Wait"})).wait(|s| s.output_text().contains("begun"));
        ed.messages();
        ed.cmd("tools.stopBuild").wait(|s| s.bg.build.is_none());
        assert!(ed.messages()[0].starts_with("Stopped after"));
    }
    // What cannot be saved is not built.
    let mut ed = Ed::empty();
    ed.s.prefs.builds = vec![serde_json::from_value(json!({"name": "Mine", "shell": "true"})).unwrap()];
    ed.run("file.open", json!({"path": path("a.txt")})).type_("y");
    std::fs::write(path("a.txt"), "by another program").unwrap();
    for what in ["file", "all"] {
        ed.set("build_saves_first", json!(what)).asked();
        assert_eq!(ed.refused("tools.build", json!({"name": "Mine"})), "not built, because a.txt is not saved");
        assert_eq!(ed.asked(), [Request::ConfirmOverwrite(ed.view())]);
    }
}

#[test]
fn words_are_counted_and_changes_unfold() {
    let mut ed = Ed::new("one two\nthree «four|»\n");
    assert_eq!(ed.s.run("tools.countWords", &json!({})), Ok(json!({"words": 1, "characters": 4, "lines": 1})));
    ed.keys("left").cmd("tools.countWords");
    assert_eq!(ed.messages(), ["1 word, 4 characters, 1 line", "4 words, 19 characters, 2 lines"]);
    let (_dir, root) = folder(&[("a.txt", "one\ntwo\n")]);
    let mut ed = opened(&root.join("a.txt"));
    assert_eq!(ed.refused("diff.toggleHunk", json!({})), "this line has no change");
    ed.type_("x").wait(|s| !s.current().unwrap().1.hunks.is_empty());
    let open = |ed: &Ed| ed.s.current().unwrap().0.open_hunks.clone();
    assert_eq!(open(ed.cmd("diff.toggleHunk")), [0]);
    assert!(open(ed.run("diff.toggleHunk", json!({"line": 0}))).is_empty());
}

#[test]
fn a_macro_is_a_list_of_commands_and_never_of_macros() {
    let mut ed = Ed::new("|");
    ed.run("macro", json!({"commands": ["edit.newline", ["text.insert", {"characters": "a"}]]})).is("\na|");
    let wrong = "bad parameters: a macro is a list of [\"command\", {arguments}]";
    for list in [json!([1]), json!({}), json!([[]]), json!([[2]])] {
        assert_eq!(ed.refused("macro", json!({"commands": list})), wrong, "{list}");
    }
    for inner in ["macro", "tools.playMacro"] {
        assert_eq!(ed.refused("macro", json!({"commands": [[inner, {}]]})), "bad parameters: a macro cannot run macros");
    }
    assert_eq!(ed.refused("tools.saveMacro", json!({})), "no macro is recorded");
    ed.cmd("tools.recordMacro").type_("b").cmd("tools.recordMacro").asked();
    ed.cmd("tools.saveMacro");
    assert!(matches!(ed.asked().as_slice(), [Request::Prompt { command: "tools.saveMacro", param: "name", .. }]));
}

#[test]
fn the_output_stays_where_one_reads_and_has_an_end() {
    let mut ed = Ed::empty();
    ed.s.print("one\r\ntwo\rthree");
    let view = ed.s.output_view();
    let caret = |s: &Session| s.view(view).unwrap().sels.newest().head;
    assert_eq!((ed.s.output_text().as_str(), caret(&ed.s)), ("one\ntwo\nthree", 13));
    ed.s.print(" four");
    assert_eq!(caret(&ed.s), 18);
    ed.s.set_sels(view, notebrace_text::Selections::caret(0), None);
    ed.s.print("\nfive");
    assert_eq!(caret(&ed.s), 0);
    ed.s.print(&"x".repeat(4_000_000));
    assert!(ed.s.output_text().ends_with("five\n[The rest of the output is not shown]\n"));
    // What still fits comes, and after the remark nothing more.
    let room = 4_000_000 - ed.s.output_text().len();
    ed.s.print(&"x".repeat(room));
    assert!(ed.s.output_text().ends_with('x'));
    for _ in 0..3 {
        ed.s.print("no more of it");
    }
    assert!(ed.s.output_text().ends_with("x\n[The rest of the output is not shown]\n"));
}

#[test]
fn replacing_in_files_says_what_could_not_be_written() {
    let (_dir, root) = folder(&[("a.txt", "two\n"), ("b.txt", "two two\n"), ("c.txt", "two\n"), ("d.txt", "two\n")]);
    let mut ed = opened(&root.join("a.txt"));
    ed.run("file.openFolder", json!({"path": root}));
    assert_eq!(ed.s.replace_in_files(), Err("search first".into()));
    ed.run("find.set", json!({"pattern": "two", "replacement": "2"})).cmd("find.inFiles");
    ed.wait(|s| !s.bg.is_searching());
    assert_eq!(ed.s.replace_in_files(), Err("search with a replacement first".into()));
    ed.asked();
    ed.run("find.set", json!({"pattern": "three"})).cmd("find.replaceInFiles");
    ed.wait(|s| !s.bg.is_searching());
    assert!(!ed.asked().iter().any(|r| matches!(r, Request::ConfirmReplace { .. })), "there is nothing to replace");
    ed.run("find.set", json!({"pattern": "two"})).cmd("find.replaceInFiles");
    ed.wait(|s| !s.bg.is_searching());
    assert!(ed.asked().contains(&Request::ConfirmReplace { matches: 5, files: 4, more: false }));
    // Two of them are others by now.
    std::fs::write(root.join("c.txt"), [0xff, 0x00, 0x01]).unwrap();
    std::fs::write(root.join("d.txt"), "gone\n").unwrap();
    let why = ed.refused("find.replaceInFiles", json!({"confirmed": true}));
    assert!(why.starts_with("replaced 3 in 2 files, but 1 could not be written. ") && why.ends_with("c.txt: not a text file"), "{why}");
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "2 2\n");
    assert_eq!(std::fs::read_to_string(root.join("d.txt")).unwrap(), "gone\n");
    assert_eq!(ed.s.replace_in_files(), Err("search with a replacement first".into()), "it is done once");
    // The open one changed and is not saved.
    ed.run("file.open", json!({"path": root.join("a.txt")})).is("|2\n");
}

#[test]
fn a_search_ends_with_the_tab_of_its_results() {
    let (_dir, root) = folder(&[("a.txt", "two\n")]);
    let mut ed = Ed::empty();
    ed.run("file.openFolder", json!({"path": root})).run("find.set", json!({"pattern": "two"}));
    ed.cmd("find.inFiles").run("file.close", json!({"force": true}));
    ed.wait(|s| s.bg.search.is_none());
    assert_eq!(ed.tabs(), [""; 0]);
    // Finished, it only waits for the next one.
    ed.cmd("find.inFiles");
    ed.wait(|s| !s.bg.is_searching());
    let text = ed.text();
    ed.s.tick();
    assert!(ed.text() == text && text.contains("1 match in 1 of 1 file"), "{text}");
}

#[test]
fn the_list_of_files_is_read_again_without_the_symbols_when_they_are_off() {
    let (_dir, root) = folder(&[("a.rs", "fn alpha() {}\n")]);
    let mut ed = Ed::empty();
    ed.set("index_project", json!(false)).run("file.openFolder", json!({"path": root}));
    ed.wait(|s| s.bg.files().len() == 1);
    std::fs::write(root.join("b.rs"), "fn beta() {}\n").unwrap();
    ed.s.bg.names_changed();
    ed.wait(|s| s.bg.files().len() == 2);
    assert_eq!(ed.s.bg.symbols.progress(), (0, 0));
    // Nothing new: the list stays as it is.
    let files = ed.s.bg.files();
    ed.s.bg.names_changed();
    for _ in 0..40 {
        ed.s.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ed.s.bg.files(), files);
    // Without a folder there is nothing to list.
    ed.cmd("project.close").s.bg.names_changed();
    let rev = ed.s.bg.folders_rev;
    ed.wait(|s| s.bg.folders_rev > rev);
    assert!(ed.s.bg.files().is_empty());
}

#[test]
fn symbols_of_a_long_text_are_listed_when_typing_pauses() {
    let (_dir, root) = folder(&[]);
    let body = "// some words to make it long\n".repeat(4000);
    std::fs::write(root.join("a.rs"), format!("{body}fn alpha() {{}}\n")).unwrap();
    let mut ed = opened(&root.join("a.rs"));
    let doc = ed.s.current().unwrap().1.id;
    let names = |ed: &Ed| ed.s.docs[&doc].known_symbols().iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    let listed = |s: &Session| s.next_tick().is_none_or(|d| d > Duration::from_millis(400));
    ed.wait(listed);
    assert_eq!(names(&ed), ["alpha"]);
    // What is typed while they are being listed makes it start over.
    ed.keys("super+down").type_("fn beta() {}\n");
    std::thread::sleep(Duration::from_millis(410));
    ed.s.tick();
    ed.type_("fn gamma() {}\n");
    next_result(&mut ed);
    ed.wait(listed);
    assert_eq!(names(&ed), ["alpha", "beta", "gamma"]);
    // A text without a file has symbols as well. In another language it has others.
    let mut new = Ed::with("rust", &format!("|{body}fn alpha() {{}}\n"));
    let doc = new.s.current().unwrap().1.id;
    new.wait(listed);
    let known = |ed: &Ed| ed.s.docs[&doc].known_symbols().iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(known(&new), ["alpha"]);
    new.type_(" ");
    std::thread::sleep(Duration::from_millis(410));
    new.s.tick();
    new.run("view.language", json!({"language": "python"}));
    next_result(&mut new);
    assert_eq!(known(&new), [""; 0], "those of the other language are left out");
    // Closed while they are being listed, nobody waits for them.
    ed.type_("x");
    std::thread::sleep(Duration::from_millis(410));
    ed.s.tick();
    ed.run("file.close", json!({"force": true}));
    next_result(&mut ed);
    assert_eq!(ed.s.docs.len(), 0);
}

#[test]
fn a_long_text_that_is_no_data_stays_as_it_is() {
    let text = format!("{{\"a\": [{}1] oh", "1, ".repeat(1_500_000));
    let mut ed = Ed::with("json", &format!("|{text}"));
    ed.cmd("text.beautify").wait(|s| !s.bg.beautifying);
    let told = ed.messages().concat();
    assert!(told.starts_with("Not JSON or anything like it") && ed.text() == text, "{told}");
    // Closed meanwhile, there is nothing to put it into.
    ed.cmd("text.beautify").run("file.close", json!({"force": true})).wait(|s| !s.bg.beautifying);
    assert_eq!(ed.messages(), ["The text changed while it was being beautified, so it stays as it is"]);
}
