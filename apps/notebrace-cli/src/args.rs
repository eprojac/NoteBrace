//! The command line of the app and of `notebrace`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// Whose command line it is: only `notebrace` runs commands and reads standard input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Program {
    App,
    Command,
}

/// A file or folder to open, and where in it. Line and column count from one.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Target {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Args {
    pub targets: Vec<Target>,
    /// Open what arrives on standard input as a new text.
    pub stdin: bool,
    pub new_window: bool,
    /// Add folders to the window in front.
    pub add: bool,
    pub wait: bool,
    pub help: bool,
    pub version: bool,
    /// A command to run, with its arguments.
    pub command: Option<(String, Value)>,
}

/// A path as JSON: its text, or the numbers of its units when it is not valid Unicode.
pub fn path_to_json(path: &Path) -> Value {
    if let Some(text) = path.to_str() {
        return text.into();
    }
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec().into();
    #[cfg(windows)]
    return std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str()).collect::<Vec<u16>>().into();
    #[cfg(not(any(unix, windows)))]
    path.to_string_lossy().into()
}

/// What [`path_to_json`] made.
pub fn path_from_json(value: &Value) -> Option<PathBuf> {
    if let Some(text) = value.as_str() {
        return Some(text.into());
    }
    #[cfg_attr(not(any(unix, windows)), allow(unused_variables))]
    let units = value.as_array()?.iter().map(|n| n.as_u64());
    #[cfg(unix)]
    return units
        .map(|n| u8::try_from(n?).ok())
        .collect::<Option<Vec<u8>>>()
        .map(|b| <OsString as std::os::unix::ffi::OsStringExt>::from_vec(b).into());
    #[cfg(windows)]
    return units
        .map(|n| u16::try_from(n?).ok())
        .collect::<Option<Vec<u16>>>()
        .map(|w| <OsString as std::os::windows::ffi::OsStringExt>::from_wide(&w).into());
    #[cfg(not(any(unix, windows)))]
    None
}

/// Reads the arguments after the program's name. The error is a sentence for the user.
pub fn parse(args: impl IntoIterator<Item = OsString>, program: Program) -> Result<Args, String> {
    let mut out = Args::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        // A name that is not valid Unicode can only be a file.
        let Some(text) = arg.to_str() else {
            out.targets.push(Target { path: arg.into(), ..Target::default() });
            continue;
        };
        match text {
            "--" => {
                // Names after it are taken as they are, with their colons and dashes.
                out.targets.extend(args.by_ref().map(|a| Target { path: a.into(), ..Target::default() }));
            }
            "-n" | "--new-window" => out.new_window = true,
            "-a" | "--add" => out.add = true,
            "-w" | "--wait" => out.wait = true,
            "-h" | "--help" => out.help = true,
            "-v" | "-V" | "--version" => out.version = true,
            "-" if program == Program::Command => out.stdin = true,
            "--command" if program == Program::Command => {
                let id = args.next().and_then(|a| a.into_string().ok()).ok_or("--command needs the name of a command")?;
                let is_object = |a: &OsString| a.to_str().is_some_and(|t| t.trim_start().starts_with('{'));
                let value = match args.next_if(is_object).and_then(|a| a.into_string().ok()) {
                    Some(text) => serde_json::from_str(&text).map_err(|e| format!("the arguments of {id} are not valid JSON: {e}"))?,
                    None => json!({}),
                };
                out.command = Some((id, value));
            }
            // What macOS adds when it starts an app: options of its own, each with a value.
            _ if program == Program::App && text.starts_with("-psn_") => {}
            _ if program == Program::App && (text.starts_with("-NS") || text.starts_with("-Apple")) => {
                args.next_if(|a| !a.to_string_lossy().starts_with('-'));
            }
            _ if text.starts_with('-') => return Err(format!("there is no option {text}; --help lists them")),
            _ => out.targets.push(target(text, &|p| p.exists())),
        }
    }
    Ok(out)
}

