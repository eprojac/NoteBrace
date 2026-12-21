//! Finding files, lines and messages in what a build printed.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use regex::{Captures, Regex};

use super::Recipe;
use crate::util::{leading_space, slice};

/// At most this many problems are collected from one output.
const MAX_PROBLEMS: usize = 10_000;
/// Only the start of a longer line is looked at.
const MAX_LINE: usize = 4096;
/// How far above the working folder a relative path is looked for.
const MAX_ABOVE: usize = 8;

/// A place in a file that a build complained about. Line and column count from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
    /// The line of the output that names the place, counted from 0.
    pub output_line: usize,
}

/// The problems in the output of a build, in the order they were printed.
///
/// `problem_pattern` is tried on every line. Its groups are, by number, 1 file, 2 line, 3 column, 4
/// message; or they are named `file`, `line`, `column` and `message`, with a number behind the name
/// when a pattern has alternatives (`file2`). A match without a line number only says which file the
/// next lines are about.
///
/// `detail_pattern` is tried on the lines in between and has one of two jobs:
///
/// * Groups `line`, `column`, `message` (1, 2, 3): a place in the file named last.
/// * Only a group `message`, `summary` or `ending`: the text for places that have none of their own. A
///   `message` stands right above its places, as `rustc` prints it, and places without one (notes) are
///   left out. An `ending` follows them, like the last line of a Python traceback. A `summary` may do
///   both, as in the output of Node.
///
/// A line that matches without any of these groups may stand between a message and its places.
///
/// The same message for the same place is listed once, also when a tool repeats it in a summary.
/// Relative paths are looked for in the working folder and then in the folders above it, because
/// tools print them from the top of a project.
pub fn problems(system: &Recipe, output: &str, start_in: &Path) -> Vec<Problem> {
    let Some(problem_pattern) = compile(&system.problem_pattern) else { return Vec::new() };
    let places = Groups::new(&problem_pattern, true);
    let detail_pattern = compile(&system.detail_pattern);
    let more = detail_pattern.as_ref().map(|regex| (regex, Groups::new(regex, false)));
    let only_below = more.as_ref().is_some_and(|(_, groups)| groups.line.is_empty() && !groups.message.is_empty());
    let mut found = Finder { resolver: Resolver::new(system, start_in), problems: Vec::new() };
    // The file named last, the message whose places may follow, and places that wait for theirs.
    let mut file = String::new();
    let mut above: Option<(String, usize)> = None;
    let mut waiting: Vec<usize> = Vec::new();
    let mut place_at = 0;

    let lines: Vec<&str> = output.lines().map(|line| slice(line, 0..line.floor_char_boundary(MAX_LINE))).collect();
    for (index, line) in lines.iter().copied().enumerate() {
        if found.problems.len() >= MAX_PROBLEMS {
            break;
        }
        if let Some(captures) = problem_pattern.captures(line)
            && let Some(name) = pick(&captures, &places.file)
        {
            if name != file {
                file = name.to_string();
            }
            let Some(at) = number(&captures, &places.line) else { continue };
            if is_made_up(name) {
                continue;
            }
            place_at = index;
            end_message(&mut above, line);
            if leading_space(line).is_empty() {
                waiting.clear();
            }
            let column = number(&captures, &places.column).unwrap_or(1);
            let own = pick(&captures, &places.message).map(str::to_string);
            let next = || line.trim_end().ends_with(':').then(|| lines.iter().skip(index + 1).find(|l| !l.trim().is_empty())).flatten();
            let message = own.or_else(|| above.as_ref().map(|(text, _)| text.clone())).or_else(|| next().map(|l| l.trim().to_string()));
            match message {
                Some(message) => found.add(&file, at, column, &message, index),
                None if only_below => {}
                None => {
                    waiting.push(found.problems.len());
                    found.add(&file, at, column, line.trim(), index);
                }
            }
            continue;
        }
        if let Some((regex, groups)) = &more
            && let Some(captures) = regex.captures(line)
        {
            if let Some(at) = number(&captures, &groups.line) {
                if !file.is_empty() {
                    let message = pick(&captures, &groups.message).unwrap_or(line.trim());
                    found.add(&file, at, number(&captures, &groups.column).unwrap_or(1), message, index);
                }
                continue;
            }
            let summary = pick(&captures, &groups.summary);
            let ending = pick(&captures, &groups.ending);
            if let Some(text) = ending.or(summary).or_else(|| pick(&captures, &groups.message)) {
                if ending.or(summary).is_some() {
                    for at in waiting.drain(..) {
                        let Some(problem) = found.problems.get_mut(at) else { continue };
                        problem.message = text.trim().to_string();
                    }
                }
                above = ending.is_none().then(|| (text.trim().to_string(), leading_space(line).len()));
            }
            continue;
        }
        // Right below a place the tool shows the source line, which may start at the left edge, too.
        let is_source = index == place_at + 1 || line.trim().bytes().all(|b| matches!(b, b'^' | b'~'));
        if !is_source && leading_space(line).is_empty() {
            waiting.clear();
        }
        end_message(&mut above, line);
        found.resolver.follow_make(line);
    }
    let mut seen = HashSet::new();
    found.problems.retain(|p| seen.insert((p.path.clone(), p.line, p.column, p.message.clone())));
    found.problems
}

