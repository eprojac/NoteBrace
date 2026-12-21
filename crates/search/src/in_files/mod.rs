//! Find in files: a search over the project folders on background threads, and the text of its
//! results buffer.

mod decode;
mod filter;
mod format;
mod hits;
#[cfg(test)]
mod tests;
mod work;

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::find::{Finder, Options};
use crate::index::ScanOptions;

pub use format::{Formatted, Jump, format};
pub use work::{Job, start};

/// What to search for and where.
#[derive(Clone)]
pub struct Request {
    pub pattern: String,
    pub options: Options,
    /// The project folders. Each file is searched once, however many folders or links lead to it; a link
    /// counts only when the file itself is not among the files searched. A root can also be a file.
    pub roots: Vec<PathBuf>,
    /// Unsaved buffers, searched instead of the file on disk. One that has no file yet is searched
    /// when its path lies in a root. Without any roots, all of these are searched and nothing else.
    pub open_texts: Vec<(PathBuf, Arc<str>)>,
    /// Where to look, separated by commas: `src/, *.rs, -*/target/*`.
    ///
    /// * `src/` or `src` (no dot, no wildcard): only in folders of this name, at any depth; `//src/`
    ///   only right in the project folder. `/home/me/notes` is a folder anywhere on the disk, even
    ///   outside the roots, and `~/` is the home folder.
    /// * `*.rs`, `src/*.rs`: only files like this. `main.rs`: a file of this name, or what is in a folder
    ///   of this name.
    /// * With folders and files, both have to fit: `src/, *.rs` are the Rust files in `src`.
    /// * `-` in front leaves out files or folders.
    pub filter: String,
    pub scan: ScanOptions,
    /// Files larger than this are not searched, and counted in [`LeftOut`]; 0 means no limit.
    pub max_file_size: u64,
    /// Stop after this many matches; 0 means no limit.
    pub max_matches: usize,
    /// Reads what is text but not Unicode, as the editor does when the settings name an encoding.
    pub older: Option<Older>,
    /// Finds parts of a file with matches that the results tell again in [`Formatted::marks`].
    pub marks: Option<Marks>,
}

/// Parts of the text of a file, in bytes and in order.
#[derive(Clone)]
pub struct Marks(pub Arc<dyn Fn(&Path, &str) -> Vec<Range<usize>> + Send + Sync>);

/// From bytes to text, `None` when they do not fit.
#[derive(Clone)]
pub struct Older(pub Arc<dyn Fn(&[u8]) -> Option<String> + Send + Sync>);

/// A line with matches.
#[derive(Clone, Debug, PartialEq)]
pub struct LineHit {
    /// Counts from 0.
    pub line: usize,
    /// The line without its end. Of a very long line only the part around the matches; matches far
    /// apart in such a line give several hits with the same line number.
    pub text: String,
    /// The matches in `text`, in bytes. A match over several lines has a span in each of them, up to
    /// twenty lines.
    pub spans: Vec<Range<usize>>,
    /// Where `text` starts in the line; more than 0 only for very long lines.
    pub offset: usize,
    /// The line goes on after `text`.
    pub cut: bool,
}

/// The matches in one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileHits {
    pub path: PathBuf,
    pub hits: Vec<LineHit>,
    /// Lines around the hits by number (from 0), up to [`MAX_CONTEXT`] on each side: the ones above a
    /// hit...
    pub before: BTreeMap<usize, String>,
    /// ...and the ones below a hit that are not already in `before`. Very long lines are cut.
    pub after: BTreeMap<usize, String>,
    /// What [`Request::marks`] found in all these lines, by their numbers: the line and the part of it.
    pub marks: Vec<(usize, Range<usize>)>,
}

/// How many lines around a hit are kept; [`format()`] shows no more than this.
pub const MAX_CONTEXT: usize = 2;

/// What a search did.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Summary {
    /// Text files read to the end.
    pub files_searched: usize,
    pub files_matched: usize,
    pub matches: usize,
    pub cancelled: bool,
    /// There are more matches than [`Request::max_matches`].
    pub truncated: bool,
    /// The pattern is too slow for some of the files: a message for the user.
    pub problem: Option<String>,
    pub left_out: LeftOut,
}

/// Files that a search was to look through and did not.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LeftOut {
    /// Larger than [`Request::max_file_size`].
    pub large: usize,
    /// Pictures, programs and the like.
    pub not_text: usize,
    /// Files and folders.
    pub unreadable: usize,
    /// Files that [`ScanOptions::file_exclude`] names.
    pub excluded: usize,
}

/// News from a [`Job`].
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A file with matches. The order is the order the threads finish in.
    File(FileHits),
    /// The search is over; nothing comes after this.
    Done(Summary),
}

/// Replace every match in one text, as the editor does for each file of "replace in files". Returns
/// the new text and the number of replacements; the caller writes the file.
pub fn replace_in_text(text: &str, request: &Request, replacement: &str) -> Result<(String, usize), String> {
    Finder::new(&request.pattern, &request.options)?.replace_all(text, replacement)
}
