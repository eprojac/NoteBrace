//! Runs the real `notebrace` against an app that this file only pretends to be.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use notebrace_cli::client::Client;
use notebrace_cli::{MOST_INPUT, launch};
use notebrace_files::control_key;
use serde_json::{Value, json};
use tempfile::TempDir;

mod common;
use common::reply;

struct App {
    home: TempDir,
    asked: Receiver<Value>,
}

impl App {
    /// An app that gives the lines of `answer`; see [`common::talk`].
    fn answering(answer: impl Fn(&Value) -> Option<Vec<u8>> + Send + 'static) -> App {
        let home = tempfile::tempdir().unwrap();
        let (listener, token) = common::listen(home.path());
        let (asks, asked) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                common::talk(stream.unwrap(), &token, |request| {
                    let _ = asks.send(request.clone());
                    answer(request)
                });
            }
        });
        App { home, asked }
    }

    /// An app that has nothing to say to anything.
    fn content() -> App {
        App::answering(|request| Some(reply(request, Ok(Value::Null))))
    }

    /// What it was asked since the last time: the methods, each with its parameters.
    fn asked(&self) -> Vec<(String, Value)> {
        self.asked.try_iter().map(|mut request| (request["method"].as_str().unwrap().to_owned(), request["params"].take())).collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        command(self.home.path(), args)
    }
}

/// `notebrace` with a settings folder of its own, and without an app that it could start.
fn command(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_notebrace"));
    command.args(args).env("NOTEBRACE_HOME", home).env(launch::APP_VARIABLE, home.join("no app")).env_remove("XDG_ACTIVATION_TOKEN");
    command.stdin(Stdio::null());
    command
}

/// What the command printed after it ended well.
fn printed(output: &Output) -> &str {
    assert!(output.status.success() && output.stderr.is_empty(), "{output:?}");
    std::str::from_utf8(&output.stdout).unwrap()
}

/// What the command said was wrong.
fn complaint(output: &Output) -> String {
    assert!(output.status.code() == Some(1) && output.stdout.is_empty(), "{output:?}");
    String::from_utf8(output.stderr.clone()).unwrap().replace("\r\n", "\n")
}

fn with_input(mut command: Command, input: Vec<u8>) -> Output {
    let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut to = process.stdin.take().unwrap();
    // It may stop reading before the end.
    let writer = std::thread::spawn(move || drop(to.write_all(&input)));
    let output = process.wait_with_output().unwrap();
    writer.join().unwrap();
    output
}

#[test]
fn files_open_in_the_app_that_runs() {
    let app = App::content();
    let here = |name: &str| std::env::current_dir().unwrap().join(name);
    let open = |paths: Value, wait: bool, new_window: bool, add: bool| json!({"paths": paths, "wait": wait, "new_window": new_window, "add": add});
    for (args, asked) in [
        (&[][..], open(json!([]), false, false, false)),
        (&["a.rs", "b.rs:3:2"], open(json!([{"path": here("a.rs")}, {"path": here("b.rs"), "line": 3, "column": 2}]), false, false, false)),
        (&["-n", "-w", "a.rs"], open(json!([{"path": here("a.rs")}]), true, true, false)),
        (&["--add", "src"], open(json!([{"path": here("src")}]), false, false, true)),
    ] {
        assert_eq!(printed(&app.command(args).output().unwrap()), "", "{args:?}");
        assert_eq!(app.asked(), [("open".to_owned(), asked)], "{args:?}");
    }
    // The desktop's word that the window may come to the front goes along.
    assert!(app.command(&["a.rs"]).env("XDG_ACTIVATION_TOKEN", "from the menu").status().unwrap().success());
    assert_eq!(app.asked()[0].1["activation"], json!("from the menu"));
}

#[test]
fn what_arrives_on_standard_input_is_a_new_text() {
    let app = App::content();
    let output = with_input(app.command(&["-"]), b"\xEF\xBB\xBFone\r\ntwo".to_vec());
    assert_eq!(printed(&output), "");
    let asked = app.asked();
    assert_eq!((asked.len(), &asked[0].1["text"], &asked[0].1["paths"]), (1, &json!("one\ntwo"), &json!([])));

    let output = with_input(app.command(&["-"]), vec![b'x'; MOST_INPUT + 1]);
    assert_eq!(complaint(&output), "notebrace: standard input holds more text than fits; save it to a file and open that\n");
    assert!(app.asked().is_empty());
}