/// A message stands for the places below it until something else starts at its level.
fn end_message(above: &mut Option<(String, usize)>, line: &str) {
    if !line.trim().is_empty() && above.as_ref().is_some_and(|(_, indent)| leading_space(line).len() <= *indent) {
        *above = None;
    }
}

/// Names such as `<string>` and `<frozen runpy>` in Python, and the sources of the Rust library, which
/// are only on the machine that built it.
fn is_made_up(name: &str) -> bool {
    name.starts_with('<') && name.ends_with('>') || name.starts_with("/rustc/")
}

fn compile(pattern: &str) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    Regex::new(pattern).inspect_err(|error| log::warn!("build pattern: {error}")).ok()
}

/// Which groups of a pattern hold what.
#[derive(Default)]
struct Groups {
    file: Vec<usize>,
    line: Vec<usize>,
    column: Vec<usize>,
    message: Vec<usize>,
    summary: Vec<usize>,
    ending: Vec<usize>,
}

impl Groups {
    fn new(regex: &Regex, with_file: bool) -> Groups {
        let mut groups = Groups::default();
        let mut named = false;
        for (index, name) in regex.capture_names().enumerate() {
            let Some(name) = name else { continue };
            named = true;
            match name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_') {
                "file" => groups.file.push(index),
                "line" => groups.line.push(index),
                "column" => groups.column.push(index),
                "message" => groups.message.push(index),
                "summary" => groups.summary.push(index),
                "ending" => groups.ending.push(index),
                _ => {}
            }
        }
        if !named {
            let first = usize::from(with_file);
            if with_file {
                groups.file.push(1);
            }
            groups.line.push(first + 1);
            groups.column.push(first + 2);
            groups.message.push(first + 3);
        }
        groups
    }
}

/// The text of the first group that took part in the match.
fn pick<'a>(captures: &Captures<'a>, groups: &[usize]) -> Option<&'a str> {
    groups.iter().find_map(|group| captures.get(*group)).map(|m| m.as_str().trim()).filter(|text| !text.is_empty())
}

fn number(captures: &Captures, groups: &[usize]) -> Option<usize> {
    pick(captures, groups)?.parse().ok()
}

struct Finder {
    resolver: Resolver,
    problems: Vec<Problem>,
}

impl Finder {
    fn add(&mut self, file: &str, line: usize, column: usize, message: &str, output_line: usize) {
        let path = self.resolver.resolve(file);
        self.problems.push(Problem { path, line: line.max(1), column: column.max(1), message: message.to_string(), output_line });
    }
}

