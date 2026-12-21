//! The text of a document: a rope addressed by UTF-8 byte offsets, the selections over it, edit
//! transactions and their undo history, and the motions that move a caret.
//!
//! Text in memory always uses `\n`; a line's text never includes it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod buffer;
mod columns;
mod edit;
mod history;
mod motion;
mod selection;

pub use buffer::{Buffer, LONG_LINE, Point};
pub use columns::{cluster_at, cluster_width, column_of, indent_columns, indent_len, indent_text, pass_columns};
pub use edit::{Bias, Edit, OffsetMap, map_offset, normalise};
pub use history::{EditKind, History, KeptHistory, Step};
pub use motion::{is_word_char, next_subword, next_word_end, prev_subword, prev_word_start, word_at};
pub use selection::{Sel, Selections};
