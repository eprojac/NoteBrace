//! One open editor: a window onto a document with its own carets, folds and scroll position.

use std::ops::Range;

use notebrace_text::{Bias, Buffer, Edit, OffsetMap, Selections};
use notebrace_tools::snippet::TransformMirror;
use serde::{Deserialize, Serialize};

use crate::bytes::BytesView;
use crate::display::DisplayMap;
use crate::document::DocId;
use crate::holes::Look;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ViewId(pub u64);

/// How the caret should come into view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reveal {
    /// Scroll as little as possible.
    Nearest,
    /// To the middle when it is off screen.
    Centre,
    /// To the middle always.
    ForceCentre,
    /// Until the line of the caret shows at an edge, and to the middle when it is far away.
    Edge,
}

/// A snippet whose fields Tab steps through.
#[derive(Clone, Debug)]
pub struct SnippetFields {
    /// Field ranges in visiting order, one list per caret the snippet was put at, with its choices.
    pub stops: Vec<Vec<Range<usize>>>,
    pub choices: Vec<Vec<String>>,
    pub current: usize,
    /// Places that show a field changed by a regular expression, with the index of that field.
    pub mirrors: Vec<(usize, TransformMirror)>,
}

/// What Earlier Selection goes back over.
#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    /// The selections before a move, with the number of undo steps there were: they fit the text as
    /// it was at that step.
    Moved(Selections, usize),
    /// A change of the text, with the number of undo steps there were after it.
    Edited(usize),
}

/// A line that was moved out because of the word typed on it.
#[derive(Clone, Debug, PartialEq)]
pub struct MovedOut {
    pub line: usize,
    /// The white space it had before.
    pub space: String,
    /// What it said then, such as `fi` or `else:`.
    pub word: String,
    /// How many lines the text had. With more or fewer, `line` may be another one.
    pub of: usize,
}

#[derive(Clone, Debug)]
pub struct View {
    pub id: ViewId,
    pub doc: DocId,
    pub sels: Selections,
    pub folds: Vec<Range<usize>>,
    /// Offsets, ascending.
    pub bookmarks: Vec<usize>,
    pub mark: Option<usize>,
    pub snippet: Option<SnippetFields>,
    /// Selections before the last moves, for Earlier Selection.
    pub past: Vec<Step>,
    pub future: Vec<Step>,
    /// `None` follows the settings.
    pub wrap: Option<bool>,
    pub display: DisplayMap,
    /// Columns and rows that fit, told by the front end.
    pub columns: usize,
    pub rows: usize,
    /// The row at the top, with the fraction scrolled past it, and the pixels scrolled right.
    pub scroll_row: f64,
    pub scroll_x: f32,
    pub reveal: Option<Reveal>,
    /// The bytes of the file show instead of its text.
    pub bytes: Option<BytesView>,
    /// A tab that the next previewed file replaces.
    pub preview: bool,
    /// Text marked by find while its panel is open.
    pub found: Vec<Range<usize>>,
    /// The document revision `found` was computed for.
    pub found_rev: u64,
    /// The text Find is limited to while "in selection" is on.
    pub find_area: Vec<Range<usize>>,
    /// Places on blank lines that New Line indented, cleaned when the caret leaves them.
    pub auto_blank: Vec<usize>,
    /// Lines that typing moved out, with the white space they had before: `fi` may become `find`.
    pub moved_out: Vec<MovedOut>,
    /// Add Next started from a word, so it looks for whole words.
    pub whole_word_run: bool,
    /// Removed lines shown above the line they were at, by the hunk's first line.
    pub open_hunks: Vec<usize>,
    /// Typing replaces the character after the caret.
    pub overwrite: bool,
}

/// Selection states kept for Earlier Selection.
const PAST: usize = 256;

impl View {
    pub fn new(id: ViewId, doc: DocId) -> Self {
        Self {
            id,
            doc,
            sels: Selections::caret(0),
            folds: Vec::new(),
            bookmarks: Vec::new(),
            mark: None,
            snippet: None,
            past: Vec::new(),
            future: Vec::new(),
            wrap: None,
            display: DisplayMap::default(),
            columns: 100,
            rows: 40,
            scroll_row: 0.0,
            scroll_x: 0.0,
            reveal: None,
            bytes: None,
            preview: false,
            found: Vec::new(),
            found_rev: u64::MAX,
            find_area: Vec::new(),
            auto_blank: Vec::new(),
            moved_out: Vec::new(),
            whole_word_run: false,
            open_hunks: Vec::new(),
            overwrite: false,
        }
    }