/// `src/main.rs:12:5` is line 12, column 5 of that file, unless a file has exactly this name.
fn target(text: &str, exists: &dyn Fn(&Path) -> bool) -> Target {
    let whole = Target { path: text.into(), line: None, column: None };
    if exists(Path::new(text)) {
        return whole;
    }
    let number = |t: &str| t.parse::<usize>().ok().filter(|n| *n > 0);
    let Some((before, last)) = text.trim_end_matches(':').rsplit_once(':') else { return whole };
    let Some(last) = number(last) else { return whole };
    let (path, line, column) = match before.rsplit_once(':').and_then(|(path, line)| Some((path, number(line)?))) {
        Some((path, line)) => (path, line, Some(last)),
        None => (before, last, None),
    };
    if path.is_empty() {
        return whole;
    }
    Target { path: path.into(), line: Some(line), column }
}

impl Args {
    /// Makes every path absolute, so that a process with another current folder understands it.
    pub fn absolute(mut self) -> Args {
        for t in &mut self.targets {
            t.path = std::path::absolute(&t.path).unwrap_or_else(|_| t.path.clone());
        }
        self
    }

    /// The parameters of the control channel's `open` for these arguments.
    pub fn open_params(&self, text: Option<String>) -> Value {
        let mut paths = Vec::new();
        for t in &self.targets {
            let mut entry = Map::new();
            entry.insert("path".into(), path_to_json(&t.path));
            for (name, value) in [("line", t.line), ("column", t.column)] {
                if let Some(value) = value {
                    entry.insert(name.into(), value.into());
                }
            }
            paths.push(Value::Object(entry));
        }
        let mut params = json!({"paths": paths, "wait": self.wait, "new_window": self.new_window, "add": self.add});
        // What the user clicked on, or the terminal, may hand this over. The desktop asks for it before
        // it lets a window of an app that runs already come to the front.
        let activation = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty());
        for (name, value) in [("text", text), ("activation", activation)] {
            if let (Some(value), Some(map)) = (value, params.as_object_mut()) {
                map.insert(name.into(), value.into());
            }
        }
        params
    }
}

/// The arguments of this process without its name.
pub fn of_process() -> impl Iterator<Item = OsString> {
    std::env::args_os().skip(1)
}

