//! Syntax highlighting for NoteBrace: which language a file is in, what every piece of a line means,
//! and the outline of a file.
//!
//! The lexer is a stack of contexts run line by line. What it carries from one line to the next is a
//! [`LineState`], so a document can be highlighted from any line whose state is known, and after an
//! edit only as far as the states differ ([`Highlighter`]). The languages are TOML files in
//! `languages/`, written for this program; `languages/README.md` describes the format.

mod bundled;
mod bytes;
mod definition;
mod gap;
mod grammar;
mod highlighter;
mod lexer;
mod pattern;
mod registry;
mod scope;
mod stale;
mod state;
mod symbols;
#[cfg(test)]
mod tests;

pub use highlighter::Highlighter;
pub use lexer::lex_line;
pub use registry::{FoldStyle, IndentRules, LangId, Language, Registry, registry};
pub use scope::{Scope, Token};
pub use state::{LineState, initial_state};
pub use symbols::{Lines, Symbol, SymbolKind, symbols};