/// With `script`, which gives a program a terminal. Some systems do not have it.
#[cfg(unix)]
#[test]
fn whoever_types_the_text_is_told_how_to_end_it() {
    use std::io::{BufRead, BufReader, Read};
    let app = App::content();
    let program = env!("CARGO_BIN_EXE_notebrace");
    let line = format!("'{program}' -");
    let args = if cfg!(target_os = "linux") { vec!["-qec", &line, "/dev/null"] } else { vec!["-q", "/dev/null", program, "-"] };
    let mut terminal = Command::new("script");
    terminal.args(args).env("NOTEBRACE_HOME", app.home.path()).env(launch::APP_VARIABLE, app.home.path().join("no app"));
    terminal.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut terminal) = terminal.spawn() else { return };
    let (mut keys, screen) = (terminal.stdin.take().unwrap(), terminal.stdout.take().unwrap());
    // Read from the terminal before anything is typed, as a person does.
    let (mut screen, mut shown) = (BufReader::new(screen), String::new());
    screen.read_line(&mut shown).unwrap();
    assert!(shown.contains("type the text, then press Control-D on an empty line"), "{shown}");
    keys.write_all(b"typed\n\x04").unwrap();
    screen.read_to_string(&mut shown).unwrap();
    assert!(terminal.wait().unwrap().success(), "{shown}");
    assert_eq!(app.asked()[0].1["text"], json!("typed\n"));
}

#[test]
fn a_command_prints_what_it_found_and_nothing_when_there_is_nothing_to_say() {
    let app = App::answering(|request| Some(reply(request, Ok(request["params"]["args"]["say"].clone()))));
    for (say, printed_line) in [
        (json!({"line": 3}), "{\"line\":3}\n"),
        (json!(["a", 1]), "[\"a\",1]\n"),
        (json!("text"), "\"text\"\n"),
        (json!(null), ""),
        (json!(true), ""),
        (json!({}), ""),
    ] {
        let args = json!({"say": say});
        let output = app.command(&["--command", "any.thing", &args.to_string()]).output().unwrap();
        assert_eq!(printed(&output), printed_line);
        assert_eq!(app.asked(), [("command".to_owned(), json!({"id": "any.thing", "args": args}))]);
    }
}

#[test]
fn a_command_runs_after_its_files_are_open_and_before_they_are_waited_for() {
    let app = App::content();
    let steps = |args: &[&str]| -> Vec<(String, Value)> {
        assert_eq!(printed(&app.command(args).output().unwrap()), "");
        app.asked().into_iter().map(|(method, params)| (method, params["wait"].clone())).collect()
    };
    let step = |method: &str, wait: Value| (method.to_owned(), wait);
    let [opened, ran, waited] = [step("open", json!(false)), step("command", Value::Null), step("open", json!(true))];
    assert_eq!(steps(&["-w", "a.rs", "--command", "text.sort"]), [opened.clone(), ran.clone(), waited]);
    assert_eq!(steps(&["a.rs", "--command", "text.sort"]), [opened, ran.clone()]);
    assert_eq!(steps(&["-w", "--command", "text.sort"]), [ran]);
}

