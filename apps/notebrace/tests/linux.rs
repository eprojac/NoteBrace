//! The real app among the programs of a Linux desktop. Scripts stand in for those, so nothing has to be
//! installed, and what the app asks of them can be read.
#![cfg(target_os = "linux")]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{App, PATIENCE, command, file, no_screen, second_program};
use notebrace_files::canonical;
use serde_json::{Value, json};

/// A folder with programs that are found before those of the computer, and no bus to ask the desktop on.
struct Desktop(tempfile::TempDir);

impl Desktop {
    fn new() -> Desktop {
        Desktop(tempfile::tempdir().unwrap())
    }

    /// Adds a program that writes down what it was started with and then runs one script after the other,
    /// one each time.
    fn program(&self, name: &str, scripts: &[&str]) {
        for (n, script) in scripts.iter().enumerate() {
            std::fs::write(self.0.path().join(format!("{name}.{}", n + 1)), script).unwrap();
        }
        let path = self.0.path().join(name);
        let count = "n=0; while read -r line; do n=$((n + 1)); done < \"$0.calls\"";
        // Without the quotes, line breaks become blanks.
        std::fs::write(&path, format!("#!/bin/sh\nset -f\necho $* >> \"$0.calls\"\n{count}\n. \"$0.$n\"\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// What `name` was started with, a line each time.
    fn calls(&self, name: &str) -> Vec<String> {
        let all = std::fs::read_to_string(self.0.path().join(format!("{name}.calls"))).unwrap_or_default();
        all.lines().map(str::to_owned).collect()
    }

    fn command(&self, home: &Path, args: &[&Path]) -> Command {
        let mut command = command(home, args);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders = [self.0.path().to_path_buf()].into_iter().chain(std::env::split_paths(&path));
        command.env("PATH", std::env::join_paths(folders).unwrap()).env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/none");
        command
    }
}

/// On a computer without a driver for its graphics.
fn without_graphics(command: &mut Command) -> &mut Command {
    for variable in ["VK_ICD_FILENAMES", "VK_DRIVER_FILES", "LIBGL_DRIVERS_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES"] {
        command.env(variable, "/none");
    }
    command
}

/// The exit code and what was printed as an error.
fn failure(command: &mut Command) -> (Option<i32>, String) {
    let out = command.output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn files_are_chosen_in_the_dialogs_of_the_desktop() {
    if no_screen() {
        return;
    }
    let (home, work, desktop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), Desktop::new());
    let (one, two) = (file(work.path(), "one.txt", "1"), file(work.path(), "two.txt", "2"));
    let folder = canonical(work.path()).unwrap();
    let (note, saved) = (folder.join("note"), folder.join("three"));
    let say = |text: String| format!("printf '%s\\n' '{text}'");
    let decided = folder.join("decided");
    let declines = format!("while ! [ -e '{}' ]; do sleep 0.05; done; sleep 0.5; exit 1", decided.display());
    desktop.program(
        "zenity",
        &[
            &say(note.display().to_string()),
            &say(format!("{}|{}", one.display(), two.display())),
            &say(saved.display().to_string()),
            // Somebody who decides against it when the test says so.
            &declines,
            &say(folder.display().to_string()),
        ],
    );
    let mut app = App::from(desktop.command(home.path(), &[]), home.path());
    app.run("file.saveAs", json!({}));
    app.until("the new text has a name", |s| s["tabs"][0]["path"] == json!(note));
    app.run("file.open", json!({}));
    let state = app.until("both files are open", |s| s["tabs"].as_array().is_some_and(|t| t.len() == 3));
    assert_eq!((&state["tabs"][1]["path"], &state["tabs"][2]["path"]), (&json!(one), &json!(two)));

    app.run("file.saveAs", json!({}));
    app.until("the file has its new name", |s| s["tabs"][2]["path"] == json!(saved));
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), "2");

    // One dialog at a time.
    app.run("file.saveAs", json!({}));
    app.run("file.openFolder", json!({}));
    app.until("the question is on the screen", |_| desktop.calls("zenity").len() == 4);
    assert_eq!(app.state()["folders"], json!([]));
    std::fs::write(decided, "").unwrap();
    app.until("the folder is open", |s| s["folders"] == json!([folder]));
    assert_eq!(app.state()["tabs"][2]["path"], json!(saved), "nothing was saved anywhere else");
    app.quit();
    let calls = desktop.calls("zenity");
    let asks = ["--filename untitled.txt", "--multiple", "--save --confirm-overwrite --filename two.txt", "--filename three", "--directory"];
    assert!(calls.len() == asks.len() && calls.iter().zip(asks).all(|(call, part)| call.contains(part)), "{calls:#?}");
}

#[test]
fn the_window_is_as_dark_as_the_desktop() {
    if no_screen() {
        return;
    }
    for (answer, dark) in [("echo \"'prefer-dark'\"", true), ("sleep 0.5; echo \"'prefer-dark'\"", true), ("echo \"'default'\"", false)] {
        let (home, desktop) = (tempfile::tempdir().unwrap(), Desktop::new());
        let script = format!("case \"$*\" in *color-scheme) {answer};; *) exit 1;; esac");
        desktop.program("gsettings", &[script.as_str(); 20]);
        let mut app = App::from(desktop.command(home.path(), &[]), home.path());
        let picture = home.path().join("window.png");
        let end = Instant::now() + PATIENCE;
        let mut is_dark = || {
            app.call("screenshot", json!({"path": picture}));
            let image = image::open(&picture).unwrap().to_luma8();
            image.get_pixel(image.width() / 2, image.height() / 2).0[0] < 128
        };
        while is_dark() != dark {
            assert!(Instant::now() < end, "{answer}");
        }
        app.quit();
    }
}

#[test]
fn a_file_is_shown_in_the_file_manager() {
    if no_screen() {
        return;
    }
    let (home, work, desktop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), Desktop::new());
    let note = file(work.path(), "note.txt", "");
    desktop.program("dbus-send", &["exit 0"]);
    let mut app = App::from(desktop.command(home.path(), &[&note]), home.path());
    app.run("file.reveal", json!({}));
    let end = Instant::now() + PATIENCE;
    while desktop.calls("dbus-send").is_empty() {
        assert!(Instant::now() < end, "nobody was asked to show it");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(desktop.calls("dbus-send")[0].contains("note.txt"));
    assert_eq!(app.state()["message"], Value::Null);
    app.quit();
}

#[test]
fn a_start_from_the_desktop_brings_the_token_that_lets_the_window_to_the_front() {
    if no_screen() {
        return;
    }
    let (home, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let note = file(work.path(), "note.txt", "");
    let mut app = App::start(home.path(), &[]);
    // X11 has no use for it, and the file opens all the same.
    let status = command(home.path(), &[&note]).env("XDG_ACTIVATION_TOKEN", "from the desktop").status().unwrap();
    assert!(status.success());
    assert_eq!(app.state()["tabs"][0]["path"], json!(note));
    app.quit();
}

#[test]
fn a_window_that_was_on_a_screen_that_is_gone_comes_back_to_one_that_is_there() {
    if no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("Session")).unwrap();
    let place = json!({"x": -5000.0, "y": -3000.0, "width": 700.0, "height": 500.0});
    let list = json!({"windows": [{"slot": "window-1", "place": place}]});
    std::fs::write(home.path().join("Session/windows.json"), list.to_string()).unwrap();
    let mut app = App::start(home.path(), &[]);
    let state = app.until("it can be reached", |s| s["place"]["x"].as_f64() >= Some(0.0));
    assert_eq!((&state["place"]["width"], &state["place"]["height"]), (&json!(700.0), &json!(500.0)));
    app.quit();
}

#[test]
fn without_a_driver_for_the_graphics_it_says_what_to_install() {
    if no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let start = |desktop: &Desktop| desktop.command(home.path(), &[]);
    let advice = "sudo apt install mesa-vulkan-drivers";

    let desktop = Desktop::new();
    desktop.program("zenity", &["exit 0"]);
    let (code, errors) = failure(without_graphics(&mut start(&desktop)));
    assert_eq!((code, errors.matches(advice).count()), (Some(1), 1), "{errors}");
    assert_eq!(errors.matches("trying again with OpenGL").count(), 1, "{errors}");
    assert!(desktop.calls("zenity").is_empty(), "a script is not bothered with a dialog");

    // Whoever started it from a menu sees a dialog, or a notice where there are no dialogs. Nothing is
    // tried again for somebody who chose the graphics.
    let chosen = |command: &mut Command| {
        without_graphics(command).env_remove("NOTEBRACE_BACKGROUND").env("WGPU_BACKEND", "vulkan").env("WGPU_POWER_PREF", "low");
        failure(command)
    };
    let (code, errors) = chosen(&mut start(&desktop));
    assert_eq!((code, errors.matches("trying again").count()), (Some(1), 0), "{errors}");
    assert!(desktop.calls("zenity")[0].contains("--error") && desktop.calls("zenity").len() == 1);

    let plain = Desktop::new();
    plain.program("notify-send", &["exit 0"]);
    let (code, _) = chosen(start(&plain).env("PATH", plain.0.path()));
    assert_eq!(code, Some(1));
    assert!(plain.calls("notify-send").concat().contains("could not open its window"));
}

#[test]
fn a_program_that_was_replaced_while_it_ran_is_not_started_over() {
    if no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let (_folder, program) = second_program();
    let mut command = Command::new(&program);
    common::prepare(&mut command, home.path());
    let app = without_graphics(&mut command).stdin(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    std::fs::remove_file(&program).unwrap();
    let out = app.wait_with_output().unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1));
    assert!(errors.contains("the app could not be started over") && errors.contains("mesa-vulkan-drivers"), "{errors}");
}

#[test]
fn without_a_screen_or_a_settings_folder_it_says_so_and_ends() {
    let work = tempfile::tempdir().unwrap();
    let no_folder = file(work.path(), "a file", "");
    let (code, errors) = failure(command(&no_folder, &[]).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("WAYLAND_SOCKET"));
    assert_eq!(code, Some(1));
    for part in ["the settings folder cannot be made", "the window could not be opened"] {
        assert!(errors.contains(part), "{errors}");
    }
    assert!(!errors.contains("apt install"), "a driver would not help: {errors}");
}
