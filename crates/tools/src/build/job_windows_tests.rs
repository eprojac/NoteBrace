//! Builds through `cmd.exe`, and programs that are started directly.

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;

use super::super::{Task, builtin, variables};
use super::*;

/// Names a file that [`a_program_that_takes_long`] keeps open.
const HELD: &str = "NOTEBRACE_TEST_HELD";

fn recipe(shell: &str, run: &[&str]) -> Recipe {
    Recipe { shell: shell.into(), run: run.iter().map(|part| part.to_string()).collect(), ..Default::default() }
}

fn begin(system: &Recipe, vars: &BTreeMap<String, String>) -> Job {
    start(system, None, vars, Arc::new(|| {})).unwrap()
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
        assert!(started.elapsed() < Duration::from_secs(60), "the build never ended: {text}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn run(system: &Recipe, vars: &BTreeMap<String, String>) -> (String, Option<i32>) {
    match finish(&mut begin(system, vars)) {
        (text, Event::Finished { code, .. }) => (text, code),
        (text, end) => panic!("{end:?}: {text}"),
    }
}

/// A folder with a blank and a letter outside of ASCII in its name, and a file in it.
fn place() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("my w\u{f6}rk");
    std::fs::create_dir(&folder).unwrap();
    (dir, folder)
}

#[test]
fn quotes_reach_the_shell_as_they_are_written() {
    let (_dir, folder) = place();
    let file = folder.join("it's 5% ^a & b.txt");
    std::fs::write(&file, "inside\r\n").unwrap();
    let vars = variables(Some(&file), None, None);
    let line = "type $file && type \"$file_folder\\$file_name\" && echo it's $file_name&& echo \"$file_stem\" \\$x && exit 3";
    let (text, code) = run(&recipe(line, &[]), &vars);
    assert_eq!(text, "inside\ninside\nit's \"it's 5% ^a & b.txt\"\n\"it's 5% ^a & b\" $x \n");
    assert_eq!(code, Some(3));
    let job = begin(&recipe("type $file_name", &[]), &vars);
    assert_eq!((job.command_line(), job.start_in()), ("type \"it's 5% ^a & b.txt\"", folder.as_path()));
}

#[test]
fn programs_are_looked_for_in_the_order_the_system_gives() {
    assert_eq!(startable(".JS;.CMD;.PY;.Exe"), [".cmd", ".exe"]);
    assert_eq!(startable(""), STARTABLE);
    assert_eq!(startable(".py;.vbs"), STARTABLE);
}

#[test]
fn a_command_runs_in_its_folder_with_its_environment() {
    let (_dir, folder) = place();
    let mut system = recipe("cd&& echo %NOTE%", &[]);
    system.env = [("NOTE".to_string(), "in ${folder}".to_string())].into();
    let (text, code) = run(&system, &variables(None, Some(&folder), None));
    assert_eq!(text, format!("{0}\nin {0}\n", folder.display()));
    assert_eq!(code, Some(0));
}

/// Not a test: what the next one starts, as this program.
#[test]
#[ignore = "only runs when another test starts it"]
fn a_program_that_shows_its_words() {
    println!("{:?}", std::env::args().skip_while(|word| word != "words:").collect::<Vec<_>>());
}

