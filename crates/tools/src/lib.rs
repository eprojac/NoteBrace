//! Tools around the text: snippets, build recipes, Git, line diffs, whole-text transforms, tags and
//! abbreviations.
//!
//! Positions are UTF-8 byte offsets. Nothing in here panics on user input; long work (builds) runs
//! on its own thread and stops when its handle is dropped.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable, clippy::indexing_slicing, clippy::string_slice)
)]

pub mod abbreviation;
pub mod build;
pub mod diff;
pub mod git;
mod process;
pub mod snippet;
pub mod tag;
pub mod transform;
mod util;

/// Called from a background thread when there is something new to poll.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;
