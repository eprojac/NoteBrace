//! The real app where only Windows has something to ask of it.
#![cfg(windows)]

mod common;

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[test]
fn the_folder_it_was_started_in_can_be_deleted_while_it_runs() {
    if common::no_screen() {
        return;
    }
    let (home, start) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut command = common::command(home.path(), &[]);
    command.current_dir(start.path());
    let app = common::App::from(command, home.path());
    std::fs::remove_dir(start.path()).unwrap();
    app.quit();
}

#[test]
fn the_installer_may_take_the_command_out_of_the_path_also_when_it_is_not_there() {
    // Nobody has the new folder of a test in the PATH, so it stays as it is.
    let (_folder, program) = common::second_program();
    let out = Command::new(program).arg("--remove-from-path").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "The command notebrace is gone");
}

/// When DirectX cannot open the window, the app starts over with OpenGL, in the folder it was started in.
/// GitHub's computers have no OpenGL that draws either, so there the second try ends with the message. Where
/// OpenGL draws, the first try opens the window with it, and there is nothing to see.
#[test]
fn a_window_that_directx_cannot_open_is_tried_again_with_opengl() {
    if common::no_screen() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let mut command = common::command(home.path(), &[]);
    // A shader compiler that is nowhere: DirectX does not start.
    let system = std::env::var("SystemRoot").unwrap();
    command.env("WGPU_DX12_COMPILER", "dxc").env("PATH", format!(r"{system}\System32")).stderr(Stdio::piped());
    let mut first = command.spawn().unwrap();
    // The second one prints to the same place, which is closed when both have ended.
    let mut stream = first.stderr.take().unwrap();
    let said = std::thread::spawn(move || {
        let mut text = String::new();
        _ = stream.read_to_string(&mut text);
        text
    });
    let Some(ended) = ended(&mut first, Duration::from_secs(30)) else {
        first.kill().unwrap();
        eprintln!("left out: the window opened all the same");
        return;
    };
    let errors = said.join().unwrap();
    assert!(ended.success(), "the first one hands over: {errors}");
    assert_eq!(errors.matches("trying again with OpenGL").count(), 1, "{errors}");
    // The first one writes it in its log too, but only the one that gives up says it as the app.
    let gave_up = errors.lines().any(|line| line.starts_with("notebrace: the window could not be opened"));
    assert!(gave_up, "the second one says why: {errors}");
}

/// How `app` ended, or `None` when it still runs after `time`.
fn ended(app: &mut Child, time: Duration) -> Option<ExitStatus> {
    let end = Instant::now() + time;
    while Instant::now() < end {
        if let Some(status) = app.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}
