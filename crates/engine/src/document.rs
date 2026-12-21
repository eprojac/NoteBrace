//! An open text: its buffer, language, history and what is known about its file.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notebrace_config::Settings;
use notebrace_files::{Encoding, LineEnding, Stamp};
use notebrace_search::in_files::Jump;
use notebrace_syntax::{Highlighter, LangId, Language, Lines, Scope, Symbol, registry};
use notebrace_text::{Bias, Buffer, Edit, History, OffsetMap};
use notebrace_tools::build::Problem;
use notebrace_tools::diff::Hunk;
use notebrace_tools::transform::detect_indent;

use crate::brackets::{Finder, scope_at, scope_in};
use crate::bytes::Bytes;
use crate::holes::Look;
use crate::indent::IndentStyle;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct DocId(pub u64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocKind {
    /// A file, or a new text that can become one.
    File,
    /// The results of Find in Files: lines lead to files.
    FindResults,
    /// The output panel. Not in a tab.
    Output,
}

/// [`Lines`] over a buffer.
pub struct BufferLines<'a>(pub &'a Buffer);

impl Lines for BufferLines<'_> {
    fn line_count(&self) -> usize {
        self.0.line_count()
    }
    fn line(&self, i: usize) -> Cow<'_, str> {
        self.0.line(i)
    }
    fn line_up_to(&self, i: usize, limit: usize) -> Cow<'_, str> {
        let start = self.0.line_start(i);
        self.0.slice_cow(start..self.0.line_end(i).min(start + limit))
    }
}

/// Lines `first..first + old` became `new` lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LineSpan {
    pub first: usize,
    pub old: usize,
    pub new: usize,
    /// Bytes at the start of the first line and at the end of the last one that are the same still.
    pub head: usize,
    pub tail: usize,
}

impl LineSpan {
    /// The lines each edit changes, last first. `buffer` is the text before them.
    pub fn all(buffer: &Buffer, edits: &[Edit]) -> Vec<LineSpan> {
        let span = |e: &Edit| {
            let (first, last) = (buffer.line_of(e.range.start), buffer.line_of(e.range.end));
            LineSpan {
                first,
                old: last - first + 1,
                new: e.text.bytes().filter(|b| *b == b'\n').count() + 1,
                head: e.range.start - buffer.line_start(first),
                tail: buffer.line_end(last) - e.range.end,
            }
        };
        edits.iter().rev().map(span).collect()
    }
}

/// What the change marks in the gutter compare with.
#[derive(Clone, Debug, Default)]
pub enum Baseline {
    /// Not asked yet: the text as last saved.
    #[default]
    Saved,
    /// The file as committed.
    Committed(Arc<str>),
}

pub struct Document {
    pub id: DocId,
    pub kind: DocKind,
    pub buffer: Buffer,
    pub history: History,
    pub path: Option<PathBuf>,
    /// A name given to a text without a file.
    pub name: Option<String>,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    pub indent: IndentStyle,
    pub highlighter: Highlighter,
    pub settings: Arc<Settings>,
    pub stamp: Option<Stamp>,
    /// The text as last read or saved.
    pub saved: Buffer,
    pub baseline: Baseline,
    pub hunks: Vec<Hunk>,
    /// The revision `hunks` describe, and the one being compared now.
    pub hunks_rev: Option<u64>,
    pub diffing: bool,
    /// Where each line of a results text leads.
    pub jumps: Vec<Option<Jump>>,
    pub match_spans: Vec<std::ops::Range<usize>>,
    /// The secrets in such a text, as the files they are in tell them.
    pub hidden: Arc<Vec<std::ops::Range<usize>>>,
    /// Errors a build reported for this file.
    pub problems: Vec<Problem>,
    /// The file is gone, or differs from what this text came from.
    pub missing: bool,
    pub changed_on_disk: bool,
    pub read_only: bool,
    /// Not text: the buffer is empty, and what shows are the bytes of the file. Nothing is ever written
    /// to it.
    pub binary: bool,
    /// The bytes of the file, while a tab shows them.
    pub bytes: Option<Bytes>,
    /// Whether these must not be shown now: what that was worked out for, and the answer.
    pub(crate) veil: Option<(Look, u64, bool)>,
    /// Something in the file could not be read in its encoding. Saving would lose it.
    pub lossy: bool,
    /// It looked like bytes, and the user chose an encoding to see it as text all the same.
    pub as_text: bool,
    /// The user picked the language or indentation; saving under another name keeps them.
    pub lang_chosen: bool,
    pub indent_chosen: bool,
    pub edited_at: Instant,
    symbols: Option<(u64, Arc<Vec<Symbol>>)>,
    /// They are being listed in the background.
    pub(crate) listing: bool,
}

/// How long one keystroke may spend on highlighting before drawing.
const LEX_BUDGET: Duration = Duration::from_millis(6);
/// Listing the symbols of a longer text takes longer than a key may.
const LISTED_AT_ONCE: usize = 100_000;
/// Lines longer than this are not read again for a single key.
const LONG_LINE: usize = 64 * 1024;