    /// Remembers the selections before a move.
    pub fn remember(&mut self, before: Selections, depth: usize) {
        if before != self.sels {
            self.step(Step::Moved(before, depth));
        }
    }

    /// Remembers that the text was changed: `depth` is the number of undo steps now, and `before` what
    /// it was.
    pub fn remember_edit(&mut self, depth: usize, before: usize) {
        // What was undone is no step any more.
        if let Some(i) = self.past.iter().position(|s| matches!(s, Step::Edited(d) if *d > depth)) {
            self.past.truncate(i);
        }
        if depth < before {
            // Taken back: what is the last step now was there before and has its place in `past`.
            self.future.clear();
            return;
        }
        self.step(Step::Edited(depth));
    }

    fn step(&mut self, step: Step) {
        // Typing goes on in the step it started.
        if self.past.last() != Some(&step) {
            self.past.push(step);
            if self.past.len() > PAST {
                self.past.remove(0);
            }
        }
        self.future.clear();
    }

    /// Ends a snippet once a caret has left it.
    pub fn leave_snippet(&mut self) {
        let Some(fields) = &self.snippet else { return };
        let all = || fields.stops.iter().flatten();
        let span = all().map(|r| r.start).min().unwrap_or(0)..=all().map(|r| r.end).max().unwrap_or(usize::MAX);
        if !self.sels.iter().all(|s| span.contains(&s.start()) && span.contains(&s.end())) {
            self.snippet = None;
        }
    }

    /// Moves everything tied to the text along with `edits`, except the selections. `buffer` is the text after them.
    pub fn follow(&mut self, edits: &[Edit], buffer: &Buffer) {
        let mut to = OffsetMap::new(edits);
        self.folds = crate::folding::follow(&self.folds, &mut to, buffer);
        for b in &mut self.bookmarks {
            *b = to.map(*b, Bias::Before);
        }
        self.bookmarks.dedup();
        self.mark = self.mark.map(|m| to.map(m, Bias::Before));
        if let Some(s) = &mut self.snippet {
            for (i, stop) in s.stops.iter_mut().enumerate() {
                for r in stop {
                    // The field being typed in grows; the others only move.
                    let grows = i == s.current;
                    let mapped = if grows { to.range(r, Bias::Before, Bias::After) } else { to.range(r, Bias::After, Bias::Before) };
                    *r = mapped.start..mapped.end.max(mapped.start);
                }
            }
            for (_, m) in &mut s.mirrors {
                let mapped = to.range(&m.range, Bias::After, Bias::Before);
                m.range = mapped.start..mapped.end.max(mapped.start);
            }
        }
        self.forget_found();
        self.find_area = self.find_area.iter().map(|r| to.range(r, Bias::Before, Bias::After)).collect();
        for a in &mut self.auto_blank {
            *a = to.map(*a, Bias::Before);
        }
        self.open_hunks.clear();
    }

    /// The matches of Find are not known any more.
    pub(crate) fn forget_found(&mut self) {
        self.found.clear();
        self.found_rev = u64::MAX;
    }

    /// Opens the folds that hide a caret or the edge of a selection.
    pub fn open_folds_at_carets(&mut self) {
        let sels = &self.sels;
        self.folds.retain(|f| !sels.iter().any(|s| (f.start < s.head && s.head < f.end) || (f.start < s.anchor && s.anchor < f.end)));
    }

    /// Brings the rows up to date with the text.
    pub fn sync(&mut self, buffer: &Buffer, wrap: Option<usize>, tab: usize, hanging: bool, look: &Look) {
        let len = buffer.len();
        self.folds.retain(|f| f.end <= len);
        self.display.sync(buffer, &mut self.folds, wrap, self.columns, tab, hanging, look, self.sels.all());
    }

    /// Scrolls to a row for [`Reveal::Edge`]. `shown` rows fit.
    pub fn scroll_to_edge(&mut self, row: usize, shown: f64) {
        let row = row as f64;
        let off = (row - self.scroll_row).min(0.0) + (row + 1.0 - self.scroll_row - shown).max(0.0);
        self.scroll_row = if off.abs() > shown / 2.0 { row - (shown / 2.0).floor() } else { self.scroll_row + off }.max(0.0);
    }

    pub fn max_scroll(&self, past_end: bool) -> f64 {
        let rows = self.display.row_count();
        if past_end { rows.saturating_sub(1) as f64 } else { rows.saturating_sub(self.rows) as f64 }
    }
}
