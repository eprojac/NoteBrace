//! Formatters that the user has installed: clang-format for C, C++, C# and Java, rustfmt for Rust.
//!
//! A program gets the text on its standard input and the name of the file, so that the settings beside
//! the file count. It is started in its own folder, not in the one of the file: a project must not be
//! able to say which program runs.
// A web page has none of these programs: only `format` is there, and says so.
#![cfg_attr(target_family = "wasm", allow(dead_code, unused_imports))]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::{Code, Style, Trouble};
use crate::process::{Output, RunError, run};

const TIMEOUT: Duration = Duration::from_secs(20);
/// Longest file with settings that is read.
const MAX_SETTINGS: u64 = 1 << 20;

/// What a program made of the text.
pub(super) struct Made {
    pub text: String,
    pub by: &'static str,
    /// The project has settings of its own, which can ask for more than another layout.
    pub own_settings: bool,
}

/// The name of the program for a language.
pub(super) fn name(code: Code) -> Option<&'static str> {
    match code {
        Code::C | Code::Cpp | Code::CSharp | Code::Java => Some("clang-format"),
        Code::Rust => Some("rustfmt"),
        _ => None,
    }
}

/// A web page starts no programs.
#[cfg(target_family = "wasm")]
pub(super) fn format(_: &str, _: Code, _: &Style, _: &OsStr) -> Option<Result<Made, Trouble>> {
    None
}

/// `None` when there is no such program in the folders of `path`, or when it does not work here.
#[cfg(not(target_family = "wasm"))]
pub(super) fn format(text: &str, code: Code, style: &Style, path: &OsStr) -> Option<Result<Made, Trouble>> {
    let by = name(code)?;
    let program = find(by, &std::env::split_paths(path).collect::<Vec<_>>(), &style.projects)?;
    let mut command = Command::new(&program);
    let own_settings = if code == Code::Rust { rust_arguments(&mut command, style) } else { clang_arguments(&mut command, text, code, style) };
    command.env("PATH", path).current_dir(program.parent()?);
    let made = made_of(run(command, text.as_bytes(), TIMEOUT, text.len() * 4 + (1 << 20)), by, text)?;
    Some(made.map(|text| Made { text, by, own_settings }))
}

/// What the end of the program means: the text that it made, or the place where it cannot read the old one.
fn made_of(ended: Result<Output, RunError>, by: &str, text: &str) -> Option<Result<String, Trouble>> {
    let output = match ended {
        Ok(output) => output,
        Err(RunError::Timeout) => return Some(Err(Trouble::nowhere(format!("{by} did not answer within {} seconds", TIMEOUT.as_secs())))),
        Err(error) => {
            log::warn!("{by}: {error:?}");
            return None;
        }
    };
    if output.success {
        // On Windows a program can write its own line ends.
        return Some(Ok(String::from_utf8(output.stdout).ok()?.replace("\r\n", "\n")));
    }
    let message = String::from_utf8_lossy(&output.stderr);
    log::warn!("{by}: {}", message.lines().next().unwrap_or_default());
    place(text, &message).map(|at| Err(Trouble::at(at, format!("{by} cannot read this"))))
}

/// Looks for a program in the absolute folders, but for those of a project and the current folder.
fn find(name: &str, folders: &[PathBuf], projects: &[PathBuf]) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let real = |path: &Path| path.canonicalize().ok();
    let mut closed: Vec<PathBuf> = projects.iter().filter_map(|p| real(p)).collect();
    let current = std::env::current_dir().ok().and_then(|c| real(&c));
    // An app from the Dock runs in the topmost folder, a terminal often in the home folder: everything is in there.
    let home = std::env::home_dir().and_then(|h| real(&h));
    closed.extend(current.clone().filter(|c| c.parent().is_some() && !home.is_some_and(|h| h.starts_with(c))));
    folders.iter().filter(|f| f.is_absolute()).map(|f| f.join(&file)).find(|program| {
        // Where it lies and, when it is a link, where that leads to.
        let places = [program.parent().and_then(real), real(program)];
        let open = places.iter().all(|p| p.as_ref().is_some_and(|p| !closed.iter().any(|c| p.starts_with(c))));
        open && places.first() != Some(&current) && crate::process::is_program(program)
    })
}

