//! The real app, from its start to its end.

mod common;

#[cfg(unix)]
#[path = "../../../crates/servers/tests/fake/mod.rs"]
mod fake;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{App, PATIENCE, command, file, no_screen, prepare};
use notebrace_cli::client::Client;
use notebrace_cli::launch;
use notebrace_files::canonical;
use serde_json::{Value, json};

#[test]
fn a_day_with_the_app() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let home = home.path();
    let one = file(work.path(), "one.rs", "fn main() {\n}\n");
    let two = file(work.path(), "two.txt", "two\n");

    let mut app = App::start(home, &[&PathBuf::from(format!("{}:1:12", one.display()))]);
    let state = app.call("state", json!({}));
    assert_eq!(state["tabs"], json!([{"title": "one.rs", "path": one, "dirty": false, "active": true, "group": 0}]));
    assert_eq!(
        (&state["language"], &state["selections"]),
        (&json!("Rust"), &json!([{"from": {"line": 1, "column": 12}, "to": {"line": 1, "column": 12}}]))
    );

    // Typed in two lines, and saved.
    app.call("type", json!({"text": "\nlet a = 1;"}));
    assert_eq!(app.text(), "fn main() {\n    let a = 1;\n}\n");
    assert_eq!(app.call("state", json!({}))["tabs"][0]["dirty"], json!(true));
    app.call("command", json!({"id": "file.save"}));
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "fn main() {\n    let a = 1;\n}\n");
    assert!(app.client.call("command", json!({"id": "no.such"})).is_err());

    // Keys, and a panel that takes typing and is left again.
    let super_key = if cfg!(target_os = "macos") { "super" } else { "ctrl" };
    let with = |key: &str| format!("{super_key}+{key}");
    app.call("keys", json!({"keys": [with("a"), if super_key == "super" { "super+alt+shift+u" } else { "alt+shift+u" }]}));
    assert_eq!(app.text(), "FN MAIN() {\n    LET A = 1;\n}\n");
    app.call("keys", json!({"keys": [with("z")]}));
    assert_eq!(app.text(), "fn main() {\n    let a = 1;\n}\n");
    app.call("keys", json!({"keys": [with("f")]}));
    app.call("type", json!({"text": "main"}));
    let state = app.call("state", json!({}));
    assert_eq!((&state["panel"], &state["selections"][0]["from"]), (&json!("find"), &json!({"line": 1, "column": 4})));
    app.call("keys", json!({"keys": ["escape"]}));
    assert_eq!(app.call("state", json!({}))["panel"], Value::Null);

    // A second start hands its file over and ends.
    let status = command(home, &[&two]).status().unwrap();
    assert!(status.success());
    let state = app.call("state", json!({}));
    assert_eq!(state["tabs"][1]["path"], json!(two));
    assert_eq!(state["tabs"][1]["active"], json!(true));

    let picture = home.join("window.png");
    let size = app.call("screenshot", json!({"path": picture}));
    assert!(size["width"].as_u64().unwrap() > 400 && std::fs::metadata(&picture).unwrap().len() > 1000);

    // Text that is not saved comes back, in both windows.
    app.call("type", json!({"text": "kept "}));
    app.call("command", json!({"id": "window.new"}));
    let windows = app.call("windows", json!({}));
    let second = windows["windows"][1]["window"].clone();
    app.call("command", json!({"id": "text.insert", "args": {"characters": "elsewhere"}, "window": second}));
    assert_eq!(app.call("text", json!({"window": second}))["text"], json!("elsewhere"));
    app.quit();
    assert_eq!(std::fs::read_to_string(&two).unwrap(), "two\n");
    assert!(notebrace_cli::client::keys(home).is_empty(), "the key file is gone");

    let mut app = App::start(home, &[]);
    let windows = app.call("windows", json!({}));
    assert_eq!(windows["windows"].as_array().unwrap().len(), 2, "{windows}");
    let first = windows["windows"][0]["window"].clone();
    assert_eq!(app.call("text", json!({"window": first}))["text"], json!("kept two\n"));
    let second = windows["windows"][1]["window"].clone();
    assert_eq!(app.call("text", json!({"window": second}))["text"], json!("elsewhere"));

    // Closing the first window moves the other one into its place; its text is kept.
    app.call("command", json!({"id": "window.close", "window": first}));
    let windows = app.call("windows", json!({}));
    assert_eq!(windows["windows"].as_array().unwrap().len(), 1, "{windows}");
    assert_eq!(app.text(), "elsewhere");
    app.call("screenshot", json!({"path": picture}));

    // Closing the last one ends the app.
    let _ = app.client.call("command", json!({"id": "window.close"}));
    app.ended();

    let mut app = App::start(home, &[]);
    let windows = app.call("windows", json!({}));
    assert_eq!(windows["windows"].as_array().unwrap().len(), 2, "{windows}");
    app.call("quit", json!({"force": true}));
    app.ended();
}

