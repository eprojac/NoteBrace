//! Running a short helper process with a time limit, and ending a whole process group.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use web_time::{Duration, Instant};

/// Why a helper process gave no result.
#[derive(Debug, PartialEq)]
pub(crate) enum RunError {
    NotStarted(String),
    Timeout,
    TooMuchOutput,
}

#[derive(Debug)]
pub(crate) struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs a command to its end. It gets its own process group, which is ended when the time is up or
/// when it writes more than `limit` bytes.
pub(crate) fn run(mut command: Command, input: &[u8], timeout: Duration, limit: usize) -> Result<Output, RunError> {
    let deadline = Instant::now() + timeout;
    command.stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    own_group(&mut command);
    let mut child = command.spawn().map_err(|error| RunError::NotStarted(error.to_string()))?;
    let (sender, results) = mpsc::channel();
    read_all(child.stdout.take(), limit, Stream::Output, sender.clone());
    read_all(child.stderr.take(), limit, Stream::Errors, sender);
    if let Some(mut pipe) = child.stdin.take() {
        let input = input.to_vec();
        // In a thread of its own: a process that does not read would hold up the limit of time. One that
        // ends without reading its input is judged by its exit code.
        std::thread::spawn(move || _ = pipe.write_all(&input));
    }
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    for _ in [Stream::Output, Stream::Errors] {
        match results.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((_, None)) => {
                end(&mut child);
                return Err(RunError::TooMuchOutput);
            }
            Ok((Stream::Output, Some(bytes))) => stdout = bytes,
            Ok((Stream::Errors, Some(bytes))) => stderr = bytes,
            Err(_) => {
                end(&mut child);
                return Err(RunError::Timeout);
            }
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Output { success: status.success(), stdout, stderr }),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
            // Out of time, or the system does not say how it ended.
            Ok(None) | Err(_) => {
                end(&mut child);
                return Err(RunError::Timeout);
            }
        }
    }
}

enum Stream {
    Output,
    Errors,
}

/// Sends what comes out of a pipe once it ends, or nothing when that is more than `limit` bytes.
fn read_all(pipe: Option<impl Read + Send + 'static>, limit: usize, stream: Stream, sender: mpsc::Sender<(Stream, Option<Vec<u8>>)>) {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        _ = pipe.map(|pipe| pipe.take(limit as u64 + 1).read_to_end(&mut bytes));
        _ = sender.send((stream, (bytes.len() <= limit).then_some(bytes)));
    });
}

fn end(child: &mut Child) {
    signal_group(child.id(), "KILL");
    _ = child.kill();
    _ = child.wait();
}

/// Whether the file can be started and is what it says.
pub(crate) fn is_program(path: &Path) -> bool {
    path.is_file() && may_run(path) && !(cfg!(target_os = "macos") && STAND_INS.stands_for_nothing(path))
}

#[cfg(unix)]
fn may_run(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0)
}

#[cfg(not(unix))]
fn may_run(_: &Path) -> bool {
    true
}

/// The programs for developers that come with a Mac. Without the tools they stand for they only open a
/// window that offers to install them.
struct StandIns<'p> {
    /// Where they are.
    folder: &'p str,
    /// Where the small package puts the tools.
    tools: &'p str,
    /// Says where they are otherwise, and fails when there are none.
    select: &'p str,
    /// How long that may take.
    patience: Duration,
}

const STAND_INS: StandIns = StandIns {
    folder: "/usr/bin",
    tools: "/Library/Developer/CommandLineTools/usr/bin",
    select: "/usr/bin/xcode-select",
    patience: Duration::from_secs(2),
};

impl StandIns<'_> {
    fn stands_for_nothing(&self, path: &Path) -> bool {
        let Ok(name) = path.strip_prefix(self.folder) else { return false };
        let mut select = Command::new(self.select);
        select.arg("-p");
        !Path::new(self.tools).join(name).exists() && !run(select, b"", self.patience, 4096).is_ok_and(|output| output.success)
    }
}

/// Makes the command the leader of a process group of its own. On Windows it also gets no window: the
/// editor has no console to share, so every helper would open one for a moment.
pub(crate) fn own_group(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    // A browser page starts no programs.
    #[cfg(not(any(unix, windows)))]
    let _ = command;
}

/// A program that comes with Windows, by its full path: a file of the same name elsewhere is not
/// taken for it.
#[cfg(windows)]
pub(crate) fn system_program(name: &str) -> std::path::PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&windows).join("System32").join(name)
}