/// A file with one of the `names` in the folder of the file or in one around it.
fn settings(style: &Style, names: &[&str]) -> Option<PathBuf> {
    let folder = style.path.as_deref().filter(|p| p.is_absolute())?.parent()?;
    folder.ancestors().find_map(|folder| names.iter().map(|n| folder.join(n)).find(|f| f.is_file()))
}

fn rust_arguments(command: &mut Command, style: &Style) -> bool {
    command.args(["--emit", "stdout", "--quiet", "--color", "never", "--edition", &edition(style)]);
    let file = settings(style, &["rustfmt.toml", ".rustfmt.toml"]);
    match &file {
        Some(file) => command.arg("--config-path").arg(file),
        None => command.args(["--config", &format!("max_width={},hard_tabs={},tab_spaces={}", style.line.max(40), style.tabs, style.width)]),
    };
    file.is_some()
}

/// The edition from the nearest `Cargo.toml`, or from the one of the workspace around it.
fn edition(style: &Style) -> String {
    const NEWEST: &str = "2024";
    let folder = style.path.as_deref().filter(|p| p.is_absolute()).and_then(Path::parent);
    for folder in folder.into_iter().flat_map(Path::ancestors) {
        let file = folder.join("Cargo.toml");
        let small = std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() < MAX_SETTINGS);
        let Some(text) = small.then(|| std::fs::read_to_string(&file).ok()).flatten() else { continue };
        let edition = text.lines().filter_map(|l| l.trim().strip_prefix("edition")).find_map(|rest| {
            let value = rest.trim_start().strip_prefix('=')?.trim_start().strip_prefix(['"', '\''])?.get(..4)?;
            value.bytes().all(|b| b.is_ascii_digit()).then(|| value.to_string())
        });
        if let Some(edition) = edition {
            return edition;
        }
        // Without a word about it a package has the first edition, unless it takes the one of its workspace.
        if text.contains("[package]") && !text.contains("edition.workspace") {
            return "2015".to_string();
        }
    }
    NEWEST.to_string()
}

fn clang_arguments(command: &mut Command, text: &str, code: Code, style: &Style) -> bool {
    let ending = match code {
        Code::C => "c",
        Code::CSharp => "cs",
        Code::Java => "java",
        _ => "cpp",
    };
    // The ending tells the language. A header is read as the language the editor takes it for.
    let file = style.path.as_deref().filter(|p| p.is_absolute());
    let file = file.map_or_else(|| PathBuf::from("text"), Path::to_path_buf);
    let same = file.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending)) || code == Code::Cpp && file.extension().is_some();
    let mut argument = std::ffi::OsString::from("--assume-filename=");
    argument.push(if same { file } else { file.with_extension(ending) });
    command.arg(argument);
    let own = settings(style, &[".clang-format", "_clang-format"]).is_some();
    command.arg("--fallback-style=none").arg(format!("--style={}", if own { "file".to_string() } else { clang_style(text, style) }));
    own
}

/// The style of the file, as far as it is easy to see, when the project does not say.
fn clang_style(text: &str, style: &Style) -> String {
    let ends = |end: &str| text.lines().filter(|l| l.trim_end().ends_with(end)).count();
    let alone = text.lines().filter(|l| l.trim() == "{").count();
    let behind_heads = ends(") {");
    // Brackets below an `if` too, only below the head of a function, or never.
    let braces = match (alone > behind_heads, alone > 0 && behind_heads > 0 && text.lines().any(|l| l.trim_end() == "{")) {
        (true, _) => "Allman",
        (false, true) => "Linux",
        _ => "Attach",
    };
    let (width, tabs) = (style.width, if style.tabs { "ForContinuationAndIndentation" } else { "Never" });
    format!(
        "{{BasedOnStyle: LLVM, ColumnLimit: {}, IndentWidth: {width}, TabWidth: {width}, UseTab: {tabs}, AccessModifierOffset: -{width}, \
         ContinuationIndentWidth: {}, ConstructorInitializerIndentWidth: {width}, BreakBeforeBraces: {braces}, DerivePointerAlignment: true, \
         IndentCaseLabels: {}, MaxEmptyLinesToKeep: 2, AllowShortFunctionsOnASingleLine: All, SortIncludes: false, \
         SortUsingDeclarations: false, ReflowComments: false, BreakStringLiterals: false, FixNamespaceComments: false}}",
        style.line,
        width.max(4),
        case_goes_in(text),
    )
}

