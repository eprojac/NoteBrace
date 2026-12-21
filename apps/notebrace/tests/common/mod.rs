//! Starts the real app with a settings folder of its own and talks to it like a script does.
//! Its windows stay behind the others and are closed at the end.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use notebrace_cli::client::Client;
use notebrace_cli::launch;
use notebrace_files::canonical;
use serde_json::{Value, json};

pub const PATIENCE: Duration = Duration::from_secs(60);

pub struct App {
    pub process: Child,
    pub client: Client,
}

/// Nothing to draw on, as on a build server. One that should have a screen says so with
/// NOTEBRACE_NEED_SCREEN, so that these tests cannot pass there without having looked at anything.
/// Only Linux can tell; elsewhere NOTEBRACE_NO_SCREEN says that there is none.
pub fn no_screen() -> bool {
    let none = cfg!(target_os = "linux") && ["DISPLAY", "WAYLAND_DISPLAY"].into_iter().all(|name| std::env::var_os(name).is_none());
    assert!(!none || std::env::var_os("NOTEBRACE_NEED_SCREEN").is_none(), "there is no display to test with");
    let none = none || std::env::var_os("NOTEBRACE_NO_SCREEN").is_some();
    if none {
        eprintln!("Left out: there is no screen to draw on.");
    }
    none
}

/// For the app that `command` is or starts: a settings folder, and to stay behind the other windows.
pub fn prepare(command: &mut Command, home: &Path) {
    command.env("NOTEBRACE_HOME", home).env("NOTEBRACE_BACKGROUND", "1");
    // No names for those who debug graphics: Wine crashes now and then when it is given one.
    command.env("WGPU_DEBUG", "0");
}

pub fn command(home: &Path, args: &[&Path]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_notebrace-app"));
    command.args(args).stdin(Stdio::null());
    prepare(&mut command, home);
    command
}

impl App {
    pub fn start(home: &Path, args: &[&Path]) -> App {
        Self::from(command(home, args), home)
    }

    /// The app that `command` starts.
    pub fn from(mut command: Command, home: &Path) -> App {
        let process = command.spawn().unwrap();
        let client = launch::wait(home, PATIENCE).expect("the app answers");
        App { process, client }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Value {
        self.client.call(method, params).unwrap_or_else(|e| panic!("{method}: {e}"))
    }

    pub fn state(&mut self) -> Value {
        self.call("state", json!({}))
    }

    /// Runs a command of the app.
    pub fn run(&mut self, command: &str, args: Value) {
        self.call("command", json!({"id": command, "args": args}));
    }

    /// Asks for the state until it is as it should be, and returns it.
    pub fn until(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + PATIENCE;
        loop {
            let state = self.state();
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < end, "{what}: {state}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn text(&mut self) -> String {
        self.call("text", json!({}))["text"].as_str().unwrap().to_owned()
    }

    pub fn ended(mut self) {
        let end = Instant::now() + PATIENCE;
        while self.process.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "the app did not quit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn quit(mut self) {
        self.call("quit", json!({}));
        self.ended();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The program under a second name in a folder of its own, where a test may take it away.
pub fn second_program() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let program = folder.path().join(format!("notebrace-app{}", std::env::consts::EXE_SUFFIX));
    std::fs::hard_link(env!("CARGO_BIN_EXE_notebrace-app"), &program).unwrap();
    (folder, program)
}

pub fn file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = canonical(dir).unwrap().join(name);
    std::fs::write(&path, text).unwrap();
    path
}