/// Also where the first choice does not work, such as DirectX under Wine: then the app starts over, and
/// still finds a file that was named from the folder it was started in.
#[test]
fn the_app_finds_out_by_itself_what_to_draw_with() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let note = file(work.path(), "note.txt", "");
    let mut first = command(home.path(), &[Path::new("note.txt")]).current_dir(work.path()).env_remove("WGPU_BACKEND").spawn().unwrap();
    let mut client = launch::wait(home.path(), PATIENCE).expect("the app answers");
    let state = client.call("state", json!({})).unwrap();
    client.call("quit", json!({})).unwrap();
    assert_eq!(state["tabs"][0]["path"], json!(note));
    assert!(first.wait().unwrap().success());
}

/// Not a test: what `notebrace FILE` does, for the next one, which starts this program again.
#[test]
#[ignore = "only runs when another test starts it"]
fn the_command_opens_a_file() {
    if let Some(name) = std::env::var_os(OPENS) {
        launch::open(&notebrace_files::dirs::settings(), &json!({"paths": [PathBuf::from(name)]})).unwrap();
    }
}

/// Names the file that [`the_command_opens_a_file`] opens.
const OPENS: &str = "NOTEBRACE_TEST_OPENS";

#[test]
fn whoever_reads_what_the_command_prints_does_not_wait_for_the_app() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let note = file(work.path(), "note.txt", "");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--ignored", "--exact", "the_command_opens_a_file"]).env(OPENS, &note);
    command.env(launch::APP_VARIABLE, env!("CARGO_BIN_EXE_notebrace-app"));
    prepare(&mut command, home.path());
    let (done, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(command.output().unwrap()));
    // The app runs on, so this would never come if it had the pipes of the command.
    let output = read.recv_timeout(2 * PATIENCE);
    let mut client = launch::wait(home.path(), PATIENCE).expect("the app answers");
    let state = client.call("state", json!({})).unwrap();
    client.call("quit", json!({"force": true})).unwrap();
    assert_eq!(state["tabs"][0]["path"], json!(note));
    assert!(output.expect("the command ended and its output too").status.success());
}

#[test]
fn waiting_ends_when_the_file_is_closed() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let note = file(work.path(), "note.txt", "");
    let mut app = App::start(home.path(), &[]);
    let mut other = Client::connect(home.path()).unwrap();
    let wait = std::thread::spawn({
        let note = note.clone();
        move || other.call("open", json!({"paths": [note], "wait": true}))
    });
    let end = Instant::now() + PATIENCE;
    while app.call("state", json!({}))["tabs"][0]["path"] != json!(note) {
        assert!(Instant::now() < end, "the file did not open");
    }
    app.call("type", json!({"text": "done"}));
    app.call("command", json!({"id": "file.save"}));
    assert!(!wait.is_finished());
    app.call("command", json!({"id": "file.close"}));
    assert!(wait.join().unwrap().is_ok());

    // A crash loses no more than the last seconds.
    app.call("command", json!({"id": "file.new", "args": {"text": "before the crash"}}));
    let kept = home.path().join("Session/window-1.json");
    let end = Instant::now() + PATIENCE;
    while !std::fs::read_to_string(&kept).is_ok_and(|t| t.contains("before the crash")) {
        assert!(Instant::now() < end, "nothing was written down");
        std::thread::sleep(Duration::from_millis(50));
    }
    app.process.kill().unwrap();
    drop(app);
    let mut app = App::start(home.path(), &[]);
    assert_eq!(app.text(), "before the crash");
    app.quit();
}

