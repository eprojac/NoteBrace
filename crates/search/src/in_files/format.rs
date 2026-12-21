//! The text of the results buffer.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::ops::Range;
use std::path::PathBuf;

use super::{FileHits, LeftOut, LineHit, MAX_CONTEXT, Request, Summary};

/// Where a line of the results leads. Both numbers count from 0; the column is a byte offset in the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

/// The results as a text buffer.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Formatted {
    pub text: String,
    /// One for each line of `text`, the empty one after the last line break included. Lines of a file
    /// lead to themselves, the line with the file's name leads to its first match.
    pub jumps: Vec<Option<Jump>>,
    /// The matches, in bytes of `text`, in order.
    pub match_spans: Vec<Range<usize>>,
    /// What [`Request::marks`] found, in the same way.
    pub marks: Vec<Range<usize>>,
}

/// How many characters of the pattern and the filter the first line repeats.
const MAX_QUOTED: usize = 200;
/// Width of the line numbers when they are short.
const NUMBER_WIDTH: usize = 5;

/// Write the results down, files in the order of their paths:
///
/// ```text
/// "needle": 2 matches in 1 of 214 files (regular expression, match case)
/// Not searched: 3 files that are not text
///
/// /project/src/a.rs  (2)
///    11 | a line of context
///    12 > a line with a needle
///       ⋯
///    40 > another needle
/// ```
///
/// Without a summary (the search is still running) the first line says so in place of the numbers.
/// `context` is the number of lines around a match, at most [`MAX_CONTEXT`]. Numbers count from 1.
pub fn format(request: &Request, files: &[FileHits], summary: Option<&Summary>, context: usize) -> Formatted {
    let mut out = Formatted::default();
    out.line(&header(request, summary), None);
    if let Some(problem) = summary.and_then(|s| s.problem.as_ref()) {
        out.line(&one_line(problem), None);
    }
    if let Some(left_out) = summary.and_then(|s| s.left_out.text(request.max_file_size)) {
        out.line(&left_out, None);
    }
    let mut files: Vec<&FileHits> = files.iter().filter(|file| !file.hits.is_empty()).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    for file in files {
        out.line("", None);
        out.file(file, context.min(MAX_CONTEXT));
    }
    out.jumps.push(None); // the line after the last line break
    out
}

/// The first line: what was looked for and where, and how that went.
fn header(request: &Request, summary: Option<&Summary>) -> String {
    let mut text = format!("\"{}\"", quoted(&request.pattern));
    let filter = request.filter.trim();
    if !filter.is_empty() {
        _ = write!(text, " in {}", quoted(filter));
    }
    match summary {
        None => text.push_str(": looking…"),
        Some(Summary { matches: 0, files_searched, .. }) => _ = write!(text, ": nothing in {}", counted(*files_searched, "file", "files")),
        Some(s) => {
            let found = counted(s.matches, "match", "matches");
            _ = write!(text, ": {found} in {} of {}", s.files_matched, counted(s.files_searched, "file", "files"));
        }
    }
    let options = &request.options;
    let names = [(options.regex, "regular expression"), (options.case_sensitive, "match case"), (options.whole_word, "whole words")];
    let names: Vec<&str> = names.into_iter().filter_map(|(on, name)| on.then_some(name)).collect();
    if !names.is_empty() {
        _ = write!(text, " ({})", names.join(", "));
    }
    if summary.is_some_and(|s| s.truncated) {
        text.push_str(", and more that are not shown");
    }
    if summary.is_some_and(|s| s.cancelled) {
        text.push_str(", stopped early");
    }
    text
}

pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn one_line(text: &str) -> String {
    text.replace('\r', "\\r").replace('\n', "\\n")
}

impl LeftOut {
    /// How many files were not searched and why, in words for the user. `limit` is the size of
    /// [`Request::max_file_size`].
    pub fn text(&self, limit: u64) -> Option<String> {
        let megabytes = limit >> 20;
        let parts = [
            (self.large, "file", "files", format!("above {megabytes} MB")),
            (self.not_text, "file that is", "files that are", "not text".into()),
            (self.unreadable, "file or folder", "files or folders", "that cannot be opened".into()),
            (self.excluded, "file", "files", "left out by Settings > Project and Search".into()),
        ];
        let parts = parts.into_iter().filter(|part| part.0 > 0);
        let parts: Vec<String> = parts.map(|(count, one, many, why)| format!("{} {why}", counted(count, one, many))).collect();
        (!parts.is_empty()).then(|| format!("Not searched: {}", parts.join(", ")))
    }
}