/// Turns printed names into paths.
struct Resolver {
    start_in: PathBuf,
    /// Where relative names are tried, in this order.
    bases: Vec<PathBuf>,
    /// Folders that `make` or `ninja` says it has entered.
    entered: Vec<PathBuf>,
    known: HashMap<String, PathBuf>,
}

impl Resolver {
    fn new(system: &Recipe, start_in: &Path) -> Resolver {
        let above = || start_in.ancestors().take(MAX_ABOVE);
        let mut bases: Vec<PathBuf> = above().map(Path::to_path_buf).collect();
        // Cargo prints paths from the folder with the lock file, also when it runs in a member.
        if system.files.iter().any(|name| name == "Cargo.toml")
            && let Some(top) = above().find(|folder| folder.join("Cargo.lock").is_file())
        {
            bases.insert(0, top.to_path_buf());
        }
        // CMake runs the compiler in the folder it writes to.
        if system.files.iter().any(|name| name == "CMakeLists.txt") {
            bases.insert(1, start_in.join("build"));
        }
        Resolver { start_in: start_in.to_path_buf(), bases, entered: Vec::new(), known: HashMap::new() }
    }

    fn resolve(&mut self, name: &str) -> PathBuf {
        if let Some(path) = self.known.get(name) {
            return path.clone();
        }
        let address = name.strip_prefix("file://").map(|rest| {
            let rest = crate::transform::url_decode(rest).unwrap_or_else(|_| rest.to_string());
            // "file:///C:/x" is "C:/x".
            let is_drive = rest.as_bytes().get(2) == Some(&b':');
            if is_drive { rest.trim_start_matches('/').to_string() } else { rest }
        });
        let path = Path::new(address.as_deref().unwrap_or(name));
        let found = if path.is_absolute() {
            clean(path)
        } else {
            let candidates = self.entered.iter().rev().chain(&self.bases);
            let exists = candidates.clone().map(|base| clean(&base.join(path))).find(|path| path.exists());
            exists.unwrap_or_else(|| clean(&candidates.take(1).fold(PathBuf::new(), |_, base| base.join(path))))
        };
        self.known.insert(name.to_string(), found.clone());
        found
    }

    /// `make` and `ninja` tell which folder the names it prints next are relative to.
    fn follow_make(&mut self, line: &str) {
        let Some((tool, rest)) = line.split_once(": ") else { return };
        if !["make", "gmake", "ninja"].iter().any(|name| tool.starts_with(name)) {
            return;
        }
        if let Some(folder) = rest.strip_prefix("Entering directory ") {
            let folder = folder.trim().trim_matches(['\'', '`', '"']);
            // Nested far deeper than any real project.
            if self.entered.len() < 256 {
                self.entered.push(self.start_in.join(folder));
            }
            self.known.clear();
        } else if rest.starts_with("Leaving directory ") {
            self.entered.pop();
            self.known.clear();
        }
    }
}

