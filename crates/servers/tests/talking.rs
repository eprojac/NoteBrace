//! Talking to a server that really is another process.

mod fake;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use fake::{Fake, until};
use notebrace_servers::{Answer, Change, Installed, Own, Server, State, What};
use serde_json::{Value, json};

const DEFINITION: &str = "textDocument/definition";

struct Case {
    fake: Fake,
    project: tempfile::TempDir,
    woken: Arc<AtomicUsize>,
    server: Server,
}

impl Case {
    /// The server is used for two languages.
    fn new(plan: Value) -> Self {
        let fake = Fake::new("rust-analyzer", &plan);
        let project = tempfile::tempdir().unwrap();
        let own = Own::from([("toml".to_owned(), "rust-analyzer".to_owned())]);
        let found = Installed::look(&[fake.bin()], &[project.path().into()], &own);
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake = Arc::new(move || _ = count.fetch_add(1, Ordering::SeqCst));
        let server = Server::start(found.of("rust").unwrap(), Some(project.path()), wake);
        Self { fake, project, woken, server }
    }

    fn running(plan: Value) -> Self {
        let case = Self::new(plan);
        until("the start", || case.server.state() != State::Starting);
        case
    }

    /// Writes a file and returns its path and address.
    fn file(&self, name: &str, text: &str) -> (PathBuf, String) {
        let path = self.project.path().join(name);
        std::fs::write(&path, text).unwrap();
        let start = if cfg!(windows) { "file:///" } else { "file://" };
        let uri = format!("{start}{}", path.display()).replace('\\', "/").replace(' ', "%20");
        (path, uri)
    }

    fn answer(&self) -> Answer {
        let mut answers = Vec::new();
        until("an answer", || {
            answers.extend(self.server.answers());
            !answers.is_empty()
        });
        assert_eq!(answers.len(), 1);
        answers.remove(0)
    }

    fn show(&self, path: &Path, rev: u64, text: &'static str) {
        self.server.show(path, "rust", rev, text.len(), || text.into());
    }

    fn ask(&self, path: &Path, line: usize, before: &str) -> u64 {
        self.server.ask(What::Definition, path, line, before).unwrap()
    }
}

fn at(uri: &str, line: usize, character: usize) -> Value {
    json!({"uri": uri, "range": {"start": {"line": line, "character": character}, "end": {"line": line, "character": character + 1}}})
}

#[test]
fn both_ways_of_counting_reach_the_same_place() {
    for (units, asked, answered) in [("utf-8", 7, 5), ("utf-16", 4, 3)] {
        let case = Case::running(json!({"units": units}));
        let text = "\u{1f600}\u{e9} name\r\nrest\r\n";
        let (path, uri) = case.file("a file.rs", text);
        case.fake.plan(&json!({"answers": {DEFINITION: [at(&uri, 0, answered)]}}));
        case.show(&path, 1, text);
        let id = case.ask(&path, 0, "\u{1f600}\u{e9} ");
        let answer = case.answer();
        let spots = answer.spots.unwrap();
        assert_eq!((answer.id, spots.len(), &spots[0].path, spots[0].line), (id, 1, &path, 0));
        assert_eq!(spots[0].text, "\u{1f600}\u{e9} name");
        assert_eq!(spots[0].column(&spots[0].text), if units == "utf-8" { 4 } else { 6 });
        let question = &case.fake.params(DEFINITION)[0];
        assert_eq!((&question["textDocument"]["uri"], &question["position"]), (&json!(uri), &json!({"line": 0, "character": asked})));
        let hello = &case.fake.params("initialize")[0];
        assert_eq!(hello["capabilities"]["general"]["positionEncodings"], json!(["utf-8", "utf-16"]));
        assert!(case.woken.load(Ordering::SeqCst) >= 2);
    }
}

