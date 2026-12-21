//! What the user can change: settings, key bindings and colours.
//!
//! - [`settings`]: the typed [`Settings`], the commented default file, and edits that keep comments.
//! - [`keys`]: chords, bindings with contexts, the default key files and the [`keys::Keymap`] that
//!   turns key presses into commands.
//! - [`pages`]: the pages of the settings window.
//! - [`scheme`]: colour schemes for the text and the interface colours derived from them.
//!
//! Every file is JSON with comments. A mistake in one is reported in plain words with its line and
//! the rest of the file still works; nothing a file holds can stop the editor from starting.

mod jsonc;
pub mod keys;
pub mod pages;
pub mod scheme;
pub mod settings;

pub use settings::Settings;

/// The platform whose keys and names are used.
pub use craft_keymap::Platform;
