//! Snippets: short bodies with stops to tab through, mirrors, choices, variables and
//! regular-expression transforms.
//!
//! The body language:
//!
//! | Written | Meaning |
//! |---|---|
//! | `$1`, `${1}` | a stop; the same number again mirrors it |
//! | `${1:text}` | a stop with a default, which may hold further stops |
//! | `${1\|a,b\|}` | a stop with choices (`\,` and `\|` are literal) |
//! | `$0` | where the caret ends up |
//! | `$NAME`, `${NAME:text}` | a variable, with a fallback when it is missing or empty |
//! | `${1/re/format/flags}`, `${NAME/re/format/flags}` | the value changed by a regular expression |
//! | `\$`, `\}`, `\\` | the plain character |
//!
//! Transform formats know `$1`, `${1}`, `${1:/upcase}` (`downcase`, `capitalize`, `camelcase`,
//! `pascalcase`, `snakecase`, `kebabcase`), `${1:+if}`, `${1:-else}`, `${1:?if:else}`, `\n`, `\t`
//! and the case switches `\U \L \E \u \l`. Flags are `g`, `i`, `m`, `s` and `x`.

mod expand;
mod library;
mod parse;
mod transform;

use std::collections::BTreeMap;
use std::ops::Range;

pub use expand::TransformMirror;
pub use library::{SnippetDef, builtin, load_dir};
pub use parse::parse;

/// A parsed snippet body.
#[derive(Clone, Debug)]
pub struct Snippet {
    nodes: Vec<parse::Node>,
    /// The body, kept so that a variable can look up how its line is indented.
    source: String,
}

/// What a snippet is expanded with.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// Variable values by name. The bundled snippets use `TM_SELECTED_TEXT` and `TM_FILENAME_BASE`.
    pub vars: BTreeMap<String, String>,
    /// Put before every line but the first.
    pub indent: String,
    /// What a tab in the body becomes. Empty keeps the tab.
    pub tab: String,
}

/// The text to insert and the stops in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    /// In visiting order. `$0` is last; it is added at the end of the text when the body has none.
    pub stops: Vec<Stop>,
}

/// One numbered stop.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub number: u32,
    /// Byte ranges in the expanded text. The first is the editable one, the rest mirror it.
    pub ranges: Vec<Range<usize>>,
    pub choices: Vec<String>,
}

impl Snippet {
    /// The text with every stop, mirror and variable filled in.
    pub fn expand(&self, cx: &Context) -> Expansion {
        self.expand_with_transforms(cx).0
    }

    /// Like [`Snippet::expand`], with the places that show a stop changed by a regular expression.
    /// They are not part of the stops: typing must go through [`TransformMirror::apply`].
    pub fn expand_with_transforms(&self, cx: &Context) -> (Expansion, Vec<TransformMirror>) {
        expand::expand(self, cx)
    }
}

/// `text` written so that a snippet body inserts it unchanged.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if matches!(c, '$' | '}' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
