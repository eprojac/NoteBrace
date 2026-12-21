//! Running one build.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf, is_separator};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::output::Output;
use super::quotes::Quote;
use super::vars::{Part, expand, parts};
use super::{Recipe, path};
use crate::Wake;
#[cfg(windows)]
use crate::process::system_program;
use crate::process::{own_group, signal_group};

/// How much output one build may hand over.
const MAX_OUTPUT: usize = 16_000_000;
/// How long a killed command may take to end by itself.
const TERM_TIME: Duration = Duration::from_millis(500);
/// How long the output may stay open after the command has ended. Whatever still writes then was
/// left behind by it and is ended.
const DRAIN_TIME: Duration = Duration::from_secs(1);

/// What happened since the last [`Job::poll`].
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// More text. Standard output and standard error in the order they were written.
    Output(String),
    /// The command has ended. `code` is `None` when a signal ended it.
    Finished { code: Option<i32>, seconds: f64, killed: bool },
    /// The command could not be started; the text says why.
    Failed(String),
}

/// A running build. Dropping it ends the command and everything the command started.
pub struct Job {
    shared: Arc<Shared>,
    control: mpsc::Sender<Control>,
    command_line: String,
    start_in: PathBuf,
}

enum Control {
    Kill,
    OutputEnded,
}

struct Shared {
    output: Mutex<Output>,
    end: Mutex<Option<Event>>,
    group: Mutex<Group>,
    wake: Wake,
}

/// The process group of the command.
#[derive(Default)]
struct Group {
    /// Its leader, from the start of the command until everything in the group is done with.
    leader: Option<u32>,
    killed: bool,
}

