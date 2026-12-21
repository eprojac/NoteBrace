//! From buffer lines to the rows on screen: soft wrap, folds, and what shows in a shorter form.
//!
//! A row is a run of the buffer. A line that is too wide for the view becomes several rows; a fold
//! hides the text inside it and joins what is left of its first and last line into one row, which
//! is never wrapped. A line of megabytes always breaks into rows, also in a view that does not wrap:
//! nothing could show it in one. In such a line, and in a text of many megabytes, secrets are looked for
//! when they are about to show.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use notebrace_text::{Buffer, Sel, cluster_at, cluster_width, indent_columns, pass_columns};

use crate::document::LineSpan;
use crate::holes::{Hole, Look, Reader, Stand};
use crate::long_line::{self, LongLine};
use crate::many;
use crate::secrets::State;

/// Columns a fold's marker takes.
pub const FOLD_COLUMNS: usize = 3;
/// The narrowest a view wraps to.
const MIN_WRAP: usize = 10;

/// Parts of the text to look at again, before they are read as one.
const MOST_UNREAD: usize = 64;

/// One row on screen. `start..end` are offsets in the buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Row {
    /// The buffer line it starts on.
    pub line: usize,
    pub start: usize,
    pub end: usize,
    /// The first row of its line, which carries the line number.
    pub first: bool,
    /// Columns a continued row is moved right.
    pub indent: usize,
}

/// A visible part of a row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Piece {
    Text(Range<usize>),
    /// Hidden text, shown as a marker.
    Fold(Range<usize>),
    /// Text that something shorter stands for.
    Hole(Range<usize>, Stand),
}

#[derive(Clone, PartialEq, Debug)]
enum Breaks {
    Unknown,
    /// Where each continued row starts, as bytes in the line. Empty: the line fits.
    At(Box<[u32]>),
    /// One of [`DisplayMap::longs`].
    Long,
}

/// How lines break.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Shape {
    /// Columns of a row.
    pub width: usize,
    pub tab: usize,
    /// Continued rows are indented like their line.
    pub hanging: bool,
}

impl Shape {
    /// Columns the continued rows of `line` are moved right: its indentation, at most half the view.
    /// The beginning of the line will do.
    pub fn hang(&self, line: &str) -> usize {
        if self.hanging { indent_columns(line, self.tab).min(self.width / 2) } else { 0 }
    }
}

/// Lines that one core works on in one go.
const PART: usize = 2048;

/// Puts `new` in place of what is known about `lines`. All of it is in the order of the lines.
fn replace<T>(all: &mut Vec<(usize, T)>, lines: &Range<usize>, new: impl IntoIterator<Item = (usize, T)>) {
    let at = |line: usize| all.partition_point(|(l, _)| *l < line);
    let (a, b) = (at(lines.start), at(lines.end));
    all.splice(a..b, new);
}

