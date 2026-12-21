//! A computer on which no thread can be started any more. Only Linux counts threads where it limits the
//! processes of a user.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::Arc;

use notebrace_servers::{Installed, Own, Server, State};

const INSIDE: &str = "NOTEBRACE_TEST_WITHOUT_THREADS";

#[test]
fn it_is_told_when_no_thread_can_be_started() {
    if std::env::var_os(INSIDE).is_none() {
        // This test once more, under a limit that is reached already. Shells have two names for it.
        let line = "ulimit -u 0 2>/dev/null || ulimit -p 0; exec \"$0\" --exact it_is_told_when_no_thread_can_be_started --nocapture";
        let result = Command::new("/bin/sh").args(["-c", line]).arg(std::env::current_exe().unwrap()).env(INSIDE, "1").status();
        return assert!(result.unwrap().success());
    }
    if std::thread::Builder::new().spawn(|| {}).is_ok() {
        return eprintln!("NOT RUN: this user has no limits");
    }
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("rust-analyzer");
    std::fs::write(&program, "").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let found = Installed::look(&[dir.path().into()], &[], &Own::new());
    let server = Server::start(found.of("rust").unwrap(), None, Arc::new(|| {}));
    let State::Ended(why) = server.state() else { panic!("nothing can have started") };
    assert!(why.starts_with("rust-analyzer could not be started: "), "{why}");
}