impl Shared {
    fn finish(&self, event: Event) {
        lock(&self.output).close();
        *lock(&self.end) = Some(event);
        (self.wake)();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything needed to start the command, worked out before the thread starts.
struct Plan {
    /// The program with its arguments, or a line for the shell.
    program: Vec<String>,
    shell: bool,
    /// Values the shell line refers to.
    arguments: Vec<(String, String)>,
    env: BTreeMap<String, String>,
    vars: BTreeMap<String, String>,
    start_in: PathBuf,
}

/// Starts a build, or one of its tasks. Comes back at once; `wake` is called when there is
/// something to [`Job::poll`]. The error is a message for the user.
pub fn start(system: &Recipe, task: Option<usize>, vars: &BTreeMap<String, String>, wake: Wake) -> Result<Job, String> {
    let (run, shell) = match task {
        Some(index) => {
            let task = system.tasks.get(index).ok_or_else(|| format!("\"{}\" has no task number {}.", system.name, index + 1))?;
            if is_empty(&task.run, &task.shell) { (&system.run, &system.shell) } else { (&task.run, &task.shell) }
        }
        None => (&system.run, &system.shell),
    };
    if is_empty(run, shell) {
        return Err(format!("\"{}\" does not say what to run.", system.name));
    }
    let vars = with_found_folders(system, vars);
    let (plan, command_line) = plan(system, run, shell, &vars)?;
    let start_in = plan.start_in.clone();
    let shared = Arc::new(Shared { output: Mutex::new(Output::new(MAX_OUTPUT)), end: Mutex::default(), group: Mutex::default(), wake });
    let (control, orders) = mpsc::channel();
    let (background, reader) = (shared.clone(), control.clone());
    let work = move || {
        let event = carry_out(plan, &background, &orders, reader);
        background.finish(event);
    };
    std::thread::Builder::new().name("build".into()).spawn(work).map_err(|error| format!("The build could not be started: {error}"))?;
    Ok(Job { shared, control, command_line, start_in })
}

impl Job {
    /// What happened since the last call, oldest first.
    pub fn poll(&mut self) -> Vec<Event> {
        // The end is looked at first: when it is there, all output is in as well.
        let end = lock(&self.shared.end).take();
        let text = lock(&self.shared.output).take();
        let output = (!text.is_empty()).then_some(Event::Output(text));
        output.into_iter().chain(end).collect()
    }

    /// Ends the command and everything it started. The `Finished` event follows.
    pub fn kill(&mut self) {
        lock(&self.shared.group).killed = true;
        _ = self.control.send(Control::Kill);
    }

    /// The command as it is run, for the user to read.
    pub fn command_line(&self) -> &str {
        &self.command_line
    }

    pub fn start_in(&self) -> &Path {
        &self.start_in
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // Done right here and not in the thread: the program may be about to end.
        let mut group = lock(&self.shared.group);
        group.killed = true;
        if let Some(leader) = group.leader {
            signal_group(leader, "KILL");
        }
        drop(group);
        _ = self.control.send(Control::Kill);
    }
}

fn is_empty(run: &[String], shell: &str) -> bool {
    shell.trim().is_empty() && run.iter().all(|part| part.trim().is_empty())
}

/// Adds `build_folder` and `build_top`, the folders where one of the system's files is.
fn with_found_folders(system: &Recipe, vars: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut vars = vars.clone();
    let path = |name: &str| vars.get(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some((nearest, outermost)) = super::choose::locate(&system.files, path("file").as_deref(), path("folder").as_deref()) {
        vars.insert("build_folder".to_string(), nearest.to_string_lossy().into_owned());
        vars.insert("build_top".to_string(), outermost.to_string_lossy().into_owned());
    }
    vars
}

fn plan(system: &Recipe, run: &[String], shell: &str, vars: &BTreeMap<String, String>) -> Result<(Plan, String), String> {
    let mut arguments = Vec::new();
    let in_shell = !shell.trim().is_empty();
    let (program, command_line) = if in_shell {
        // The shell of Windows does not read `\$`, so there it ends here.
        let (pieces, missing) = parts(shell, vars, cfg!(not(windows)));
        refuse_missing(&missing)?;
        let (line, shown) = shell_line(&pieces, &mut arguments);
        (vec![line], shown)
    } else {
        let mut program = Vec::new();
        for argument in run {
            refuse_missing(&parts(argument, vars, false).1)?;
            program.push(expand(argument, vars));
        }
        let line = program.iter().map(|argument| quoted(argument)).collect::<Vec<_>>().join(" ");
        (program, line)
    };
    let default = "${build_folder:${file_folder:${folder:${project_folder}}}}";
    let start_in = expand(if system.start_in.trim().is_empty() { default } else { &system.start_in }, vars);
    let mut start_in = match start_in.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(is_separator) => {
            std::env::home_dir().unwrap_or_default().join(rest.trim_start_matches(is_separator))
        }
        _ => PathBuf::from(start_in),
    };
    if start_in.is_relative() {
        let base = ["folder", "file_folder", "project_folder"].iter().find_map(|name| vars.get(*name)).filter(|base| !base.is_empty());
        let base = base.map(PathBuf::from).or_else(std::env::home_dir).unwrap_or_default();
        start_in = if start_in.as_os_str().is_empty() { base } else { base.join(start_in) };
    }
    if !start_in.is_dir() {
        return Err(format!("The working folder {} does not exist.", start_in.display()));
    }
    Ok((Plan { program, shell: in_shell, arguments, env: system.env.clone(), vars: vars.clone(), start_in }, command_line))
}

fn refuse_missing(missing: &[String]) -> Result<(), String> {
    match missing.first() {
        None => Ok(()),
        // An extension or a file name may well be empty; the file itself may not.
        Some(name) if name == "file_ending" || name == "user_folder" => Ok(()),
        Some(name) if name.starts_with("file") => Err("This build needs a file. Save the text first.".to_string()),
        Some(name) if name.starts_with("project") => Err("This build needs a project. Open one first.".to_string()),
        Some(_) => Err("This build needs a folder. Open one first.".to_string()),
    }
}

/// An argument as it would be typed in a shell.
fn quoted(argument: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./=:,+@%^".contains(c) || is_separator(c);
    if !argument.is_empty() && argument.chars().all(plain) {
        argument.to_string()
    } else if cfg!(windows) {
        format!("\"{argument}\"")
    } else {
        format!("'{}'", argument.replace('\'', "'\\''"))
    }
}

/// The line the shell gets. Values are not written into it but handed over in the environment, so a
/// file name with quotes, spaces or `$(...)` in it stays a file name. The second line is the same
/// with the values in it, for the user to read.
fn shell_line(pieces: &[Part], arguments: &mut Vec<(String, String)>) -> (String, String) {
    let mut line = String::new();
    let mut shown = String::new();
    let mut reader = super::quotes::Reader::new(cfg!(windows));
    for piece in pieces {
        match piece {
            Part::Text(text) => {
                shown.push_str(text);
                line.push_str(text);
                reader.read(text);
            }
            Part::Value(value) => {
                let name = format!("NOTEBRACE_ARG_{}", arguments.len() + 1);
                let reference = if cfg!(windows) { format!("%{name}%") } else { format!("${{{name}}}") };
                let quote = reader.value();
                if cfg!(windows) && quote == Quote::None {
                    // Programs on Windows read `\"` as a quote, as in `$folder\$file_name`, and `\\"` as both.
                    let slashes = line.len() - line.trim_end_matches('\\').len();
                    line.push_str(&"\\".repeat(slashes));
                }
                match quote {
                    Quote::None => line.extend(["\"", &reference, "\""]),
                    Quote::Single => line.extend(["'\"", &reference, "\"'"]),
                    Quote::Double => line.push_str(&reference),
                }
                shown.push_str(&if quote == Quote::None { quoted(value) } else { value.clone() });
                // The same after `C:\`, where the closing quote would follow.
                let end = if cfg!(windows) && value.ends_with('\\') { "\\" } else { "" };
                arguments.push((name, format!("{value}{end}")));
            }
        }
    }
    (line, shown)
}

/// The whole life of the command, on the thread of the job.
fn carry_out(plan: Plan, shared: &Arc<Shared>, orders: &mpsc::Receiver<Control>, reader: mpsc::Sender<Control>) -> Event {
    let path = path::search_path();
    let started = Instant::now();
    let (output, mut child) = {
        // Held while starting, so that a job dropped right now still finds its process.
        let mut group = lock(&shared.group);
        if group.killed {
            return Event::Finished { code: None, seconds: 0.0, killed: true };
        }
        match launch(&plan, path) {
            Ok((output, child)) => {
                group.leader = Some(child.id());
                (output, child)
            }
            Err(error) => return Event::Failed(why_not_started(&plan, &error)),
        }
    };
    // The thread itself keeps one sender, so the channel stays open while it waits.
    let _open = reader.clone();
    read(output, shared.clone(), reader);
    let code = wait(&mut child, orders);
    let killed = {
        let mut group = lock(&shared.group);
        group.leader = None;
        group.killed
    };
    Event::Finished { code, seconds: started.elapsed().as_secs_f64(), killed }
}

/// Starts the command. Its output ends when the last process that has the other side of the pipe ends;
/// the one here is closed on the way out.
fn launch(plan: &Plan, path: OsString) -> std::io::Result<(std::io::PipeReader, Child)> {
    // What `$NAME` in the settings may refer to: the build variables and the environment.
    let mut known: BTreeMap<String, String> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    known.insert("PATH".to_string(), path.to_string_lossy().into_owned());
    known.extend(plan.vars.clone());
    let own: Vec<(&String, String)> = plan.env.iter().map(|(name, value)| (name, expand(value, &known))).collect();
    let is_path = |name: &str| name == "PATH" || cfg!(windows) && name.eq_ignore_ascii_case("PATH");
    let path = own.iter().find(|(name, _)| is_path(name)).map_or(path, |(_, value)| value.into());
    let (first, arguments) = plan.program.split_first().map_or(("", &[][..]), |(first, rest)| (first.as_str(), rest));
    let mut command = if plan.shell { shell(first) } else { Command::new(program(first, &plan.start_in, &path)) };
    command.args(arguments).current_dir(&plan.start_in).envs(plan.arguments.iter().map(|(name, value)| (name, value)));
    command.env("PATH", path).env("TERM", "dumb");
    // Python keeps what it prints to a pipe until it ends, and Windows gives it another encoding.
    command.env("PYTHONUNBUFFERED", "1").env("PYTHONUTF8", "1").envs(own);
    let (output, input) = std::io::pipe()?;
    command.stdin(Stdio::null()).stdout(input.try_clone()?).stderr(input);
    own_group(&mut command);
    Ok((output, command.spawn()?))
}

#[cfg(not(windows))]
fn shell(line: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", line]);
    command
}

/// `cmd.exe` takes everything between the first and the last quote as its line, and knows no way to
/// write a quote inside of it: the line goes in as it is. It prints in the old encoding its console had
/// when it was started, so the first one changes that and starts another for the line. The line comes to
/// it in a variable that is filled in (`!...!`) after everything else in the first one's own was understood.
#[cfg(windows)]
fn shell(line: &str) -> Command {
    let mut command = Command::new(system_program("cmd.exe"));
    let start =
        r#"/D /V:ON /S /C "%SystemRoot%\System32\chcp.com 65001 >nul 2>&1 & %SystemRoot%\System32\cmd.exe /D /V:OFF /S /C "!NOTEBRACE_LINE!"""#;
    std::os::windows::process::CommandExt::raw_arg(&mut command, start);
    command.env("NOTEBRACE_LINE", line);
    command
}

/// The system finds the program in the `PATH` by itself.
#[cfg(not(windows))]
fn program(name: &str, _: &Path, _: &OsStr) -> PathBuf {
    name.into()
}

/// The endings of programs that can be started without a shell.
#[cfg(windows)]
const STARTABLE: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];

/// These endings in the order of the variable `PATHEXT`, which also lists scripts that only a shell can start.
#[cfg(windows)]
fn startable(order: &str) -> Vec<&'static str> {
    let order = order.to_lowercase();
    let listed: Vec<&str> = order.split(';').filter_map(|ending| STARTABLE.into_iter().find(|own| *own == ending)).collect();
    if listed.is_empty() { STARTABLE.to_vec() } else { listed }
}

