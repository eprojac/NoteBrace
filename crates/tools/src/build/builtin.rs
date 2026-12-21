//! The build recipes that come with the editor.

use std::sync::OnceLock;

use super::{Recipe, Task};

/// `file:line:column: error: text`, as C compilers and many others print it.
const COMPILER: &str = r"^((?:[A-Za-z]:)?[^:\n]+):(\d+):(?:(\d+):)? ((?:fatal error|error|warning): .*)$";

/// Python and the C compilers, as their usual installers name them.
const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };
const CC: &str = if cfg!(windows) { "gcc" } else { "cc" };
const CXX: &str = if cfg!(windows) { "g++" } else { "c++" };
/// The program made from a single file. Windows only starts files with this ending.
const MADE: &str = if cfg!(windows) { "$file_folder/$file_stem.exe" } else { "$file_folder/$file_stem.out" };

/// The build recipes that come with the editor.
pub fn builtin() -> &'static [Recipe] {
    static ALL: OnceLock<Vec<Recipe>> = OnceLock::new();
    ALL.get_or_init(all)
}

fn system(name: &str, languages: &[&str], files: &[&str], command: &[&str], problem_pattern: &str, tasks: &[(&str, &[&str])]) -> Recipe {
    let (run, shell) = split(command);
    Recipe {
        name: name.to_string(),
        languages: strings(languages),
        files: strings(files),
        run,
        shell,
        problem_pattern: problem_pattern.to_string(),
        tasks: tasks
            .iter()
            .map(|(name, command)| {
                let (run, shell) = split(command);
                Task { name: name.to_string(), run, shell }
            })
            .collect(),
        ..Recipe::default()
    }
}

/// A line for the shell that makes a program with `compiler` and starts it. Quoted as a whole: `cmd.exe`
/// would end the name of the program at a `/` outside of quotes.
fn make_and_start(compiler: &str, libraries: &str) -> String {
    format!("{compiler} $file -o \"{MADE}\"{libraries} && \"{MADE}\"")
}