/// Takes `.` and `..` out of a path without looking at the disk.
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => _ = out.pop(),
            Component::ParentDir if out.has_root() => {}
            part => out.push(part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::builtin;
    use super::*;

    fn system(name: &str) -> &'static Recipe {
        builtin().iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name}"))
    }

    /// (path, line, column, message, output line) of every problem.
    fn run(name: &str, output: &str) -> Vec<(String, usize, usize, String, usize)> {
        let found = problems(system(name), output, Path::new("/w"));
        let path = |p: &super::Problem| p.path.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        found.into_iter().map(|p| (path(&p), p.line, p.column, p.message, p.output_line)).collect()
    }

    fn one(name: &str, output: &str, path: &str, line: usize, column: usize, message: &str) {
        let found = run(name, output);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!((found[0].0.as_str(), found[0].1, found[0].2, found[0].3.as_str()), (path, line, column, message), "{name}");
    }

    #[test]
    fn cargo_messages_come_from_the_line_above_the_place() {
        let output = "\
   Compiling app v0.1.0 (/w)
warning: unused variable: `x`
 --> src/lib.rs:2:9
  |
2 |     let x = 1;
  |         ^ help: if this is intentional, prefix it with an underscore: `_x`
  |
  = note: `#[warn(unused_variables)]` on by default

error[E0308]: mismatched types
   --> src/main.rs:120:18
    |
120 |     let y: i32 = \"a\";
    |                  ^^^ expected `i32`, found `&str`
    |
note: function defined here
   --> src/other.rs:5:4
    |
error: could not compile `app` (bin \"app\") due to 1 previous error; 1 warning emitted
";
        assert_eq!(
            run("Cargo", output),
            [
                ("/w/src/lib.rs".to_string(), 2, 9, "warning: unused variable: `x`".to_string(), 2),
                ("/w/src/main.rs".to_string(), 120, 18, "error[E0308]: mismatched types".to_string(), 10),
            ]
        );
    }

    #[test]
    fn a_panic_in_a_test_shows_what_failed() {
        let output = "thread 'tests::works' (12) panicked at src/lib.rs:10:9:\nassertion `left == right` failed\n  left: 1\n right: 2\nnote: run with `RUST_BACKTRACE=1`\n";
        one("Cargo", output, "/w/src/lib.rs", 10, 9, "assertion `left == right` failed");
    }

    #[test]
    fn cargo_paths_start_at_the_workspace_even_when_run_in_a_member() {
        let dir = tempfile::tempdir().unwrap();
        let member = dir.path().join("crates/a");
        for folder in [dir.path(), &member] {
            std::fs::create_dir_all(folder.join("src")).unwrap();
            std::fs::write(folder.join("src/lib.rs"), "").unwrap();
        }
        std::fs::write(dir.path().join("Cargo.lock"), "").unwrap();
        let output = "error: x\n --> src/lib.rs:1:1\nerror: y\n --> crates/a/src/lib.rs:1:1\n";
        let found = problems(system("Cargo"), output, &member);
        assert_eq!(found.iter().map(|p| p.path.clone()).collect::<Vec<_>>(), [dir.path().join("src/lib.rs"), member.join("src/lib.rs")]);
    }

    #[test]
    fn a_python_traceback_gives_every_frame_the_final_message() {
        let output = "start\nTraceback (most recent call last):\n  File \"/w/a.py\", line 10, in <module>\n    main()\n  File \"lib/b.py\", line 3, in main\n    raise ValueError(\"bad: é\")\nValueError: bad: é\n\nDuring handling of the above exception, another exception occurred:\n\nTraceback (most recent call last):\n  File \"/w/a.py\", line 12, in <module>\nKeyError\n";
        let found = run("Python", output);
        assert_eq!(
            found.iter().map(|p| (p.0.as_str(), p.1, p.3.as_str())).collect::<Vec<_>>(),
            [("/w/a.py", 10, "ValueError: bad: é"), ("/w/lib/b.py", 3, "ValueError: bad: é"), ("/w/a.py", 12, "KeyError"),]
        );
        one(
            "Python",
            "  File \"a.py\", line 2\n    x = = 1\n        ^\nSyntaxError: invalid syntax\n",
            "/w/a.py",
            2,
            1,
            "SyntaxError: invalid syntax",
        );
    }

    #[test]
    fn node_names_the_error_for_the_source_line_and_for_the_stack() {
        let output = "/w/a.js:3\n    throw new Error('x');\n    ^\n\nError: x\n    at f (/w/a.js:3:11)\n    at file:///w/m.mjs:7:1\n    at Module._compile (node:internal/modules/cjs/loader:1554:14)\n\nNode.js v26.0.0\n";
        let found = run("Node", output);
        assert_eq!(
            found.iter().map(|p| (p.0.as_str(), p.1, p.2, p.3.as_str())).collect::<Vec<_>>(),
            [("/w/a.js", 3, 1, "Error: x"), ("/w/a.js", 3, 11, "Error: x"), ("/w/m.mjs", 7, 1, "Error: x"),]
        );
    }

    #[test]
    fn single_line_messages_of_the_other_tools_are_found() {
        one("TypeScript", "src/a.ts(3,5): error TS2322: Type 'string' is wrong.\n", "/w/src/a.ts", 3, 5, "error TS2322: Type 'string' is wrong.");
        one("TypeScript", "src/a b.tsx:3:5 - error TS2322: Type\n", "/w/src/a b.tsx", 3, 5, "error TS2322: Type");
        one("Go", "# example.com/app\n./main.go:7:2: undefined: foo\n", "/w/main.go", 7, 2, "undefined: foo");
        one("Go", "--- FAIL: TestX (0.00s)\n    sub/x_test.go:12: got 1, want 2\n", "/w/sub/x_test.go", 12, 1, "got 1, want 2");
        one(
            "C, single file",
            "a.c:3:5: error: use of undeclared identifier 'x'\na.c:1:1: note: declared here\n",
            "/w/a.c",
            3,
            5,
            "error: use of undeclared identifier 'x'",
        );
        one("C++, single file", "/w/a b.cpp:3: fatal error: no such file\n", "/w/a b.cpp", 3, 1, "fatal error: no such file");
        one("Make", "Makefile:3: *** missing separator.  Stop.\n", "/w/Makefile", 3, 1, "*** missing separator.  Stop.");
        one(
            "CMake",
            "CMake Error at sub/CMakeLists.txt:4 (add_executable):\n  Cannot find source file:\n",
            "/w/sub/CMakeLists.txt",
            4,
            1,
            "Cannot find source file:",
        );
        one("CMake", "/w/a.c:3:5: warning: unused\n", "/w/a.c", 3, 5, "warning: unused");
        one("Swift", "/w/a.swift:3:5: error: cannot find 'x' in scope\n", "/w/a.swift", 3, 5, "error: cannot find 'x' in scope");
        one("Java, single file", "A.java:3: error: ';' expected\n", "/w/A.java", 3, 1, "error: ';' expected");
        one(
            "PHP",
            "PHP Parse error:  syntax error, unexpected end of file in /w/a.php on line 9\n",
            "/w/a.php",
            9,
            1,
            "PHP Parse error:  syntax error, unexpected end of file",
        );
        one("PHP", "Fatal error: Uncaught Exception: not in here in /w/a.php:4\n", "/w/a.php", 4, 1, "Fatal error: Uncaught Exception: not in here");
        one("Lua", "lua: a.lua:3: attempt to call a nil value\n", "/w/a.lua", 3, 1, "attempt to call a nil value");
        one("Shell script", "a.sh: line 3: foo: command not found\n", "/w/a.sh", 3, 1, "foo: command not found");
        one("Ruby", "a.rb:3:in 'Foo::Bar#baz': divided by 0 (ZeroDivisionError)\n", "/w/a.rb", 3, 1, "divided by 0 (ZeroDivisionError)");
        one("Ruby", "a.rb:1: syntax error, unexpected end-of-input\n", "/w/a.rb", 1, 1, "syntax error, unexpected end-of-input");
        one(
            ".NET",
            "/w/P.cs(3,5): error CS0103: The name 'x' does not exist [/w/P.csproj]\n",
            "/w/P.cs",
            3,
            5,
            "error CS0103: The name 'x' does not exist",
        );
    }

    #[test]
    fn places_below_a_file_name_belong_to_it() {
        let output = "\n/w/src/a.js\n  1:10  error  'x' is never used  no-unused-vars\n  12:3  warning  Empty block  no-empty\n\n/w/src/b.js\n  2:1  error  Unexpected  no-undef\n";
        let found = run("npm", output);
        assert_eq!(
            found.iter().map(|p| (p.0.as_str(), p.1, p.2)).collect::<Vec<_>>(),
            [("/w/src/a.js", 1, 10), ("/w/src/a.js", 12, 3), ("/w/src/b.js", 2, 1)]
        );
        assert_eq!(found[0].3, "error  'x' is never used  no-unused-vars");
        one("npm", "src/a.ts(3,5): error TS1: no\n", "/w/src/a.ts", 3, 5, "error TS1: no");
        one("npm", "src/a.css:3:5: error: no\n", "/w/src/a.css", 3, 5, "error: no");
    }

    #[test]
    fn numbered_groups_of_a_pattern_are_file_line_column_message() {
        let mut own = Recipe { problem_pattern: r"^(\S+):(\d+):(\d+): (.+)$".into(), ..Default::default() };
        let found = problems(&own, "./sub/../é.txt:0:0: zero\r\nx", Path::new("/w"));
        assert_eq!(found, [Problem { path: "/w/é.txt".into(), line: 1, column: 1, message: "zero".into(), output_line: 0 }]);
        own.problem_pattern = r"^(\S+):(\d+)".into();
        assert_eq!(
            problems(&own, "  a\nb.c:7 went wrong", Path::new("/w"))[0].message,
            "b.c:7 went wrong",
            "the line itself when there is no message"
        );
        own.problem_pattern = "(".into();
        assert!(problems(&own, "a:1", Path::new("/w")).is_empty());
        assert!(problems(&Recipe::default(), "a:1", Path::new("/w")).is_empty());
    }

    #[test]
    fn names_follow_the_folders_that_make_enters() {
        let output = "make[1]: Entering directory '/w/sub'\na.c:1:1: error: x\nmake[1]: Leaving directory '/w/sub'\na.c:1:1: error: y\n";
        assert_eq!(run("Make", output).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["/w/sub/a.c", "/w/a.c"]);
        let endless: String = (1..=300).map(|i| format!("make[{i}]: Entering directory '/w/{i}'\n")).collect();
        one("Make", &format!("{endless}a.c:1:1: error: x\n"), "/w/256/a.c", 1, 1, "error: x");
    }

    #[test]
    fn a_place_belongs_to_the_file_above_it_or_to_none() {
        let own = Recipe { problem_pattern: r"^in (\S+)$".into(), detail_pattern: r"^\s*(\d+):(\d+) (.+)$".into(), ..Default::default() };
        let found = problems(&own, "1:2 too early\nin a.b\n  3:4 here", Path::new("/w"));
        assert_eq!(found, [Problem { path: "/w/a.b".into(), line: 3, column: 4, message: "here".into(), output_line: 2 }]);
    }

    #[test]
    fn groups_with_other_names_and_lines_without_an_end_do_no_harm() {
        let pattern = r"^(?P<file>\S+):(?P<line>\d+): (?P<code>\w+) (?P<message>.+)$";
        let own = Recipe { problem_pattern: pattern.into(), ..Default::default() };
        let found = problems(&own, &format!("a.b:7: E12 {}", "é".repeat(MAX_LINE)), Path::new("/w"));
        assert_eq!((found[0].line, found[0].message.len()), (7, MAX_LINE - 12), "cut before a character that does not fit");
    }

    #[test]
    fn large_outputs_and_huge_lines_are_quick() {
        let started = std::time::Instant::now();
        let many: String = (1..50_000).map(|i| format!("error: x\n --> src/a.rs:{i}:1\n")).collect();
        assert_eq!(run("Cargo", &many).len(), MAX_PROBLEMS);
        run("npm", &"a:".repeat(2_000_000));
        run("Python", &"x: y\n".repeat(500_000));
        assert!(started.elapsed().as_secs() < 15, "{:?}", started.elapsed());
    }
}
