//! Finding things: fuzzy matching for the palettes, find and replace in a text, the index of a
//! project's files, and find in files.
//!
//! Nothing here knows about documents or windows. Positions are UTF-8 byte offsets, text uses `\n`.
//! Background work ([`index::FileIndex`], [`in_files::Job`]) runs on its own threads, calls the
//! [`Wake`] it was given when there is something new to read, and stops when its handle is dropped. In a
//! web page there are no threads and the files are in memory: the work is done before it returns.
// What walks a disk and shares out work between threads is left over in a web page.
#![cfg_attr(target_family = "wasm", allow(dead_code, unused_imports))]

pub mod by_name;
pub mod find;
mod fold;
pub mod fuzzy;
pub mod glob;
pub mod in_files;
#[cfg(target_family = "wasm")]
mod in_memory;
pub mod index;

/// Called from a background thread when new results can be picked up.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;
