//! A block of columns over several lines, and what of each line lies in it. A tab, or a character two
//! columns wide, may lie in it in part: spaces stand for that part.

use notebrace_text::{cluster_at, cluster_width};

use crate::text::Text;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Block {
    /// The first column and the last one.
    pub first: usize,
    pub last: usize,
    /// `$`: up to the end of each line.
    pub to_end: bool,
}

/// What a piece is cut out for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    Yank,
    Delete,
    Insert,
    Append,
    Replace,
    Shift,
    Unshift,
}

/// The part of one line. Its columns and widths count in display columns, the others in bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Piece {
    pub start: usize,
    pub len: usize,
    /// Spaces in place of the part of a character that the edge of the block cuts.
    pub before: usize,
    pub after: usize,
    /// The column of the first character that starts in the block, and the one after the last.
    pub first: usize,
    pub end: usize,
    /// Columns of the characters at the edges.
    pub first_width: usize,
    pub last_width: usize,
    /// Columns and bytes of the white space in front of the block.
    pub blank: usize,
    pub blank_len: usize,
    /// The line ends before the block does.
    pub short: bool,
    /// The whole block lies in one character.
    pub one_char: bool,
}

impl Piece {
    pub fn end_byte(&self) -> usize {
        self.start + self.len
    }
}

pub fn piece(text: &Text, line: usize, block: &Block, cut: Cut) -> Piece {
    let (line, tab) = (text.line(line), text.tab());
    let wide = |at: usize, column: usize| cluster_width(cluster_at(&line, at), column, tab);
    let deletes = cut != Cut::Yank;
    let mut piece = Piece::default();
    let (mut at, mut before, mut column) = (0, 0, 0);
    while column < block.first && at < line.len() {
        let c = cluster_at(&line, at);
        piece.first_width = wide(at, column);
        column += piece.first_width;
        if matches!(c, " " | "\t") {
            piece.blank += piece.first_width;
            piece.blank_len += 1;
        } else {
            (piece.blank, piece.blank_len) = (0, 0);
        }
        before = at;
        at += c.len();
    }
    (piece.start, piece.first, piece.end) = (at, column, column);
    if column < block.first {
        piece.short = true;
        if !deletes || cut == Cut::Append {
            piece.after = block.last + 1 - block.first;
        }
        return piece;
    }
    piece.before = column - block.first;
    if deletes && piece.before > 0 {
        piece.before = piece.first_width - piece.before;
    }
    let mut end = at;
    if column > block.last {
        piece.one_char = true;
        let width = block.last + 1 - block.first;
        match cut {
            Cut::Insert => piece.after = piece.first_width - piece.before,
            Cut::Append => {
                piece.before += width;
                piece.after = piece.first_width - piece.before;
            }
            Cut::Delete | Cut::Replace | Cut::Shift => {
                piece.before = piece.first_width - (column - block.first);
                piece.after = column - block.last - 1;
            }
            Cut::Yank | Cut::Unshift => piece.before = width,
        }
    } else {
        let mut last = end;
        while column <= block.last && end < line.len() {
            last = end;
            piece.last_width = wide(end, column);
            column += piece.last_width;
            end += cluster_at(&line, end).len();
        }
        piece.end = column;
        if column <= block.last && matches!(cut, Cut::Yank | Cut::Append | Cut::Replace) {
            piece.short = true;
            piece.after = if cut == Cut::Append { block.last + 1 - column } else { 0 };
        } else if column > block.last {
            piece.after = column - block.last - 1;
            if !deletes && piece.after > 0 {
                piece.after = piece.last_width - piece.after;
                end = if end == at { end } else { last };
            }
        }
    }
    if deletes && piece.before > 0 {
        piece.start = before;
    }
    piece.len = end - piece.start;
    piece
}
