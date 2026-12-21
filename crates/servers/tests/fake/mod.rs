//! A small language server for tests: the test program itself, started once more by a script in a
//! folder of its own. What it does stands in a file that the test may change at any time:
//!
//! * `units`: what its positions count in
//! * `cannot`: the questions it says it has no answer for, such as `implementation`
//! * `answers`: what it answers, by method
//! * `error`: an error it answers every question with: the text, or `[code, text]`
//! * `waits`: it keeps every answer, and reads nothing more, until the plan does not say this any more
//! * `reading`: milliseconds for which it says it reads the project
//! * `asks`: requests it makes once it has started, as `[method, params]`
//! * `tells`: notices it sends then, as `[method, params]`
//! * `on`: what it does at a method instead of answering: `crash`, `rubbish`, `long`, `refuse` or
//!   `nothing`; with `garble` half a message comes before the answer
//! * `stays`: it does not end when it is asked to
//! * `helper`: it starts a program that keeps its output open for a long time
//!
//! The test harness prints lines of its own before the first message, as the scripts that start real
//! servers may do.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PLACE: &str = "FAKE_LANGUAGE_SERVER";
/// What the test program is started with to be the server.
const THE_SERVER: &str = "--exact fake::the_server --nocapture";

pub struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    /// A server that is called `name` and does what `plan` says.
    pub fn new(name: &str, plan: &Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("bin")).unwrap();
        let fake = Self { dir };
        fake.plan(plan);
        fake.called(name);
        fake
    }

    /// Gives it one more name.
    pub fn called(&self, name: &str) {
        let (place, program) = (self.dir.path().display().to_string(), std::env::current_exe().unwrap().display().to_string());
        let path = self.bin().join(name);
        #[cfg(unix)]
        script(&path, &format!("{PLACE}='{place}' exec '{program}' {THE_SERVER}"));
        #[cfg(windows)]
        std::fs::write(path.with_added_extension("cmd"), format!("@set {PLACE}={place}\r\n@\"{program}\" {THE_SERVER}\r\n")).unwrap();
    }

    /// The folder it is in.
    pub fn bin(&self) -> PathBuf {
        self.dir.path().join("bin")
    }

    pub fn plan(&self, plan: &Value) {
        // In one step: it may be reading. On Windows that has to end first.
        let new = self.dir.path().join("plan.new");
        std::fs::write(&new, plan.to_string()).unwrap();
        until("the new plan", || std::fs::rename(&new, self.dir.path().join("plan")).is_ok());
    }

    /// Everything it was sent.
    pub fn heard(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.dir.path().join("heard")).unwrap_or_default();
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// What was sent with every message of one kind.
    pub fn params(&self, method: &str) -> Vec<Value> {
        self.heard().into_iter().filter(|m| m["method"] == method).map(|m| m["params"].clone()).collect()
    }

    /// The numbers of the processes it has been, the last one last.
    pub fn processes(&self) -> Vec<u32> {
        let text = std::fs::read_to_string(self.dir.path().join("processes")).unwrap_or_default();
        text.lines().filter_map(|l| l.parse().ok()).collect()
    }

    /// Whether one of its processes still runs: it keeps a file locked as long as it does.
    pub fn runs(&self) -> bool {
        self.processes().iter().any(|p| std::fs::File::open(lock_of(self.dir.path(), *p)).unwrap().try_lock().is_err())
    }
}

/// Makes a program out of lines for the shell. A process that another test starts at this moment has the
/// file open for writing too, until it is another program itself, and as long as that is so, this one
/// cannot be started.
#[cfg(unix)]
pub fn script(path: &Path, lines: &str) {
    std::fs::write(path, format!("#!/bin/sh\n[ \"$1\" = --try ] && exit\n{lines}\n")).unwrap();
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    until("the last writer", || std::process::Command::new(path).arg("--try").status().is_ok());
}

fn lock_of(dir: &Path, process: u32) -> PathBuf {
    dir.join(format!("{process}.lock"))
}

/// Waits for something that happens in another thread or process.
#[track_caller]
pub fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// No test: the server, when the script starts this program.
#[test]
fn the_server() {
    if let Some(dir) = std::env::var_os(PLACE) {
        serve(Path::new(&dir));
        std::process::exit(0);
    }
}