/// The value of an environment variable that says yes or no.
pub fn is_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(OsString::from), Program::App)
    }
    fn command(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(OsString::from), Program::Command)
    }
    fn at(path: &str, line: Option<usize>, column: Option<usize>) -> Target {
        Target { path: path.into(), line, column }
    }

    #[test]
    fn a_line_and_a_column_can_follow_a_name() {
        let parse = |text: &str| target(text, &|p| p == Path::new("a:7"));
        assert_eq!(parse("a.rs"), at("a.rs", None, None));
        assert_eq!(parse("a.rs:12"), at("a.rs", Some(12), None));
        assert_eq!(parse("a.rs:12:5"), at("a.rs", Some(12), Some(5)));
        assert_eq!(parse("a.rs:12:5:"), at("a.rs", Some(12), Some(5)), "as compilers print it");
        assert_eq!(parse("C:\\a.rs:3"), at("C:\\a.rs", Some(3), None));
        for name in ["C:\\a.rs", "a:b", "a.rs:0", ":12", "a.rs:", "a.rs:99999999999999999999999"] {
            assert_eq!(parse(name), at(name, None, None), "{name}");
        }
        assert_eq!(parse("a:7"), at("a:7", None, None), "a file with this very name goes first");
        assert_eq!(parse("a:7:2"), at("a", Some(7), Some(2)));
    }

    #[test]
    fn options_are_read_wherever_they_are() {
        let args = command(&["-w", "one.rs", "--new-window", "two.rs:3"]).unwrap();
        assert!(args.wait && args.new_window && !args.stdin);
        assert_eq!(args.targets, [at("one.rs", None, None), at("two.rs", Some(3), None)]);
        assert!(command(&["--help"]).unwrap().help);
        assert!(command(&["--add", "src"]).unwrap().add && app(&["-a", "src"]).unwrap().add);
        assert!(command(&["--version"]).unwrap().version);
        assert!(command(&["-"]).unwrap().stdin);
    }

    #[test]
    fn everything_after_two_dashes_is_a_name() {
        let args = command(&["-n", "--", "-w", "a:3", "--"]).unwrap();
        assert!(args.new_window && !args.wait);
        assert_eq!(args.targets, [at("-w", None, None), at("a:3", None, None), at("--", None, None)]);
    }

    #[test]
    fn unknown_options_are_refused_with_their_name() {
        assert!(command(&["--colour"]).unwrap_err().contains("--colour"));
        assert!(app(&["-"]).is_err(), "only the command line reads standard input");
        assert!(app(&["--command", "file.new"]).is_err());
    }

    #[test]
    fn what_macos_adds_is_left_out() {
        let args = app(&["-psn_0_12345", "-NSDocumentRevisionsDebugMode", "YES", "-AppleLanguages", "(en)", "a.rs", "-NSFlag", "-n"]).unwrap();
        assert_eq!(args.targets, [at("a.rs", None, None)]);
        assert!(args.new_window);
    }

    #[test]
    fn a_command_takes_arguments_only_as_an_object() {
        let args = command(&["--command", "find.show", r#"{"panel": "find"}"#]).unwrap();
        assert_eq!(args.command, Some(("find.show".into(), json!({"panel": "find"}))));
        let args = command(&["--command", "file.save", "a.rs"]).unwrap();
        assert_eq!(args.command, Some(("file.save".into(), json!({}))));
        assert_eq!(args.targets.len(), 1);
        assert!(command(&["--command"]).is_err());
        assert!(command(&["--command", "find.show", "{oops"]).unwrap_err().contains("find.show"));
    }

    #[test]
    fn a_variable_says_yes_unless_it_is_empty_or_zero() {
        for (value, on) in [(None, false), (Some(""), false), (Some("0"), false), (Some("1"), true), (Some("yes"), true)] {
            assert_eq!(is_on(value.map(OsStr::new)), on, "{value:?}");
        }
    }

    #[test]
    fn paths_travel_absolute_with_their_position() {
        // An empty name is no place, and the app says so.
        assert_eq!(command(&[""]).unwrap().absolute().targets, [at("", None, None)]);
        let args = command(&["-w", "a.rs:4:2"]).unwrap().absolute();
        let mut params = args.open_params(Some("text".into()));
        // Only there when the tests were started from a menu.
        params.as_object_mut().unwrap().remove("activation");
        let path = std::env::current_dir().unwrap().join("a.rs");
        assert_eq!(
            params,
            json!({"paths": [{"path": path, "line": 4, "column": 2}], "wait": true, "new_window": false, "add": false, "text": "text"})
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_name_that_is_not_unicode_is_a_file() {
        #[cfg(unix)]
        let (name, units, too_large) = (<OsString as std::os::unix::ffi::OsStringExt>::from_vec(vec![b'a', 0xFF]), json!([97, 255]), 256);
        #[cfg(windows)]
        let (name, units, too_large) = (<OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0x61, 0xD800]), json!([97, 0xD800]), 65536);
        let args = parse([name.clone()], Program::Command).unwrap();
        assert_eq!(args.targets, [Target { path: name.clone().into(), ..Target::default() }]);
        let params = args.open_params(None);
        assert_eq!(params["paths"][0]["path"], units);
        assert_eq!(path_from_json(&params["paths"][0]["path"]), Some(name.into()));
        assert_eq!(path_from_json(&json!("/a b/ü")), Some("/a b/ü".into()));
        for bad in [json!(null), json!(5), json!([too_large]), json!(["a"])] {
            assert_eq!(path_from_json(&bad), None, "{bad}");
        }
    }
}