#[cfg(unix)]
#[test]
fn nothing_is_lost_when_it_cannot_be_written_or_read() {
    use std::os::unix::fs::PermissionsExt;
    if no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let session = home.path().join("Session");
    let allow = |path: &Path, mode: u32| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    let mut app = App::start(home.path(), &[]);
    app.call("type", json!({"text": "first"}));
    allow(&session, 0o500);
    if std::fs::write(session.join("try"), "").is_ok() {
        // The administrator may write everywhere.
        return app.quit();
    }

    // Neither a window nor the app goes while the text in it is the only copy.
    app.call("command", json!({"id": "window.new"}));
    let windows = app.call("windows", json!({}));
    let second = windows["windows"][1]["window"].clone();
    app.call("command", json!({"id": "text.insert", "args": {"characters": "second"}, "window": second}));
    app.call("command", json!({"id": "window.close", "window": second}));
    assert_eq!(app.call("windows", json!({}))["windows"].as_array().unwrap().len(), 2);
    app.call("quit", json!({}));
    std::thread::sleep(Duration::from_secs(2));
    assert!(app.process.try_wait().unwrap().is_none(), "it ended without keeping the text");
    assert!(app.call("state", json!({}))["message"].as_str().unwrap().contains("could not be written"));
    app.call("keys", json!({"keys": ["escape"]}));
    allow(&session, 0o700);
    app.quit();

    let mut app = App::start(home.path(), &[]);
    let windows = app.call("windows", json!({}));
    let texts: Vec<Value> =
        windows["windows"].as_array().unwrap().iter().map(|w| app.call("text", json!({"window": w["window"]}))["text"].take()).collect();
    assert_eq!(texts, [json!("first"), json!("second")]);
    app.quit();

    // Contents that cannot be read now are not written over by an empty window.
    let contents = session.join("window-1.json");
    allow(&contents, 0o000);
    let app = App::start(home.path(), &[]);
    app.quit();
    let aside = session.join("window-1.json.unread-1");
    allow(&aside, 0o600);
    assert!(std::fs::read_to_string(&aside).unwrap().contains("first"));
}

#[test]
fn a_start_while_the_app_ends_opens_its_file_all_the_same() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let name = file(work.path(), "with a space and ü.txt", "here\n");
    let mut first = App::start(home.path(), &[]);
    first.call("type", json!({"text": "kept"}));
    first.call("quit", json!({"force": true}));
    let process = command(home.path(), &[&name]).spawn().unwrap();
    first.ended();
    let mut next = App { process, client: launch::wait(home.path(), PATIENCE).expect("the second start became the app") };
    let tabs = next.call("state", json!({}))["tabs"].take();
    assert_eq!(tabs.as_array().unwrap().iter().map(|t| &t["path"]).collect::<Vec<_>>(), [&Value::Null, &json!(name)]);
    next.quit();
}