/// What a text without a name is called by.
pub(crate) fn first_words(line: &str) -> String {
    line.trim().chars().take(36).collect()
}

impl Document {
    pub fn new(id: DocId, kind: DocKind, text: &str, lang: LangId, settings: Arc<Settings>) -> Self {
        let buffer = Buffer::new(text);
        let mut doc = Self {
            id,
            kind,
            saved: buffer.clone(),
            buffer,
            history: History::new(),
            path: None,
            name: None,
            encoding: Encoding::UTF8,
            line_ending: LineEnding::native(),
            indent: IndentStyle::default(),
            highlighter: Highlighter::new(lang),
            settings,
            stamp: None,
            baseline: Baseline::Saved,
            hunks: Vec::new(),
            hunks_rev: None,
            diffing: false,
            jumps: Vec::new(),
            match_spans: Vec::new(),
            hidden: Arc::default(),
            problems: Vec::new(),
            missing: false,
            changed_on_disk: false,
            read_only: false,
            binary: false,
            bytes: None,
            veil: None,
            lossy: false,
            as_text: false,
            lang_chosen: false,
            indent_chosen: false,
            edited_at: Instant::now(),
            symbols: None,
            listing: false,
        };
        doc.find_indent();
        doc
    }

    /// Takes the indentation from the text or, when that does not tell, from the settings.
    pub fn find_indent(&mut self) {
        if self.indent_chosen {
            return;
        }
        let s = &self.settings;
        let width = s.indent_width.clamp(1, 16);
        self.indent = IndentStyle { tabs: !s.indent_with_spaces, width };
        if s.indent_from_file {
            let end = self.buffer.len().min(200_000);
            if let Some((tabs, w)) = detect_indent(&self.buffer.slice_cow(0..end)) {
                self.indent = IndentStyle { tabs, width: if tabs { width } else { w } };
            }
        }
    }

    pub fn lang(&self) -> LangId {
        self.highlighter.lang()
    }