/// What `f` makes of `0..count`, cut into parts for all cores when that is a lot.
fn in_parts<T: Send>(count: usize, f: impl Fn(Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    if count <= PART {
        return f(0..count);
    }
    many::map(count.div_ceil(PART), |i| f(i * PART..((i + 1) * PART).min(count))).into_iter().flatten().collect()
}

/// From line `line` on, which starts on row `row`, every line is one row. Until the next of these.
#[derive(Clone, Copy, Debug)]
struct Step {
    line: usize,
    row: usize,
}

/// Secrets in a text too large to look at all of it: those of each part that was asked for.
#[derive(Debug, Default)]
struct Near(Mutex<(u64, BTreeMap<usize, Arc<[Range<usize>]>>)>);

/// About how much is looked at in one go, and more than anybody reads: so much is not looked through for
/// what one command or a status bar wants to know.
const NEAR: usize = 16 * 1024;
pub(crate) const FAR: usize = 4 * NEAR;

impl Clone for Near {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Near {
    fn forget(&mut self) {
        *self = Self::default();
    }

    /// The secrets that `range` of `buffer` touches.
    fn secrets(&self, buffer: &Buffer, look: &Look, range: &Range<usize>) -> Vec<Range<usize>> {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (rev, parts) = &mut *guard;
        if *rev != buffer.rev() {
            (*rev, *parts) = (buffer.rev(), BTreeMap::new());
        }
        let mut reader = Reader::new(look.clone(), buffer, None);
        let mut out = Vec::new();
        for i in range.start / NEAR..=range.end / NEAR {
            let part = parts.entry(i).or_insert_with(|| {
                let end = buffer.snap(((i + 1) * NEAR).min(buffer.len()));
                reader.secrets(buffer.snap(i * NEAR)..end).into()
            });
            out.extend(part.iter().filter(|r| r.start < range.end && range.start < r.end).cloned());
        }
        crate::secrets::joined(out)
    }
}

/// The rows of one view. Call [`DisplayMap::sync`] before asking it anything.
#[derive(Clone, Debug, Default)]
pub struct DisplayMap {
    wrap: Option<usize>,
    /// How lines break that do: all of them while wrapping, else the very long ones.
    shape: Shape,
    folds: Vec<Range<usize>>,
    /// One entry per buffer line while wrapping.
    breaks: Vec<Breaks>,
    /// While wrapping, `starts[line]` is the first row of `line`; one more entry than lines.
    starts: Vec<u32>,
    /// Without wrapping nearly every line is one row: the places where that is not so.
    steps: Vec<Step>,
    longs: Vec<LongLine>,
    /// What to show in a shorter form, the lines that have such parts, and those not looked at yet.
    look: Look,
    holes: Vec<(usize, Box<[Hole]>)>,
    unread: Vec<Range<usize>>,
    /// What lines leave open for the next one: a secret may go over several.
    states: Vec<(usize, State)>,
    near: Near,
    /// The line and the start of each hole that is open because a caret is in it.
    open: Vec<(usize, usize)>,
    lines: usize,
    rows: usize,
    stale: bool,
}

impl DisplayMap {
    /// Brings the map up to date. `wrap` is the width in columns; `columns` is the width of the view,
    /// for very long lines in one that does not wrap. Folds in such lines are taken out: they would join
    /// all of it into one row. They are in order, and none is inside of another. `look` says what shows
    /// in a shorter form, but where the `carets` are.
    pub fn sync(
        &mut self,
        buffer: &Buffer,
        folds: &mut Vec<Range<usize>>,
        wrap: Option<usize>,
        columns: usize,
        tab: usize,
        hanging: bool,
        look: &Look,
        carets: &[Sel],
    ) {
        let wrap = wrap.map(|w| w.max(MIN_WRAP));
        let shape = Shape { width: wrap.unwrap_or(columns.max(MIN_WRAP)), tab, hanging };
        self.stale |= self.wrap != wrap || self.lines != buffer.line_count();
        if self.look != *look {
            self.holes.clear();
            self.states.clear();
            self.near.forget();
            self.unread.clear();
            self.unread.push(0..buffer.line_count());
            self.breaks.clear();
            self.stale = true;
        }
        self.look.clone_from(look);
        self.read_holes(buffer);
        self.open_holes(buffer, carets);
        if self.shape != shape {
            self.stale |= wrap.is_some() || !self.longs.is_empty();
            self.breaks.clear();
            self.longs.iter_mut().for_each(LongLine::forget);
        }
        if wrap.is_none() {
            // Nobody keeps them up to date from here on.
            self.breaks = Vec::new();
        }
        (self.wrap, self.shape, self.lines) = (wrap, shape, buffer.line_count());
        if self.stale {
            self.find_longs(buffer);
        }
        if !self.longs.is_empty() {
            folds.retain(|f| self.long(buffer.line_of(f.start)).is_none() && self.long(buffer.line_of(f.end)).is_none());
        }
        if self.folds != *folds {
            self.folds.clone_from(folds);
            self.stale = true;
        }
        if !std::mem::take(&mut self.stale) {
            return;
        }
        self.starts.clear();
        self.steps.clear();
        if wrap.is_some() { self.count_rows(buffer) } else { self.find_steps(buffer) }
    }

    /// Looks for holes in the lines that changed, and in those after them as long as what is left open is
    /// not what it was.
    fn read_holes(&mut self, buffer: &Buffer) {
        let mut unread = std::mem::take(&mut self.unread);
        if self.look.large || self.look == Look::default() {
            return;
        }
        unread.sort_by_key(|r| r.start);
        for lines in unread {
            let lines = lines.start..lines.end.min(buffer.line_count());
            let parts = lines.len().div_ceil(PART);
            let part = |i: usize| lines.start + i * PART..(lines.start + (i + 1) * PART).min(lines.end);
            // Each part begins with what the first line leaves open, which is mostly right for a table.
            let start = self.look.start(buffer);
            let look = &self.look;
            let found = many::map(parts, |i| {
                let state = if part(i).start > 0 { start } else { State::default() };
                let (mut holes, mut states, mut state) = (Vec::new(), Vec::new(), state);
                for line in part(i) {
                    let (found, next) = look.read(buffer, line, state);
                    holes.extend((!found.is_empty()).then(|| (line, found.into_boxed_slice())));
                    states.extend((next != State::default()).then_some((line, next)));
                    state = next;
                }
                (holes, states)
            });
            let (mut holes, mut states) = (Vec::new(), Vec::new());
            for (some, left) in found {
                holes.extend(some);
                states.extend(left);
            }
            replace(&mut self.holes, &lines, holes);
            replace(&mut self.states, &lines, states);
            // What each part began with was a guess.
            for i in 0..=parts {
                self.go_on(buffer, part(i).start.min(lines.end));
            }
        }
    }

    /// What the lines above `line` leave open.
    fn state_before(&self, line: usize) -> State {
        let at = |line: usize| self.states.binary_search_by_key(&line, |(l, _)| *l).ok().and_then(|i| self.states.get(i));
        line.checked_sub(1).and_then(at).map_or(State::default(), |(_, state)| *state)
    }

    /// Reads on from line `from` until one leaves the same open as before.
    fn go_on(&mut self, buffer: &Buffer, from: usize) {
        let (mut holes, mut states) = (Vec::new(), Vec::new());
        let (mut line, mut state) = (from, self.state_before(from));
        while line < buffer.line_count() {
            let (found, next) = self.look.read(buffer, line, state);
            if *found != *self.all_holes(line)
                && let Some(breaks) = self.breaks.get_mut(line)
            {
                (*breaks, self.stale) = (Breaks::Unknown, true);
            }
            holes.extend((!found.is_empty()).then(|| (line, found.into_boxed_slice())));
            states.extend((next != State::default()).then_some((line, next)));
            (line, state) = (line + 1, next);
            if next == self.state_before(line) {
                break;
            }
        }
        replace(&mut self.holes, &(from..line), holes);
        replace(&mut self.states, &(from..line), states);
    }

    /// Shows all of a long word while a caret or an end of a selection is in the part that is left out.
    fn open_holes(&mut self, buffer: &Buffer, carets: &[Sel]) {
        if self.holes.is_empty() {
            self.open.clear();
            return;
        }
        let mut open: Vec<(usize, usize)> = Vec::new();
        for at in carets.iter().flat_map(|s| [s.head, s.anchor]) {
            let line = buffer.line_of(at);
            let column = at - buffer.line_start(line);
            let inside = |h: &&Hole| h.stand == Stand::Dots && h.start < column && column < h.end;
            open.extend(self.all_holes(line).iter().find(inside).map(|h| (line, h.start)));
        }
        open.sort_unstable();
        open.dedup();
        if open == self.open {
            return;
        }
        // Their lines may take more rows now, or fewer.
        for (line, _) in self.open.iter().chain(&open) {
            if let Some(breaks) = self.breaks.get_mut(*line) {
                (*breaks, self.stale) = (Breaks::Unknown, true);
            }
        }
        self.open = open;
    }

    fn all_holes(&self, line: usize) -> &[Hole] {
        self.holes.binary_search_by_key(&line, |(l, _)| *l).ok().and_then(|i| self.holes.get(i)).map_or(&[], |(_, holes)| holes)
    }

    /// The holes of `line` that show.
    fn holes(&self, line: usize) -> impl Iterator<Item = &Hole> {
        self.all_holes(line).iter().filter(move |h| self.open.binary_search(&(line, h.start)).is_err())
    }

    /// Brings the very long lines up to date with the text.
    fn find_longs(&mut self, buffer: &Buffer) {
        let mut known = std::mem::take(&mut self.longs).into_iter().peekable();
        for line in long_line::all(buffer) {
            while known.next_if(|l| l.line < line).is_some() {}
            let mut long = known.next_if(|l| l.line == line).unwrap_or_else(|| LongLine::new(line));
            long.fill(buffer, &self.shape);
            self.longs.push(long);
        }
    }

    fn long(&self, line: usize) -> Option<&LongLine> {
        self.longs.binary_search_by_key(&line, |l| l.line).ok().and_then(|i| self.longs.get(i))
    }

    /// The lines folds hide, from the top: those after the first one of each. A fold that starts on a
    /// line hidden already goes on with it.
    fn hidden(&self, buffer: &Buffer) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::with_capacity(self.folds.len());
        for fold in &self.folds {
            let lines = buffer.line_of(fold.start) + 1..buffer.line_of(fold.end) + 1;
            match out.last_mut() {
                Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
                _ if lines.is_empty() => {}
                _ => out.push(lines),
            }
        }
        out
    }

    fn breaks_in(&self, buffer: &Buffer, line: usize) -> Breaks {
        if self.long(line).is_some() {
            return Breaks::Long;
        }
        let (shape, text) = (self.shape, buffer.line(line));
        let holes: Vec<&Hole> = self.holes(line).collect();
        Breaks::At(break_around(&text, &holes, shape.width, shape.tab, 0, shape.hang(&text)))
    }

    /// Wrapping: a line can be any number of rows.
    fn count_rows(&mut self, buffer: &Buffer) {
        let mut breaks = std::mem::take(&mut self.breaks);
        breaks.resize(self.lines, Breaks::Unknown);
        let unknown: Vec<usize> = breaks.iter().enumerate().filter(|(_, b)| **b == Breaks::Unknown).map(|(i, _)| i).collect();
        let found = in_parts(unknown.len(), |part| unknown.get(part).unwrap_or_default().iter().map(|i| self.breaks_in(buffer, *i)).collect());
        breaks.iter_mut().filter(|b| **b == Breaks::Unknown).zip(found).for_each(|(slot, at)| *slot = at);
        self.breaks = breaks;
        let mut rows: Vec<u32> = self.breaks.iter().map(|b| if let Breaks::At(at) = b { at.len() as u32 + 1 } else { 1 }).collect();
        let mut set = |lines: Range<usize>, n: u32| rows.iter_mut().take(lines.end).skip(lines.start).for_each(|rows| *rows = n);
        for long in &self.longs {
            set(long.line..long.line + 1, long.row_count() as u32);
        }
        for fold in &self.folds {
            // Joined with other lines it is one row.
            let line = buffer.line_of(fold.start);
            set(line..line + 1, 1);
        }
        for lines in self.hidden(buffer) {
            set(lines, 0);
        }
        self.starts.reserve(self.lines + 1);
        let mut sum = 0u32;
        self.starts.push(0);
        for n in rows {
            sum += n;
            self.starts.push(sum);
        }
        self.rows = sum as usize;
    }

    /// Not wrapping: every line is one row but for the very long and the hidden ones.
    fn find_steps(&mut self, buffer: &Buffer) {
        let hidden = self.hidden(buffer);
        let is_hidden = |line: usize| hidden.get(hidden.partition_point(|h| h.end <= line)).is_some_and(|h| h.start <= line);
        let longs = self.longs.iter().filter(|l| !is_hidden(l.line)).map(|l| (l.line..l.line + 1, l.row_count()));
        let mut odd: Vec<(Range<usize>, usize)> = longs.chain(hidden.iter().map(|h| (h.clone(), 0))).collect();
        odd.sort_unstable_by_key(|(lines, _)| lines.start);
        let mut next = Step { line: 0, row: 0 };
        for (lines, rows) in odd {
            let row = next.row + lines.start - next.line;
            self.steps.push(Step { line: lines.start, row });
            next = Step { line: lines.end, row: row + rows };
            self.steps.push(next);
        }
        self.rows = next.row + self.lines.saturating_sub(next.line);
    }

    /// What `span` says was changed.
    pub fn edited(&mut self, span: &LineSpan) {
        let LineSpan { first, old, new, head, tail } = *span;
        self.stale = true;
        if !self.longs.is_empty() {
            LongLine::edited(&mut self.longs, first, old, new, head, tail);
        }
        self.edited_holes(first, old, new);
        if self.wrap.is_some() && !self.breaks.is_empty() {
            let a = first.min(self.breaks.len());
            let b = (first + old).min(self.breaks.len());
            self.breaks.splice(a..b, std::iter::repeat_n(Breaks::Unknown, new));
        }
    }

    fn edited_holes(&mut self, first: usize, old: usize, new: usize) {
        if self.look == Look::default() {
            return;
        }
        let moved = |line: usize| if line >= first + old { line + new - old } else { line.min(first + new) };
        replace(&mut self.holes, &(first..first + old), None);
        replace(&mut self.states, &(first..first + old), None);
        self.holes.iter_mut().rev().take_while(|(l, _)| *l >= first).for_each(|(l, _)| *l = moved(*l));
        self.states.iter_mut().rev().take_while(|(l, _)| *l >= first).for_each(|(l, _)| *l = moved(*l));
        self.open.retain(|(l, _)| !(first..first + old).contains(l));
        self.open.iter_mut().for_each(|(l, _)| *l = if *l >= first { moved(*l) } else { *l });
        // What waits and is touched again grows over the change.
        let (mut from, mut to) = (first, first + new);
        self.unread.retain_mut(|r| {
            if r.end <= first {
                return true;
            }
            let (start, end) = (if r.start >= first + old { moved(r.start) } else { r.start.min(first) }, moved(r.end));
            if r.start >= first + old {
                *r = start..end;
                return true;
            }
            (from, to) = (from.min(start), to.max(end));
            false
        });
        self.unread.push(from..to);
        // Many changes before the next look, as when every match is replaced: their lines are read again
        // together, which costs less than following each part of them through all the others.
        if self.unread.len() > MOST_UNREAD {
            let all = self.unread.iter().fold(from..to, |all, r| all.start.min(r.start)..all.end.max(r.end));
            self.unread = vec![all];
        }
    }

    pub fn row_count(&self) -> usize {
        self.rows.max(1)
    }

    /// The first row of `line`. Of a hidden one the row that comes next.
    fn first_row(&self, line: usize) -> usize {
        if self.wrap.is_some() {
            return self.starts.get(line).map_or(0, |s| *s as usize);
        }
        let next = self.steps.partition_point(|s| s.line <= line);
        let step = next.checked_sub(1).and_then(|i| self.steps.get(i)).copied().unwrap_or(Step { line: 0, row: 0 });
        (step.row + line - step.line).min(self.steps.get(next).map_or(self.rows, |s| s.row))
    }

    /// The line that shows on row `row`.
    fn line_on(&self, row: usize) -> usize {
        let line = if self.wrap.is_some() {
            self.starts.partition_point(|s| *s as usize <= row).saturating_sub(1)
        } else {
            let next = self.steps.partition_point(|s| s.row <= row);
            let step = next.checked_sub(1).and_then(|i| self.steps.get(i)).copied().unwrap_or(Step { line: 0, row: 0 });
            (step.line + row - step.row).min(self.steps.get(next).map_or(usize::MAX, |s| s.line.saturating_sub(1)))
        };
        line.min(self.lines.saturating_sub(1))
    }

    /// The fold whose hidden text holds the start of `line`, if any.
    fn fold_over_line(&self, buffer: &Buffer, line: usize) -> Option<&Range<usize>> {
        let at = buffer.line_start(line);
        let i = self.folds.partition_point(|f| f.start < at);
        i.checked_sub(1).and_then(|i| self.folds.get(i)).filter(|f| f.end >= at)
    }

    /// The line whose row shows `line`: itself, or the first line of the folds that hide it.
    pub fn visible_line(&self, buffer: &Buffer, mut line: usize) -> usize {
        while let Some(fold) = self.fold_over_line(buffer, line) {
            line = buffer.line_of(fold.start);
        }
        line
    }

    /// Where the row that starts on visible line `line` ends when folds join lines to it.
    fn joined_end(&self, buffer: &Buffer, line: usize) -> Option<usize> {
        let mut end = buffer.line_end(line);
        let mut joined = None;
        let from = self.folds.partition_point(|f| f.end < buffer.line_start(line));
        for fold in self.folds.get(from..).unwrap_or_default() {
            if fold.start > end {
                break;
            }
            end = buffer.line_end(buffer.line_of(fold.end)).max(end);
            joined = Some(end);
        }
        joined
    }

    /// Where the rows of `line` after its first start, as bytes in it: none unless the view wraps.
    fn breaks_of(&self, line: usize) -> &[u32] {
        if let Some(Breaks::At(at)) = self.breaks.get(line) { at } else { &[] }
    }

    /// Row `index`; past the end is the last row.
    pub fn row(&self, buffer: &Buffer, index: usize) -> Row {
        let index = index.min(self.row_count() - 1);
        let line = self.line_on(index);
        let sub = index.saturating_sub(self.first_row(line));
        let (start, end) = (buffer.line_start(line), buffer.line_end(line));
        if let Some(long) = self.long(line) {
            let row = long.row(sub);
            return Row { line, start: start + row.start, end: start + row.end, first: sub == 0, indent: if sub == 0 { 0 } else { long.indent } };
        }
        if let Some(end) = self.joined_end(buffer, line) {
            return Row { line, start, end, first: true, indent: 0 };
        }
        let at = self.breaks_of(line);
        let from = sub.checked_sub(1).and_then(|i| at.get(i)).map_or(0, |b| *b as usize);
        let to = at.get(sub).map_or(end - start, |b| *b as usize);
        let indent = if sub == 0 { 0 } else { self.shape.hang(&buffer.line_head(line)) };
        Row { line, start: start + from, end: start + to, first: sub == 0, indent }
    }

    /// The row `offset` is drawn on.
    pub fn row_of(&self, buffer: &Buffer, offset: usize) -> usize {
        let line = buffer.line_of(offset);
        let shown = if self.folds.is_empty() { line } else { self.visible_line(buffer, line) };
        let base = self.first_row(shown);
        if let Some(long) = self.long(line).filter(|_| shown == line) {
            return base + long.row_of(offset.min(buffer.len()) - buffer.line_start(line));
        }
        if self.wrap.is_none() || shown != line || self.joined_end(buffer, shown).is_some() {
            return base;
        }
        let column = offset.min(buffer.len()) - buffer.line_start(line);
        base + self.breaks_of(line).partition_point(|b| *b as usize <= column)
    }

    /// The parts of `row`, left to right.
    pub fn pieces(&self, buffer: &Buffer, row: &Row) -> Vec<Piece> {
        let pieces = self.folded(row);
        if self.look == Look::default() {
            return pieces;
        }
        let mut out = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let Piece::Text(range) = &piece else {
                out.push(piece);
                continue;
            };
            let mut at = range.start;
            for (hole, stand) in self.holes_in(buffer, range) {
                // Where a row or a fold ends within a secret, stars stand on both sides.
                let hole = hole.start.max(at)..hole.end.min(range.end);
                if at < hole.start {
                    out.push(Piece::Text(at..hole.start));
                }
                at = hole.end;
                out.push(Piece::Hole(hole, stand));
            }
            if at < range.end || range.is_empty() {
                out.push(Piece::Text(at..range.end));
            }
        }
        out
    }

    /// The holes that show in `range`, which lies in one line.
    fn holes_in(&self, buffer: &Buffer, range: &Range<usize>) -> Vec<(Range<usize>, Stand)> {
        let line = buffer.line_of(range.start);
        if self.look.hide.is_some() && (self.look.large || self.long(line).is_some()) {
            return self.near.secrets(buffer, &self.look, range).into_iter().map(|r| (r, Stand::Stars)).collect();
        }
        let start = buffer.line_start(line);
        let shows = |h: &&Hole| {
            let (from, to) = (start + h.start, start + h.end);
            from < range.end && range.start < to && (h.stand == Stand::Stars || range.start <= from && to <= range.end)
        };
        self.holes(line).filter(shows).map(|h| (start + h.start..start + h.end, h.stand)).collect()
    }

    /// Whether it knows the secrets of `buffer` as it is now.
    pub(crate) fn knows(&self, buffer: &Buffer, look: &Look) -> bool {
        self.unread.is_empty() && self.look == *look && self.lines == buffer.line_count()
    }

    /// The secrets that `range` touches, whole, from the left. An empty range is in one or touches none.
    pub fn secrets_at(&self, buffer: &Buffer, range: &Range<usize>) -> Vec<Range<usize>> {
        if self.look.hide.is_none() {
            return Vec::new();
        }
        if self.look.large {
            return self.near.secrets(buffer, &self.look, range);
        }
        let lines = buffer.line_of(range.start)..=buffer.line_of(range.end);
        let from = self.holes.partition_point(|(line, _)| line < lines.start());
        let holes = self.holes.get(from..).unwrap_or_default().iter().take_while(|(line, _)| line <= lines.end());
        let mut out: Vec<Range<usize>> = holes
            .flat_map(|(line, holes)| {
                let start = buffer.line_start(*line);
                holes.iter().filter(|h| h.stand == Stand::Stars).map(move |h| start + h.start..start + h.end)
            })
            .filter(|r| r.start < range.end && range.start < r.end)
            .collect();
        for long in self.longs.iter().filter(|l| lines.contains(&l.line)) {
            let (start, end) = (buffer.line_start(long.line), buffer.line_end(long.line));
            out.extend(self.near.secrets(buffer, &self.look, &(range.start.max(start)..range.end.min(end))));
        }
        out
    }

    /// Whether all of `range`, which lies in one line, shows as it is.
    pub fn shows(&self, buffer: &Buffer, range: &Range<usize>) -> bool {
        let line = buffer.line_of(range.start);
        let start = buffer.line_start(line);
        self.holes(line).all(|h| start + h.end <= range.start || range.end <= start + h.start) && self.secrets_at(buffer, range).is_empty()
    }

    /// Whether how much text `range` is may be told: there are no stars in it. In a great deal of a text
    /// that is looked at only where it shows, nobody knows.
    pub fn may_count(&self, buffer: &Buffer, range: &Range<usize>) -> bool {
        let is_near = || self.look.large || self.longs.iter().any(|l| buffer.line_start(l.line) < range.end && range.start < buffer.line_end(l.line));
        self.look.hide.is_none() || (range.len() <= FAR || !is_near()) && self.secrets_at(buffer, range).is_empty()
    }

    /// The column of `offset` in its line, with stars for what is hidden. None where that is not known.
    pub fn column_of_line(&self, buffer: &Buffer, offset: usize) -> Option<usize> {
        let start = buffer.line_start(buffer.line_of(offset));
        if self.may_count(buffer, &(start..offset)) {
            return Some(buffer.column(offset, self.shape.tab));
        }
        if offset - start > FAR {
            return None;
        }
        let (mut at, mut column) = (start, 0);
        for secret in self.secrets_at(buffer, &(start..offset)) {
            column = pass_columns(&buffer.slice_cow(at..secret.start), column, usize::MAX, self.shape.tab).1 + Stand::Stars.columns();
            at = secret.end;
        }
        Some(pass_columns(&buffer.slice_cow(at..offset.max(at)), column, usize::MAX, self.shape.tab).1)
    }

    /// The text of `row` and its folds.
    fn folded(&self, row: &Row) -> Vec<Piece> {
        let from = self.folds.partition_point(|f| f.end < row.start || (f.end == row.start && f.start < row.start));
        let mut at = row.start;
        let mut out = Vec::new();
        for fold in self.folds.get(from..).unwrap_or_default() {
            if fold.start >= row.end && !(fold.start == row.end && fold.is_empty()) {
                break;
            }
            if at < fold.start {
                out.push(Piece::Text(at..fold.start));
            }
            out.push(Piece::Fold(fold.clone()));
            at = fold.end;
        }
        if at < row.end || out.is_empty() {
            out.push(Piece::Text(at..row.end));
        }
        out
    }

    /// The display column of `offset` on its row. Inside a fold and inside a hole it is that of the mark.
    pub fn column(&self, buffer: &Buffer, row: &Row, offset: usize) -> usize {
        self.column_after(buffer, row, (row.start, row.indent), offset)
    }

    /// [`Self::column`] for an `offset` behind `from`, a place on the row whose column is known.
    pub fn column_after(&self, buffer: &Buffer, row: &Row, from: (usize, usize), offset: usize) -> usize {
        let (from, mut column) = from;
        for piece in self.pieces(buffer, row) {
            match piece {
                Piece::Text(range) => {
                    if range.end < from {
                        continue;
                    }
                    let range = range.start.max(from)..range.end;
                    let text = buffer.slice_cow(range.clone());
                    let mut end = offset.saturating_sub(range.start).min(text.len());
                    while !text.is_char_boundary(end) {
                        end += 1;
                    }
                    column = pass_columns(&text[..end], column, usize::MAX, self.shape.tab).1;
                    if end < text.len() {
                        return column;
                    }
                }
                Piece::Fold(range) => {
                    if range.start < from {
                        continue;
                    }
                    if offset < range.end {
                        return column;
                    }
                    column += FOLD_COLUMNS;
                }
                Piece::Hole(range, stand) => {
                    if range.end <= from {
                        continue;
                    }
                    if offset < range.end {
                        return column;
                    }
                    column += stand.columns();
                }
            }
        }
        column
    }

    /// The offset at display column `column` of `row`: the nearer side of the character there.
    pub fn offset_at(&self, buffer: &Buffer, row: &Row, column: usize) -> usize {
        let mut at = row.indent;
        for piece in self.pieces(buffer, row) {
            match piece {
                Piece::Text(range) => {
                    let text = buffer.slice_cow(range.clone());
                    let (i, reached) = pass_columns(&text, at, column, self.shape.tab);
                    at = reached;
                    if i < text.len() {
                        let cluster = cluster_at(&text, i);
                        let w = cluster_width(cluster, at, self.shape.tab);
                        let after = w > 1 && (column.saturating_sub(at)) * 2 >= w;
                        return range.start + i + if after { cluster.len() } else { 0 };
                    }
                }
                Piece::Fold(range) => {
                    if at + FOLD_COLUMNS > column {
                        return range.start;
                    }
                    at += FOLD_COLUMNS;
                }
                // Never into the hidden part: what stands there would be typed into blindly.
                Piece::Hole(range, stand) => {
                    if at + stand.columns() > column {
                        return if (column.saturating_sub(at)) * 2 >= stand.columns() && stand == Stand::Stars { range.end } else { range.start };
                    }
                    at += stand.columns();
                }
            }
        }
        if row.end >= buffer.line_end(row.line) {
            return row.end;
        }
        // The end of a wrapped row is the start of the next one: stay on this row.
        match self.pieces(buffer, row).pop() {
            Some(Piece::Hole(last, _)) => last.start,
            _ => buffer.prev_grapheme(row.end).max(row.start),
        }
    }

    /// The part that is left out at `column` of `row`.
    pub fn hole_at(&self, buffer: &Buffer, row: &Row, column: usize) -> Option<(Range<usize>, Stand)> {
        self.pieces(buffer, row).into_iter().find_map(|piece| {
            let Piece::Hole(range, stand) = piece else { return None };
            let at = self.column(buffer, row, range.start);
            (at..at + stand.columns()).contains(&column).then_some((range, stand))
        })
    }

    pub fn wrap(&self) -> Option<usize> {
        self.wrap
    }
}

