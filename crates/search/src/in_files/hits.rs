//! From matches in a text to the lines that are shown.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;

use super::{FileHits, LineHit, MAX_CONTEXT};

/// Longer lines are cut to about this many bytes.
pub(super) const MAX_LINE: usize = 1_000;
/// Or to this many, when there are very many matches.
const MIN_LINE: usize = 200;
/// About as much text as the lines of all matches may have together, or the window is slow to show them.
const MAX_PAGE: usize = 32_000_000;
/// How much of a cut line is shown before the match.
const LEAD: usize = 100;
/// Lines shown of one match.
const MAX_LINES_OF_MATCH: usize = 20;

/// Walks down a text line by line.
struct Lines<'a> {
    text: &'a str,
    number: usize,
    /// The current line, without its end.
    range: Range<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut lines = Lines { text, number: 0, range: 0..0 };
        lines.range = lines.line_at(0);
        lines
    }

    fn line_at(&self, start: usize) -> Range<usize> {
        let rest = self.text.get(start..).unwrap_or_default();
        start..start + rest.find('\n').unwrap_or(rest.len())
    }

    /// Go to the next line. This must not be the last one.
    fn advance(&mut self) {
        self.range = self.line_at(self.range.end + 1);
        self.number += 1;
    }

    /// Go down to the line that contains `offset`.
    fn go_to(&mut self, offset: usize) {
        if offset <= self.range.end {
            return;
        }
        let between = self.text.get(self.range.end..offset).unwrap_or_default();
        let Some(last) = between.rfind('\n') else { return };
        self.number += between.bytes().filter(|b| *b == b'\n').count();
        self.range = self.line_at(self.range.end + last + 1);
    }
}

/// Where lines are cut, with this many matches so far.
pub(super) fn longest_line(matches: usize) -> usize {
    (MAX_PAGE / (1 + 2 * MAX_CONTEXT) / matches.max(1)).clamp(MIN_LINE, MAX_LINE)
}

/// Group the matches, which are in order, by line. Lines are cut to about `longest` bytes.
pub(super) fn collect(path: PathBuf, text: &str, matches: &[Range<usize>], longest: usize) -> FileHits {
    let mut hits: Vec<LineHit> = Vec::new();
    let mut context = Context { text, longest, before: BTreeMap::new(), after: BTreeMap::new(), shown: None };
    let mut lines = Lines::new(text);
    for found in matches {
        lines.go_to(found.start);
        for i in 0..MAX_LINES_OF_MATCH {
            let line = lines.range.clone();
            // A match that ends with a line break does not reach into the next line.
            if i > 0 && found.end <= line.start {
                break;
            }
            context.around(lines.number, &line);
            add(&mut hits, text, longest, lines.number, &line, found.start.max(line.start)..found.end.min(line.end));
            if found.end <= line.end {
                break;
            }
            lines.advance();
        }
    }
    let Context { before, after, .. } = context;
    FileHits { path, hits, before, after, marks: Vec::new() }
}

impl FileHits {
    /// Keeps those of `marks` that are in lines of the results. They are in order.
    pub(super) fn mark(&mut self, text: &str, marks: &[Range<usize>]) {
        let mut lines = Lines::new(text);
        for mark in marks {
            lines.go_to(mark.start);
            loop {
                let (number, line) = (lines.number, lines.range.clone());
                let is_hit = self.hits.binary_search_by_key(&number, |hit| hit.line).is_ok();
                if is_hit || self.before.contains_key(&number) || self.after.contains_key(&number) {
                    self.marks.push((number, mark.start.max(line.start) - line.start..mark.end.min(line.end) - line.start));
                }
                if mark.end <= line.end {
                    break;
                }
                lines.advance();
            }
        }
    }
}

/// Add one piece of a match that lies in one line.
fn add(hits: &mut Vec<LineHit>, text: &str, longest: usize, number: usize, line: &Range<usize>, span: Range<usize>) {
    let part = window(text, line, span.start, longest);
    if let Some(last) = hits.last_mut().filter(|last| last.line == number) {
        let start = line.start + last.offset;
        let end = start + last.text.len();
        // A match that goes on behind what is shown gets a part of its own, if that shows more of it.
        if span.end <= end || part.start <= start {
            last.spans.push(span.start - start..span.end.min(end) - start);
            return;
        }
    }
    let inside = span.start - part.start..span.end.min(part.end) - part.start;
    hits.push(LineHit {
        line: number,
        text: text.get(part.clone()).unwrap_or_default().into(),
        spans: Vec::from([inside]),
        offset: part.start - line.start,
        cut: part.end < line.end,
    });
}

/// The part of the line to show for a match at `at`: all of it unless it is very long.
fn window(text: &str, line: &Range<usize>, at: usize, longest: usize) -> Range<usize> {
    if line.len() <= longest {
        return line.clone();
    }
    // Near the end of the line show more of what is before the match.
    let start = at.saturating_sub(LEAD).min(line.end - longest);
    let start = boundary(text, start.max(line.start));
    // A few bytes more when that gets to the end: the start can be moved by a part of a character.
    let end = if line.end - start < longest + char::MAX.len_utf8() { line.end } else { boundary(text, start + longest) };
    start..end
}

/// The character boundary at or before `at`.
fn boundary(text: &str, at: usize) -> usize {
    (0..=at).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0)
}

/// Collects the lines around the hits. The hits come in order.
struct Context<'a> {
    text: &'a str,
    longest: usize,
    before: BTreeMap<usize, String>,
    after: BTreeMap<usize, String>,
    /// The last hit line: its number and its end.
    shown: Option<(usize, usize)>,
}

impl Context<'_> {
    fn around(&mut self, number: usize, line: &Range<usize>) {
        if self.shown.is_some_and(|(last, _)| last == number) {
            return;
        }
        self.after.remove(&number);
        // Upwards, not over the hit before.
        let floor = self.shown.map_or(0, |(_, end)| end + 1);
        let (mut at, mut above) = (line.start, number);
        for _ in 0..MAX_CONTEXT {
            if at <= floor {
                break;
            }
            let end = at - 1;
            let start = self.text.get(..end).and_then(|text| text.rfind('\n')).map_or(0, |i| i + 1);
            above -= 1;
            self.after.remove(&above);
            self.before.insert(above, self.cut(start..end));
            at = start;
        }
        // Downwards; hits that follow take back what is theirs.
        let (mut end, mut below) = (line.end, number);
        for _ in 0..MAX_CONTEXT {
            if end + 1 >= self.text.len() {
                break; // what follows a final line break is no line to show
            }
            let start = end + 1;
            end = start + self.text.get(start..).map_or(0, |rest| rest.find('\n').unwrap_or(rest.len()));
            below += 1;
            self.after.insert(below, self.cut(start..end));
        }
        self.shown = Some((number, line.end));
    }

    fn cut(&self, line: Range<usize>) -> String {
        if line.len() <= self.longest {
            return self.text.get(line).unwrap_or_default().into();
        }
        let end = boundary(self.text, line.start + self.longest);
        format!("{}…", self.text.get(line.start..end).unwrap_or_default())
    }
}
