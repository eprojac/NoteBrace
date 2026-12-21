//! Our own layout for the languages with braces, for a computer without a program that does it better.
//!
//! It changes white space only and leaves every line break where it is: the indentation of the lines,
//! the spaces where the rules of all styles agree, blanks at the end of lines, and more than two empty
//! lines. Where it is not sure, it leaves a line as it is. Our [`super::same`] looks at the result.

mod certain;
mod gaps;
mod indent;
#[cfg(test)]
mod tests;

use super::scan::{self, Kind, Piece};
use super::{Code, Style, Trouble};

/// More brackets in each other than this are no code that somebody wrote.
const DEEPEST: usize = 500;

/// A line of code: the pieces `first..last`, of which the last can go over several lines of the text.
struct Line {
    first: usize,
    last: usize,
    /// Where its text begins, with the white space.
    start: usize,
    /// The column of its first piece.
    old: usize,
    /// Empty lines before it.
    empty: usize,
}

/// The text cut into pieces and lines, which nothing changes any more.
struct View<'t> {
    text: &'t str,
    code: Code,
    /// Columns of one step of the indentation.
    unit: usize,
    /// Columns a tab stands for.
    tab: usize,
    pieces: Vec<Piece>,
    lines: Vec<Line>,
    /// For every bracket the place of the other one.
    pairs: Vec<Option<usize>>,
    /// `#if` takes brackets apart in a way that nobody can follow: the indentation stays.
    frozen: bool,
}

pub(super) fn tidy(text: &str, code: Code, style: &Style) -> Result<String, Trouble> {
    let pieces = scan::pieces(text, code)?;
    let unit = style.width.clamp(1, 16);
    let tab = if style.tabs { unit } else { tab_width(text, unit) };
    let mut view = View { text, code, unit, tab, pieces, lines: Vec::new(), pairs: Vec::new(), frozen: false };
    view.lines = view.cut_lines();
    view.pair_up()?;
    let columns = indent::columns(&view);
    let gaps = gaps::Gaps::new(&view);
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    // The column of the comment at the end of the line before, as it was and as it is.
    let mut beside: Option<(usize, usize)> = None;
    for (n, (line, mut column)) in view.lines.iter().zip(columns).enumerate() {
        out.extend(std::iter::repeat_n('\n', line.empty.min(2)));
        let goes_on = beside.filter(|(old, _)| view.lead(line).is_none() && line.old == *old && line.empty == 0);
        if let Some((_, new)) = goes_on {
            column = indent::Column { new, follows: None, base: 0 };
        }
        view.write_indent(&mut out, line, &column, style.tabs);
        let moved = column.new as isize - line.old as isize;
        let comment = gaps.write(&mut out, n, line, moved, style.tabs);
        beside = comment.map(|(old, new)| (line.old + old, column.new + new)).or(goes_on);
        out.push('\n');
    }
    Ok(out)
}

/// What a tab stands for in a file that is indented with spaces. Old files have tabs for eight columns
/// among them, others for one step. The one that fits better to the lines around is taken.
fn tab_width(text: &str, unit: usize) -> usize {
    if unit == 8 || !text.contains('\t') {
        return unit;
    }
    let (mut wide, mut narrow, mut before) = (0usize, 0usize, None);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let space = line.len() - line.trim_start_matches([' ', '\t']).len();
        let head = line.get(..space).unwrap_or_default();
        if let (true, Some(before)) = (head.starts_with('\t'), before) {
            wide += usize::from(column_of(head, 8).abs_diff(before) <= unit);
            narrow += usize::from(column_of(head, unit).abs_diff(before) <= unit);
        }
        before = (!head.contains('\t') && space > 0).then_some(space);
    }
    if wide > narrow { 8 } else { unit }
}

/// The column behind `text` when it stands at the begin of a line.
fn column_of(text: &str, tab: usize) -> usize {
    text.chars().fold(0, |column, c| step(column, c, tab))
}

fn step(column: usize, c: char, tab: usize) -> usize {
    if c == '\t' { column + tab - column % tab } else { column + 1 }
}