#[test]
fn quitting_asks_in_every_window_when_text_is_not_kept() {
    if no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let user = home.path().join("User");
    std::fs::create_dir(&user).unwrap();
    std::fs::write(user.join("settings.json"), r#"{"keep_unsaved_text": false}"#).unwrap();
    let mut app = App::start(home.path(), &[]);
    app.call("type", json!({"text": "first"}));
    app.call("command", json!({"id": "window.new"}));
    // Right after the command, the new window is the one in front.
    app.call("type", json!({"text": "second"}));
    app.call("quit", json!({}));
    app.call("quit", json!({}));
    std::thread::sleep(Duration::from_secs(2));
    assert!(app.process.try_wait().unwrap().is_none(), "it ended without asking");
    let windows = app.call("windows", json!({}));
    let windows = windows["windows"].as_array().unwrap();
    assert_eq!(windows.iter().map(|w| &w["title"]).collect::<Vec<_>>(), [&json!("first"), &json!("second")]);
    app.call("quit", json!({"force": true}));
    app.ended();
}

#[test]
fn a_tab_and_a_folder_go_where_they_are_sent() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = |name: &str| {
        let path = canonical(work.path()).unwrap().join(name);
        std::fs::create_dir(&path).unwrap();
        path
    };
    let (one, two) = (folder("one"), folder("two"));
    let mut app = App::start(home.path(), &[&one]);
    // `notebrace --add two` adds it to the window; without it, another window opens.
    app.call("open", json!({"paths": [{"path": two}], "add": true}));
    assert_eq!(app.call("state", json!({}))["folders"], json!([one, two]));
    app.call("command", json!({"id": "file.new", "args": {"text": "a"}}));
    app.call("type", json!({"text": "moved "}));
    app.call("command", json!({"id": "tab.toNewWindow"}));
    assert_eq!(app.call("windows", json!({}))["windows"].as_array().unwrap().len(), 2);
    assert_eq!(app.text(), "amoved ", "the new window is in front");
    app.call("quit", json!({"force": true}));
    app.ended();
}

#[cfg(not(windows))]
#[test]
fn the_options_of_the_windows_installer_do_nothing_elsewhere() {
    let home = tempfile::tempdir().unwrap();
    for option in ["--register-file-kinds", "--unregister-file-kinds"] {
        let out = command(home.path(), &[Path::new(option)]).output().unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("nothing to do"), "{option}");
    }
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0, "it ends before it makes its folders");
}

#[cfg(unix)]
#[test]
fn a_language_server_ends_with_the_app() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let main = file(work.path(), "main.rs", "fn main() {\n    made(1);\n}\n");
    let lib = file(work.path(), "lib.rs", "make!(made);\n");
    let place = json!({"line": 0, "character": 6});
    let answer = json!({"uri": format!("file://{}", lib.display()), "range": {"start": place, "end": place}});
    // One that does not end when it is asked to.
    let server = fake::Fake::new("my-server", &json!({"stays": true, "answers": {"textDocument/implementation": answer}}));
    let user = home.path().join("User");
    std::fs::create_dir(&user).unwrap();
    let settings = json!({"language_server_commands": {"rust": format!("'{}'", server.bin().join("my-server").display())}});
    std::fs::write(user.join("settings.json"), settings.to_string()).unwrap();

    for hurry in [false, true] {
        let mut app = App::start(home.path(), &[&PathBuf::from(format!("{}:2:6", main.display()))]);
        let runs = server.processes().len();
        fake::until("the look for servers", || app.client.call("command", json!({"id": "go.implementation"})).is_ok());
        fake::until("the jump", || app.call("state", json!({}))["selections"][0]["from"] == json!({"line": 1, "column": 7}));
        assert_eq!(app.text(), "make!(made);\n");
        assert!(server.processes().len() > runs && server.runs());
        app.call("quit", json!({"force": hurry}));
        app.ended();
        fake::until("the end of the server", || !server.runs());
    }
}

#[test]
fn a_start_without_a_window_prints_and_ends() {
    let home = tempfile::tempdir().unwrap();
    let run = |option: &str| {
        let out = command(home.path(), &[Path::new(option)]).output().unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    };
    let (code, help, errors) = run("--help");
    assert!((code, errors.as_str()) == (Some(0), "") && help.contains("--new-window"), "{help}{errors}");
    assert_eq!(run("--version"), (Some(0), format!("NoteBrace {}\n", env!("CARGO_PKG_VERSION")), String::new()));
    let (code, out, errors) = run("--no-such-option");
    assert!((code, out.as_str()) == (Some(2), "") && errors.contains("--no-such-option"), "{errors}");
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0, "it ends before it makes its folders");
}

#[test]
fn a_second_start_tells_what_the_app_could_not_open() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let broken = file(work.path(), "broken.notebrace-project", "{");
    let app = App::start(home.path(), &[]);
    let out = command(home.path(), &[&broken]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("broken.notebrace-project"));
    app.quit();
}