/// The file that the name of a program stands for. Windows itself finds only `.exe` files in the
/// `PATH`, and tools such as npm are `.cmd` files.
#[cfg(windows)]
fn program(name: &str, start_in: &Path, path: &OsStr) -> PathBuf {
    let mut endings = startable(&std::env::var("PATHEXT").unwrap_or_default());
    if STARTABLE.iter().any(|ending| name.to_lowercase().ends_with(ending)) {
        endings.insert(0, "");
    }
    let find = |folder: &Path| endings.iter().map(|ending| folder.join(format!("{name}{ending}"))).find(|file| file.is_file());
    if name.contains(is_separator) {
        let file = find(start_in).unwrap_or_else(|| start_in.join(name));
        return std::path::absolute(&file).unwrap_or(file);
    }
    std::env::split_paths(path).filter(|folder| folder.is_absolute()).find_map(|folder| find(&folder)).unwrap_or_else(|| name.into())
}

fn why_not_started(plan: &Plan, error: &std::io::Error) -> String {
    let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
    let program = if plan.shell { shell } else { plan.program.first().map_or("", String::as_str) };
    let place = if cfg!(windows) { "your PATH" } else { "the PATH of your login shell" };
    match error.kind() {
        std::io::ErrorKind::NotFound if program.contains('/') && plan.start_in.join(program).exists() => {
            format!("\"{program}\" could not be started: the program named in its first line was not found.")
        }
        std::io::ErrorKind::NotFound => format!("\"{program}\" was not found. Is it installed, and is its folder in {place}?"),
        std::io::ErrorKind::PermissionDenied => format!("\"{program}\" may not be run: it is not an executable file."),
        _ => format!("\"{program}\" could not be started: {error}"),
    }
}