#[test]
fn texts_are_sent_once_and_closed_once() {
    let case = Case::running(json!({}));
    let (path, uri) = case.file("a.rs", "");
    assert!(!case.server.knows(&path));
    case.show(&path, 1, "one\r\ntwo\rthree");
    case.server.show(&path, "rust", 1, 0, || unreachable!("it has this one"));
    case.show(&path, 2, "two");
    case.server.show(&case.project.path().join("a.py"), "python", 1, 0, || unreachable!("no language of this server"));
    case.server.keep_only(|p| p == path);
    assert!(case.server.knows(&path));
    case.server.keep_only(|_| false);
    case.server.keep_only(|_| false);
    case.show(&path, 1, "again");
    until("the last text", || case.fake.params("textDocument/didOpen").len() == 2);
    let opened = case.fake.params("textDocument/didOpen");
    assert_eq!(opened[0]["textDocument"], json!({"uri": uri, "languageId": "rust", "version": 1, "text": "one\ntwo three"}));
    assert_eq!(opened[1]["textDocument"]["text"], "again");
    let changed = case.fake.params("textDocument/didChange");
    assert_eq!(changed, [json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": "two"}]})]);
    assert_eq!(case.fake.params("textDocument/didClose"), [json!({"textDocument": {"uri": uri}})]);
}

#[test]
fn a_text_that_changes_its_language_is_opened_anew() {
    let case = Case::running(json!({}));
    let (path, uri) = case.file("a.txt", "");
    case.show(&path, 1, "x = 1");
    case.server.show(&path, "toml", 1, 0, || "x = 1".into());
    case.server.show(&path, "toml", 1, 0, || unreachable!("it has this one"));
    until("the second text", || case.fake.params("textDocument/didOpen").len() == 2);
    let text = |language: &str, version: u64| json!({"textDocument": {"uri": uri, "languageId": language, "version": version, "text": "x = 1"}});
    let heard: Vec<Value> = case.fake.heard().iter().filter(|m| m["method"] != "initialize").map(|m| json!([m["method"], m["params"]])).collect();
    let closed = json!(["textDocument/didClose", {"textDocument": {"uri": uri}}]);
    let opened = |language: &str, version: u64| json!(["textDocument/didOpen", text(language, version)]);
    assert_eq!(heard, [json!(["initialized", {}]), opened("rust", 1), closed, opened("toml", 2)]);
}

#[test]
fn what_happens_on_the_disk_is_told_to_those_who_want_it() {
    let registers = json!([["client/registerCapability", {"registrations": [{"id": "1", "method": "workspace/didChangeWatchedFiles"}]}]]);
    for (plan, saves, changes) in [(json!({"asks": registers}), 1, 1), (json!({"cannot": ["save"]}), 0, 0)] {
        let case = Case::running(plan);
        let (path, uri) = case.file("a.rs", "");
        until("what it registers", || changes == 0 || !case.fake.heard().iter().all(|m| m["id"] != "q0"));
        case.server.saved(&path);
        case.show(&path, 1, "x");
        case.server.saved(&path);
        case.server.files_changed([(path.as_path(), Change::Changed), (&case.project.path().join("b.rs"), Change::Deleted)].into_iter());
        case.ask(&path, 0, "");
        case.answer();
        assert_eq!(case.fake.params("textDocument/didSave"), vec![json!({"textDocument": {"uri": uri}}); saves], "only of a text it knows");
        let other = uri.replace("a.rs", "b.rs");
        let told = json!({"changes": [{"uri": uri, "type": 2}, {"uri": other, "type": 3}]});
        assert_eq!(case.fake.params("workspace/didChangeWatchedFiles"), vec![told; changes]);
    }
}

#[test]
fn slow_answers_hold_nobody_up_and_can_be_given_up() {
    let case = Case::running(json!({"waits": true}));
    let (path, uri) = case.file("a.rs", "x");
    let first = case.ask(&path, 0, "");
    case.server.cancel(first);
    let second = case.ask(&path, 0, "");
    // Much more than fits into a pipe, and it reads nothing until it may answer.
    case.server.show(&path, "rust", 1, 5 << 20, || "long ".repeat(1 << 20));
    case.fake.plan(&json!({"answers": {DEFINITION: at(&uri, 0, 0)}}));
    let answer = case.answer();
    assert_eq!((answer.id, answer.spots.unwrap().len()), (second, 1), "nothing comes for the first");
    until("the text", || !case.fake.params("textDocument/didOpen").is_empty());
    assert_eq!(case.fake.params("$/cancelRequest"), [json!({"id": first})]);
}

#[test]
fn questions_of_the_server_are_answered() {
    let asks = json!([
        ["workspace/configuration", {"items": [{"section": "a"}, {"section": "b"}]}],
        ["window/workDoneProgress/create", {"token": "r"}],
        ["client/registerCapability", {"registrations": [{"id": "1", "method": "textDocument/implementation"}]}],
        ["workspace/workspaceFolders", null],
        ["window/showMessageRequest", {}],
    ]);
    let case = Case::running(json!({"asks": asks, "cannot": ["implementation"]}));
    assert_eq!(case.server.can(What::Definition), Some(true));
    let replies = || case.fake.heard().into_iter().filter(|m| m["id"].is_string()).collect::<Vec<_>>();
    until("the replies", || replies().len() == 5);
    let replies = replies();
    assert_eq!(replies[0], json!({"jsonrpc": "2.0", "id": "q0", "result": [null, null]}));
    assert_eq!(replies[1], json!({"jsonrpc": "2.0", "id": "q1", "result": null}));
    assert_eq!(replies[2]["result"], Value::Null);
    assert!(replies[3]["result"][0]["uri"].as_str().unwrap().starts_with("file:///"));
    assert_eq!(replies[4]["error"]["code"], -32601);
    assert_eq!(case.server.can(What::Implementation), Some(false), "that has to be said at once");
}

#[test]
fn it_is_ready_when_it_has_read_the_project() {
    let started = Instant::now();
    let case = Case::running(json!({"reading": 700}));
    until("work", || case.server.state() == State::Reading);
    until("the end of it", || case.server.state() == State::Ready);
    // Half a second without any work is the sign.
    assert!(started.elapsed() >= Duration::from_millis(1200), "{:?}", started.elapsed());
}

/// rust-analyzer lets cargo check the project again and again, and tells it like this.
#[test]
fn work_on_the_side_is_not_waited_for() {
    let begin = json!({"token": "rust-analyzer/flycheck/0", "value": {"kind": "begin", "title": "cargo check", "cancellable": true}});
    let case = Case::running(json!({"tells": [["$/progress", begin]]}));
    until("the server", || case.server.state() == State::Ready);
}

#[test]
fn an_error_is_an_answer_too() {
    for (error, why, again) in [(json!("it is confused"), "it is confused", false), (json!([-32801, "content modified"]), "content modified", true)] {
        let case = Case::running(json!({ "error": error }));
        let (path, _) = case.file("a.rs", "x");
        case.ask(&path, 0, "");
        let answer = case.answer();
        assert_eq!((answer.spots.unwrap_err().as_str(), answer.again), (why, again));
    }
}

#[test]
fn what_means_nothing_here_is_passed_over() {
    let case = Case::running(json!({"tells": [["window/logMessage", {"type": 3, "message": "hello"}], ["$/progress", "what?"]]}));
    let (path, uri) = case.file("a.rs", "x");
    // Half a message comes right before the answer.
    case.fake.plan(&json!({"on": {DEFINITION: "garble"}, "answers": {DEFINITION: at(&uri, 0, 0)}}));
    case.ask(&path, 0, "");
    assert_eq!(case.answer().spots.unwrap().len(), 1);
}

fn reason(server: &Server) -> String {
    let mut why = String::new();
    until("the end", || match server.state() {
        State::Ended(reason) => {
            why = reason;
            true
        }
        _ => false,
    });
    why
}

#[test]
fn a_crash_is_told_with_the_last_lines() {
    let registers = json!([["client/registerCapability", {"registrations": [{"id": "1", "method": "workspace/didChangeWatchedFiles"}]}]]);
    let case = Case::running(json!({"asks": registers, "on": {DEFINITION: "crash"}}));
    let (path, _) = case.file("a.rs", "x");
    until("what it registers", || case.fake.heard().iter().any(|m| m["id"] == "q0"));
    case.show(&path, 1, "x");
    let id = case.ask(&path, 0, "");
    let answer = case.answer();
    assert_eq!(answer.id, id);
    assert_eq!(answer.spots.unwrap_err(), "rust-analyzer ended by itself: the first line / it broke / in the middle");
    assert_eq!(reason(&case.server), "rust-analyzer ended by itself: the first line / it broke / in the middle");
    assert!(case.server.ask(What::Definition, &path, 0, "").is_none() && case.server.can(What::Definition).is_none());
    case.server.show(&path, "rust", 2, 0, || unreachable!("there is nobody to tell"));
    case.server.files_changed([(path.as_path(), Change::Deleted)].into_iter());
    case.server.cancel(id);
    case.server.give_up();
    assert_eq!(reason(&case.server), "rust-analyzer ended by itself: the first line / it broke / in the middle", "it had ended before");
    assert!(!case.fake.runs());
    // In the middle of the first words too.
    assert!(reason(&Case::new(json!({"on": {"initialize": "crash"}})).server).contains("it broke"));
}

#[cfg(unix)]
#[test]
fn a_crash_is_noticed_though_a_helper_lives_on() {
    let case = Case::running(json!({"helper": true, "on": {DEFINITION: "crash"}}));
    let (path, _) = case.file("a.rs", "x");
    case.ask(&path, 0, "");
    assert!(reason(&case.server).contains("it broke"));
}

#[test]
fn what_makes_no_sense_ends_it() {
    for (what, why) in [("rubbish", "what it sent made no sense"), ("long", "it sent a message that was too long")] {
        let case = Case::running(json!({"on": {DEFINITION: what}}));
        let (path, _) = case.file("a.rs", "x");
        case.ask(&path, 0, "");
        assert!(case.answer().spots.is_err());
        assert_eq!(reason(&case.server), format!("rust-analyzer was ended, because {why}"));
        until("the end of the process", || !case.fake.runs());
    }
}

#[test]
fn one_that_answers_nothing_can_be_given_up() {
    let case = Case::running(json!({"stays": true, "on": {DEFINITION: "nothing"}}));
    let (path, _) = case.file("a.rs", "x");
    case.ask(&path, 0, "");
    case.server.give_up();
    // It may still live for a moment, and nobody asks it any more.
    assert!(matches!(case.server.state(), State::Ended(_)) && case.server.ask(What::Definition, &path, 0, "").is_none());
    assert!(case.answer().spots.is_err());
    assert_eq!(reason(&case.server), "rust-analyzer was ended, because it did not answer any more");
    until("the end of the process", || !case.fake.runs());
}

#[test]
fn one_that_cannot_begin_says_why() {
    let case = Case::new(json!({"on": {"initialize": "refuse"}}));
    assert_eq!(reason(&case.server), "rust-analyzer was ended, because it could not begin: not today");
    until("the end of the process", || !case.fake.runs());
}

#[test]
fn one_that_reads_nothing_is_ended_before_the_memory_is_full() {
    let case = Case::running(json!({}));
    let (path, _) = case.file("a.rs", "x");
    // It is stuck with this text.
    let (done, wait) = std::sync::mpsc::channel::<()>();
    case.server.show(&path, "rust", 1, 1, move || wait.recv().map_or_else(|_| "x".to_owned(), |()| unreachable!()));
    // One text may be as long as it likes.
    case.server.show(&path, "rust", 2, 2 << 30, || unreachable!("nobody reads it"));
    assert!(!matches!(case.server.state(), State::Ended(_)));
    case.show(&path, 3, "x");
    assert_eq!(reason(&case.server), "rust-analyzer was ended, because it no longer read what it was sent");
    drop(done);
    until("the end of the process", || !case.fake.runs());
}

/// It could not even be asked to end.
#[cfg(unix)]
#[test]
fn one_that_closes_its_input_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let hello = json!({"jsonrpc": "2.0", "id": 0, "result": {"capabilities": {"definitionProvider": true}}}).to_string();
    // It reads the first message, as far as it has to, and answers.
    let answer = format!("printf 'Content-Length: {}\\r\\n\\r\\n%s' '{hello}'", hello.len());
    let lines = ["PATH=/usr/bin:/bin", "head -c 300 >/dev/null", "exec <&-", &answer, "exec sleep 30"];
    fake::script(&dir.path().join("rust-analyzer"), &lines.join("\n"));
    let found = Installed::look(&[dir.path().into()], &[], &Own::new());
    let server = Server::start(found.of("rust").unwrap(), None, Arc::new(|| {}));
    until("the start", || server.state() != State::Starting);
    let mut asked = 0;
    until("the end", || {
        asked += usize::from(server.ask(What::Definition, &dir.path().join("a.rs"), 0, "").is_some());
        server.state() == State::Ended("rust-analyzer ended by itself".into())
    });
    let answers = server.answers();
    assert!(asked > 0 && answers.len() == asked && answers.iter().all(|a| a.spots.is_err()), "nobody waits for ever");
}

/// So it is with a file in the home folder.
#[test]
fn a_server_can_do_without_a_folder() {
    let case = Case::new(json!({}));
    let found = Installed::look(&[case.fake.bin()], &[], &Own::new());
    let fake = Fake::new("rust-analyzer", &json!({"asks": [["workspace/workspaceFolders", null]]}));
    let lone = Installed::look(&[fake.bin()], &[], &Own::new());
    assert!(found != lone);
    let server = Server::start(lone.of("rust").unwrap(), None, Arc::new(|| {}));
    until("the start", || server.state() != State::Starting);
    assert_eq!(server.root(), None);
    let hello = &fake.params("initialize")[0];
    assert!(hello["rootUri"].is_null() && hello["workspaceFolders"].is_null());
    until("the reply", || fake.heard().iter().any(|m| m["id"] == "q0" && m["result"].is_null()));
}

#[test]
fn a_program_that_does_not_start_is_told() {
    let case = Case::new(json!({}));
    let gone = case.project.path().join("gone");
    let found = Installed::look(&[case.fake.bin()], &[], &Own::new());
    let server = Server::start(found.of("rust").unwrap(), Some(&gone), Arc::new(|| {}));
    assert!(reason(&server).starts_with("rust-analyzer could not be started: "), "{}", reason(&server));
}

#[test]
fn ending_is_polite_first() {
    let case = Case::running(json!({}));
    let fake = case.fake;
    until("the first words", || fake.heard().len() == 2);
    drop(case.server);
    until("the end", || !fake.runs());
    let heard: Vec<Value> = fake.heard().iter().map(|m| m["method"].clone()).collect();
    assert_eq!(heard, ["initialize", "initialized", "shutdown", "exit"]);
}

#[test]
fn one_that_is_still_starting_is_only_told_to_end() {
    let case = Case::new(json!({"on": {"initialize": "nothing"}}));
    let fake = case.fake;
    until("the first words", || !fake.heard().is_empty());
    drop(case.server);
    until("the end", || !fake.runs());
    let heard: Vec<Value> = fake.heard().iter().map(|m| m["method"].clone()).collect();
    assert_eq!(heard, ["initialize", "exit"]);
}

#[test]
fn one_that_does_not_listen_is_ended_by_force() {
    for hello in ["", "nothing"] {
        let case = Case::new(json!({"stays": true, "on": {"initialize": hello}}));
        let fake = case.fake;
        until("the first words", || !fake.heard().is_empty());
        until("the start", || !hello.is_empty() || case.server.state() != State::Starting);
        let started = Instant::now();
        drop(case.server);
        assert!(started.elapsed() < Duration::from_millis(800), "the caller does not wait: {:?}", started.elapsed());
        until("the end", || !fake.runs());
        assert!(started.elapsed() > Duration::from_millis(900) && started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
}
