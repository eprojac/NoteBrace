//! Prints what the packages need from the list of kinds. Run by the scripts in `packaging`.

use std::io::Write;
use std::process::ExitCode;

use notebrace_kinds::package;

fn main() -> ExitCode {
    let text = match std::env::args().nth(1).as_deref() {
        Some("plist") => package::info_plist(),
        Some("desktop") => package::desktop_entry(),
        Some("mime") => package::mime_package(),
        _ => {
            _ = writeln!(std::io::stderr(), "Usage: kinds plist | desktop | mime");
            return ExitCode::from(2);
        }
    };
    match std::io::stdout().write_all(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
