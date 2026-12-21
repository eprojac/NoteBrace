//! What the `notebrace` command and the app share: reading the command line, and talking to a running
//! app through its control channel.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod args;
pub mod client;
pub mod launch;

/// More text than this is not taken from standard input.
pub const MOST_INPUT: usize = 48_000_000;
