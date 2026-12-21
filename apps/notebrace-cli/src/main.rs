//! `notebrace`: opens files in NoteBrace from the terminal, and runs its commands from scripts.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use notebrace_cli::args::{self, Args, Program};
use notebrace_cli::{MOST_INPUT, launch};
use notebrace_files::dirs;
use serde_json::{Value, json};

const HELP: &str = "\
notebrace: open files in NoteBrace

Usage: notebrace [options] [file[:line[:column]] | folder | -]...
       notebrace --command ID [ARGUMENTS]

  -                  open what arrives on standard input as a new text
  -w, --wait         return when the files are closed
  -n, --new-window   open them in a window of their own
  -a, --add          add folders to the window in front
  --command ID JSON  run a command in the window in front, with arguments as a JSON object
  --                 everything after it is a name, even when it starts with a dash
  --version          print the version
  -h, --help         print this
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // Unlike `eprintln!`, no panic when nobody reads it.
            let _ = writeln!(std::io::stderr(), "notebrace: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print(text: &str) -> Result<(), String> {
    match std::io::stdout().write_all(text.as_bytes()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn run() -> Result<(), String> {
    let args = args::parse(args::of_process(), Program::Command)?.absolute();
    if args.help {
        return print(HELP);
    }
    if args.version {
        return print(&format!("NoteBrace {}\n", env!("CARGO_PKG_VERSION")));
    }
    let text = if args.stdin { Some(standard_input()?) } else { None };
    let opens = text.is_some() || args.new_window || !args.targets.is_empty();
    let mut app = if opens || args.command.is_none() {
        // With a command to run afterwards, waiting for the files comes last.
        let first = Args { wait: args.wait && args.command.is_none(), ..args.clone() };
        launch::open(&dirs::settings(), &first.open_params(text))?
    } else {
        launch::connect(&dirs::settings())?
    };
    if let Some((id, value)) = &args.command {
        let result = app.call("command", json!({"id": id, "args": value}))?;
        if !matches!(&result, Value::Null | Value::Bool(_)) && result != json!({}) {
            print(&format!("{result}\n"))?;
        }
        if args.wait && !args.targets.is_empty() {
            app.call("open", args.open_params(None))?;
        }
    }
    Ok(())
}

fn standard_input() -> Result<String, String> {
    let mut input = std::io::stdin().lock();
    if input.is_terminal() {
        let keys = if cfg!(windows) { "Control-Z and Enter" } else { "Control-D" };
        let _ = writeln!(std::io::stderr(), "notebrace: type the text, then press {keys} on an empty line");
    }
    let mut bytes = Vec::new();
    input.by_ref().take(MOST_INPUT as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > MOST_INPUT {
        return Err("standard input holds more text than fits; save it to a file and open that".into());
    }
    Ok(notebrace_files::decode(bytes, None).text)
}
