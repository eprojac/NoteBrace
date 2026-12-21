//! What Vim needs from the editor around it.

use std::ops::Range;

use notebrace_config::keys::Chord;
use notebrace_text::{Buffer, Edit, Selections};
use serde_json::Value;

/// Settings of the text in front that change what commands do.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Columns that a tab takes.
    pub tab_width: usize,
    /// Columns of one step of `>` and `<`.
    pub shift_width: usize,
    /// Whether indentation is made of spaces.
    pub spaces: bool,
    /// Whether the keys with Ctrl that Vim knows belong to it, and not to the other key bindings.
    pub ctrl_keys: bool,
    /// Whether text that is yanked, deleted and put goes through the clipboard of the system too.
    pub clipboard: bool,
    /// Letters that leave insert mode when they are typed one after the other, such as `jk`; or empty.
    pub leave_insert: String,
    /// What starts a comment to the end of the line in this language, if anything does.
    pub line_comment: Option<String>,
    /// Whether a new line starts with the indentation of the one it is opened from.
    pub auto_indent: bool,
}

/// Where a command that scrolls puts the line of the caret.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Top,
    Middle,
    Bottom,
}

/// The editor, as Vim sees it: the text in front, its carets, and the commands of the editor.
pub trait Host {
    /// The text in front.
    fn text(&self) -> &Buffer;
    /// Which text that is. Marks and jumps belong to one.
    fn text_id(&self) -> u64;
    /// Its path, so that a mark in it finds it again.
    fn path(&self) -> Option<String>;
    fn options(&self) -> Options;

    fn carets(&self) -> Selections;
    /// Puts the carets somewhere and brings them into view. In visual mode they are the selected text,
    /// a piece for each line of a block, and [`Vim::cursor`](crate::Vim::cursor) says where the cursor is.
    fn set_carets(&mut self, carets: Selections);

    /// Changes the text, in any order of `edits`, and puts the carets to `after`, which count in the
    /// text as it is then. False when the text cannot be changed, which the editor has said then.
    fn edit(&mut self, edits: Vec<Edit>, after: Selections) -> bool;
    /// Everything that happens between these two is one step of undo.
    fn begin(&mut self);
    fn end(&mut self);
    /// Takes back one step, with the carets where they were before it. The range reaches from the first
    /// change to the last one, in the text as it is after that. `None` when there is nothing left.
    fn undo(&mut self) -> Option<Range<usize>>;
    /// Makes the step again that was taken back last, with the carets where they were after it.
    fn redo(&mut self) -> Option<Range<usize>>;
    /// The white space at the start of a line opened at `at`: after the line that ends there, or before
    /// the one that starts there.
    fn indent_at(&self, at: usize) -> String;

    /// What the editor does with a key that Vim leaves to it, such as a letter typed in insert mode: it
    /// may close a bracket or take a suggestion. Vim asks for it again when an insertion is repeated.
    fn press(&mut self, chord: Chord);

    /// The clipboard of the system.
    fn clipboard(&mut self) -> String;
    fn set_clipboard(&mut self, text: String);

    /// The lines that can be seen, from the first to the one after the last.
    fn shown(&self) -> Range<usize>;
    /// How many lines fit into the window, also when the text has not as many.
    fn height(&self) -> usize {
        self.shown().len()
    }
    /// Scrolls so that `line` is in this place.
    fn scroll_to(&mut self, line: usize, place: Place);
    /// The offset that many rows further down, or up, at the column of the caret. Rows and lines differ
    /// where lines wrap and blocks are folded.
    fn by_rows(&self, from: usize, rows: isize) -> usize;
    /// The part of a line that shows in one row with `at`, as a range of the text.
    fn row(&self, at: usize) -> Range<usize> {
        let line = self.text().line_of(at);
        self.text().line_start(line)..self.text().line_end(line)
    }
    /// The lines that show as one with `line`, because they are folded.
    fn folded(&self, line: usize) -> Range<usize> {
        line..line + 1
    }

    /// Runs a command of the editor, such as `go.definition`. The message says why it could not.
    fn run(&mut self, command: &str, args: Value) -> Result<(), String>;
    /// What a setting of the editor is now, such as `line_numbers`.
    fn setting(&self, name: &str) -> Value;
    /// A word for the status bar.
    fn say(&mut self, text: &str);
    /// Marks what was searched for, everywhere in the text: a regular expression as the crate
    /// `fancy-regex` reads it. `None` takes the marks away.
    fn mark_found(&mut self, pattern: Option<&str>);
}
