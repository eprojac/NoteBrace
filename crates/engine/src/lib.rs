//! NoteBrace's engine: the editing session and its commands.
//!
//! **Everything is a command.** Each thing a user can do is a [`CommandSpec`] with a stable id
//! (`lines.join`, `select.addNext`), a label, its menu, a parameter description and a `run`
//! function. Menus, keys, the list of commands, the `notebrace` command line and the control channel all
//! call [`Session::run`].
//!
//! The registry is adapted from WordCraft's engine (crates/engine/src/lib.rs), Copyright (c) 2026
//! ArtCraft Team and the WordCraft contributors, MIT OR Apache-2.0.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod beautify;
pub mod brackets;
pub mod bytes;
pub mod clipboard;
pub mod cmd;
pub mod completion;
pub mod context;
pub mod display;
pub mod document;
pub mod file_types;
pub mod find;
pub mod folding;
pub mod holes;
pub mod indent;
pub mod jobs;
pub mod jumps;
pub mod layout;
mod long_line;
mod many;
pub mod menu;
pub mod open;
pub mod palette;
pub mod prefs;
pub mod project;
pub mod request;
pub mod secrets;
pub mod seek;
pub mod servers;
pub mod session;
pub mod settings_window;
pub mod shortcuts;
pub mod spell;
pub mod symbols;
pub mod unsaved;
pub mod view;
pub mod vim;
pub mod words;

use std::collections::HashMap;

use serde_json::Value;

pub use notebrace_config as config;
pub use notebrace_files as files;
pub use notebrace_search as search;
pub use notebrace_syntax as syntax;
pub use notebrace_text as text;
pub use notebrace_tools as tools;
pub use notebrace_vim::{Mode as VimMode, Vim};

pub use context::Handled;
pub use document::{DocId, DocKind, Document};
pub use layout::{Group, Layout};
pub use request::{PaletteKind, Panel, Request};
pub use session::Session;
pub use view::{View, ViewId};

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum CmdError {
    #[error("unknown command `{0}`")]
    Unknown(String),
    #[error("bad parameters: {0}")]
    Params(String),
    #[error("{0}")]
    Disabled(String),
    #[error("{0}")]
    Failed(String),
}

impl CmdError {
    pub fn failed(e: impl std::fmt::Display) -> Self {
        Self::Failed(e.to_string())
    }
}

pub type CmdResult = Result<Value, CmdError>;

/// A registered command.
#[derive(Clone)]
pub struct CommandSpec {
    pub id: &'static str,
    /// What menus and the list of commands call it.
    pub label: &'static str,
    /// The group it is listed under: `Edit`, `Lines`, `Go`…
    pub area: &'static str,
    /// Parameter description for agents and key binding authors (`{"by": "words", "forward": bool}`).
    pub params: &'static str,
    /// Changes text: what it does becomes one undo step, and a read-only document refuses it.
    pub edits: bool,
    /// Listed in the list of commands. Commands that only make sense with parameters are not.
    pub palette: bool,
    /// Kept by the macro recorder.
    pub recorded: bool,
    /// `None` = enabled; `Some(reason)` = not now.
    pub enabled: fn(&Session) -> Option<&'static str>,
    /// Whether menus and the list of commands offer it just now. It may still run, with parameters that
    /// say what it is about.
    pub offered: fn(&Session) -> bool,
    pub run: fn(&mut Session, &Value) -> CmdResult,
}

fn always(_: &Session) -> Option<&'static str> {
    None
}

/// Needs a file in front.
pub fn needs_view(s: &Session) -> Option<&'static str> {
    s.active_view().is_none().then_some("no file is open")
}

impl CommandSpec {
    /// A command that changes text in the active view.
    pub const fn edit(id: &'static str, label: &'static str, area: &'static str, run: fn(&mut Session, &Value) -> CmdResult) -> Self {
        Self { id, label, area, params: "{}", edits: true, palette: true, recorded: true, enabled: needs_view, offered: |_| true, run }
    }
    /// A command that moves around the active view without changing its text.
    pub const fn motion(id: &'static str, label: &'static str, area: &'static str, run: fn(&mut Session, &Value) -> CmdResult) -> Self {
        Self { id, label, area, params: "{}", edits: false, palette: true, recorded: true, enabled: needs_view, offered: |_| true, run }
    }
    /// A command about the window, files or the app.
    pub const fn app(id: &'static str, label: &'static str, area: &'static str, run: fn(&mut Session, &Value) -> CmdResult) -> Self {
        Self { id, label, area, params: "{}", edits: false, palette: true, recorded: false, enabled: always, offered: |_| true, run }
    }
    pub const fn params(mut self, p: &'static str) -> Self {
        self.params = p;
        self
    }
    pub const fn hidden(mut self) -> Self {
        self.palette = false;
        self
    }
    pub const fn when(mut self, f: fn(&Session) -> Option<&'static str>) -> Self {
        self.enabled = f;
        self
    }
    pub const fn offered(mut self, f: fn(&Session) -> bool) -> Self {
        self.offered = f;
        self
    }
}

/// All commands by id.
pub struct Registry {
    specs: Vec<CommandSpec>,
    by_id: HashMap<&'static str, usize>,
}

impl Registry {
    pub fn new(specs: Vec<CommandSpec>) -> Self {
        let by_id = specs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        Self { specs, by_id }
    }
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.by_id.get(id).and_then(|i| self.specs.get(*i))
    }
    pub fn all(&self) -> &[CommandSpec] {
        &self.specs
    }
}

/// Parameter helpers.
pub mod p {
    use serde_json::Value;

    use crate::CmdError;

    pub fn str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
        v.get(k).and_then(Value::as_str)
    }
    pub fn req_str<'a>(v: &'a Value, k: &str) -> Result<&'a str, CmdError> {
        str(v, k).ok_or_else(|| CmdError::Params(format!("`{k}` (text) is required")))
    }
    pub fn f64(v: &Value, k: &str) -> Option<f64> {
        v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite())
    }
    pub fn usize(v: &Value, k: &str) -> Option<usize> {
        v.get(k).and_then(Value::as_u64).and_then(|x| usize::try_from(x).ok())
    }
    pub fn req_usize(v: &Value, k: &str) -> Result<usize, CmdError> {
        usize(v, k).ok_or_else(|| CmdError::Params(format!("`{k}` (a whole number) is required")))
    }
    pub fn bool(v: &Value, k: &str) -> Option<bool> {
        v.get(k).and_then(Value::as_bool)
    }
    /// `k` as a flag that is off when absent.
    pub fn flag(v: &Value, k: &str) -> bool {
        bool(v, k).unwrap_or(false)
    }
}