/// What a row may end after, besides white space.
fn ends_row(b: u8) -> bool {
    matches!(b, b' ' | b',' | b';' | b'-' | b'/' | b')' | b']' | b'}')
}

/// Where `line` breaks to fit `width` columns: after the last space that fits, else anywhere. Its first
/// row starts at column `first`, the others at `hang`.
pub(crate) fn break_line(line: &str, width: usize, tab: usize, first: usize, hang: usize) -> Box<[u32]> {
    break_around(line, &[], width, tab, first, hang)
}

/// [`break_line`] for a line with holes. It never breaks within one.
fn break_around(line: &str, holes: &[&Hole], width: usize, tab: usize, first: usize, hang: usize) -> Box<[u32]> {
    if holes.is_empty() && line.bytes().fold(true, |plain, b| plain & (0x20..0x7f).contains(&b)) {
        return break_plain(line.as_bytes(), width, first, hang);
    }
    let mut breaks = Vec::new();
    let mut column = first;
    let mut row_start = 0;
    // The byte after the last place the row may break, and the column there.
    let mut candidate: Option<(usize, usize)> = None;
    let mut holes = holes.iter().peekable();
    let mut i = 0;
    while i < line.len() {
        let hole = holes.next_if(|h| h.start == i);
        let cluster = hole.map_or_else(|| cluster_at(line, i), |h| line.get(h.start..h.end).unwrap_or(" "));
        let first = if hole.is_some() { '*' } else { cluster.chars().next().unwrap_or(' ') };
        let wide = |column: usize| hole.map_or_else(|| cluster_width(cluster, column, tab), |h| h.stand.columns());
        // What is carried over to the next row may fill it.
        while column + wide(column) > width && !first.is_whitespace() && i > row_start {
            let (at, at_column) = candidate.take().unwrap_or((i, column));
            breaks.push(at as u32);
            row_start = at;
            column = hang + (column - at_column);
        }
        column += wide(column);
        i += cluster.len();
        if first.is_whitespace() || first.is_ascii() && ends_row(first as u8) {
            candidate = Some((i, column));
        }
    }
    breaks.into_boxed_slice()
}