/// Sends a signal ("TERM", "KILL") to every process of the group that `leader` started. Windows has no
/// polite way to ask a program without a window, so there both end them.
#[cfg(windows)]
pub(crate) fn signal_group(leader: u32, _signal: &str) {
    let mut command = Command::new(system_program("taskkill.exe"));
    command.args(["/T", "/F", "/PID", &leader.to_string()]);
    own_group(&mut command);
    _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Sends a signal ("TERM", "KILL") to every process of the group that `leader` started. With the `kill`
/// of the shell, because not every system has `/bin/kill`, and in the one form that every shell reads.
#[cfg(not(windows))]
pub(crate) fn signal_group(leader: u32, signal: &str) {
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", &format!("kill -s {signal} -- -{leader}")]);
    _ = shell.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_program_that_does_not_read_is_ended_in_time() {
        let started = Instant::now();
        assert_eq!(run(sh("sleep 30"), &vec![b'a'; 1 << 20], SECOND / 5, 1000).unwrap_err(), RunError::Timeout);
        assert!(started.elapsed() < 10 * SECOND);
    }

    #[test]
    fn both_streams_and_the_result_come_back() {
        let out = run(sh("cat; echo oops >&2; exit 3"), b"hello", 10 * SECOND, 1000).unwrap();
        assert_eq!((out.success, out.stdout.as_slice(), out.stderr.as_slice()), (false, b"hello".as_slice(), b"oops\n".as_slice()));
    }

    #[test]
    fn a_process_that_takes_too_long_is_ended_with_its_children() {
        let started = Instant::now();
        assert_eq!(run(sh("sleep 60 & sleep 60"), b"", SECOND / 4, 1000).unwrap_err(), RunError::Timeout);
        assert_eq!(run(sh("exec >&- 2>&-; sleep 60"), b"", SECOND / 4, 1000).unwrap_err(), RunError::Timeout);
        assert!(started.elapsed() < 10 * SECOND);
    }

    #[test]
    fn endless_output_is_cut_off() {
        assert_eq!(run(sh("yes"), b"", 20 * SECOND, 100_000).unwrap_err(), RunError::TooMuchOutput);
    }

    /// Starting one without its tool opens a window.
    #[test]
    fn a_stand_in_of_a_mac_is_a_program_once_the_tools_are_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
        std::fs::create_dir(path("tools")).unwrap();
        std::fs::write(path("tools/git"), "").unwrap();
        crate::util::write_script(Path::new(&path("chosen")), "#!/bin/sh\n[ \"$*\" = -p ]\n");
        crate::util::write_script(Path::new(&path("none")), "#!/bin/sh\nexit 2\n");
        let stands_for_nothing = |select: &str, name: &str| {
            let (folder, tools, select) = (path("bin"), path("tools"), path(select));
            // A script may take seconds to start while every test runs at once.
            StandIns { folder: &folder, tools: &tools, select: &select, patience: 30 * SECOND }.stands_for_nothing(Path::new(&path(name)))
        };
        assert!(stands_for_nothing("none", "bin/rustfmt"));
        assert!(stands_for_nothing("gone", "bin/rustfmt"), "nobody says that there are tools");
        assert!(!stands_for_nothing("none", "bin/git"), "the small package has this one");
        assert!(!stands_for_nothing("chosen", "bin/rustfmt"), "they are in another place");
        assert!(!stands_for_nothing("none", "other/rustfmt"), "what is elsewhere is no stand-in");
    }

    #[test]
    fn what_is_no_program_is_not_started() {
        for path in ["/no/such/program", "/"] {
            assert!(matches!(run(Command::new(path), b"", SECOND, 10), Err(RunError::NotStarted(_))), "{path}");
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn cmd(line: &str) -> Command {
        let mut command = Command::new(system_program("cmd.exe"));
        std::os::windows::process::CommandExt::raw_arg(&mut command, format!("/D /S /C \"{line}\""));
        command
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn both_streams_and_the_result_come_back() {
        let out = run(cmd("findstr x& echo oops>&2& exit 3"), b"a\r\nx\r\n", 30 * SECOND, 1000).unwrap();
        assert_eq!((out.success, out.stdout.as_slice(), out.stderr.as_slice()), (false, b"x\r\n".as_slice(), b"oops\r\n".as_slice()));
    }

    #[test]
    fn a_process_that_takes_too_long_or_says_too_much_is_ended() {
        let started = Instant::now();
        assert_eq!(run(cmd("for /L %i in (0,0,1) do @rem"), b"", SECOND, 1000).unwrap_err(), RunError::Timeout);
        assert_eq!(run(cmd("for /L %i in (0,0,1) do @echo more"), b"", 60 * SECOND, 1000).unwrap_err(), RunError::TooMuchOutput);
        assert!(started.elapsed() < 60 * SECOND);
    }

    #[test]
    fn what_is_no_program_is_not_started() {
        assert!(matches!(run(Command::new("no-such-program"), b"", SECOND, 10), Err(RunError::NotStarted(_))));
    }
}