/// What the user typed, on one line and not longer than a line should be.
fn quoted(text: &str) -> String {
    match text.char_indices().nth(MAX_QUOTED) {
        Some((end, _)) => one_line(text.get(..end).unwrap_or_default()) + "…",
        None => one_line(text),
    }
}

/// The lines of both lists by their numbers.
fn in_order<'a>(before: &'a BTreeMap<usize, String>, after: &'a BTreeMap<usize, String>) -> impl Iterator<Item = (usize, &'a str)> {
    let (mut before, mut after) = (before.iter().peekable(), after.iter().peekable());
    std::iter::from_fn(move || {
        let first = match (before.peek(), after.peek()) {
            (Some(one), Some(other)) => one.0 <= other.0,
            (one, _) => one.is_some(),
        };
        let next = if first { before.next() } else { after.next() };
        next.map(|(number, text)| (*number, text.as_str()))
    })
}

impl Formatted {
    fn line(&mut self, text: &str, jump: Option<Jump>) {
        self.text.push_str(text);
        self.end_line(jump);
    }

    fn end_line(&mut self, jump: Option<Jump>) {
        self.text.push('\n');
        self.jumps.push(jump);
    }

    /// A line of a file that is not a hit.
    fn context(&mut self, file: &FileHits, number: usize, text: &str, width: usize) {
        _ = write!(self.text, "{:>width$} | ", number + 1);
        self.mark(file, number, 0..text.len());
        self.text.push_str(text);
        self.end_line(Some(Jump { path: file.path.clone(), line: number, column: 0 }));
    }

    /// The marks in `part` of a line, which is written next.
    fn mark(&mut self, file: &FileHits, number: usize, part: Range<usize>) {
        let at = self.text.len();
        let marks = file.marks.get(file.marks.partition_point(|(line, _)| *line < number)..).unwrap_or_default();
        let marks = marks.iter().take_while(|(line, _)| *line == number).map(|(_, m)| m.start.max(part.start)..m.end.min(part.end));
        self.marks.extend(marks.filter(|m| m.start < m.end).map(|m| at + m.start - part.start..at + m.end - part.start));
    }

    fn file(&mut self, file: &FileHits, context: usize) {
        let jump = |line: usize, column: usize| Some(Jump { path: file.path.clone(), line, column });
        let first = file.hits.first().and_then(|hit| jump(hit.line, hit.column()));
        let found: usize = file.hits.iter().map(|hit| hit.spans.len()).sum();
        self.line(&format!("{}  ({found})", one_line(&file.path.to_string_lossy())), first);

        let end = file.hits.last().map_or(0, |hit| hit.line);
        let below = (end.saturating_add(1)..=end.saturating_add(context)).rev().find(|number| file.after.contains_key(number));
        let width = (below.unwrap_or(end) + 1).to_string().len().max(NUMBER_WIDTH);

        let mut around = in_order(&file.before, &file.after).peekable();
        let mut last: Option<usize> = None;
        let mut hit_before: Option<usize> = None;
        for hit in &file.hits {
            let is_near = |number: usize| hit.line - number <= context || hit_before.is_some_and(|line| number - line <= context);
            while let Some((number, text)) = around.next_if(|(number, _)| *number <= hit.line) {
                if number < hit.line && is_near(number) {
                    self.gap(&mut last, number, width);
                    self.context(file, number, text, width);
                }
            }
            self.gap(&mut last, hit.line, width);
            self.hit(file, hit, width, jump(hit.line, hit.column()));
            hit_before = Some(hit.line);
        }
        for (number, text) in around.take_while(|(number, _)| number - end <= context) {
            self.gap(&mut last, number, width);
            self.context(file, number, text, width);
        }
    }

    /// Mark lines left out between the last one and `next`.
    fn gap(&mut self, last: &mut Option<usize>, next: usize, width: usize) {
        if last.is_some_and(|last| next > last + 1) {
            self.line(&format!("{:>width$}", "⋯", width = width + 2), None);
        }
        *last = Some(next);
    }

    fn hit(&mut self, file: &FileHits, hit: &LineHit, width: usize, jump: Option<Jump>) {
        let lead = if hit.offset > 0 { "…" } else { "" };
        let tail = if hit.cut { "…" } else { "" };
        _ = write!(self.text, "{:>width$} > {lead}", hit.line + 1);
        self.mark(file, hit.line, hit.offset..hit.offset + hit.text.len());
        let at = self.text.len();
        self.match_spans.extend(hit.spans.iter().map(|span| at + span.start..at + span.end));
        _ = write!(self.text, "{}{tail}", hit.text);
        self.end_line(jump);
    }
}

impl LineHit {
    /// Where the first match starts in the line, in bytes.
    pub fn column(&self) -> usize {
        self.offset + self.spans.first().map_or(0, |span| span.start)
    }
}