fn add_line(path: &Path, line: &str) {
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(path).unwrap();
    file.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn say(message: &Value) {
    say_text(&message.to_string());
}

fn say_text(text: &str) {
    let mut out = std::io::stdout().lock();
    _ = write!(out, "Content-Length: {}\r\n\r\n{text}", text.len());
    _ = out.flush();
}

fn hear(from: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap_or(0) == 0 {
            return None;
        }
        match line.trim().split_once(": ") {
            Some((_, number)) => length = number.parse().unwrap(),
            None => break,
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

/// What it is told to do at this moment. On Windows nobody can read it while it is written anew.
fn plan_in(dir: &Path) -> Value {
    let mut plan = Value::Null;
    until("the plan", || std::fs::read_to_string(dir.join("plan")).is_ok_and(|text| serde_json::from_str(&text).map(|p| plan = p).is_ok()));
    plan
}

fn serve(dir: &Path) {
    let number = std::process::id();
    let alive = std::fs::File::create(lock_of(dir, number)).unwrap();
    alive.lock().unwrap();
    add_line(&dir.join("processes"), &number.to_string());
    let mut input = BufReader::new(std::io::stdin());
    while let Some(message) = hear(&mut input) {
        add_line(&dir.join("heard"), &message.to_string());
        let plan = plan_in(dir);
        let method = message["method"].as_str().unwrap_or_default();
        match plan["on"][method].as_str() {
            Some("crash") => {
                eprintln!("the first line\nit broke\nin the middle");
                std::process::exit(3);
            }
            Some("rubbish") => {
                _ = std::io::stdout().write_all(&vec![b'x'; 3 << 20]);
                continue;
            }
            Some("long") => {
                _ = std::io::stdout().write_all(b"Content-Length: 4000000000\r\n\r\n");
                _ = std::io::stdout().flush();
                continue;
            }
            Some("refuse") => {
                say(&json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32603, "message": "not today"}}));
                continue;
            }
            Some("nothing") => continue,
            Some("garble") => say_text("{\"jsonrpc\": "),
            _ => {}
        }
        let stays = plan["stays"] == true;
        match method {
            "initialize" => {
                let can = |name: &str| !plan["cannot"].as_array().is_some_and(|c| c.contains(&json!(name)));
                let mut abilities = json!({
                    "textDocumentSync": {"openClose": true, "change": 1, "save": can("save")},
                    "definitionProvider": can("definition"),
                    "implementationProvider": can("implementation"),
                });
                if let Some(units) = plan["units"].as_str() {
                    abilities["positionEncoding"] = json!(units);
                }
                say(&json!({"jsonrpc": "2.0", "id": message["id"], "result": {"capabilities": abilities}}));
            }
            "initialized" => start(&plan),
            "shutdown" if !stays => say(&json!({"jsonrpc": "2.0", "id": message["id"], "result": null})),
            "exit" if !stays => return,
            _ if method.starts_with("textDocument/") && !message["id"].is_null() => {
                until("the word to answer", || plan_in(dir)["waits"] != true);
                let mut answer = json!({"jsonrpc": "2.0", "id": message["id"]});
                match &plan["error"] {
                    Value::Null => answer["result"] = plan["answers"][method].clone(),
                    Value::Array(error) => answer["error"] = json!({"code": error[0], "message": error[1]}),
                    error => answer["error"] = json!({"code": -32603, "message": error}),
                }
                say(&answer);
            }
            _ => {}
        }
    }
    // Its input was closed.
    let plan = std::fs::read_to_string(dir.join("plan")).unwrap_or_default();
    while plan.contains("\"stays\":true") {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn start(plan: &Value) {
    if plan["helper"] == true {
        std::process::Command::new("/bin/sh").args(["-c", "sleep 30 &"]).stdin(std::process::Stdio::null()).status().unwrap();
    }
    for tell in plan["tells"].as_array().into_iter().flatten() {
        say(&json!({"jsonrpc": "2.0", "method": tell[0], "params": tell[1]}));
    }
    for (i, ask) in plan["asks"].as_array().into_iter().flatten().enumerate() {
        say(&json!({"jsonrpc": "2.0", "id": format!("q{i}"), "method": ask[0], "params": ask[1]}));
    }
    if let Some(time) = plan["reading"].as_u64() {
        let report = |value: Value| say(&json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": "r", "value": value}}));
        report(json!({"kind": "begin", "title": "Reading"}));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(time));
            report(json!({"kind": "report", "message": "nearly"}));
            report(json!({"kind": "end"}));
        });
    }
}
