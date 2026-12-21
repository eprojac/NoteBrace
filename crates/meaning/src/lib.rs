//! Finds short texts, such as the settings, by their words and by what they mean: "my eyes hurt at
//! night" finds the dark mode. Everything happens on this computer.
//!
//! A small table of word vectors ([`model`]) turns a text into a direction, and the cosine of the
//! angle between two directions says how close their meanings are. Words that are typed as they
//! stand, or only begun, count as well ([`index`]), because a table of meanings knows nothing of
//! half a word.

mod index;
mod model;
mod words;

pub use index::{Entry, Fit, Hit, Index};
pub use words::marks;
