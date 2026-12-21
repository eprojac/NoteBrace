//! Starting a server and ending it with everything it started.

use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::find::Program;

/// A process that ends with everything it started when this is dropped.
pub(crate) struct Process {
    pub child: Child,
}

impl Drop for Process {
    fn drop(&mut self) {
        // Windows cannot say any more what a process that has ended had started. Elsewhere its number is
        // still that of the group: if anybody waited for its end, then only just now.
        if cfg!(unix) || matches!(self.child.try_wait(), Ok(None)) {
            kill_group(self.child.id());
        }
        // Where no other program can be started any more, the one that kills cannot be either.
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

/// Starts `program` in `root`, as the leader of a process group of its own. Without a folder it gets
/// one where it finds nothing of the user's.
pub(crate) fn start(program: &Program, root: Option<&Path>) -> std::io::Result<Process> {
    let mut command = Command::new(&program.path);
    command.args(&program.args).current_dir(root.map_or_else(std::env::temp_dir, Path::to_path_buf)).env("PATH", &program.folders);
    if cfg!(windows) {
        // Servers that are command files would look for their own programs in the project first.
        command.env("NoDefaultCurrentDirectoryInExePath", "1");
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    own_group(&mut command);
    Ok(Process { child: command.spawn()? })
}

/// Ends the process and all it started. Its number must still be its own.
pub(crate) fn kill_group(leader: u32) {
    // Both programs are a part of every system. Mostly an error means that nobody is left.
    _ = killer(leader).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// The shell has a `kill` of its own. Not every system has one in a file, and those that do read the
/// number of a group in different ways.
#[cfg(unix)]
fn killer(leader: u32) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &format!("kill -s KILL -- -{leader}")]);
    command
}

/// A browser page starts no programs, so there is nothing to end.
#[cfg(not(any(unix, windows)))]
fn killer(_leader: u32) -> Command {
    Command::new("kill")
}

#[cfg(not(any(unix, windows)))]
fn own_group(_command: &mut Command) {}

#[cfg(windows)]
fn killer(leader: u32) -> Command {
    let mut command = Command::new("taskkill");
    command.args(["/T", "/F", "/PID", &leader.to_string()]);
    own_group(&mut command);
    command
}

/// Makes the program the leader of a process group of its own.
#[cfg(unix)]
fn own_group(command: &mut Command) {
    std::os::unix::process::CommandExt::process_group(command, 0);
}

/// Windows knows by itself who started whom. But it would open a console window for a program that
/// writes text.
#[cfg(windows)]
fn own_group(command: &mut Command) {
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use web_time::{Duration, Instant};

    /// Says something and lives on for a while, as does another one it has started.
    fn two() -> Command {
        let (program, arguments) = if cfg!(windows) {
            ("cmd", ["/C", "start /B ping -n 30 127.0.0.1 & echo x & ping -n 30 127.0.0.1"])
        } else {
            ("/bin/sh", ["-c", "sleep 30 & echo; sleep 30; true"])
        };
        let mut command = Command::new(program);
        command.args(arguments);
        command
    }

    #[test]
    fn the_whole_group_ends() {
        let mut command = two();
        own_group(&mut command);
        let mut process = Process { child: command.stdout(Stdio::piped()).spawn().unwrap() };
        let mut output = process.child.stdout.take().unwrap();
        output.read_exact(&mut [0]).unwrap();
        let started = Instant::now();
        drop(process);
        // It comes to an end only when the last of them is gone.
        output.read_to_end(&mut Vec::new()).unwrap();
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    }
}