/// A command whose first word is `sh` is a line for the shell.
fn split(command: &[&str]) -> (Vec<String>, String) {
    match command {
        ["sh", line] => (Vec::new(), line.to_string()),
        _ => (strings(command), String::new()),
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn env(mut system: Recipe, name: &str, value: &str) -> Recipe {
    system.env.insert(name.to_string(), value.to_string());
    system
}

fn lines(mut system: Recipe, detail_pattern: &str) -> Recipe {
    system.detail_pattern = detail_pattern.to_string();
    system
}

fn all() -> Vec<Recipe> {
    // Compilers before 1.73 put the message of a panic in front of the place.
    const RUST_PLACE: &str = r"^(?:\s*-->|thread .* panicked at(?: (?P<message>'.*'),)?) (?P<file>.+?):(?P<line>\d+):(?P<column>\d+):?$";
    const RUST_MESSAGE: &str = r"^(?P<message>(?:error|warning)(?:\[\w+\])?: .*)$";
    const JS: [&str; 4] = ["javascript", "jsx", "typescript", "tsx"];
    const PYTHON_PLACE: &str = concat!(
        // Frames, also those of an exception group; warnings and the messages of pytest, mypy and
        // Ruff; what py_compile says about indentation.
        r#"^[\s|]*File "(?P<file>[^"]+)", line (?P<line>\d+)"#,
        r"|^(?P<file2>(?:[A-Za-z]:)?[^:\s][^:]*\.py):(?P<line2>\d+):(?:(?P<column2>\d+):)? (?P<message2>.+)$",
        r"|^Sorry: (?P<message3>\w+: .*) \((?P<file3>[^()]+), line (?P<line3>\d+)\)$",
    );
    const PYTHON_ERROR: &str = r"^(?:\s*\| )?(?P<ending>[A-Za-z_][\w.]*: .*|[A-Za-z_][\w.]*(?:Error|Exception|Exit|Interrupt|Iteration|Warning))$";
    // "/w/a.js:3" above the source line, then "    at f (/w/a.js:3:11)".
    const NODE: &str = r"^(?:\s+at (?:async )?(?:.*?\()?)?((?:file://)?(?:[A-Za-z]:)?[/\\][^<>]*?):(\d+)(?::(\d+))?\)?$";
    const JS_ERROR: &str = r"^(?:Uncaught )?(?P<summary>(?:\w+ )?\[?\w*(?:Error|Exception)\b.*)$";
    // Whatever the scripts of a package run: tsc, ESLint (a path, then "  3:5  error  ..."), Node and
    // test runners, Vite and Rollup, esbuild.
    const NPM: &str = concat!(
        r"|^(?P<file3>(?:[A-Za-z]:)?[^:\s][^:]*\.\w+):(?P<line3>\d+):(?P<column3>\d+): (?P<message3>.*)$",
        r"|^(?P<file4>(?:file://)?(?:[A-Za-z]:)?[/\\][^:()]+\.\w+)(?::(?P<line4>\d+))?$",
        r"|^\s+at (?:async )?(?:.*?\()?(?P<file5>(?:file://)?(?:(?:[A-Za-z]:)?[/\\][^<>]*?|[^<>():\s]+\.\w+)):(?P<line5>\d+):(?P<column5>\d+)\)?$",
        r"|^(?P<file6>[^:\s(]+\.\w+) \((?P<line6>\d+):(?P<column6>\d+)\): (?P<message6>.*)$",
        r"|^\s+(?P<file7>[^:\s][^:]*\.\w+):(?P<line7>\d+):(?P<column7>\d+):$",
    );
    const NPM_ERROR: &str = concat!(
        r"^\s+(?P<line>\d+):(?P<column>\d+)\s+(?P<message>(?:error|warning)\s+.*)$|^\S+ \[(?:ERROR|WARNING)\] (?P<message2>.*)$|",
        r"^(?:Uncaught )?(?P<summary>(?:\w+ )?\[?\w*(?:Error|Exception)\b.*)$",
    );
    // A message, or the places below a panic. The lines between a panic and its places name functions.
    const GO: &str = concat!(
        r"^\s*(?:vet: )?(?P<file>(?:[A-Za-z]:)?[^:\s][^:]*\.go):(?P<line>\d+):(?:(?P<column>\d+):)? (?P<message>.*)$",
        r"|^\t(?P<file2>(?:[A-Za-z]:)?[/\\].*\.go):(?P<line2>\d+)(?: \+0x[0-9a-f]+)?$",
    );
    const GO_ERROR: &str = r"^(?P<summary>(?:panic|fatal error): .*)$|^(?:goroutine \d+ .*|\S+\(.*\)|created by .*|\[signal .*)$";
    const JAVA: &str = concat!(
        r"^(?P<file>.+?\.java):(?P<line>\d+): (?P<message>(?:error|warning): .*)$",
        // Frames of the library have "java.base/" in front and no source here.
        r"|^\s+at [\w.$<>]+\((?P<file2>[^()/\\]+\.java):(?P<line2>\d+)\)$",
    );
    const JAVA_ERROR: &str = r#"^(?:Exception in thread "[^"]*" |Caused by: )?(?P<summary>[\w.$]+(?:Exception|Error)\b.*)$"#;
    const DOTNET: &str = concat!(
        r"^\s*(?P<file>.+?)\((?P<line>\d+),(?P<column>\d+)\): (?P<message>(?:error|warning) .*?)(?: \[[^\[\]]+\])?$",
        r"|^\s+at .+ in (?P<file2>.+?):line (?P<line2>\d+)$",
    );
    const DOTNET_ERROR: &str = r"^(?:Unhandled exception\. )?(?P<summary>[\w.]+(?:Exception|Error): .*)$";
    const TSC: &str = r"^(?P<file>.+?)\((?P<line>\d+),(?P<column>\d+)\): (?P<message>(?:error|warning) .*)$|^(?P<file2>.+?):(?P<line2>\d+):(?P<column2>\d+) - (?P<message2>(?:error|warning) .*)$";
    let local_tools = if cfg!(windows) { "${build_folder}/node_modules/.bin;$PATH" } else { "${build_folder}/node_modules/.bin:$PATH" };
    vec![
        lines(
            system(
                "Cargo",
                &["rust"],
                &["Cargo.toml"],
                &["cargo", "build"],
                RUST_PLACE,
                &[
                    ("Run", &["cargo", "run"]),
                    ("Test", &["cargo", "test"]),
                    ("Check", &["cargo", "check", "--all-targets"]),
                    ("Clippy", &["cargo", "clippy", "--all-targets"]),
                ],
            ),
            RUST_MESSAGE,
        ),
        lines(
            system(
                "Rust, single file",
                &["rust"],
                &[],
                &["rustc", "--edition", "2021", "--crate-name", "main", "$file", "-o", MADE],
                RUST_PLACE,
                &[("Run", &["sh", &make_and_start("rustc --edition 2021 --crate-name main", "")])],
            ),
            RUST_MESSAGE,
        ),
        // Unbuffered, so that prints and errors arrive in order.
        env(
            lines(
                system(
                    "Python",
                    &["python"],
                    &[],
                    &[PYTHON, "$file"],
                    PYTHON_PLACE,
                    &[
                        ("Check Only", &[PYTHON, "-m", "py_compile", "$file"]),
                        ("Run Unit Tests", &[PYTHON, "-m", "unittest", "discover", "-s", "${folder:$file_folder}"]),
                    ],
                ),
                PYTHON_ERROR,
            ),
            "PYTHONIOENCODING",
            "utf-8",
        ),
        env(
            system(
                "TypeScript",
                &["typescript", "tsx"],
                &["tsconfig.json"],
                &["tsc", "--pretty", "false"],
                TSC,
                &[("Check", &["tsc", "--pretty", "false", "--noEmit"]), ("Watch", &["tsc", "--pretty", "false", "--watch"])],
            ),
            "PATH",
            local_tools,
        ),
        env(
            lines(
                system(
                    "npm",
                    &["javascript", "jsx", "typescript", "tsx", "vue", "svelte", "json"],
                    &["package.json"],
                    &["npm", "run", "build"],
                    &format!("{TSC}{NPM}"),
                    &[("Start", &["npm", "start"]), ("Test", &["npm", "test"]), ("Build", &["npm", "run", "build"])],
                ),
                NPM_ERROR,
            ),
            "PATH",
            local_tools,
        ),
        system("TypeScript, single file", &["typescript", "tsx"], &[], &["tsc", "--pretty", "false", "$file"], TSC, &[]),
        lines(
            system(
                "Node",
                &JS[..2],
                &[],
                &["node", "$file"],
                NODE,
                &[("Check Syntax", &["node", "--check", "$file"]), ("Run Tests", &["node", "--test"])],
            ),
            JS_ERROR,
        ),
        lines(
            system(
                "Go",
                &["go"],
                &[],
                &["go", "build"],
                GO,
                &[
                    ("Run", &["go", "run", "."]),
                    ("Run This File", &["go", "run", "$file"]),
                    ("Test", &["go", "test", "./..."]),
                    ("Vet", &["go", "vet", "./..."]),
                ],
            ),
            GO_ERROR,
        ),
        Recipe {
            start_in: "${build_top:${folder}}".to_string(),
            ..system(
                "CMake",
                &["c", "cpp", "cmake"],
                &["CMakeLists.txt"],
                &["sh", "cmake -S . -B build && cmake --build build"],
                r"^(?P<file>(?:[A-Za-z]:)?[^:\n]+):(?P<line>\d+):(?:(?P<column>\d+):)? (?P<message>(?:fatal error|error|warning): .*)$|^CMake (?:Error|(?:Deprecation )?Warning)(?: \(dev\))? at (?P<file2>.+?):(?P<line2>\d+)(?: \(.*\))?:$",
                &[
                    ("Configure", &["cmake", "-S", ".", "-B", "build"]),
                    ("Clean", &["cmake", "--build", "build", "--target", "clean"]),
                    ("Test", &["sh", "cmake -S . -B build && cmake --build build && ctest --test-dir build --output-on-failure"]),
                ],
            )
        },
        system(
            "Make",
            &["c", "cpp", "makefile"],
            &["Makefile", "makefile", "GNUmakefile"],
            &["make"],
            r"^((?:[A-Za-z]:)?[^:\n]+):(\d+):(?:(\d+):)? ((?:(?:fatal error|error|warning): |\*\*\* ).*)$",
            &[("Clean", &["make", "clean"]), ("Test", &["make", "test"])],
        ),
        system(
            "C, single file",
            &["c"],
            &[],
            &[CC, "-g", "-Wall", "-Wextra", "$file", "-o", MADE, "-lm"],
            COMPILER,
            &[("Run", &["sh", &make_and_start(&format!("{CC} -g -Wall -Wextra"), " -lm")])],
        ),
        system(
            "C++, single file",
            &["cpp"],
            &[],
            &[CXX, "-std=c++20", "-g", "-Wall", "-Wextra", "$file", "-o", MADE],
            COMPILER,
            &[("Run", &["sh", &make_and_start(&format!("{CXX} -std=c++20 -g -Wall -Wextra"), "")])],
        ),
        system(
            "Swift Package",
            &["swift"],
            &["Package.swift"],
            &["swift", "build"],
            COMPILER,
            &[("Run", &["swift", "run"]), ("Test", &["swift", "test"])],
        ),
        system("Swift", &["swift"], &[], &["swift", "$file"], COMPILER, &[("Compile", &["swiftc", "$file", "-o", MADE])]),
        lines(system("Java, single file", &["java"], &[], &["javac", "-Xlint", "$file"], JAVA, &[("Run", &["java", "$file"])]), JAVA_ERROR),
        lines(
            system(
                ".NET",
                &["csharp"],
                &["*.csproj", "*.sln", "*.slnx"],
                &["dotnet", "build"],
                DOTNET,
                &[("Run", &["dotnet", "run"]), ("Test", &["dotnet", "test"])],
            ),
            DOTNET_ERROR,
        ),
        system(
            "Ruby",
            &["ruby"],
            &[],
            &["ruby", "$file"],
            r"^\s*(?:from )?(?:ruby: )?(?P<file>[^:]+\.rb):(?P<line>\d+):(?:in [`'][^']*': | )?(?P<message>.*)$",
            &[("Check Syntax", &["ruby", "-wc", "$file"])],
        ),
        system(
            "PHP",
            &["php"],
            &[],
            &["php", "$file"],
            r"^(?P<message>.*) in (?P<file>(?:[A-Za-z]:)?[^:]+?)(?: on line |:)(?P<line>\d+)$",
            &[("Check Syntax", &["php", "-l", "$file"])],
        ),
        system(
            "Lua",
            &["lua"],
            &[],
            &["lua", "$file"],
            r"^(?:lua[\w.]*: )(?P<file>.+?):(?P<line>\d+): (?P<message>.*)$",
            &[("Check Syntax", &["luac", "-p", "$file"])],
        ),
        system(
            "Shell script",
            &["shell"],
            &[],
            &["bash", "$file"],
            r"^(?P<file>[^:]+): line (?P<line>\d+): (?P<message>.*)$",
            &[("Check Syntax", &["bash", "-n", "$file"])],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::*;

    #[test]
    fn every_system_has_a_name_a_command_and_patterns_that_compile() {
        let mut names = std::collections::HashSet::new();
        for system in builtin() {
            assert!(names.insert(&system.name), "{}", system.name);
            assert!(!system.run.is_empty() || !system.shell.is_empty(), "{}", system.name);
            assert!(!system.languages.is_empty() || !system.files.is_empty());
            assert!(!system.problem_pattern.is_empty());
            Regex::new(&system.problem_pattern).unwrap();
            Regex::new(&system.detail_pattern).unwrap();
            for task in &system.tasks {
                assert!(!task.name.is_empty() && (!task.run.is_empty() || !task.shell.is_empty()), "{}", system.name);
            }
        }
    }

    #[test]
    fn the_promised_variants_are_there() {
        for (system, tasks) in [
            ("Cargo", &["Run", "Test", "Check", "Clippy"][..]),
            ("Go", &["Run", "Test"]),
            ("Make", &["Clean", "Test"]),
            ("npm", &["Start", "Test", "Build"]),
            ("C, single file", &["Run"]),
            ("C++, single file", &["Run"]),
        ] {
            let found = builtin().iter().find(|s| s.name == system).unwrap();
            for task in tasks {
                assert!(found.tasks.iter().any(|v| v.name == *task), "{system} {task}");
            }
        }
    }
}
