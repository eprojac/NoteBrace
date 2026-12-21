//! Whole-text transforms: lines, letter case, wrapping, indentation and encodings.
//!
//! Every function takes text and gives text back; what they are applied to (a selection, a file) is
//! the caller's business. Windows line endings survive wherever lines are touched.

mod case;
pub mod code;
pub mod data;
mod encode;
mod indent;
mod lines;
mod wrap;

pub use case::{camel, kebab, lower, pascal, snake, swap, title, upper};
pub use encode::{decode_base64, encode_base64, html_decode, html_encode, url_decode, url_encode};
pub use indent::{detect_indent, spaces_to_tabs, tabs_to_spaces, trim_trailing};
pub use lines::{SortOptions, reverse_lines, shuffle_lines, sort_lines, unique_lines};
pub use wrap::wrap_paragraph;

/// A place for a message, such as "line 3, column 5", with the column in characters.
fn line_and_column(text: &str, at: usize) -> String {
    let before = text.get(..at).unwrap_or(text);
    let line = before.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().trim_start_matches('\u{feff}').chars().count() + 1;
    format!("line {line}, column {column}")
}