/// The first `case` stands further in than its `switch`.
fn case_goes_in(text: &str) -> bool {
    let space = |line: &str| line.len() - line.trim_start().len();
    let mut lines = text.lines();
    let Some(switch) = lines.find(|l| l.trim_start().starts_with("switch")) else { return false };
    lines.find(|l| l.trim_start().starts_with("case ")).is_some_and(|case| space(case) > space(switch))
}

/// The place in a message such as `--> <stdin>:3:5` or `<stdin>:3:5: error`.
fn place(text: &str, message: &str) -> Option<usize> {
    let rest = message.split("<stdin>:").nth(1)?;
    let mut numbers = rest.split([':', ' ', '\n', '\r']).map(str::parse::<usize>);
    let (line, column) = (numbers.next()?.ok()?, numbers.next()?.ok()?);
    let start = text.split_inclusive('\n').take(line.checked_sub(1)?).map(str::len).sum::<usize>();
    let line = text.get(start..)?.lines().next().unwrap_or_default();
    Some(start + line.chars().take(column.saturating_sub(1)).map(char::len_utf8).sum::<usize>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(path: Option<PathBuf>) -> Style {
        Style { tabs: false, width: 4, line: 100, path, projects: Vec::new() }
    }

    #[test]
    fn the_place_comes_out_of_a_message() {
        let text = "fn a() {\n    \u{e9} b(\n}\n";
        assert_eq!(place(text, "error: expected one of\n --> <stdin>:2:7\n  |\n"), Some(text.find("b(").unwrap()));
        assert_eq!(place(text, "error: 'rustfmt' is not installed"), None);
        assert_eq!(place(text, "<stdin>:0:0"), None);
    }

    #[test]
    fn the_edition_comes_from_the_package_or_its_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("Cargo.toml", "[workspace.package]\nedition = \"2021\"\n");
        write("a/Cargo.toml", "[package]\nedition.workspace = true\n");
        write("b/Cargo.toml", "[package]\nname = \"b\"\n");
        write("c/Cargo.toml", "[package]\nedition='2018'\n");
        write("d/Cargo.toml", "# The package is further out.\n");
        let of = |name: &str| edition(&style(Some(dir.path().join(name))));
        assert_eq!([of("a/src/lib.rs"), of("b/src/lib.rs"), of("c/src/x/y.rs"), of("d/e.rs")], ["2021", "2015", "2018", "2021"]);
        assert_eq!(edition(&style(None)), "2024");
    }

    #[test]
    fn a_style_is_read_from_the_text() {
        let of = |text: &str| clang_style(text, &style(None));
        assert!(of("int a() {\n  if (b) {\n  }\n}\n").contains("BreakBeforeBraces: Attach"));
        assert!(of("int a()\n{\n  if (b) {\n  }\n  if (b) {\n  }\n}\n").contains("BreakBeforeBraces: Linux"));
        assert!(of("int a()\n{\n  if (b)\n  {\n  }\n}\n").contains("BreakBeforeBraces: Allman"));
        assert!(of("switch (a) {\n  case 1:\n").contains("IndentCaseLabels: true"));
        assert!(of("switch (a) {\ncase 1:\n").contains("IndentCaseLabels: false"));
    }

    #[test]
    fn the_end_of_a_program_says_what_to_do() {
        let of = |success: bool, stdout: &[u8], stderr: &str| {
            let output = Output { success, stdout: stdout.to_vec(), stderr: stderr.into() };
            made_of(Ok(output), "rustfmt", "a;\nb(").map(|made| made.map_err(|e| e.message("a;\nb(")))
        };
        assert_eq!(of(true, b"a;\r\nb()\r\n", "a warning"), Some(Ok("a;\nb()\n".into())));
        assert_eq!(of(false, b"", "error: no end\n --> <stdin>:2:2\n"), Some(Err("line 2, column 2: rustfmt cannot read this".into())));
        // It does not work here, so it is as if there were none.
        assert_eq!(of(false, b"", "error: toolchain 'stable' is not installed"), None);
        assert_eq!(of(true, b"\xff\xfe", ""), None);
        for error in [RunError::NotStarted("no permission".into()), RunError::TooMuchOutput] {
            assert!(made_of(Err(error), "rustfmt", "a").is_none());
        }
        let late = made_of(Err(RunError::Timeout), "rustfmt", "a").unwrap().unwrap_err();
        assert_eq!(late.message("a"), "rustfmt did not answer within 20 seconds");
    }

    /// A pretend program that gives back what it was asked: its arguments, one in a line, and the text.
    #[cfg(unix)]
    #[test]
    fn a_program_gets_the_text_the_name_of_the_file_and_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        for name in ["clang-format", "rustfmt"] {
            crate::util::write_script(&bin.join(name), "#!/bin/sh\nprintf '%s\\n' \"$@\"\nexec cat\n");
        }
        // `cat` is in one of the others.
        let path = std::env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let ask = |code: Code, file: Option<PathBuf>| {
            let made = format("text;", code, &style(file), &path).unwrap().unwrap();
            assert!(made.by == name(code).unwrap() && made.text.ends_with("\ntext;"), "{}", made.text);
            (made.text, made.own_settings)
        };
        let file = |name: &str| dir.path().join("project").join(name);
        std::fs::create_dir(dir.path().join("project")).unwrap();

        // A name with the ending of the language, whatever the file is called.
        for (code, named, wanted) in [
            (Code::C, Some("a.c"), "a.c"),
            (Code::C, Some("a.h"), "a.c"),
            (Code::Cpp, Some("a.h"), "a.h"),
            (Code::Cpp, Some("a"), "a.cpp"),
            (Code::CSharp, Some("a.CS"), "a.CS"),
            (Code::Java, Some("a.java"), "a.java"),
            (Code::Java, None, "text.java"),
        ] {
            let (asked, own_settings) = ask(code, named.map(file));
            let wanted = named.map_or(PathBuf::from(wanted), |_| file(wanted));
            assert!(asked.starts_with(&format!("--assume-filename={}\n", wanted.display())), "{asked}");
            assert!(asked.contains("\n--style={BasedOnStyle: LLVM, ColumnLimit: 100, IndentWidth: 4,") && !own_settings, "{asked}");
        }
        let (asked, own_settings) = ask(Code::Rust, Some(file("a.rs")));
        assert!(asked.contains("\n--edition\n2024\n--config\nmax_width=100,hard_tabs=false,tab_spaces=4\n") && !own_settings, "{asked}");

        // What the project says counts, also from a folder around the one of the file.
        std::fs::write(file("_clang-format"), "").unwrap();
        std::fs::write(dir.path().join("rustfmt.toml"), "").unwrap();
        let (asked, own_settings) = ask(Code::C, Some(file("a.c")));
        assert!(asked.contains("\n--style=file\n") && own_settings, "{asked}");
        let (asked, own_settings) = ask(Code::Rust, Some(file("a.rs")));
        assert!(asked.contains(&format!("\n--config-path\n{}\n", dir.path().join("rustfmt.toml").display())) && own_settings, "{asked}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_never_taken_from_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let (project, other) = (dir.path().join("project"), dir.path().join("other"));
        for folder in [project.join("bin"), other.clone()] {
            std::fs::create_dir_all(&folder).unwrap();
            crate::util::write_script(&folder.join("tidy"), "#!/bin/sh\n");
        }
        let projects = [project.clone()];
        let inside = project.join("bin");
        assert_eq!(find("tidy", &[inside.clone(), other.clone()], &projects), Some(other.join("tidy")));
        assert_eq!(find("tidy", std::slice::from_ref(&inside), &projects), None);
        assert_eq!(find("tidy", std::slice::from_ref(&inside), &[]), Some(inside.join("tidy")));
        assert_eq!(find("tidy", &[PathBuf::from("bin"), PathBuf::from(".")], &[]), None);
        // A link that leads into the project, and a file that nobody can run.
        let links = dir.path().join("links");
        std::fs::create_dir_all(&links).unwrap();
        std::os::unix::fs::symlink(inside.join("tidy"), links.join("tidy")).unwrap();
        std::fs::write(links.join("plain"), "").unwrap();
        assert_eq!(find("tidy", std::slice::from_ref(&links), &projects), None);
        assert_eq!(find("plain", std::slice::from_ref(&links), &[]), None);
    }
}