fn read(mut output: impl Read + Send + 'static, shared: Arc<Shared>, done: mpsc::Sender<Control>) {
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 << 10];
        loop {
            let length = match output.read(&mut buffer) {
                Ok(0) => break,
                Ok(length) => length,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let (news, closed) = {
                let mut output = lock(&shared.output);
                (output.push(buffer.get(..length).unwrap_or_default()), output.is_closed())
            };
            if news {
                (shared.wake)();
            }
            if closed {
                break;
            }
        }
        _ = done.send(Control::OutputEnded);
    });
}

/// Waits until the command and its output have ended, and ends them when told to.
fn wait(child: &mut Child, orders: &mpsc::Receiver<Control>) -> Option<i32> {
    let leader = child.id();
    let mut status = None;
    let mut ended_at: Option<Instant> = None;
    let mut output_ended = false;
    // When the polite request to stop was sent, and whether the other one was.
    let mut asked: Option<Instant> = None;
    let mut forced = false;
    let mut pause = Duration::from_millis(50);
    let mut eager = Duration::from_millis(1);
    loop {
        match orders.recv_timeout(pause) {
            Ok(Control::Kill) if asked.is_none() => {
                asked = Some(Instant::now());
                signal_group(leader, "TERM");
            }
            Ok(Control::OutputEnded) => output_ended = true,
            Ok(Control::Kill) | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
        if ended_at.is_none() {
            match child.try_wait() {
                Ok(None) => {}
                // It has ended, or the system does not know it any more.
                ended => {
                    status = ended.ok().flatten().and_then(|found| found.code());
                    ended_at = Some(Instant::now());
                }
            }
        }
        if !forced && asked.is_some_and(|at| at.elapsed() >= TERM_TIME || (ended_at.is_some() && output_ended)) {
            // Also when the leader is gone: one of the others may have ignored the request. They all get
            // the time to clean up, unless nobody is left to write anything.
            forced = true;
            signal_group(leader, "KILL");
        }
        if let Some(at) = ended_at {
            if output_ended {
                break;
            }
            if at.elapsed() >= DRAIN_TIME {
                signal_group(leader, "KILL");
                break;
            }
        }
        pause = match (ended_at.or(asked), output_ended) {
            (Some(_), _) => Duration::from_millis(10),
            // A command closes its output when it ends, so look soon, then less and less often.
            (None, true) => {
                eager = (eager * 2).min(Duration::from_millis(50));
                eager
            }
            (None, false) => Duration::from_millis(50),
        };
    }
    status
}

#[cfg(all(test, windows))]
#[path = "job_windows_tests.rs"]
mod tests;

#[cfg(all(test, unix))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::{builtin, variables};
    use super::*;

    fn quiet() -> Wake {
        Arc::new(|| {})
    }

    fn shell(line: &str) -> Recipe {
        Recipe { name: "test".into(), shell: line.into(), ..Default::default() }
    }

    fn in_folder(folder: &Path) -> BTreeMap<String, String> {
        variables(None, Some(folder), None)
    }

    /// Polls to the end: all text, and the last event.
    fn finish(job: &mut Job) -> (String, Event) {
        let started = Instant::now();
        let mut text = String::new();
        loop {
            for event in job.poll() {
                match event {
                    Event::Output(more) => text.push_str(&more),
                    end => return (text, end),
                }
            }
            assert!(started.elapsed() < Duration::from_secs(30), "the build never ended: {text}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn run_line(line: &str) -> (String, Event) {
        let dir = tempfile::tempdir().unwrap();
        finish(&mut start(&shell(line), None, &in_folder(dir.path()), quiet()).unwrap())
    }

    fn is_running(pid: &str) -> bool {
        Command::new("/bin/kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
    }

    fn gone(pid: &str) -> bool {
        (0..300).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            !is_running(pid)
        })
    }

    #[test]
    fn both_streams_arrive_in_the_order_they_were_written() {
        let (text, end) = run_line("for i in 1 2 3 4 5; do echo out$i; echo err$i >&2; done; printf 'é\\033[31mred\\033[0m'; exit 3");
        assert_eq!(text, "out1\nerr1\nout2\nerr2\nout3\nerr3\nout4\nerr4\nout5\nerr5\néred");
        let Event::Finished { code: Some(3), seconds, killed: false } = end else { panic!("{end:?}") };
        assert!((0.0..30.0).contains(&seconds));
        let long = "0123456789".repeat(40_000);
        assert_eq!(run_line("i=0; while [ $i -lt 40000 ]; do printf 0123456789; i=$((i+1)); done").0, long, "one long line without an end");
    }

    #[test]
    fn a_command_runs_in_its_folder_with_its_environment() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let mut system = shell("pwd; echo \"$NOTE\"; case $PATH in /my/bin:*/bin*) echo path ok;; esac");
        system.env = [("NOTE".into(), "in ${folder}".into()), ("PATH".into(), "/my/bin:$PATH".into())].into();
        let mut job = start(&system, None, &in_folder(&folder), quiet()).unwrap();
        assert_eq!(job.start_in(), folder);
        assert_eq!(finish(&mut job).0, format!("{0}\nin {0}\npath ok\n", folder.display()));
    }

    #[test]
    fn a_file_name_can_never_run_as_a_command() {
        let dir = tempfile::tempdir().unwrap();
        // With two blanks in a row, which would show that it was split into words.
        let name = "a $(touch hacked)  `touch hacked` 'b' \"c\" ;touch hacked; $HOME *.txt";
        let file = dir.path().join(name);
        std::fs::write(&file, "").unwrap();
        let vars = variables(Some(&file), None, None);
        let line = "ls $file_name; ls \"$file_name\"; ls '$file_name'; echo \"$(ls \"$file_name\")\"; echo \"`ls $file_name`\"; printf '%s\\n' \"a\\\"$file_name\"; echo \\$HOME";
        let mut job = start(&shell(line), None, &vars, quiet()).unwrap();
        assert!(job.command_line().starts_with("ls 'a $(touch hacked)"), "{}", job.command_line());
        let (text, _) = finish(&mut job);
        assert_eq!(text.lines().take(5).collect::<Vec<_>>(), [name; 5]);
        assert!(text.ends_with(&format!("a\"{name}\n$HOME\n")), "{text}");
        assert!(!dir.path().join("hacked").exists());
        let direct = Recipe { run: vec!["printf".into(), "%s|".into(), "$file_name".into(), "${file_ending}".into()], ..Default::default() };
        let mut job = start(&direct, None, &vars, quiet()).unwrap();
        assert!(job.command_line().starts_with("printf '%s|' 'a $(touch"));
        assert_eq!(finish(&mut job).0, format!("{name}|txt|"));
    }

    #[test]
    fn killing_ends_the_whole_tree_even_when_it_ignores_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let line = "sh -c 'trap \"\" TERM; echo $$; while :; do sleep 0.1; done' & sleep 100 & echo $!; wait";
        let mut job = start(&shell(line), None, &in_folder(dir.path()), quiet()).unwrap();
        let mut text = String::new();
        while text.lines().count() < 2 {
            text.extend(job.poll().into_iter().filter_map(|e| if let Event::Output(t) = e { Some(t) } else { None }));
            std::thread::sleep(Duration::from_millis(2));
        }
        job.kill();
        let (_, end) = finish(&mut job);
        assert!(matches!(end, Event::Finished { killed: true, code: None, .. }), "{end:?}");
        for pid in text.lines() {
            assert!(gone(pid), "{pid} is still running");
        }
    }

    #[test]
    fn a_stopped_command_may_clean_up_even_when_its_parent_ends_first() {
        let dir = tempfile::tempdir().unwrap();
        // The shell in front ends at once; the one it started needs a moment.
        let line = "sh -c 'trap \"sleep 0.1; touch cleaned; exit\" TERM; echo ready; while :; do sleep 0.01; done' & wait";
        let mut job = start(&shell(line), None, &in_folder(dir.path()), quiet()).unwrap();
        while job.poll().is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        job.kill();
        assert!(matches!(finish(&mut job).1, Event::Finished { killed: true, .. }));
        assert!(dir.path().join("cleaned").exists());
    }

    #[test]
    fn a_silent_descendant_that_ignores_the_request_is_ended_too() {
        let dir = tempfile::tempdir().unwrap();
        let line = "sh -c 'trap \"\" TERM; echo $$ > pid; exec >/dev/null 2>&1; while :; do sleep 0.1; done' & wait";
        let mut job = start(&shell(line), None, &in_folder(dir.path()), quiet()).unwrap();
        let pid = loop {
            if let Some(pid) = std::fs::read_to_string(dir.path().join("pid")).ok().filter(|pid| pid.ends_with('\n')) {
                break pid;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        job.kill();
        finish(&mut job);
        assert!(gone(pid.trim()));
    }

    #[test]
    fn dropping_a_job_ends_the_whole_tree() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = start(&shell("sleep 100 & echo $!; sleep 100"), None, &in_folder(dir.path()), quiet()).unwrap();
        let pid = loop {
            if let Some(Event::Output(text)) = job.poll().into_iter().next() {
                break text.trim().to_string();
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(is_running(&pid));
        drop(job);
        assert!(gone(&pid));
    }

    #[test]
    fn a_job_dropped_at_once_never_runs_on() {
        let dir = tempfile::tempdir().unwrap();
        for _ in 0..5 {
            drop(start(&shell("sleep 0.4; touch ran"), None, &in_folder(dir.path()), quiet()).unwrap());
        }
        std::thread::sleep(Duration::from_millis(800));
        assert!(!dir.path().join("ran").exists());
    }

    #[test]
    fn a_command_that_closes_its_output_early_is_waited_for() {
        let (text, end) = run_line("echo started; exec >&- 2>&-; sleep 0.5; exit 3");
        assert_eq!(text, "started\n");
        assert!(matches!(end, Event::Finished { code: Some(3), seconds, killed: false } if seconds >= 0.5), "{end:?}");
    }

    #[test]
    fn processes_left_behind_do_not_keep_the_build_open() {
        let started = Instant::now();
        let (text, end) = run_line("sleep 100 & echo $!");
        assert!(matches!(end, Event::Finished { code: Some(0), killed: false, .. }));
        assert!(started.elapsed() < Duration::from_secs(20));
        assert!(gone(text.trim()));
    }

    #[test]
    fn endless_output_stays_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = start(&shell("yes 'a line of output' | head -c 60000000; echo; echo the end"), None, &in_folder(dir.path()), quiet()).unwrap();
        let (text, _) = finish(&mut job);
        assert!(text.len() < MAX_OUTPUT * 5 / 4, "{}", text.len());
        assert!(text.contains("left out]") && text.ends_with("\nthe end\n"));
    }

    #[test]
    fn the_owner_is_woken_for_output_and_for_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let mut job =
            start(&shell("echo a; echo b"), None, &in_folder(dir.path()), Arc::new(move || _ = count.fetch_add(1, Ordering::SeqCst))).unwrap();
        while woken.load(Ordering::SeqCst) < 2 {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(finish(&mut job).0, "a\nb\n");
        assert!(job.poll().is_empty());
    }

    #[test]
    fn what_cannot_run_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let vars = in_folder(dir.path());
        let error = |system: &Recipe, task| start(system, task, &vars, quiet()).err().unwrap();
        assert!(error(&Recipe::default(), None).contains("does not say what to run"));
        assert!(error(&shell("x"), Some(3)).contains("task number 4"));
        assert!(error(&shell("cat $file"), None).contains("Save the text first"));
        let nothing_open = start(&shell("ls $folder"), None, &variables(None, None, None), quiet());
        assert!(nothing_open.err().unwrap().contains("needs a folder"));
        assert!(error(&Recipe { run: vec!["$project".into()], ..Default::default() }, None).contains("project"));
        assert!(error(&Recipe { start_in: "/no/such".into(), ..shell("x") }, None).contains("/no/such does not exist"));
        let missing = Recipe { run: vec!["no-such-program-here".into()], ..Default::default() };
        let (_, end) = finish(&mut start(&missing, None, &vars, quiet()).unwrap());
        let Event::Failed(message) = end else { panic!("{end:?}") };
        assert!(message.contains("\"no-such-program-here\" was not found"));
        crate::util::write_script(&dir.path().join("script"), "#!/no/such/interpreter\n");
        let too_long = "x".repeat(3_000_000);
        for (run, part) in [
            (vec!["./script"], "in its first line"),
            (vec!["."], "not an executable file"),
            (vec!["echo", &too_long], "\"echo\" could not be started: "),
        ] {
            let system = Recipe { run: run.into_iter().map(String::from).collect(), ..Default::default() };
            let (_, end) = finish(&mut start(&system, None, &vars, quiet()).unwrap());
            assert!(matches!(&end, Event::Failed(message) if message.contains(part)), "{end:?}");
        }
    }

    #[test]
    fn a_build_runs_in_the_folder_that_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(folder.join("with blank/é")).unwrap();
        let file = folder.join("with blank/a.txt");
        let project = folder.join("x.notebrace-project");
        let place = |own: &str, file: Option<&Path>, open: Option<&Path>, project: Option<&Path>| {
            let system = Recipe { start_in: own.into(), ..shell("pwd") };
            let mut job = start(&system, None, &variables(file, open, project), quiet()).unwrap();
            let (text, _) = finish(&mut job);
            assert_eq!(Path::new(text.trim_end()), job.start_in());
            job.start_in().to_path_buf()
        };
        assert_eq!(place("", Some(&file), Some(&folder), None), folder.join("with blank"));
        assert_eq!(place("", None, Some(&folder), None), folder);
        assert_eq!(place("", None, None, Some(&project)), folder);
        assert_eq!(place("$file_folder/é", Some(&file), None, None), folder.join("with blank/é"));
        assert_eq!(place("with blank", Some(&file), Some(&folder), None), folder.join("with blank"));
        let error = start(&Recipe { start_in: "~/no such folder".into(), ..shell("pwd") }, None, &in_folder(&folder), quiet()).err().unwrap();
        let home = std::env::home_dir().unwrap();
        assert_eq!(error, format!("The working folder {} does not exist.", home.join("no such folder").display()));
    }

    /// Says what it was given, one piece for each time it is asked, and then that it broke.
    struct Pieces(Vec<std::io::Result<&'static str>>);

    impl Read for Pieces {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let piece = if self.0.is_empty() { Err(std::io::Error::other("broken")) } else { self.0.remove(0) };
            piece.map(|text| text.as_bytes().read(buffer).unwrap())
        }
    }

    /// What is read from `output` by the time that the reader says it is done.
    fn read_to_the_end(output: impl Read + Send + 'static, shared: &Arc<Shared>) -> String {
        let (sender, orders) = mpsc::channel();
        read(output, shared.clone(), sender);
        assert!(matches!(orders.recv_timeout(Duration::from_secs(20)), Ok(Control::OutputEnded)));
        lock(&shared.output).take()
    }

    fn shared() -> Arc<Shared> {
        Arc::new(Shared { output: Mutex::new(Output::new(MAX_OUTPUT)), end: Mutex::default(), group: Mutex::default(), wake: quiet() })
    }

    #[test]
    fn output_goes_on_after_an_interruption_and_ends_when_it_breaks() {
        let interrupted = std::io::Error::from(std::io::ErrorKind::Interrupted);
        assert_eq!(read_to_the_end(Pieces(vec![Ok("one "), Err(interrupted), Ok("two")]), &shared()), "one two");
    }

    #[test]
    fn a_process_that_was_left_behind_is_not_listened_to_for_ever() {
        let shared = shared();
        shared.finish(Event::Finished { code: Some(0), seconds: 0.0, killed: false });
        assert_eq!(read_to_the_end(std::io::repeat(b'x'), &shared), "");
    }

    #[test]
    fn a_variant_without_a_command_runs_the_main_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut system = shell("echo main");
        system.tasks = vec![
            super::super::Task { name: "Same".into(), ..Default::default() },
            super::super::Task { name: "Own".into(), run: vec!["echo".into(), "own".into()], ..Default::default() },
        ];
        let vars = in_folder(dir.path());
        assert_eq!(finish(&mut start(&system, Some(0), &vars, quiet()).unwrap()).0, "main\n");
        assert_eq!(finish(&mut start(&system, Some(1), &vars, quiet()).unwrap()).0, "own\n");
    }

    #[test]
    fn a_project_command_runs_where_its_file_is() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let source = folder.join("src/deep");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(folder.join("Makefile"), "all:\n\t@echo made in $(CURDIR)\n\t@false\n").unwrap();
        let file = source.join("a.c");
        std::fs::write(&file, "").unwrap();
        let make = builtin().iter().find(|s| s.name == "Make").unwrap();
        let mut job = start(make, None, &variables(Some(&file), Some(&folder), None), quiet()).unwrap();
        assert_eq!((job.start_in(), job.command_line()), (folder.as_path(), "make"));
        let (text, end) = finish(&mut job);
        if matches!(&end, Event::Failed(why) if why.contains("was not found")) {
            return; // No Make on this machine.
        }
        assert!(text.contains(&format!("made in {}", folder.display())), "{text}");
        assert!(matches!(end, Event::Finished { code: Some(2), .. }), "{end:?}");
    }

    #[test]
    fn a_c_file_is_compiled_and_its_error_found() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let file = folder.join("my test.c");
        let c = builtin().iter().find(|s| s.name == "C, single file").unwrap();
        let vars = variables(Some(&file), None, None);
        std::fs::write(&file, "int main(void) {\n  return x;\n}\n").unwrap();
        let mut job = start(c, None, &vars, quiet()).unwrap();
        let (text, end) = finish(&mut job);
        if matches!(end, Event::Failed(_)) {
            return; // No C compiler on this machine.
        }
        let found = super::super::problems(c, &text, job.start_in());
        assert_eq!((found[0].path.as_path(), found[0].line, found[0].column), (file.as_path(), 2, 10), "{text}");
        std::fs::write(&file, "#include <stdio.h>\nint main(void) { puts(\"it runs\"); }\n").unwrap();
        let (text, end) = finish(&mut start(c, Some(0), &vars, quiet()).unwrap());
        assert_eq!(text, "it runs\n");
        assert!(matches!(end, Event::Finished { code: Some(0), .. }));
    }
}