#[test]
fn what_goes_wrong_is_said_and_ends_in_an_error() {
    let app = App::answering(|request| Some(reply(request, Err("there is no such command"))));
    assert_eq!(complaint(&app.command(&["--command", "no.such"]).output().unwrap()), "notebrace: there is no such command\n");
    assert_eq!(complaint(&app.command(&["--colour"]).output().unwrap()), "notebrace: there is no option --colour; --help lists them\n");

    // No app runs, and none is where it should be.
    let home = tempfile::tempdir().unwrap();
    let error = complaint(&command(home.path(), &["a.rs"]).output().unwrap());
    assert!(error.contains("NoteBrace was not found") && error.contains(launch::APP_VARIABLE), "{error}");

    // A Mac's app is there, on another system.
    #[cfg(not(target_os = "macos"))]
    {
        let bundle = home.path().join("NoteBrace.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        std::fs::write(bundle.join("Contents/MacOS/NoteBrace"), "").unwrap();
        let output = command(home.path(), &["a.rs"]).env(launch::APP_VARIABLE, &bundle).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
    }
}

#[test]
fn help_and_version_need_no_app() {
    let home = tempfile::tempdir().unwrap();
    let say = |arg: &str| printed(&command(home.path(), &[arg]).output().unwrap()).to_owned();
    assert_eq!(say("--version"), format!("NoteBrace {}\n", env!("CARGO_PKG_VERSION")));
    let help = say("--help");
    for word in ["Usage: notebrace", "--wait", "--new-window", "--add", "--command", "--version", "--help"] {
        assert!(help.contains(word), "{word}");
    }
    // Whoever reads it may have seen enough, as `head` does.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    assert!(command(home.path(), &["--help"]).stdout(writer).status().unwrap().success());
}

#[cfg(target_os = "linux")]
#[test]
fn output_that_does_not_fit_on_the_disk_is_an_error() {
    let home = tempfile::tempdir().unwrap();
    let full = std::fs::File::options().write(true).open("/dev/full").unwrap();
    let output = command(home.path(), &["--help"]).stdout(full).stderr(Stdio::piped()).spawn().unwrap().wait_with_output().unwrap();
    assert!(complaint(&output).contains("No space left"), "{output:?}");
}

#[test]
fn an_app_that_is_about_to_end_is_asked_again() {
    let first = std::sync::atomic::AtomicBool::new(true);
    let app = App::answering(move |request| {
        let ends = first.swap(false, std::sync::atomic::Ordering::SeqCst);
        (!ends).then(|| reply(request, Ok(Value::Null)))
    });
    assert_eq!(printed(&app.command(&["a.rs"]).output().unwrap()), "");
    let asked = app.asked();
    assert!(asked.len() == 2 && asked[0] == asked[1], "{asked:?}");
}

#[test]
fn nobody_is_waited_for_longer_than_agreed() {
    let home = tempfile::tempdir().unwrap();
    assert!(launch::wait(home.path(), Duration::from_millis(120)).is_none());
    let app = App::content();
    assert!(launch::wait(app.home.path(), Duration::ZERO).is_some());
}

#[test]
fn only_the_answer_to_the_question_counts_and_anything_else_is_an_error() {
    // What the app sends, with the number of the request in place of `#`, and what comes of it.
    for (sent, came) in [
        ("{\"id\": #, \"ok\": true, \"result\": 5}\n", Ok(json!(5))),
        ("{\"id\": 99, \"ok\": true, \"result\": 4}\n{\"id\": #, \"ok\": true}\n", Ok(Value::Null)),
        ("{\"id\": #, \"ok\": false, \"error\": \"no\"}\n", Err("no")),
        ("{\"id\": #}\n", Err("it did not work")),
        ("{\"ok\": false, \"error\": \"too many\"}\n", Err("too many")),
        ("what?\n", Err("the answer makes no sense")),
        ("\u{0}", Err("the connection to NoteBrace broke")),
        ("", Err("NoteBrace closed the connection")),
    ] {
        let app = App::answering(move |request| match sent {
            "" => None,
            // Not a letter in UTF-8.
            "\u{0}" => Some(b"\xFF\n".to_vec()),
            _ => Some(sent.replace('#', &request["id"].to_string()).into_bytes()),
        });
        let mut client = Client::connect(app.home.path()).unwrap();
        let answer = client.call("state", json!({"window": 1}));
        match came {
            Ok(result) => assert_eq!(answer, Ok(result), "{sent}"),
            Err(why) => assert!(answer.as_ref().is_err_and(|error| error.starts_with(why)), "{sent}: {answer:?}"),
        }
        assert_eq!(client.is_gone(), sent.is_empty() || sent == "\u{0}", "{sent}");
        assert_eq!(app.asked(), [("state".to_owned(), json!({"window": 1}))]);
    }
}

#[test]
fn a_key_that_is_not_the_apps_opens_nothing() {
    let app = App::content();
    let key = std::fs::read_dir(app.home.path()).unwrap().next().unwrap().unwrap().path();
    control_key::write(&key, "guessed").unwrap();
    assert!(Client::connect(app.home.path()).is_none());
    assert!(app.asked().is_empty());
    let port = PathBuf::from(&key).extension().unwrap().to_str().unwrap().strip_prefix("local-").unwrap().parse().unwrap();
    assert_eq!(Client::open(port, "guessed").err().as_deref(), Some("this is not the key"));
}
