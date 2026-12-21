#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo, clippy::unimplemented, clippy::unreachable)]
#![warn(missing_docs)]
// In a web page the files are in memory (see `memory`), and the code that writes to a disk is left over.
#![cfg_attr(target_family = "wasm", allow(dead_code, unused_imports, clippy::drop_non_drop))]
//! Files for NoteBrace: reading text in any common encoding, writing it back without ever leaving a
//! half-written file, the folders the app keeps its own state in, and noticing what other programs
//! change.
//!
//! - [`load`] reads a file into text with `\n` line endings and reports its encoding, its line
//!   ending and a [`Stamp`] of the version that was read.
//! - [`save`] writes the text back in that encoding and line ending. It replaces the file in one
//!   step and refuses when the file is no longer the version that was read.
//! - [`store`] keeps JSON values (the session, the window layout) the same way.
//! - [`watch`] reports open files and folders that change on disk.
//! - [`ops`] creates, renames, duplicates and trashes files for the side bar.
//! - [`memory`] stands in for the disk in a web page.

pub mod control_key;
mod detect;
pub mod dirs;
mod encoding;
mod endings;
mod error;
pub mod fs;
mod load;
#[cfg(any(target_family = "wasm", test))]
pub mod memory;
mod names;
pub mod ops;
mod real;
mod save;
mod stamp;
pub mod store;
pub mod watch;

pub use encoding::Encoding;
pub use endings::LineEnding;
pub use error::FileError;
pub use load::{Decoded, Loaded, MAX_FILE_SIZE, decode, load, looks_binary, read_bytes};
pub use real::canonical;
pub use save::{SaveOptions, encode, save, sweep_leftovers, write_bytes};
pub use stamp::{Stamp, stamp};

/// Called from a background thread when there is something to collect, so the app draws a frame.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// Whether these tests run under Wine, which differs from Windows in two things they look at: it calls
/// a file whose name is too long missing instead of giving the name as the reason, and it does nothing
/// when a name should only change its letter case.
#[cfg(test)]
fn on_wine() -> bool {
    cfg!(windows) && std::path::Path::new(r"C:\windows\system32\winecfg.exe").exists()
}

/// For a test that needs other environment variables than the ones the tests were started with. They
/// cannot be changed safely while other tests run, so the test runs itself again in a process of its own.
#[cfg(test)]
mod again {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    const FOLDER: &str = "NOTEBRACE_TEST_FOLDER";

    /// In the process that [`run`] started: the folder it was given.
    pub(crate) fn folder() -> Option<PathBuf> {
        std::env::var_os(FOLDER).map(PathBuf::from)
    }

    /// Runs the test `name` with `variables`. It has to pass there as well.
    pub(crate) fn run(name: &str, folder: &Path, variables: &[(&str, &OsStr)]) {
        let mut test = std::process::Command::new(std::env::current_exe().unwrap());
        let done = test.args(["--exact", name]).env(FOLDER, folder).envs(variables.iter().copied()).output().unwrap();
        let output = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && output.contains("1 passed"), "{output}");
    }
}
