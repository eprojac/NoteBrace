#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo, clippy::unimplemented, clippy::unreachable)]
#![warn(missing_docs)]
//! Files as bytes, for files that are no text.
//!
//! - [`Source`] reads the parts of a file that are asked for and keeps some of them, so that a file
//!   of any size opens at once.
//! - [`search`] finds bytes and text, [`strings`] lists the readable parts, [`overview`] sums up
//!   what is where. They run on threads of their own, as a [`Job`].
//! - [`meaning`] says what some bytes are as numbers, characters and dates, [`known`] which type of
//!   file starts like this, and [`form`] writes bytes down for the clipboard.

pub mod form;
mod job;
pub mod known;
pub mod meaning;
pub mod overview;
pub mod search;
mod source;
pub mod strings;

pub use job::Job;
pub use source::Source;

/// Called from a background thread when there is something new to pick up.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// What sort of byte one is, for its colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    /// 00.
    Zero,
    /// A character of ASCII, or the white space of texts.
    Readable,
    /// The other codes below 20, and 7F.
    Control,
    /// 80 to FE.
    High,
    /// FF.
    Full,
}

impl Sort {
    /// All of them, in the order of [`overview::Part::shares`].
    pub const ALL: [Sort; 5] = [Sort::Zero, Sort::Readable, Sort::Control, Sort::High, Sort::Full];

    /// The sort of one byte.
    pub fn of(byte: u8) -> Sort {
        match byte {
            0 => Sort::Zero,
            b'\t' | b'\n' | b'\r' | 0x20..=0x7E => Sort::Readable,
            0x01..=0x1F | 0x7F => Sort::Control,
            0x80..=0xFE => Sort::High,
            0xFF => Sort::Full,
        }
    }
}