/// [`break_line`] for a line of plain ASCII, where a byte is a column. Looks at the ends of the rows only.
fn break_plain(line: &[u8], width: usize, first: usize, hang: usize) -> Box<[u32]> {
    let mut breaks = Vec::new();
    let (mut row_start, mut column) = (0, first);
    loop {
        // The first character that does not fit. Spaces may stand out.
        let mut i = row_start + width.saturating_sub(column).max(1);
        while line.get(i) == Some(&b' ') {
            i += 1;
        }
        let Some(row) = line.get(row_start..i).filter(|_| i < line.len()) else { return breaks.into_boxed_slice() };
        row_start += row.iter().rposition(|b| ends_row(*b)).map_or(row.len(), |last| last + 1);
        breaks.push(row_start as u32);
        column = hang;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(text: &str, folds: &[Range<usize>], wrap: Option<usize>) -> (Buffer, DisplayMap) {
        let b = Buffer::new(text);
        let mut m = DisplayMap::default();
        m.sync(&b, &mut folds.to_vec(), wrap, 80, 4, true, &Look::default(), &[]);
        (b, m)
    }

    fn shown(b: &Buffer, m: &DisplayMap) -> Vec<String> {
        (0..m.row_count())
            .map(|i| {
                m.pieces(b, &m.row(b, i))
                    .into_iter()
                    .map(|p| match p {
                        Piece::Text(r) => b.slice(r),
                        Piece::Fold(_) | Piece::Hole(_, Stand::Dots) => "…".into(),
                        Piece::Hole(_, Stand::Stars) => "*".into(),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn lines_changed_while_not_wrapping_break_anew() {
        let mut b = Buffer::new(&"word ".repeat(10));
        let mut m = DisplayMap::default();
        // The view is as wide as what it wraps to.
        let rows = |b: &Buffer, m: &mut DisplayMap, wrap| {
            m.sync(b, &mut Vec::new(), wrap, 20, 4, true, &Look::default(), &[]);
            m.row_count()
        };
        assert_eq!((rows(&b, &mut m, Some(20)), rows(&b, &mut m, None)), (3, 1));
        let all = 0..b.len();
        change(&mut b, &mut m, all, "short");
        assert_eq!((rows(&b, &mut m, None), rows(&b, &mut m, Some(20))), (1, 1));
    }

    #[test]
    fn without_wrap_or_folds_a_row_is_a_line() {
        let (b, m) = map("a\nbb\n", &[], None);
        assert_eq!(shown(&b, &m), ["a", "bb", ""]);
        assert_eq!(m.row_of(&b, 3), 1);
    }

    #[test]
    fn long_lines_break_after_spaces_and_hang_under_their_indent() {
        let (b, m) = map("  the quick brown fox\nshort", &[], Some(14));
        assert_eq!(shown(&b, &m), ["  the quick ", "brown fox", "short"]);
        assert_eq!(m.row(&b, 1).indent, 2);
        for offset in 0..=b.len() {
            let row = m.row_of(&b, offset);
            let r = m.row(&b, row);
            let column = m.column(&b, &r, offset);
            assert_eq!(m.offset_at(&b, &r, column), offset, "offset {offset}");
        }
    }

    #[test]
    fn a_word_longer_than_the_view_breaks_anywhere() {
        let (b, m) = map("abcdefghijklmnopqrstuvwxyz", &[], Some(10));
        assert_eq!(shown(&b, &m), ["abcdefghij", "klmnopqrst", "uvwxyz"]);
    }

    #[test]
    fn a_fold_joins_its_first_and_last_line() {
        let text = "fn a() {\n  one\n  two\n}\nend";
        let fold = 8..text.find("\n}").unwrap() + 1;
        let (b, m) = map(text, std::slice::from_ref(&fold), None);
        assert_eq!(shown(&b, &m), ["fn a() {…}", "end"]);
        assert_eq!(m.row_of(&b, 12), 0);
        let row = m.row(&b, 0);
        assert_eq!(m.column(&b, &row, fold.end), 11);
        assert_eq!(m.offset_at(&b, &row, 11), fold.end);
        assert_eq!(m.offset_at(&b, &row, 9), fold.start);
        assert_eq!(m.row_of(&b, b.len()), 1);
    }

    #[test]
    fn a_column_is_the_same_counted_from_any_place_on_the_row() {
        let number = format!("0x{}", "ab12".repeat(10));
        let text = format!("\tf\u{e9}({number}) {{\n  one\n}} // \u{1f600} {number} end\n");
        let fold = text.find("\n  one").unwrap()..text.find("} //").unwrap();
        let b = Buffer::new(&text);
        let mut m = DisplayMap::default();
        m.sync(&b, &mut vec![fold], None, 80, 4, true, &look(30, false), &[]);
        assert_eq!(shown(&b, &m), ["\tf\u{e9}(0xab12ab12\u{2026}ab12ab12) {\u{2026}} // \u{1f600} 0xab12ab12\u{2026}ab12ab12 end", ""]);
        let row = m.row(&b, 0);
        for from in (row.start..=row.end).filter(|at| b.clamp(*at) == *at) {
            // Within what is hidden there is no place to count from.
            if m.pieces(&b, &row).iter().any(|p| matches!(p, Piece::Fold(r) | Piece::Hole(r, _) if r.start < from && from < r.end)) {
                continue;
            }
            let start = (from, m.column(&b, &row, from));
            for to in from..=row.end {
                assert_eq!(m.column_after(&b, &row, start, to), m.column(&b, &row, to), "{from} to {to}");
            }
        }
        // An offset within a character is at its end, one within a fold is where that starts.
        let (letter, hidden) = (text.find('\u{e9}').unwrap(), text.find("one").unwrap());
        assert_eq!(m.column(&b, &row, letter + 1), m.column(&b, &row, letter + 2));
        assert_eq!(m.column(&b, &row, hidden), m.column(&b, &row, text.find("\n  one").unwrap()));
    }

    #[test]
    fn behind_the_end_of_a_wrapped_row_is_its_last_place() {
        let (b, m) = map("one two three", &[], Some(1));
        assert_eq!((m.wrap(), shown(&b, &m)), (Some(10), vec!["one two ".to_string(), "three".to_string()]), "never narrower");
        assert_eq!((m.offset_at(&b, &m.row(&b, 0), 99), m.offset_at(&b, &m.row(&b, 1), 99)), (7, 13));
        // Behind dots that end a row is before them, or typing would go into the next one.
        let word = "ab12".repeat(10);
        let b = Buffer::new(&format!("{word}{word}"));
        let mut m = DisplayMap::default();
        m.sync(&b, &mut Vec::new(), Some(13), 80, 4, true, &look(30, false), &[]);
        let row = m.row(&b, 0);
        assert!(matches!(m.pieces(&b, &row).last(), Some(Piece::Hole(hole, _)) if m.offset_at(&b, &row, 99) == hole.start), "{:?}", shown(&b, &m));
    }

    #[test]
    fn thousands_of_lines_break_like_a_few() {
        let lines = 5000;
        let (b, m) = map(&"one two three\n".repeat(lines), &[], Some(10));
        assert_eq!(m.row_count(), 2 * lines + 1);
        assert!((0..lines).all(|i| m.row_of(&b, b.line_start(i) + 8) == 2 * i + 1));
    }

    #[test]
    fn a_very_long_line_is_laid_out_again_for_a_view_of_another_width() {
        let b = Buffer::new(&"x".repeat(notebrace_text::LONG_LINE + 1));
        let mut m = DisplayMap::default();
        let mut rows = |columns| {
            m.sync(&b, &mut Vec::new(), None, columns, 4, true, &Look::default(), &[]);
            m.row_count()
        };
        let (wide, narrow) = (rows(200), rows(100));
        assert!(narrow.abs_diff(2 * wide) < 40 && wide * 200 > notebrace_text::LONG_LINE, "{wide} {narrow}");
    }

    /// Makes one edit in the text and tells the map.
    fn change(b: &mut Buffer, m: &mut DisplayMap, range: Range<usize>, text: &str) {
        let edits = [notebrace_text::Edit::replace(range, text)];
        let spans = LineSpan::all(b, &edits);
        b.apply(&edits);
        spans.iter().for_each(|s| m.edited(s));
    }

    #[test]
    fn many_changes_at_once_leave_the_short_forms_as_a_fresh_look_finds_them() {
        let look = look(30, false);
        let mut b = Buffer::new(&format!("let key = \"{}\";\n", "x".repeat(60)).repeat(300));
        let mut m = DisplayMap::default();
        m.sync(&b, &mut Vec::new(), Some(40), 80, 4, true, &look, &[]);
        // Every other value is short now, and some lines are new.
        let edits: Vec<_> = (0..150)
            .map(|i| {
                let start = b.line_start(2 * i) + 11;
                notebrace_text::Edit::replace(start..start + 60, if i % 3 == 0 { "short\n\"two\"" } else { "short" })
            })
            .collect();
        let spans = LineSpan::all(&b, &edits);
        b.apply(&edits);
        spans.iter().for_each(|s| m.edited(s));
        m.sync(&b, &mut Vec::new(), Some(40), 80, 4, true, &look, &[]);
        let mut fresh = DisplayMap::default();
        fresh.sync(&b, &mut Vec::new(), Some(40), 80, 4, true, &look, &[]);
        assert_eq!((m.holes.len(), shown(&b, &m)), (150, shown(&b, &fresh)));
        assert_eq!(m.holes, fresh.holes);
    }

    #[test]
    fn editing_one_line_rebreaks_only_it() {
        let mut b = Buffer::new("one two three four\nfive six seven eight");
        let mut m = DisplayMap::default();
        m.sync(&b, &mut Vec::new(), Some(10), 80, 4, false, &Look::default(), &[]);
        assert_eq!(m.row_count(), 5);
        change(&mut b, &mut m, 0..13, "");
        m.sync(&b, &mut Vec::new(), Some(10), 80, 4, false, &Look::default(), &[]);
        assert_eq!(shown(&b, &m), [" four", "five six ", "seven ", "eight"].map(String::from).to_vec().as_slice());
    }

    #[test]
    fn what_is_carried_over_does_not_make_a_row_too_wide() {
        // Nothing to break after but the indentation: the second row is full at once.
        let (b, m) = map(&format!("        {}", "x".repeat(30)), &[], Some(20));
        assert_eq!(shown(&b, &m), ["        ", "xxxxxxxxxxxx", "xxxxxxxxxxxx", "xxxxxx"]);
    }

    #[test]
    fn plain_text_breaks_the_same_both_ways() {
        let mut seed = 7u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        for _ in 0..4000 {
            let indent = " ".repeat(next(9) as usize);
            let words: String = (0..next(90)).map(|_| [" ", "a", "bc", ",", "-", "   ", "wordword", "}"][next(8) as usize]).collect();
            let line = format!("{indent}x{words}");
            let (width, hang) = (10 + next(20) as usize, indent.len().min(5));
            for first in [0, hang] {
                let plain = break_plain(line.as_bytes(), width, first, hang);
                // A character that is not ASCII at the end makes it go the long way.
                let long: Vec<u32> = break_line(&format!("{line}\u{300}"), width, 4, first, hang).into_vec();
                assert_eq!(plain.to_vec(), long, "{line:?} {width} {first} {hang}");
                assert_eq!(plain, break_line(&line, width, 4, first, hang));
            }
        }
    }

    /// Every row of the map follows the one before, fits, and is found again by its offsets.
    fn check(b: &Buffer, m: &DisplayMap, width: usize) {
        let mut at = 0;
        let step = (m.row_count() / 3000).max(1);
        for i in 0..m.row_count() {
            let row = m.row(b, i);
            assert_eq!(row.start, at, "row {i}");
            assert_eq!((b.line_of(row.start), row.first), (row.line, b.line_start(row.line) == row.start), "row {i}");
            if i % step == 0 {
                assert_eq!((m.row_of(b, row.start), m.row_of(b, row.end - usize::from(row.end > row.start))), (i, i), "row {i}");
                // Without wrapping only a very long line is cut.
                let whole = row.first && row.end == b.line_end(row.line) && !b.is_long(row.line);
                assert!(whole || m.column(b, &row, row.end) <= width || b.slice(row.start..row.end).ends_with(' '), "row {i}");
            }
            at = if row.end == b.line_end(row.line) { row.end + 1 } else { row.end };
        }
        assert_eq!(at, b.len() + 1);
    }

    #[test]
    fn a_very_long_line_is_many_rows_in_any_view() {
        let long: String = (0..150_000).map(|i| format!("\"key {i}\": [{i}, \"é\"], ")).collect();
        let text = format!("first\n  {long}\nlast\n{}", "x".repeat(notebrace_text::LONG_LINE + 1));
        for wrap in [None, Some(60)] {
            let mut b = Buffer::new(&text);
            let mut m = DisplayMap::default();
            let width = wrap.unwrap_or(90);
            // A fold that would join all of the long line is taken out, one below it is not.
            let last = b.line_start(2);
            let mut folds = Vec::new();
            folds.push(b.line_start(1) + 5..b.line_start(1) + 9);
            m.sync(&b, &mut folds, wrap, 90, 4, true, &Look::default(), &[]);
            assert!(folds.is_empty() && m.row_count() > long.len() / width);
            assert_eq!(m.row(&b, 1).indent + m.row(&b, 2).indent, 2);
            check(&b, &m, width);

            // Typing, deleting, breaking the line in two, joining it again, and edits far apart.
            let mut sync = |b: &Buffer| {
                m.sync(b, &mut Vec::new(), wrap, 90, 4, true, &Look::default(), &[]);
                let mut fresh = DisplayMap::default();
                fresh.sync(b, &mut Vec::new(), wrap, 90, 4, true, &Look::default(), &[]);
                assert!(m.row_count().abs_diff(fresh.row_count()) < 40, "{} {}", m.row_count(), fresh.row_count());
                check(b, &m, width);
                std::mem::take(&mut m)
            };
            let mut m = sync(&b);
            for (range, new) in [
                (1_000_000..1_000_000, "x"),
                (8..8, "y"),
                (last - 1..last - 1, "z"),
                (500_000..900_000, ""),
                (1_500_000..1_500_000, "\n"),
                (700_000..700_000, "a\nb\nc"),
                (1_500_004..1_500_005, ""),
                (0..6, ""),
                (40_000..40_000, &*"new text, ".repeat(30_000)),
            ] {
                let range = b.clamp(range.start)..b.clamp(range.end);
                change(&mut b, &mut m, range, new);
                m.sync(&b, &mut Vec::new(), wrap, 90, 4, true, &Look::default(), &[]);
                check(&b, &m, width);
            }
            let edits: Vec<_> = [10, 300_000, 300_001, 2_000_000].map(|at| notebrace_text::Edit::insert(b.clamp(at), "q")).to_vec();
            let spans = LineSpan::all(&b, &edits);
            b.apply(&edits);
            spans.iter().for_each(|s| m.edited(s));
            m.sync(&b, &mut Vec::new(), wrap, 90, 4, true, &Look::default(), &[]);
            check(&b, &m, width);
            // Nothing long is left.
            let all = 0..b.len();
            change(&mut b, &mut m, all, "a\nb");
            m.sync(&b, &mut Vec::new(), wrap, 90, 4, true, &Look::default(), &[]);
            assert_eq!(shown(&b, &m), ["a", "b"]);
        }
    }

    #[test]
    fn folds_hide_lines_the_same_with_and_without_wrap() {
        let text = (0..40).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let b = Buffer::new(&text);
        let at = |line: usize| b.line_end(line);
        // One that goes on from the last line of the one before, one inside a line, one to the end.
        let folds = [at(2)..at(5), at(5)..at(7), at(10) - 2..at(10), at(20)..at(22), at(23)..at(24), at(30)..at(39)];
        let (_, plain) = map(&text, &folds, None);
        let (_, wrapped) = map(&text, &folds, Some(70));
        assert_eq!(shown(&b, &plain), shown(&b, &wrapped));
        assert_eq!(plain.row_count(), 40 - 5 - 2 - 1 - 9);
        for offset in 0..=b.len() {
            assert_eq!(plain.row_of(&b, offset), wrapped.row_of(&b, offset), "offset {offset}");
        }
    }

    fn look(shorten: usize, secrets: bool) -> Look {
        Look { shorten: Some(shorten), ..if secrets { Look::hiding(crate::secrets::Place::Env, Arc::default()) } else { Look::default() } }
    }

    #[test]
    fn a_long_word_takes_a_row_until_a_caret_goes_into_it() {
        let number = format!("0x{}", "ab12".repeat(40));
        let b = Buffer::new(&format!("call({number}, 1);\nnext"));
        let mut m = DisplayMap::default();
        let mut rows = |caret: usize, wrap: Option<usize>| {
            m.sync(&b, &mut Vec::new(), wrap, 80, 4, true, &look(127, false), &[Sel::caret(caret)]);
            (shown(&b, &m), m.clone())
        };
        let (all, map) = rows(0, Some(40));
        assert_eq!(all, ["call(0xab12ab12\u{2026}ab12ab12, 1);", "next"]);
        let row = map.row(&b, 0);
        // The end of the line is thirteen columns behind the dots: 8 digits and ", 1);".
        assert_eq!(map.column(&b, &row, b.line_end(0)), 5 + 10 + 3 + 8 + 5);
        assert_eq!(map.hole_at(&b, &row, 16), Some((15..5 + number.len() - 8, Stand::Dots)));
        assert_eq!((map.offset_at(&b, &row, 16), map.offset_at(&b, &row, 18)), (15, 5 + number.len() - 8));
        assert_eq!(rows(15, Some(40)).0.len(), 2, "beside the dots is not in them");
        let (open, map) = rows(16, Some(40));
        assert_eq!((open.len(), open.concat()), (6, b.slice(0..b.len()).replace('\n', "")));
        assert_eq!(map.row_of(&b, b.len()), 5);
        assert_eq!(rows(b.len(), Some(40)).0, all, "they close behind the caret");
        assert_eq!(rows(0, None).0, all);
        assert_eq!(rows(99, None).0, b.slice(0..b.len()).split('\n').collect::<Vec<_>>());
    }

    #[test]
    fn stars_tell_neither_the_secret_nor_how_long_it_is() {
        let b = Buffer::new("A_TOKEN=ab\nB_TOKEN=abcdefghijklmnopqrstuvwxyz0123456789 # why");
        let mut m = DisplayMap::default();
        m.sync(&b, &mut Vec::new(), Some(30), 80, 4, true, &look(127, true), &[Sel::caret(25)]);
        assert_eq!(shown(&b, &m), ["A_TOKEN=*", "B_TOKEN=* # why"], "also with the caret in it");
        let row = m.row(&b, 1);
        let (from, to) = (b.line_start(1) + 8, b.line_start(1) + 44);
        assert_eq!((m.column(&b, &row, from), m.column(&b, &row, from + 18), m.column(&b, &row, to)), (8, 8, 16));
        // A click comes before or behind them.
        assert_eq!((8..17).map(|c| m.offset_at(&b, &row, c)).collect::<Vec<_>>(), [from, from, from, from, to, to, to, to, to]);
    }

    #[test]
    fn after_any_edit_the_rows_are_those_of_a_new_map() {
        let mut seed = 99u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % n
        };
        let parts = ["\n", " ", "x ", "0123456789abcdef", "ab12cd34ef56", "KEY=", "\n\n", "\u{fc}", "\t", "long_word_", "a, b", "", "KEY=\"", "\""];
        for round in 0..60 {
            let (wrap, secrets) = ([None, Some(24), Some(60)][round % 3], round % 2 == 0);
            let look = look(30, secrets);
            let mut b = Buffer::new(&(0..next(60)).map(|_| parts[next(parts.len())]).collect::<String>());
            let mut m = DisplayMap::default();
            for step in 0..40 {
                let mut edits = Vec::new();
                let mut at = 0;
                for _ in 0..1 + next(3) {
                    let start = b.clamp(at + next(40));
                    let end = b.clamp(start + next(30));
                    edits.push(notebrace_text::Edit::replace(start..end, &*(0..next(5)).map(|_| parts[next(parts.len())]).collect::<String>()));
                    at = end + 1;
                    if at >= b.len() {
                        break;
                    }
                }
                let spans = LineSpan::all(&b, &edits);
                b.apply(&edits);
                spans.iter().for_each(|s| m.edited(s));
                if next(3) == 0 && step < 39 {
                    // Several changes before anything is drawn.
                    continue;
                }
                let carets = [Sel::caret(b.clamp(next(b.len() + 1)))];
                m.sync(&b, &mut Vec::new(), wrap, 60, 4, true, &look, &carets);
                let mut fresh = DisplayMap::default();
                fresh.sync(&b, &mut Vec::new(), wrap, 60, 4, true, &look, &carets);
                assert_eq!((&m.holes, shown(&b, &m)), (&fresh.holes, shown(&b, &fresh)), "round {round}, step {step}");
                let width = wrap.unwrap_or(usize::MAX);
                for i in 0..m.row_count() {
                    let row = m.row(&b, i);
                    for piece in m.pieces(&b, &row) {
                        let Piece::Text(range) = piece else { continue };
                        assert!(range.start == row.start || range.is_empty() || m.row_of(&b, range.start) == i);
                    }
                    let text = b.slice(row.start..row.end);
                    let tail = text.len() - text.trim_end().len();
                    assert!(m.column(&b, &row, row.end - tail) <= width, "row {i} is too wide");
                }
            }
        }
    }
}