impl<'t> View<'t> {
    fn word(&self, i: usize) -> &'t str {
        self.pieces.get(i).and_then(|p| self.text.get(p.start..p.end)).unwrap_or_default()
    }

    fn kind(&self, i: usize) -> Option<Kind> {
        self.pieces.get(i).map(|p| p.kind)
    }

    /// The white space before the piece `i`.
    fn space_before(&self, i: usize) -> &'t str {
        let from = i.checked_sub(1).and_then(|b| self.pieces.get(b)).map_or(0, |p| p.end);
        self.pieces.get(i).and_then(|p| self.text.get(from..p.start)).unwrap_or_default()
    }

    fn is_code(&self, i: usize) -> bool {
        self.kind(i).is_some_and(|k| !matches!(k, Kind::Comment | Kind::Directive))
    }

    /// The next piece after `i` that is code.
    fn next(&self, i: usize) -> usize {
        (i + 1..self.pieces.len()).find(|i| self.is_code(*i)).unwrap_or(self.pieces.len())
    }

    /// The last piece before `i` that is code.
    fn before(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|i| self.is_code(*i))
    }

    fn word_before(&self, i: usize) -> &'t str {
        self.before(i).map_or("", |i| self.word(i))
    }

    fn pair(&self, i: usize) -> Option<usize> {
        self.pairs.get(i).copied().flatten()
    }

    fn cut_lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            let space = self.space_before(i);
            let breaks = space.bytes().filter(|b| *b == b'\n').count();
            if let Some(line) = lines.last_mut().filter(|_| breaks == 0) {
                line.last = i + 1;
                continue;
            }
            let start = piece.start - space.len() + space.rfind('\n').map_or(0, |i| i + 1);
            let old = column_of(self.text.get(start..piece.start).unwrap_or_default(), self.tab);
            // At the begin of the text there is no end of a line before.
            lines.push(Line { first: i, last: i + 1, start, old, empty: if i == 0 { 0 } else { breaks - 1 } });
        }
        lines
    }

    /// The first piece of a line that is code.
    fn lead(&self, line: &Line) -> Option<usize> {
        (line.first..line.last).find(|i| self.is_code(*i))
    }

    /// Nothing but comments comes after the piece `i` in its line.
    fn ends_line(&self, i: usize) -> bool {
        let next = self.next(i);
        next >= self.pieces.len() || (i + 1..=next).any(|n| self.space_before(n).contains('\n'))
    }

    /// Finds the pairs of brackets. The parts of an `#if` are alternatives: each begins with the brackets
    /// that were open before it.
    fn pair_up(&mut self) -> Result<(), Trouble> {
        let mut pairs = vec![None; self.pieces.len()];
        let mut open: Vec<usize> = Vec::new();
        let mut saved: Vec<(Vec<usize>, Option<Vec<usize>>)> = Vec::new();
        let mut conditions = false;
        let mut trouble = None;
        for (i, piece) in self.pieces.iter().enumerate() {
            match (piece.kind, self.word(i)) {
                (Kind::Directive, word) => {
                    conditions |= scan::condition(word).is_some();
                    match scan::condition(word) {
                        Some(scan::Condition::If(_)) => saved.push((open.clone(), None)),
                        Some(scan::Condition::Else) => {
                            if let Some((before, first)) = saved.last_mut() {
                                let end = std::mem::replace(&mut open, before.clone());
                                first.get_or_insert(end);
                            }
                        }
                        Some(scan::Condition::End) => {
                            if let Some((_, Some(first))) = saved.pop() {
                                open = first;
                            }
                        }
                        None => {}
                    }
                }
                (Kind::Sign, "(" | "[" | "{") => open.push(i),
                (Kind::Sign, word @ (")" | "]" | "}")) => match open.pop() {
                    Some(from) if matches!((self.word(from), word), ("(", ")") | ("[", "]") | ("{", "}")) => {
                        // Each part of an `#if` can close it: the first one counts.
                        pairs.get_mut(from).into_iter().for_each(|pair| _ = pair.get_or_insert(i));
                        pairs.get_mut(i).into_iter().for_each(|pair| *pair = Some(from));
                    }
                    Some(from) => {
                        trouble.get_or_insert(Trouble::at(self.start(from), "this bracket is closed by another kind of bracket"));
                    }
                    None => {
                        trouble.get_or_insert(Trouble::at(piece.start, "this bracket was never opened"));
                    }
                },
                _ => {}
            }
            if open.len() > DEEPEST {
                return Err(Trouble::at(piece.start, "the brackets are nested too deeply"));
            }
        }
        if let Some(from) = open.last() {
            trouble.get_or_insert(Trouble::at(self.start(*from), "this bracket is never closed"));
        }
        self.pairs = pairs;
        self.frozen = trouble.is_some();
        if conditions { Ok(()) } else { trouble.map_or(Ok(()), Err) }
    }

    /// The colon of `case a:`, which begins at `from`.
    fn case_colon(&self, from: usize) -> Option<usize> {
        let (mut i, mut questions) = (self.next(from), 0usize);
        loop {
            match self.word(i) {
                "(" | "[" | "{" => i = self.pair(i)?,
                "?" => questions += 1,
                ":" if questions > 0 => questions -= 1,
                ":" => return Some(i),
                ";" | "}" | "->" | "" => return None,
                _ => {}
            }
            i = self.next(i);
        }
    }

    fn start(&self, i: usize) -> usize {
        self.pieces.get(i).map_or(self.text.len(), |p| p.start)
    }

    /// The white space `line` had.
    fn old_space(&self, line: &Line) -> &'t str {
        self.text.get(line.start..self.start(line.first)).unwrap_or_default()
    }

    fn write_indent(&self, out: &mut String, line: &Line, column: &indent::Column, tabs: bool) {
        let old = self.old_space(line);
        if column.new == line.old && (column.follows.is_some() || self.tab != self.unit || self.frozen) {
            out.push_str(old);
            return;
        }
        // A line that goes on keeps what it has more than the line before it: tabs, then spaces to a column.
        let before = column.follows.and_then(|n| self.lines.get(n));
        if let Some(before) = before
            && let Some(more) = old.strip_prefix(self.old_space(before))
            && column.new + before.old == line.old + column.base
        {
            blanks(out, column.base, self.unit, tabs);
            out.push_str(more);
            return;
        }
        blanks(out, column.new, self.unit, tabs);
    }
}

/// White space up to `column`.
fn blanks(out: &mut String, column: usize, unit: usize, tabs: bool) {
    if tabs {
        out.extend(std::iter::repeat_n('\t', column / unit));
    }
    out.extend(std::iter::repeat_n(' ', if tabs { column % unit } else { column }));
}
