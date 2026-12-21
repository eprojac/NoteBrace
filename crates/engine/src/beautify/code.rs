//! Beautify for source code. What is selected decides which lines change; how they come out is the same
//! as when the whole text is laid out.

use std::ops::Range;
use std::path::PathBuf;

use notebrace_text::{Sel, Selections};
use notebrace_tools::transform::code::{Code, Laid, Places, Style, format, format_lines};
use notebrace_tools::transform::data;

use super::Made;
use crate::document::Document;
use crate::open::differences;
use crate::view::View;

/// A longer text is laid out in the background.
const AT_ONCE: usize = 50_000;
/// The longest line where the settings name no column, or one that no code fits in.
const LINE: usize = 100;
const SHORTEST_LINE: usize = 40;

/// Code to lay out, with all it needs, so that it can go to another thread.
pub(super) struct Job {
    text: String,
    code: Code,
    style: Style,
    /// Nothing for the whole text.
    selected: Vec<Range<usize>>,
    sels: Selections,
}

impl Job {
    /// Nothing when the text is in a language that cannot be laid out.
    pub fn new(view: &View, doc: &Document, selected: &[Range<usize>], projects: Vec<PathBuf>) -> Option<Self> {
        let code = language(&doc.language().key)?;
        let line = doc.settings.column_guides.first().copied().filter(|column| *column >= SHORTEST_LINE).unwrap_or(LINE);
        let style = Style { tabs: doc.indent.tabs, width: doc.indent.width, line, path: doc.path.clone(), projects };
        Some(Self { text: doc.buffer.to_text(), code, style, selected: selected.to_vec(), sels: view.sels.clone() })
    }

    /// What can be data and not code: a file that holds nothing but what a program printed, or a value that
    /// is selected. This only looks at the begin, see [`Self::is_data`].
    pub fn may_be_data(&self) -> bool {
        let begins = |text: &str| text.trim_start().starts_with(['{', '[']);
        match self.selected.as_slice() {
            [] => matches!(self.code, Code::JavaScript | Code::Jsx | Code::TypeScript | Code::Tsx | Code::Python) && begins(&self.text),
            // `[Test]` before a function is code.
            _ if matches!(self.code, Code::C | Code::Cpp | Code::CSharp) => self.parts().all(|p| p.trim_start().starts_with('{')),
            _ => self.parts().all(begins),
        }
    }

    /// Reads all of it, which takes a moment for a long text.
    pub fn is_data(&self) -> bool {
        self.may_be_data()
            && if self.selected.is_empty() { data::squeeze(&self.text).is_ok() } else { self.parts().all(|p| data::squeeze(p).is_ok()) }
    }

    fn parts(&self) -> impl Iterator<Item = &str> {
        self.selected.iter().filter_map(|r| self.text.get(r.clone()))
    }

    pub fn is_slow(&self) -> bool {
        self.text.len() > AT_ONCE || self.code.may_start_a_program()
    }

    pub fn run(&self) -> Result<Made, String> {
        let laid = match self.selected.as_slice() {
            [] => format(&self.text, self.code, &self.style),
            lines => format_lines(&self.text, self.code, &self.style, lines),
        };
        let Laid { text: new, by } = laid.map_err(|e| format!("Not beautified: {}", e.message(&self.text)))?;
        let places = Places::new(&self.text, &new);
        Ok(Made {
            edits: differences(&self.text, &new),
            sels: self.sels.iter().map(|s| Sel::new(places.of(s.anchor), places.of(s.head))).collect(),
            name: by.map_or_else(|| self.code.name().into(), |by| format!("{} with {by}", self.code.name())),
            data: None,
            minified: false,
        })
    }
}

/// The message for a language nobody here can lay out.
pub(super) fn cannot(language: &str) -> String {
    format!("{language} cannot be beautified. These can: {}", Code::NAMES)
}

fn language(key: &str) -> Option<Code> {
    Some(match key {
        "html" => Code::Html,
        "css" => Code::Css,
        "scss" => Code::Scss,
        "less" => Code::Less,
        "javascript" => Code::JavaScript,
        "jsx" => Code::Jsx,
        "typescript" => Code::TypeScript,
        "tsx" => Code::Tsx,
        "xml" => Code::Xml,
        "python" => Code::Python,
        "c" => Code::C,
        "cpp" => Code::Cpp,
        "csharp" => Code::CSharp,
        "java" => Code::Java,
        "qsharp" => Code::QSharp,
        "rust" => Code::Rust,
        _ => return None,
    })
}
