//! Language servers: which there are for a language, whether one is installed, and talking to one
//! over its standard input and output.
//!
//! Nothing here blocks the caller. Every server has threads of its own that write, read and wait for
//! its end; they call the [`Wake`] they were given when there is something to ask for. Dropping a
//! [`Server`] ends its process, politely first and by force after a second.
//!
//! Lines count from 0 and columns are bytes into a line, as everywhere in the editor. What the
//! protocol counts in is worked out here and in [`Spot::column`].
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable, clippy::indexing_slicing, clippy::string_slice)
)]

mod answer;
mod find;
mod frame;
mod known;
mod process;
mod reading;
mod server;
mod talk;
mod units;
mod uri;

pub use answer::Spot;
pub use find::{Installed, Own, Program, words};
pub use known::usual;
pub use server::{Answer, Server, State, What, end_all};
pub use talk::Change;

/// Called from a background thread when there is something new to ask a server for.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// A lock that a thread which stopped in the middle does not take with it.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
