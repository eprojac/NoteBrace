//! Which lines can fold, and over what.

use std::ops::Range;

use notebrace_syntax::FoldStyle;
use notebrace_text::{Bias, Buffer, OffsetMap};

/// How far below a line its block is looked for.
const LIMIT: usize = 200_000;

/// The `#` count of a Markdown-style heading.
fn heading_level(line: &str) -> Option<usize> {
    let n = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&n).then_some(n).filter(|n| line.get(*n..).is_none_or(|rest| rest.is_empty() || rest.starts_with([' ', '\t'])))
}

/// Whether a block starts on `line`: cheap enough to ask for every line on screen.
pub fn can_fold(buffer: &Buffer, line: usize, style: FoldStyle, tab: usize) -> bool {
    let Some(indent) = buffer.indent(line, tab) else { return false };
    if style == FoldStyle::Heading {
        return heading_level(&buffer.line_head(line)).is_some() && line + 1 < buffer.line_count();
    }
    (line + 1..buffer.line_count().min(line + 50)).find_map(|i| buffer.indent(i, tab)).is_some_and(|next| next > indent)
}

/// The text hidden when `line`'s block folds: from the end of the line to the end of the last line
/// that belongs to it.
pub fn region(buffer: &Buffer, line: usize, style: FoldStyle, tab: usize) -> Option<Range<usize>> {
    if !can_fold(buffer, line, style, tab) {
        return None;
    }
    let level = heading_level(&buffer.line_head(line));
    let indent = buffer.indent(line, tab)?;
    let mut last = line;
    for i in line + 1..buffer.line_count().min(line + LIMIT) {
        let Some(deep) = buffer.indent(i, tab) else { continue };
        let inside = match style {
            FoldStyle::Heading => heading_level(&buffer.line_head(i)).is_none_or(|l| level.is_some_and(|own| l > own)),
            FoldStyle::Indent => deep > indent,
        };
        if !inside {
            break;
        }
        last = i;
    }
    (last > line).then(|| buffer.line_end(line)..buffer.line_end(last))
}

/// The innermost block around `line` that is not in `folded`, the one that starts on it first.
pub fn enclosing(buffer: &Buffer, line: usize, style: FoldStyle, tab: usize, folded: &[Range<usize>]) -> Option<Range<usize>> {
    if let Some(range) = region(buffer, line, style, tab).filter(|r| !folded.contains(r)) {
        return Some(range);
    }
    let at = buffer.line_start(line);
    (0..line)
        .rev()
        .take(LIMIT)
        .filter_map(|i| region_if_outer(buffer, i, line, style, tab))
        .find(|r| r.start < at && r.end >= at && !folded.contains(r))
}

/// [`region`] of `i`, skipping lines that cannot hold `line` without measuring their whole block.
fn region_if_outer(buffer: &Buffer, i: usize, line: usize, style: FoldStyle, tab: usize) -> Option<Range<usize>> {
    if style == FoldStyle::Indent
        && let Some(own) = buffer.indent(line, tab)
        && buffer.indent(i, tab).unwrap_or(0) >= own
    {
        return None;
    }
    region(buffer, i, style, tab)
}

/// Every block whose first line is `level` steps deep (1 = outermost).
pub fn at_level(buffer: &Buffer, level: usize, style: FoldStyle, tab: usize) -> Vec<Range<usize>> {
    let mut open: Vec<usize> = Vec::new();
    let mut out: Vec<Range<usize>> = Vec::new();
    for line in 0..buffer.line_count() {
        let at = buffer.line_start(line);
        open.retain(|end| *end >= at);
        let depth = open.len() + 1;
        if depth > level {
            continue;
        }
        if let Some(range) = region(buffer, line, style, tab) {
            if depth == level {
                out.push(range.clone());
            }
            open.push(range.end);
        }
    }
    out
}

/// `range` grown to whole characters: a selection may end in the middle of one, as between the two letters of a
/// flag, and a fold there would show half of it.
pub fn whole(b: &Buffer, range: Range<usize>) -> Range<usize> {
    let end = b.snap(range.end);
    b.snap(range.start)..if end == b.clamp(range.end) { end } else { b.next_grapheme(end) }
}

/// `folds` moved along with the edits of `to`, in `buffer` after them. Typing over half of a character can join
/// what is left to one inside a fold, as the two letters of a flag, so they grow to whole characters again.
pub fn follow(folds: &[Range<usize>], to: &mut OffsetMap, buffer: &Buffer) -> Vec<Range<usize>> {
    merge(&[], folds.iter().map(|r| to.range(r, Bias::After, Bias::Before)).filter(|r| r.start < r.end).map(|r| whole(buffer, r)))
}

/// `folds` with `new` added: sorted, with the ones inside another dropped.
pub fn merge(folds: &[Range<usize>], new: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = folds.iter().cloned().chain(new).filter(|r| r.start < r.end).collect();
    all.sort_by_key(|r| (r.start, usize::MAX - r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(all.len());
    for r in all {
        match out.last_mut() {
            Some(last) if r.start < last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "fn a() {\n    if x {\n        y();\n    }\n\n    z();\n}\nfn b() {}\n";

    #[test]
    fn a_block_folds_to_its_last_indented_line() {
        let b = Buffer::new(CODE);
        let fold = region(&b, 0, FoldStyle::Indent, 4).unwrap();
        assert_eq!(b.slice(fold), "\n    if x {\n        y();\n    }\n\n    z();");
        assert_eq!(region(&b, 2, FoldStyle::Indent, 4), None);
        assert_eq!(region(&b, 7, FoldStyle::Indent, 4), None);
    }

    #[test]
    fn the_innermost_block_around_a_line_is_found() {
        let b = Buffer::new(CODE);
        assert_eq!(enclosing(&b, 2, FoldStyle::Indent, 4, &[]), region(&b, 1, FoldStyle::Indent, 4));
        assert_eq!(enclosing(&b, 5, FoldStyle::Indent, 4, &[]), region(&b, 0, FoldStyle::Indent, 4));
        assert_eq!(enclosing(&b, 7, FoldStyle::Indent, 4, &[]), None);
    }

    #[test]
    fn levels_count_from_the_outside() {
        let b = Buffer::new(CODE);
        assert_eq!(at_level(&b, 1, FoldStyle::Indent, 4).len(), 1);
        assert_eq!(at_level(&b, 2, FoldStyle::Indent, 4), [region(&b, 1, FoldStyle::Indent, 4).unwrap()]);
    }

    #[test]
    fn a_heading_folds_its_section_with_the_smaller_headings() {
        let b = Buffer::new("# A\ntext\n## B\nmore\n# C\nend");
        assert_eq!(b.slice(region(&b, 0, FoldStyle::Heading, 4).unwrap()), "\ntext\n## B\nmore");
        assert_eq!(b.slice(region(&b, 2, FoldStyle::Heading, 4).unwrap()), "\nmore");
    }
}
