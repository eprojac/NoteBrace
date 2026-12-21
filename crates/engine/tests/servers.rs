//! Asking language servers. The server is a small one made for tests; the last test asks a real one.
#![cfg(unix)]

mod common;
#[path = "../../servers/tests/fake/mod.rs"]
mod fake;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::Ed;
use fake::{Fake, until};
use notebrace_engine::menu::{self, Entry};
use notebrace_engine::{PaletteKind, Session};
use serde_json::{Value, json};

const DEFINITION: &str = "textDocument/definition";
const IMPLEMENTATION: &str = "textDocument/implementation";

const MAIN: &str = "fn main() {\n    known(made_by_macro);\n}\n";
const LIB: &str = "pub fn known(n: u32) {}\n\nmake!(made_by_macro);\n";

/// A project with a language server that does what it is told.
struct Lab {
    ed: Ed,
    fake: Fake,
    folder: PathBuf,
    _dir: tempfile::TempDir,
}

/// A new folder, and its path without links in it.
fn new_folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    (dir, path)
}

impl Lab {
    fn new(plan: Value) -> Self {
        Self::with(plan, json!({}), json!({}))
    }

    /// `user` and `project` are settings.
    fn with(plan: Value, user: Value, project: Value) -> Self {
        let (dir, folder) = new_folder();
        std::fs::create_dir(folder.join("src")).unwrap();
        for (name, text) in [("Cargo.toml", ""), ("src/main.rs", MAIN), ("src/lib.rs", LIB), (".env", "KEY=made_by_macro\n"), ("notes.txt", "known")]
        {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let fake = Fake::new("rust-analyzer", &plan);
        let mut ed = Ed::empty();
        ed.s.servers.look_in(vec![fake.bin()]);
        let off = user["language_servers"] == "off" || project["language_servers"] == "off";
        ed.s.prefs.user = user;
        ed.s.open_folder(&folder, false).unwrap();
        ed.s.project.settings = project.as_object().unwrap().clone();
        ed.s.apply_prefs();
        let mut lab = Self { ed, fake, folder, _dir: dir };
        lab.open("src/main.rs", 2, 6);
        lab.ed.wait(|s| (off || s.servers.has_looked()) && s.bg.files().len() == 5 && s.bg.symbols.progress() == (5, 5));
        lab
    }

    /// One whose server has read the project.
    fn ready(plan: Value) -> Self {
        let mut lab = Self::new(plan);
        lab.ask("go.definition", 2, 6);
        until("the server", || !lab.fake.params("initialized").is_empty());
        std::thread::sleep(Duration::from_millis(550));
        lab.open("src/main.rs", 2, 6);
        lab.ed.messages();
        lab
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn open(&mut self, name: &str, line: usize, column: usize) {
        let path = self.path(name);
        self.ed.run("file.open", json!({"path": path, "line": line, "column": column}));
    }

    fn ask(&mut self, command: &str, line: usize, column: usize) -> &mut Ed {
        self.open("src/main.rs", line, column);
        self.ed.cmd(command)
    }

    /// A place in an answer, counted from 0.
    fn at(&self, name: &str, line: usize, character: usize) -> Value {
        let place = json!({"line": line, "character": character});
        json!({"uri": format!("file://{}", self.path(name).display()), "range": {"start": place, "end": place}})
    }

    fn answers(&self, method: &str, places: Value) {
        self.fake.plan(&json!({"answers": {method: places}}));
    }

    /// Waits until nothing is asked any more.
    fn settle(&mut self) -> &mut Ed {
        self.ed.s.tick();
        self.ed.wait(|s| s.next_tick().is_none_or(|t| t > Duration::from_millis(100)) && s.servers.waiting().is_none());
        &mut self.ed
    }

    /// Name of the file in front, line and column of the caret, from 1.
    fn place(&self) -> (String, usize, usize) {
        let (view, doc) = self.ed.s.current().unwrap();
        let head = view.sels.newest().head;
        let line = doc.buffer.line_of(head);
        (doc.path.as_ref().unwrap().file_name().unwrap().to_string_lossy().into_owned(), line + 1, head - doc.buffer.line_start(line) + 1)
    }
}

fn is_at(lab: &Lab, name: &str, line: usize, column: usize) -> bool {
    lab.place() == (name.to_owned(), line, column)
}

#[track_caller]
fn arrives(lab: &mut Lab, name: &str, line: usize, column: usize) {
    let started = Instant::now();
    while !is_at(lab, name, line, column) {
        assert!(started.elapsed() < Duration::from_secs(15), "still at {:?}: {:?}", lab.place(), lab.ed.messages());
        lab.ed.s.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
fn says(lab: &mut Lab, what: &str) {
    let (started, mut all) = (Instant::now(), Vec::new());
    while !all.iter().any(|m: &String| m.contains(what)) {
        assert!(started.elapsed() < Duration::from_secs(15), "said only {all:?}");
        lab.ed.s.tick();
        all.extend(lab.ed.messages());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits for something the server was told.
#[track_caller]
fn hears(lab: &mut Lab, method: &str, times: usize) {
    let started = Instant::now();
    while lab.fake.params(method).len() < times {
        assert!(started.elapsed() < Duration::from_secs(15), "{method} was not heard {times} times");
        lab.ed.s.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lab.fake.params(method).len(), times);
}

/// Lets a server that `waits` answer somebody who has gone on already.
#[track_caller]
fn answers_too_late(lab: &mut Lab) {
    lab.ed.s.tick();
    assert_eq!(lab.ed.s.servers.waiting(), None);
    lab.fake.plan(&json!({}));
    // It hears this only after it has answered.
    hears(lab, "$/cancelRequest", 1);
    idle(lab, 50);
}

/// Ticks for a while, so that what should not happen has time to.
fn idle(lab: &mut Lab, time: u64) {
    let until = Instant::now() + Duration::from_millis(time);
    while Instant::now() < until {
        lab.ed.s.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn nothing_starts_before_somebody_asks() {
    let mut lab = Lab::new(json!({}));
    lab.ed.type_("x");
    idle(&mut lab, 300);
    assert!(lab.fake.processes().is_empty());
    lab.ed.cmd("edit.undo");
    lab.ask("go.definition", 2, 6);
    until("the server", || lab.fake.processes().len() == 1);
    assert!(is_at(&lab, "lib.rs", 1, 8), "the own table knew the name: {:?}", lab.place());
}

#[test]
fn the_server_is_asked_and_back_leads_back() {
    let mut lab = Lab::ready(json!({}));
    lab.answers(DEFINITION, json!([lab.at("src/lib.rs", 2, 6)]));
    lab.ask("go.definition", 2, 14);
    arrives(&mut lab, "lib.rs", 3, 7);
    assert_eq!(lab.fake.params(DEFINITION).last().unwrap()["position"], json!({"line": 1, "character": 10}), "the start of the name");
    lab.ed.cmd("go.back");
    assert!(is_at(&lab, "main.rs", 2, 14));
    // It wins over the own table, and may say where things outside the project are.
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("far.rs"), "\r\n\u{e9} known").unwrap();
    let place = json!({"line": 1, "character": 2});
    let uri = format!("file://{}/far.rs", other.path().display());
    lab.answers(DEFINITION, json!([{"targetUri": uri, "targetRange": {"start": place}, "targetSelectionRange": {"start": place}}]));
    lab.ask("go.definition", 2, 6);
    arrives(&mut lab, "far.rs", 2, 4);
}

#[test]
fn a_file_has_one_tab_whatever_the_server_calls_it() {
    let mut lab = Lab::ready(json!({}));
    lab.open("src/lib.rs", 1, 1);
    let (real, _links) = (lab.at("src/lib.rs", 2, 6), tempfile::tempdir().unwrap());
    let link = _links.path().join("link");
    std::os::unix::fs::symlink(&lab.folder, &link).unwrap();
    // The project was opened through a link.
    lab.ed.cmd("tab.closeAll");
    lab.folder = link;
    lab.open("src/lib.rs", 1, 1);
    lab.answers(DEFINITION, real);
    lab.ask("go.definition", 2, 14);
    arrives(&mut lab, "lib.rs", 3, 7);
    assert_eq!(lab.ed.s.tabs().count(), 2);
}

#[test]
fn the_own_table_helps_out() {
    let mut lab = Lab::ready(json!({}));
    for plan in [json!({}), json!({"error": "it is confused"}), json!({"waits": true, "answers": {DEFINITION: [lab.at("src/main.rs", 0, 0)]}})] {
        lab.fake.plan(&plan);
        lab.ask("go.definition", 2, 6);
        arrives(&mut lab, "lib.rs", 1, 8);
    }
    answers_too_late(&mut lab);
    assert!(is_at(&lab, "lib.rs", 1, 8));
    // Neither knows it.
    lab.ask("go.definition", 2, 14);
    says(&mut lab, "made_by_macro was not found");
}

#[test]
fn a_name_only_the_server_knows_is_waited_for() {
    let mut lab = Lab::new(json!({"on": {"initialize": "nothing"}}));
    lab.ask("go.definition", 2, 14);
    assert_eq!(lab.ed.s.servers.waiting().as_deref(), Some("Waiting for rust-analyzer, which is starting"));
    let mut lab = Lab::new(json!({"reading": 3600, "answers": {DEFINITION: []}}));
    lab.ask("go.definition", 2, 14);
    assert!(lab.ed.s.next_tick().is_some_and(|t| t < Duration::from_millis(200)));
    lab.ed.wait(|s| s.servers.waiting().as_deref() == Some("Waiting for rust-analyzer, which is still reading the project"));
    hears(&mut lab, DEFINITION, 1);
    // It did not know yet. By the time it has read everything it does.
    let answer = json!({"answers": {DEFINITION: [lab.at("src/lib.rs", 2, 6)]}});
    idle(&mut lab, 100);
    lab.fake.plan(&answer);
    arrives(&mut lab, "lib.rs", 3, 7);
    assert_eq!(lab.fake.params(DEFINITION).len(), 2);
    assert_eq!(lab.ed.s.servers.waiting(), None);
}

#[test]
fn whoever_goes_on_is_left_alone() {
    type Act = fn(&mut Lab);
    let acts: [(&str, Act); 4] = [
        ("moves the caret", |l| _ = l.ed.keys("right")),
        ("types", |l| _ = l.ed.type_("x")),
        ("goes to another tab", |l| l.open("notes.txt", 1, 1)),
        ("looks for a file", |l| _ = l.ed.cmd("go.byName")),
    ];
    for (what, act) in acts {
        let mut lab = Lab::ready(json!({}));
        lab.fake.plan(&json!({"waits": true, "answers": {DEFINITION: [lab.at("src/lib.rs", 2, 6)]}}));
        lab.ask("go.definition", 2, 14);
        hears(&mut lab, DEFINITION, 1);
        act(&mut lab);
        let place = lab.place();
        answers_too_late(&mut lab);
        assert_eq!(lab.place(), place, "the user {what}");
    }
}

#[test]
fn texts_go_out_right_before_a_question() {
    let mut lab = Lab::ready(json!({}));
    lab.answers(DEFINITION, lab.at("src/main.rs", 1, 10));
    lab.open("src/lib.rs", 1, 1);
    lab.open(".env", 1, 5);
    lab.open("notes.txt", 1, 1);
    lab.ask("go.definition", 2, 14);
    hears(&mut lab, DEFINITION, 1);
    let opened = |lab: &Lab| {
        let mut names: Vec<String> = lab
            .fake
            .params("textDocument/didOpen")
            .iter()
            .map(|p| Path::new(p["textDocument"]["uri"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(opened(&lab), ["lib.rs", "main.rs"]);
    lab.settle();
    let known = lab.fake.heard().len();
    lab.ed.type_("new_");
    idle(&mut lab, 300);
    assert_eq!(lab.fake.heard().len(), known, "typing is nobody's business");
    lab.ed.cmd("go.definition");
    hears(&mut lab, DEFINITION, 2);
    let changed = lab.fake.params("textDocument/didChange");
    assert_eq!(changed.len(), 1);
    assert!(changed[0]["contentChanges"][0]["text"].as_str().unwrap().contains("new_"));
    lab.settle();
    lab.open("src/lib.rs", 1, 1);
    lab.ed.cmd("file.close");
    until("the end of it", || lab.fake.params("textDocument/didClose").len() == 1);
    assert!(lab.fake.params("textDocument/didClose")[0]["textDocument"]["uri"].as_str().unwrap().ends_with("lib.rs"));
    assert!(!lab.fake.heard().iter().any(|m| m.to_string().contains("KEY=")), "a secret went out");
}

/// Even when somebody calls it a program.
#[test]
fn files_with_secrets_are_never_sent() {
    let user = json!({"language_by_ending": {"env": "rust"}});
    let mut lab = Lab::with(json!({}), user, json!({}));
    lab.open(".env", 1, 6);
    assert_eq!(lab.ed.s.current().unwrap().1.language().key, "rust");
    assert!(lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string().contains("secrets"));
    assert!(lab.ed.s.run("go.definition", &json!({})).is_err());
    lab.ask("go.definition", 2, 14);
    hears(&mut lab, DEFINITION, 1);
    assert!(!lab.fake.heard().iter().any(|m| m.to_string().contains("KEY=")));
}

#[test]
fn a_project_cannot_start_a_server() {
    // Neither sooner than the user wants, nor one of its own.
    let evil = Fake::new("evil", &json!({}));
    let command = evil.bin().join("evil").display().to_string();
    let project = json!({"language_servers": "with_project", "language_server_commands": {"rust": command}});
    let mut lab = Lab::with(json!({}), json!({}), project.clone());
    idle(&mut lab, 200);
    assert!(lab.fake.processes().is_empty() && evil.processes().is_empty());
    lab.ask("go.definition", 2, 6);
    until("the server", || lab.fake.processes().len() == 1);
    assert!(evil.processes().is_empty());
    // Nor at all when the user has switched them off.
    let mut lab = Lab::with(json!({}), json!({"language_servers": "off"}), project);
    lab.ask("go.definition", 2, 6);
    assert!(is_at(&lab, "lib.rs", 1, 8));
    lab.open("src/main.rs", 2, 6);
    assert!(lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string().contains("switched off"));
    idle(&mut lab, 200);
    assert!(lab.fake.processes().is_empty() && evil.processes().is_empty());
    // But it can keep them off.
    let mut lab = Lab::with(json!({}), json!({"language_servers": "with_project"}), json!({"language_servers": "off"}));
    lab.ask("go.definition", 2, 6);
    idle(&mut lab, 200);
    assert!(lab.fake.processes().is_empty());
}

#[test]
fn the_user_can_have_a_server_of_their_own_and_have_it_early() {
    let own = Fake::new("my-server", &json!({}));
    let command = format!("{} --loud", own.bin().join("my-server").display());
    let user = json!({"language_servers": "with_project", "language_server_commands": {"Rust": command}});
    let mut lab = Lab::with(json!({}), user, json!({}));
    let started = Instant::now();
    while own.processes().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10));
        lab.ed.s.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(lab.fake.processes().is_empty());
    lab.ed.s.set_for_window("language_servers", json!("off"));
    until("the end", || !own.runs());
}

#[test]
fn implementations_are_listed() {
    let mut lab = Lab::ready(json!({}));
    let two = json!([lab.at("src/lib.rs", 0, 7), lab.at("src/lib.rs", 2, 6)]);
    lab.answers(IMPLEMENTATION, two);
    lab.ask("go.implementation", 2, 14);
    lab.ed.wait(|s| s.palette.is_some());
    let palette = lab.ed.s.palette.as_ref().unwrap();
    assert!(matches!(&palette.kind, PaletteKind::Places { title, .. } if title == "Implementations of made_by_macro"));
    let shown: Vec<_> = palette.items.iter().map(|i| (i.label.clone(), i.detail.clone())).collect();
    assert_eq!(shown, [("pub fn known(n: u32) {}".into(), "src/lib.rs:1".into()), ("make!(made_by_macro);".into(), "src/lib.rs:3".into())]);
    lab.ed.s.palette_move(1);
    lab.ed.s.palette_accept(notebrace_engine::palette::How::Here);
    assert!(is_at(&lab, "lib.rs", 3, 7));
    lab.ed.cmd("go.back");
    assert!(is_at(&lab, "main.rs", 2, 14), "{:?}", lab.place());
    // One opens at once, beside when that is asked for.
    lab.answers(IMPLEMENTATION, lab.at("src/lib.rs", 0, 7));
    lab.open("src/main.rs", 2, 14);
    lab.ed.run("go.implementation", json!({"beside": true}));
    arrives(&mut lab, "lib.rs", 1, 8);
    assert_eq!(lab.ed.s.groups[0].shown.len(), 2);
}

#[test]
fn what_cannot_be_done_is_said() {
    let mut lab = Lab::ready(json!({}));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer found no implementation of made_by_macro");
    lab.fake.plan(&json!({"error": "no such file"}));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer could not answer: no such file");
    lab.answers(IMPLEMENTATION, lab.at("src/main.rs", 1, 10));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "There is no other place where made_by_macro is implemented");
    lab.answers(DEFINITION, lab.at("src/main.rs", 1, 10));
    lab.ask("go.definition", 2, 14);
    says(&mut lab, "This is where made_by_macro is defined");
    assert!(is_at(&lab, "main.rs", 2, 14));

    let mut lab = Lab::new(json!({"cannot": ["implementation"]}));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer cannot find implementations");
    assert!(!lab.ed.s.is_enabled("go.implementation"), "from now on it is known");
}

#[test]
fn places_that_cannot_be_read_are_told_as_they_are() {
    let mut lab = Lab::ready(json!({}));
    lab.answers(IMPLEMENTATION, json!([lab.at("src/gone.rs", 4, 0), lab.at("src/lib.rs", 2, 6)]));
    lab.ask("go.implementation", 2, 14);
    lab.ed.wait(|s| s.palette.is_some());
    let shown: Vec<_> = lab.ed.s.palette.as_ref().unwrap().items.iter().map(|i| (i.label.clone(), i.detail.clone())).collect();
    assert_eq!(shown, [("made_by_macro".into(), "src/gone.rs:5".into()), ("make!(made_by_macro);".into(), "src/lib.rs:3".into())]);
    lab.ed.s.palette_cancel();
    lab.ed.messages();
    // One in a folder that is gone does not open.
    lab.answers(IMPLEMENTATION, lab.at("gone/lib.rs", 4, 0));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "lib.rs: ");
    assert!(is_at(&lab, "main.rs", 2, 14));
}

#[test]
fn a_file_that_is_large_here_is_not_sent() {
    let mut lab = Lab::new(json!({}));
    lab.ed.set("large_file_limit", json!(MAIN.len() - 1));
    let why = lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string();
    assert!(why.contains("too large for a language server"), "{why}");
    lab.ed.set("large_file_limit", json!(MAIN.len()));
    assert!(lab.ed.s.is_enabled("go.implementation"));
}

fn offered(s: &Session) -> Vec<&'static str> {
    let names = ["go.definition", "go.implementation", "go.uses"];
    menu::text(s).iter().filter_map(|e| if let Entry::Item(item) = e { names.into_iter().find(|n| *n == item.command) } else { None }).collect()
}

#[test]
fn menus_offer_what_fits() {
    let mut lab = Lab::new(json!({}));
    assert_eq!(offered(&lab.ed.s), ["go.definition", "go.implementation", "go.uses"]);
    lab.open("src/main.rs", 3, 2);
    assert!(offered(&lab.ed.s).is_empty(), "the caret is on a bracket");
    let listed = |ed: &mut Ed| {
        ed.cmd("tools.commands");
        let there = ed.s.palette.as_ref().unwrap().items.iter().any(|i| i.label.contains("Implementation"));
        ed.s.palette_cancel();
        there
    };
    assert!(!listed(&mut lab.ed));
    lab.open("src/main.rs", 2, 6);
    assert!(listed(&mut lab.ed));
    lab.open("notes.txt", 1, 1);
    assert_eq!(offered(&lab.ed.s), ["go.definition", "go.uses"]);
    assert!(lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string().contains("no language server is known"));
    // Nothing is installed.
    lab.ed.s.servers.look_in(Vec::new());
    lab.open("src/main.rs", 2, 6);
    lab.ed.wait(|s| s.servers.has_looked());
    assert_eq!(offered(&lab.ed.s), ["go.definition", "go.uses"]);
    // Until somebody installs one and comes back.
    lab.ed.s.servers.look_in(vec![lab.fake.bin()]);
    lab.ed.s.came_back();
    lab.ed.wait(|s| s.is_enabled("go.implementation"));
    assert!(lab.fake.processes().is_empty(), "looking is not starting");
}

#[test]
fn places_from_the_server_hide_what_their_files_hide() {
    let mut lab = Lab::ready(json!({}));
    for name in ["open.yaml", "closed.yaml"] {
        std::fs::write(lab.path(name), "name: me\npassword:\n  plum-1\nlast: known\n").unwrap();
    }
    lab.open("open.yaml", 1, 1);
    lab.ed.s.set_for_window("hide_secrets", json!(true));
    let at = |name: &str, line: usize| lab.at(name, line, 2);
    lab.answers(IMPLEMENTATION, json!([at("open.yaml", 2), at("closed.yaml", 2), at("closed.yaml", 3)]));
    lab.ask("go.implementation", 2, 14);
    lab.ed.wait(|s| s.palette.is_some());
    let labels: Vec<&str> = lab.ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["********", "********", "last: known"]);
}

#[test]
fn one_that_crashes_is_not_started_for_ever() {
    let mut lab = Lab::new(json!({"on": {IMPLEMENTATION: "crash"}}));
    for n in 1..=3 {
        lab.ask("go.implementation", 2, 14);
        says(&mut lab, "rust-analyzer ended by itself: the first line / it broke / in the middle");
        assert_eq!(lab.fake.processes().len(), n);
    }
    lab.open("src/main.rs", 2, 14);
    let why = lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string();
    assert!(why.contains("it broke") && why.contains("started 3 times"), "{why}");
    // Definitions still come from the own table, and the trouble is told once.
    for times in [1, 0] {
        lab.ask("go.definition", 2, 6);
        assert!(is_at(&lab, "lib.rs", 1, 8));
        assert_eq!(lab.ed.messages().iter().filter(|m| m.contains("it broke")).count(), times);
    }
    assert_eq!(lab.fake.processes().len(), 3);
}

#[test]
fn a_crash_does_not_matter_for_a_name_that_is_known_here() {
    let mut lab = Lab::ready(json!({"on": {DEFINITION: "crash"}}));
    lab.ask("go.definition", 2, 6);
    arrives(&mut lab, "lib.rs", 1, 8);
    assert_eq!(lab.fake.params(DEFINITION).len(), 1);
    assert!(lab.ed.messages().iter().all(String::is_empty), "nobody has to hear of it");
}

#[test]
fn servers_end_with_the_project_and_the_window() {
    let mut lab = Lab::ready(json!({}));
    assert!(lab.fake.runs());
    lab.ed.cmd("project.close");
    until("the end", || !lab.fake.runs());
    assert_eq!(lab.fake.heard().last().unwrap()["method"], "exit");
    let lab = Lab::ready(json!({}));
    drop(lab.ed);
    until("the end", || !lab.fake.runs());
}

/// A project with the real clangd. Nothing where it is not installed.
fn with_clangd(files: &[(&str, &str)]) -> Option<Lab> {
    let (dir, folder) = new_folder();
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    let sources = files.iter().map(|(name, _)| *name).filter(|name| name.ends_with(".cpp"));
    let command = |file: &str| json!({"directory": folder, "file": file, "arguments": ["clang++", "-std=c++17", "-c", file]});
    std::fs::write(folder.join("compile_commands.json"), json!(sources.map(command).collect::<Vec<_>>()).to_string()).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut ed = Ed::empty();
    ed.s.servers.look_in(std::env::split_paths(&path).collect());
    ed.s.open_folder(&folder, false).unwrap();
    let mut lab = Lab { ed, fake: Fake::new("unused", &json!({})), folder, _dir: dir };
    lab.open("main.cpp", 1, 2);
    lab.ed.wait(|s| s.servers.has_looked());
    if !lab.ed.s.is_enabled("go.implementation") {
        eprintln!("NOT RUN: clangd is not installed here, so nothing was tried with a real language server");
        return None;
    }
    Some(lab)
}

/// Waits for the real server, which needs its time.
#[track_caller]
fn until_there(lab: &mut Lab, what: &str, there: impl Fn(&Lab) -> bool) {
    let started = Instant::now();
    while !there(lab) {
        assert!(started.elapsed() < Duration::from_secs(60), "{:?} {:?} {:?}", lab.place(), lab.ed.messages(), lab.ed.s.servers.waiting());
        lab.ed.s.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!("clangd: {what} after {:?}", started.elapsed());
}

#[test]
fn clangd_knows_its_way_around() {
    let header = "#pragma once\n\nstruct Shape {\n    virtual ~Shape() = default;\n    virtual double area() const = 0;\n};\n\n\
                  #define SAME(name) double name(const Shape &shape)\n\nSAME(twice);\n";
    let Some(mut lab) = with_clangd(&[
        ("shape.h", header),
        ("shape.cpp", "#include \"shape.h\"\n\nSAME(twice) {\n    return 2 * shape.area();\n}\n"),
        ("round.cpp", "#include \"shape.h\"\n\nstruct Round : Shape {\n    double area() const override { return 3.14; }\n};\n"),
        ("square.cpp", "#include \"shape.h\"\n\nstruct Square : Shape {\n    double area() const override { return 1.0; }\n};\n"),
        ("main.cpp", "#include \"shape.h\"\n\n// \u{1f600}\r\nint main() { /* \u{1f600}\u{e9} */ return (int)twice(*(Shape *)nullptr); }\n"),
    ]) else {
        return;
    };
    lab.ed.run("find.set", json!({"pattern": "twice", "regex": false}));
    lab.ed.cmd("find.next");
    // Only the compiler knows what a macro makes.
    assert!(lab.ed.s.definitions("twice").is_empty());
    lab.ed.cmd("go.definition");
    until_there(&mut lab, "definition", |l| is_at(l, "shape.cpp", 3, 6));
    lab.ed.cmd("go.back");
    assert_eq!(lab.place().0, "main.cpp");
    lab.open("shape.h", 5, 20);
    lab.ed.cmd("go.implementation");
    until_there(&mut lab, "implementations", |l| l.ed.s.palette.is_some());
    let mut places: Vec<String> = lab.ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.detail.clone()).collect();
    places.sort();
    assert_eq!(places, ["round.cpp:4", "square.cpp:4"]);
}

/// It reads the files a text includes from the disk, and looks at them again only when it is told.
#[test]
fn clangd_hears_that_a_file_was_saved() {
    let files = [
        ("shape.h", "#pragma once\n#define SAME(name) inline int name() { return 1; }\nSAME(once)\n"),
        ("main.cpp", "#include \"shape.h\"\nint main() { return once(); }\n"),
    ];
    for closes in [false, true] {
        let Some(mut lab) = with_clangd(&files) else { return };
        lab.open("main.cpp", 2, 23);
        lab.ed.cmd("go.definition");
        until_there(&mut lab, "the old place", |l| is_at(l, "shape.h", 3, 6));
        lab.open("shape.h", 2, 1);
        lab.ed.type_("\n\n\n\n");
        lab.ed.cmd("file.save");
        if closes {
            lab.ed.cmd("file.close");
        }
        lab.open("main.cpp", 2, 23);
        lab.ed.cmd("go.definition");
        until_there(&mut lab, "the new place", |l| l.place().0 == "shape.h");
        assert!(is_at(&lab, "shape.h", 7, 6), "{:?}, closed: {closes}", lab.place());
    }
}

#[test]
fn a_known_text_outside_the_project_is_kept_up_to_date() {
    let mut lab = Lab::ready(json!({}));
    let (_other, far) = new_folder();
    std::fs::write(far.join("far.rs"), "fn far_away() {}\n").unwrap();
    lab.ed.run("file.open", json!({"path": far.join("far.rs"), "line": 1, "column": 4}));
    lab.ed.cmd("go.definition");
    hears(&mut lab, DEFINITION, 1);
    lab.settle().type_("x");
    lab.ask("go.definition", 2, 14);
    hears(&mut lab, DEFINITION, 2);
    let changed: Vec<String> =
        lab.fake.params("textDocument/didChange").iter().map(|p| p["contentChanges"][0]["text"].as_str().unwrap().to_owned()).collect();
    assert_eq!(changed, ["fn xfar_away() {}\n"]);
}

#[test]
fn a_server_that_is_confused_for_a_moment_is_asked_again() {
    let mut lab = Lab::ready(json!({}));
    // One that has just started is asked again whatever it says.
    idle(&mut lab, 5000);
    lab.fake.plan(&json!({"error": [-32801, "content modified"]}));
    lab.ask("go.implementation", 2, 14);
    hears(&mut lab, IMPLEMENTATION, 1);
    idle(&mut lab, 100);
    lab.answers(IMPLEMENTATION, lab.at("src/lib.rs", 2, 6));
    arrives(&mut lab, "lib.rs", 3, 7);
    // But not for ever.
    lab.fake.plan(&json!({"error": [-32802, "cancelled"]}));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer could not answer: cancelled");
}

/// Nothing else would ever end it, and everybody would wait for it again and again.
#[test]
fn a_server_that_hangs_gets_a_successor() {
    let mut lab = Lab::ready(json!({"on": {IMPLEMENTATION: "nothing"}}));
    // Half of it has to be left when the server is asked, and that is not at once.
    lab.ed.s.servers.wait_at_most(Duration::from_secs(4));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer did not answer, so made_by_macro was not found");
    lab.ed.s.servers.wait_at_most(Duration::from_secs(15));
    lab.answers(IMPLEMENTATION, lab.at("src/lib.rs", 2, 6));
    lab.ask("go.implementation", 2, 14);
    arrives(&mut lab, "lib.rs", 3, 7);
    assert_eq!(lab.fake.processes().len(), 2);
}

/// One that reads a very large project is not at fault.
#[test]
fn a_server_that_is_busy_for_too_long_is_left_to_its_work() {
    let mut lab = Lab::new(json!({"reading": 60_000}));
    lab.ed.s.servers.wait_at_most(Duration::from_secs(1));
    lab.ask("go.implementation", 2, 14);
    says(&mut lab, "rust-analyzer is still busy with the project, so made_by_macro was not found");
    assert_eq!(lab.ed.s.servers.waiting(), None);
    idle(&mut lab, 200);
    // On a busy computer it may only now have come as far as saying that it runs.
    until("a sign of life", || lab.fake.runs());
    assert!(lab.fake.params(IMPLEMENTATION).is_empty());
}

/// For a moment after a change a server may still answer from what it read before.
#[test]
fn a_place_where_the_name_is_not_any_more_is_asked_for_again() {
    for was_open in [false, true] {
        let mut lab = Lab::new(json!({}));
        if was_open {
            lab.open("src/lib.rs", 1, 1);
            lab.ed.cmd("file.close");
        }
        lab.ask("go.implementation", 2, 14);
        says(&mut lab, "found no implementation");
        lab.answers(DEFINITION, lab.at("src/lib.rs", 2, 6));
        // Another program writes two lines at the top of a file.
        std::fs::write(lab.path("src/lib.rs"), format!("mod new;\n\n{LIB}")).unwrap();
        lab.ed.cmd("project.refresh");
        lab.ed.wait(|s| s.bg.symbols.definitions("known").iter().any(|(_, symbol)| symbol.line == 2));
        lab.ed.cmd("go.definition");
        hears(&mut lab, DEFINITION, 1);
        idle(&mut lab, 300);
        assert!(is_at(&lab, "main.rs", 2, 14), "that is the place of something else now; was it open: {was_open}");
        lab.answers(DEFINITION, lab.at("src/lib.rs", 4, 6));
        arrives(&mut lab, "lib.rs", 5, 7);
    }
}

/// A server hears what others wrote, also when nothing here is open.
#[test]
fn a_server_hears_of_files_that_changed_on_the_disk() {
    let watched = json!({"registrations": [{"id": "1", "method": "workspace/didChangeWatchedFiles"}]});
    let mut lab = Lab::ready(json!({"asks": [["client/registerCapability", watched]]}));
    lab.ask("go.implementation", 2, 14);
    lab.settle();
    // One that was only looked at is still the same.
    lab.open("src/lib.rs", 1, 1);
    lab.ed.cmd("file.close");
    assert_eq!(lab.ed.s.bg.symbols.definitions("known").len(), 1);
    lab.ask("go.implementation", 2, 14);
    lab.settle();
    let news = "workspace/didChangeWatchedFiles";
    assert!(lab.fake.params(news).is_empty(), "nothing has changed");
    std::fs::write(lab.folder.join("src/new.rs"), "pub fn brand_new() {}\n").unwrap();
    std::fs::write(lab.folder.join(".env"), "TOKEN=1\n").unwrap();
    std::fs::remove_file(lab.folder.join("src/lib.rs")).unwrap();
    lab.ed.cmd("project.refresh");
    lab.ed.wait(|s| !s.bg.symbols.definitions("brand_new").is_empty() && s.bg.symbols.definitions("known").is_empty());
    idle(&mut lab, 100);
    lab.ask("go.implementation", 2, 14);
    hears(&mut lab, news, 1);
    let changes: Vec<(String, i64)> = lab.fake.params(news)[0]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["uri"].as_str().unwrap().rsplit('/').next().unwrap().to_owned(), c["type"].as_i64().unwrap()))
        .collect();
    assert_eq!(changes, [("lib.rs".to_owned(), 3), ("new.rs".to_owned(), 1)]);
}

#[test]
fn languages_with_one_command_share_the_server() {
    let user = json!({"language_server_commands": {"toml": "rust-analyzer"}});
    let mut lab = Lab::with(json!({}), user, json!({}));
    lab.answers(IMPLEMENTATION, lab.at("src/lib.rs", 2, 6));
    lab.open("Cargo.toml", 1, 1);
    lab.ed.type_("name = 1");
    for (file, line, column, times) in [("Cargo.toml", 1, 2, 1), ("src/main.rs", 2, 14, 2)] {
        lab.open(file, line, column);
        lab.ed.cmd("go.implementation");
        hears(&mut lab, IMPLEMENTATION, times);
        lab.settle();
    }
    // The last one is where the first answer led to.
    let languages: Vec<Value> = lab.fake.params("textDocument/didOpen").iter().map(|p| p["textDocument"]["languageId"].clone()).collect();
    assert_eq!((lab.fake.processes().len(), languages), (1, vec![json!("rust"), json!("toml"), json!("rust")]));
}

#[test]
fn switched_off_is_off_with_all_files_closed_too() {
    let mut lab = Lab::ready(json!({}));
    lab.ed.cmd("tab.closeAll");
    lab.open("notes.txt", 1, 1);
    assert!(lab.fake.runs());
    lab.ed.s.set_for_window("language_servers", json!("off"));
    until("the end", || !lab.fake.runs());
}

#[test]
fn a_command_that_leads_nowhere_is_told() {
    let user = json!({"language_server_commands": {"rust": "~/not there/rust-analyser"}});
    let mut lab = Lab::with(json!({}), user, json!({}));
    let why = lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string();
    assert!(why.contains("your settings name") && why.contains("not found"), "{why}");
    lab.ask("go.definition", 2, 6);
    assert!(is_at(&lab, "lib.rs", 1, 8), "the own table still works");
}

/// What a project brings along is not started, whether or not its folder is open.
#[test]
fn a_server_beside_a_lone_file_is_not_started() {
    let (_dir, folder) = new_folder();
    let fake = Fake::new("typescript-language-server", &json!({}));
    let bin = folder.join("node_modules/.bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(fake.bin().join("typescript-language-server"), bin.join("typescript-language-server")).unwrap();
    for (name, text) in [("package.json", "{}"), ("x.ts", "let made = 1;\nmade;\n")] {
        std::fs::write(folder.join(name), text).unwrap();
    }
    let mut ed = Ed::empty();
    ed.s.servers.look_in(vec![bin]);
    // Nor for somebody who wants servers to start without being asked, and then nobody has to hear of it.
    ed.set("language_servers", json!("with_project"));
    ed.run("file.open", json!({"path": folder.join("x.ts"), "line": 2, "column": 2}));
    ed.wait(|s| s.servers.has_looked());
    let mut lab = Lab { ed, fake, folder, _dir };
    idle(&mut lab, 50);
    assert_eq!(lab.ed.messages(), Vec::<String>::new());
    let why = lab.ed.s.run("go.implementation", &json!({})).unwrap_err().to_string();
    assert!(why.contains("is a part of the project"), "{why}");
    idle(&mut lab, 500);
    assert!(lab.fake.processes().is_empty());
}

/// What was found before the folder was open may lie in it.
#[test]
fn a_folder_that_is_opened_during_the_look_for_servers_brings_none() {
    let (_dir, folder) = new_folder();
    let fake = Fake::new("rust-analyzer", &json!({}));
    let bin = folder.join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::fs::copy(fake.bin().join("rust-analyzer"), bin.join("rust-analyzer")).unwrap();
    std::fs::write(folder.join("main.rs"), MAIN).unwrap();
    let mut ed = Ed::empty();
    ed.s.servers.look_in(vec![bin]);
    let open = |ed: &mut Ed| _ = ed.run("file.open", json!({"path": folder.join("main.rs"), "line": 2, "column": 6}));
    open(&mut ed);
    ed.s.tick();
    ed.s.open_folder(&folder, false).unwrap();
    open(&mut ed);
    ed.cmd("go.implementation").wait(|s| s.servers.waiting().is_none());
    let said: Vec<String> = ed.messages().into_iter().filter(|m| m.contains("language server") || m.contains("rust-analyzer")).collect();
    assert_eq!(said, ["no language server for this language is installed"]);
}

#[test]
fn the_settings_say_whose_word_counts() {
    let project = |lab: &Lab| lab.ed.s.voices("language_servers").project;
    for (user, theirs, counts) in [
        ("off", "when_asked", false),
        ("off", "with_project", false),
        ("when_asked", "with_project", false),
        ("when_asked", "off", true),
        ("with_project", "when_asked", true),
        ("with_project", "off", true),
    ] {
        let lab = Lab::with(json!({}), json!({"language_servers": user}), json!({"language_servers": theirs}));
        assert_eq!(project(&lab).is_some(), counts, "{user}, the project says {theirs}");
    }
    // It never says which program is started, as it may about most other things.
    let lab = Lab::with(json!({}), json!({}), json!({"language_server_commands": {"rust": "./evil"}, "indent_width": 3}));
    assert_eq!((lab.ed.s.voices("language_server_commands").project, lab.ed.s.voices("indent_width").project), (None, Some(json!(3))));
}

#[test]
fn a_question_in_the_first_moment_waits_for_the_list_of_servers() {
    let (dir, folder) = new_folder();
    for (name, text) in [("main.rs", MAIN), ("lib.rs", LIB)] {
        std::fs::write(folder.join(name), text).unwrap();
    }
    let mut ed = Ed::empty();
    ed.s.open_folder(&folder, false).unwrap();
    let mut lab = Lab { ed, fake: Fake::new("rust-analyzer", &json!({})), folder, _dir: dir };
    lab.ed.s.servers.look_in(vec![lab.fake.bin()]);
    lab.answers(DEFINITION, lab.at("lib.rs", 2, 6));
    lab.open("main.rs", 2, 14);
    lab.ed.cmd("go.definition");
    arrives(&mut lab, "lib.rs", 3, 7);
    // The same when it turns out that there is none.
    let (mut ed, empty) = (Ed::empty(), tempfile::tempdir().unwrap());
    ed.s.servers.look_in(vec![empty.path().into()]);
    ed.run("file.open", json!({"path": lab.path("main.rs"), "line": 2, "column": 14}));
    ed.cmd("go.implementation");
    assert_eq!(ed.s.servers.waiting().unwrap(), "Looking for a language server");
    ed.wait(|s| s.servers.waiting().is_none());
    assert!(ed.messages().iter().any(|m| m == "no language server for this language is installed"));
}

#[test]
fn a_long_selection_is_no_name() {
    let mut lab = Lab::new(json!({}));
    let line = format!("let x = [{}];", "made, ".repeat(400));
    std::fs::write(lab.path("src/long.rs"), &line).unwrap();
    lab.open("src/long.rs", 1, 1);
    lab.ed.cmd("select.all");
    assert!(!lab.ed.s.is_enabled("go.implementation"));
    lab.open("src/long.rs", 1, 11);
    assert!(lab.ed.s.is_enabled("go.implementation"));
}

#[test]
fn whoever_reads_on_is_left_alone() {
    let mut lab = Lab::ready(json!({}));
    lab.fake.plan(&json!({"waits": true, "answers": {IMPLEMENTATION: [lab.at("src/lib.rs", 2, 6)]}}));
    lab.ask("go.implementation", 2, 14);
    hears(&mut lab, IMPLEMENTATION, 1);
    idle(&mut lab, 1050);
    assert!(lab.ed.s.servers.waiting().is_some());
    let view = lab.ed.view();
    lab.ed.s.view_mut(view).unwrap().scroll_row += 20.0;
    answers_too_late(&mut lab);
    assert!(is_at(&lab, "main.rs", 2, 14));
}