#[test]
fn a_path_with_backslashes_stays_one_argument() {
    let (_dir, folder) = place();
    let file = folder.join("a b.txt");
    let vars = variables(Some(&file), Some(Path::new(r"C:\")), None);
    let me = std::env::current_exe().unwrap();
    let start = format!("\"{}\" --ignored --exact --nocapture build::job::tests::a_program_that_shows_its_words words:", me.display());
    let line = format!(r#"{start} $folder "$folder" $file_folder\$file_name "$file_folder\${{file_stem}}.o" end"#);
    let (text, code) = run(&recipe(&line, &[]), &vars);
    let (file, object) = (file.display().to_string(), file.with_extension("o").display().to_string());
    let words = format!("{:?}", ["words:", r"C:\", r"C:\", &file, &object, "end"]);
    assert!(text.contains(&words) && code == Some(0), "{words}: {text}");
}

#[test]
fn a_tool_is_found_by_its_bare_name_whatever_its_ending() {
    let (_dir, folder) = place();
    let tools = folder.join("node_modules/.bin");
    std::fs::create_dir_all(&tools).unwrap();
    // As npm makes them: a script for other systems, and the one for this.
    std::fs::write(tools.join("tool"), "#!/bin/sh\n").unwrap();
    std::fs::write(tools.join("tool.js"), "").unwrap();
    std::fs::write(tools.join("tool.cmd"), "@echo tool [%1] [%2]\r\n@exit /b 4\r\n").unwrap();
    std::fs::write(folder.join("own.bat"), "@echo own\r\n").unwrap();
    let vars = variables(None, Some(&folder), None);
    let mut system = recipe("", &["tool", "a b", "c&d"]);
    system.env = [("PATH".to_string(), "${folder}/node_modules/.bin;$PATH".to_string())].into();
    assert_eq!(run(&system, &vars), ("tool [\"a b\"] [\"c&d\"]\n".to_string(), Some(4)));
    for name in ["./own", "own.bat", ".\\own.bat"] {
        let here = Recipe { env: [("PATH".to_string(), "$folder;$PATH".to_string())].into(), ..recipe("", &[name]) };
        assert_eq!(run(&here, &vars), ("own\n".to_string(), Some(0)), "{name}");
    }
    let (_, end) = finish(&mut begin(&recipe("", &["no-such-tool"]), &vars));
    let Event::Failed(why) = end else { panic!("{end:?}") };
    assert_eq!(why, "\"no-such-tool\" was not found. Is it installed, and is its folder in your PATH?");
}

#[test]
fn programs_of_the_system_start_by_name() {
    let vars = variables(None, Some(&std::env::temp_dir()), None);
    assert_eq!(run(&recipe("", &["cmd", "/C", "exit", "7"]), &vars).1, Some(7));
}

#[test]
fn a_task_without_a_command_runs_the_main_one() {
    let mut system = recipe("echo main", &[]);
    system.tasks = vec![Task { name: "Same".into(), ..Default::default() }];
    let vars = variables(None, Some(&std::env::temp_dir()), None);
    let mut job = start(&system, Some(0), &vars, Arc::new(|| {})).unwrap();
    assert_eq!(finish(&mut job).0, "main\n");
}

/// Not a test: what the next ones start, as this program, and end.
#[test]
#[ignore = "only runs when another test starts it"]
fn a_program_that_takes_long() {
    let Some(path) = std::env::var_os(HELD) else { return };
    let _held = OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(path).unwrap();
    println!("ready");
    std::thread::sleep(Duration::from_secs(100));
}

/// A build that starts this program through the shell, once the program holds its file.
fn long_build(folder: &Path) -> (Job, PathBuf) {
    let held = folder.join("held");
    let line =
        format!("\"{}\" --ignored --exact --nocapture build::job::tests::a_program_that_takes_long", std::env::current_exe().unwrap().display());
    let system = Recipe { env: [(HELD.to_string(), held.to_string_lossy().into_owned())].into(), ..recipe(&line, &[]) };
    let mut job = begin(&system, &variables(None, Some(folder), None));
    let mut text = String::new();
    let started = Instant::now();
    while !text.contains("ready") {
        for event in job.poll() {
            let Event::Output(more) = event else { panic!("{event:?}: {text}") };
            text.push_str(&more);
        }
        assert!(started.elapsed() < Duration::from_secs(60), "it did not start: {text}");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(OpenOptions::new().read(true).open(&held).is_err(), "nobody holds the file");
    (job, held)
}

fn is_let_go(held: &Path) -> bool {
    (0..1000).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        OpenOptions::new().read(true).open(held).is_ok()
    })
}

#[test]
fn stopping_a_build_ends_what_the_shell_started() {
    let (_dir, folder) = place();
    let (mut job, held) = long_build(&folder);
    let started = Instant::now();
    job.kill();
    let (_, end) = finish(&mut job);
    assert!(matches!(end, Event::Finished { killed: true, .. }), "{end:?}");
    assert!(is_let_go(&held));
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn dropping_a_build_ends_it_too() {
    let (_dir, folder) = place();
    let (job, held) = long_build(&folder);
    drop(job);
    assert!(is_let_go(&held));
}

#[test]
fn a_single_c_file_is_made_and_started() {
    let (_dir, folder) = place();
    let file = folder.join("my test.c");
    let c = builtin().iter().find(|system| system.name == "C, single file").unwrap();
    let vars = variables(Some(&file), None, None);
    std::fs::write(&file, "#include <stdio.h>\nint main(void) { puts(\"it runs\"); }\n").unwrap();
    if let (_, Event::Failed(_)) = finish(&mut begin(c, &vars)) {
        // No compiler on this computer; another program takes the place of what it would make.
        std::fs::copy(system_program("cmd.exe"), file.with_extension("exe")).unwrap();
        assert_eq!(run(&recipe("cd&& \"$file_folder/$file_stem.exe\" /D /C echo it runs", &[]), &vars).0.lines().last(), Some("it runs"));
        return;
    }
    let mut job = start(c, Some(0), &vars, Arc::new(|| {})).unwrap();
    assert_eq!(finish(&mut job).0, "it runs\n");
}