    pub fn language(&self) -> &'static Language {
        registry().get(self.lang())
    }

    /// The language at `offset`: JavaScript inside a page's script, for one.
    pub fn language_at(&self, offset: usize) -> &'static Language {
        registry().get(self.highlighter.state_before(self.buffer.line_of(offset)).language())
    }

    /// Too big for wrapping, highlighting and everything that reads all of it.
    pub fn is_large(&self) -> bool {
        self.buffer.len() as u64 > self.settings.large_file_limit
    }

    pub fn set_lang(&mut self, lang: LangId) {
        self.highlighter.set_lang(lang);
        self.symbols = None;
        self.find_indent();
    }

    /// The file's name, or the first words of a text without one. What shows is
    /// [`crate::Session::title_of`].
    pub fn title(&self) -> String {
        if let Some(name) = self.path.as_deref().and_then(Path::file_name) {
            return name.to_string_lossy().into_owned();
        }
        if let Some(name) = &self.name {
            return name.clone();
        }
        self.named_by().map(|line| first_words(&self.buffer.line_head(line))).unwrap_or_else(|| "untitled".into())
    }

    /// The line that gives a text without a name one.
    pub(crate) fn named_by(&self) -> Option<usize> {
        let lines = 0..if self.path.is_none() && self.name.is_none() { self.buffer.line_count().min(20) } else { 0 };
        lines.into_iter().find(|i| !self.buffer.line_head(*i).trim().is_empty())
    }

    /// Closing it would lose something.
    pub fn is_dirty(&self) -> bool {
        // A file that was there and is gone: the only copy is here now.
        let gone = self.missing && self.stamp.is_some();
        self.kind == DocKind::File && !self.binary && (gone || !self.history.is_saved()) && !(self.path.is_none() && self.buffer.is_empty())
    }

    /// Makes the edits and keeps everything that is tied to line numbers in step. Returns the
    /// inverse and the lines that changed, last first.
    pub fn apply(&mut self, edits: &[Edit]) -> (Vec<Edit>, Vec<LineSpan>) {
        let spans = LineSpan::all(&self.buffer, edits);
        if self.kind == DocKind::FindResults {
            self.move_results(edits);
        }
        let inverse = self.buffer.apply(edits);
        for s in &spans {
            self.highlighter.invalidate(s.first, s.old, s.new);
            for p in &mut self.problems {
                if p.line > s.first + s.old {
                    p.line = p.line + s.new - s.old;
                }
            }
            // Rough until the next comparison: later hunks move with their lines.
            for h in &mut self.hunks {
                if h.new.start >= s.first + s.old {
                    h.new = h.new.start + s.new - s.old..h.new.end + s.new - s.old;
                }
            }
        }
        self.edited_at = Instant::now();
        (inverse, spans)
    }

    /// Keeps the lines of results with what they lead to. Called before the text changes.
    fn move_results(&mut self, edits: &[Edit]) {
        let b = &self.buffer;
        self.jumps.resize(self.jumps.len().max(b.line_count()), None);
        for e in edits.iter().rev() {
            let (first, last) = (b.line_of(e.range.start), b.line_of(e.range.end));
            let more = e.text.bytes().filter(|b| *b == b'\n').count();
            // Whole lines that go, or come in front of one, leave the line after them alone.
            let whole = e.range.start == b.line_start(first) && (last > first || e.text.ends_with('\n'));
            let gone = if whole { first..last } else { first + 1..last + 1 };
            self.jumps.splice(gone, std::iter::repeat_n(None, more));
        }
        let mut to = OffsetMap::new(edits);
        let moved = self.match_spans.iter().map(|r| to.range(r, Bias::After, Bias::Before));
        self.match_spans = moved.filter(|r| r.start < r.end).collect();
        if !self.hidden.is_empty() {
            let mut to = OffsetMap::new(edits);
            let moved = self.hidden.iter().map(|r| to.range(r, Bias::Before, Bias::After));
            self.hidden = Arc::new(moved.filter(|r| r.start < r.end).collect());
        }
    }

    /// Highlights down to `line`, within a budget that keeps typing smooth. True when done.
    pub fn highlight_to(&mut self, line: usize) -> bool {
        if self.is_large() {
            return true;
        }
        let Self { buffer, highlighter, .. } = self;
        highlighter.advance(&BufferLines(buffer), line.min(buffer.line_count()), LEX_BUDGET)
    }

    /// Right only as far as the text is highlighted: see [`crate::Session::know_scopes`].
    pub fn scope_at(&self, offset: usize) -> Scope {
        scope_at(&self.buffer, &self.highlighter, offset)
    }

    /// The scope of what is typed at `offset`. At the end of a line nothing stands there yet, and it is
    /// what the line would go on with: an open string goes on.
    pub fn scope_typed_at(&self, offset: usize) -> Scope {
        let b = &self.buffer;
        let line = b.line_of(offset);
        if offset != b.line_end(line) || b.line_len(line) > LONG_LINE {
            return self.scope_at(offset);
        }
        let text = b.line(line);
        let mut tokens = Vec::new();
        notebrace_syntax::lex_line(&self.highlighter.state_before(line), &format!("{text} "), &mut tokens);
        scope_in(&tokens, text.len())
    }

    /// Brackets of the language at `offset`.
    pub fn brackets_at(&self, offset: usize) -> Finder<'_> {
        Finder { buffer: &self.buffer, hl: &self.highlighter, brackets: &self.language_at(offset).brackets }
    }

    /// Every symbol Go > Symbol in This File lists: nothing for a large text. Kept until the text changes.
    pub fn symbols(&mut self) -> Arc<Vec<Symbol>> {
        if self.is_large() {
            return Arc::default();
        }
        if let Some((rev, symbols)) = &self.symbols
            && *rev == self.buffer.rev()
        {
            return symbols.clone();
        }
        let found = Arc::new(notebrace_syntax::symbols(self.lang(), &BufferLines(&self.buffer)));
        self.symbols = Some((self.buffer.rev(), found.clone()));
        found
    }

    /// [`Self::symbols`], unless listing them takes a while. Then they are listed in the background.
    pub(crate) fn symbols_at_once(&mut self) -> Option<Arc<Vec<Symbol>>> {
        if self.buffer.len() <= LISTED_AT_ONCE { Some(self.symbols()) } else { self.symbol_cache() }
    }

    /// [`Self::symbols`] while typing: of a longer text those from a moment ago.
    pub(crate) fn symbols_lately(&mut self) -> Arc<Vec<Symbol>> {
        self.symbols_at_once().or_else(|| self.symbols.as_ref().map(|(_, s)| s.clone())).unwrap_or_default()
    }

    /// Whether [`Self::symbols_lately`] is behind the text.
    pub(crate) fn needs_list(&self) -> bool {
        !self.listing && self.buffer.len() > LISTED_AT_ONCE && !self.is_large() && self.symbol_cache().is_none()
    }

    /// Takes the symbols that were listed in the background.
    pub(crate) fn take_symbols(&mut self, rev: u64, lang: LangId, symbols: Arc<Vec<Symbol>>) {
        self.listing = false;
        if lang == self.lang() && self.symbols.as_ref().is_none_or(|(r, _)| *r != self.buffer.rev()) {
            self.symbols = Some((rev, symbols));
        }
    }

    /// What [`Self::symbols`] found last, when the text is still the same.
    pub(crate) fn symbol_cache(&self) -> Option<Arc<Vec<Symbol>>> {
        self.symbols.as_ref().filter(|(rev, _)| *rev == self.buffer.rev()).map(|(_, s)| s.clone())
    }

    /// The folder relative names in this text start from.
    pub fn folder(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }

    pub fn baseline_text(&self) -> Arc<str> {
        match &self.baseline {
            Baseline::Saved => self.saved.text(),
            Baseline::Committed(text) => text.clone(),
        }
    }
}
