//! `notebrace` starts the app when none runs. This program is both: the test, and the app that is started. An app
//! gets no arguments, so then both tests below run in it, and a variable tells them apart.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use notebrace_cli::launch;
use notebrace_files::dirs;
use serde_json::{Value, json};

mod common;

const IS_APP: &str = "NOTEBRACE_TEST_IS_APP";

fn is_app() -> bool {
    std::env::var_os(IS_APP).is_some()
}

/// Not a test: the app. It leaves when it is told to, or after a while when the test has failed.
#[test]
fn plays_the_app_when_it_is_started_as_one() {
    if !is_app() {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        std::process::exit(1);
    });
    let (listener, token) = common::listen(&dirs::settings());
    let mut opened = Value::Null;
    let mut told_to_quit = false;
    while !told_to_quit {
        let (stream, _) = listener.accept().unwrap();
        common::talk(stream, &token, |request| {
            let before = opened.clone();
            if request["method"] == "open" {
                opened = request["params"]["paths"].clone();
            }
            told_to_quit = request["method"] == "quit";
            Some(common::reply(request, Ok(before)))
        });
    }
}

#[test]
fn the_app_is_started_when_none_runs_and_stays_when_the_command_is_done() {
    if is_app() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let start = |app: &Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_notebrace"));
        command.arg("/work/a.rs").env("NOTEBRACE_HOME", home.path()).env(launch::APP_VARIABLE, app).env(IS_APP, "1");
        // All that it prints, which would not end while the app has a hand on it.
        command.output().unwrap()
    };
    // A file that cannot be started.
    let broken = home.path().join("broken.exe");
    std::fs::write(&broken, "no program").unwrap();
    assert_eq!(start(&broken).status.code(), Some(1));

    let output = start(&std::env::current_exe().unwrap());
    let app = launch::wait(home.path(), Duration::ZERO);
    assert!(output.status.success() && output.stdout.is_empty() && output.stderr.is_empty(), "{output:?}");
    let opened = app.expect("the app still answers").call("quit", json!({})).unwrap();
    assert_eq!(opened, json!([{"path": std::path::absolute("/work/a.rs").unwrap()}]));
}
