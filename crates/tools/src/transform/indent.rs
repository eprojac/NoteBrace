//! Tabs, spaces and trailing whitespace.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::util::slice;

/// Widest tab that is taken seriously.
const MAX_TAB: usize = 64;
/// How much of a text [`detect_indent`] looks at.
const DETECT_LINES: usize = 10_000;

/// Replaces every tab by the spaces that reach the same column. `tab` is the width of a tab.
pub fn tabs_to_spaces(text: &str, tab: usize) -> String {
    let tab = tab.clamp(1, MAX_TAB);
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for line in text.split_inclusive('\n') {
        let mut column = 0;
        let mut pieces = line.split('\t').peekable();
        while let Some(piece) = pieces.next() {
            out.push_str(piece);
            if pieces.peek().is_some() {
                column += width(piece);
                let spaces = tab - column % tab;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
        }
    }
    out
}

/// Writes the indentation of every line with tabs. What does not fill a tab stays as spaces;
/// whitespace after the first character is not touched.
pub fn spaces_to_tabs(text: &str, tab: usize) -> String {
    let tab = tab.clamp(1, MAX_TAB);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut column = 0;
        let mut end = 0;
        for byte in line.bytes() {
            match byte {
                b' ' => column += 1,
                b'\t' => column += tab - column % tab,
                _ => break,
            }
            end += 1;
        }
        out.extend(std::iter::repeat_n('\t', column / tab));
        out.extend(std::iter::repeat_n(' ', column % tab));
        out.push_str(slice(line, end..line.len()));
    }
    out
}

/// Removes spaces, tabs and other blanks at the end of every line. Line breaks and form feeds stay.
pub fn trim_trailing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let body = if body.len() < line.len() { body.strip_suffix('\r').unwrap_or(body) } else { body };
        let ending = slice(line, body.len()..line.len());
        out.push_str(
            body.trim_end_matches(|c: char| c.is_whitespace() && !matches!(c, '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')),
        );
        out.push_str(ending);
    }
    out
}

/// How the text is indented: tabs or not, and the number of spaces of one level. `None` when there is
/// no indentation to learn from. With tabs the number is always 4: a file does not say how wide its
/// tabs are meant to be.
pub fn detect_indent(text: &str) -> Option<(bool, usize)> {
    let mut tab_lines = 0usize;
    let mut space_lines = 0usize;
    // How often the indentation grew by 2 to 8 spaces from one line to the next. Behind an open bracket or
    // a colon that says more than in the middle of a text.
    let mut steps = [0usize; 9];
    let mut before = 0usize;
    let mut opened = false;
    // How many lines begin in a column, counted up to the next 8.
    let mut columns = [0usize; 8];
    for line in text.lines().take(DETECT_LINES) {
        let space = line.bytes().take_while(|b| *b == b' ').count();
        let rest = line.as_bytes().get(space..).unwrap_or_default();
        match rest.first() {
            None | Some(b'\r') => continue,
            Some(b'\t') if space == 0 => {
                if !line.trim().is_empty() {
                    tab_lines += 1;
                    before = 0;
                }
                continue;
            }
            // The inner lines of a block comment sit one column off.
            Some(b'*') if space % 2 == 1 => continue,
            _ => {}
        }
        if space > 1 {
            space_lines += 1;
            columns.get_mut(space % 8).into_iter().for_each(|c| *c += 1);
        }
        if space > before
            && let Some(count) = steps.get_mut(space - before)
        {
            *count += if opened { 8 } else { 1 };
        }
        before = space;
        opened = line.trim_end().ends_with(['{', '(', '[', ':']);
    }
    if tab_lines > 0 && tab_lines >= space_lines {
        return Some((true, 4));
    }
    let best = steps.iter().enumerate().skip(2).rev().max_by_key(|(_, count)| **count)?;
    let width = match best.0 {
        // Many lines lie half a step further in than they could with steps this wide.
        wide @ (4 | 8) if columns.iter().skip(wide / 2).step_by(wide).sum::<usize>() * 4 > space_lines => wide / 2,
        width => width,
    };
    (*best.1 > 0).then_some((false, width))
}

/// Columns a piece of text without tabs takes.
pub(super) fn width(text: &str) -> usize {
    if text.is_ascii() {
        return text.bytes().filter(|b| !b.is_ascii_control()).count();
    }
    text.graphemes(true).map(|g| g.width().min(2)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_reach_the_next_tab_stop() {
        assert_eq!(tabs_to_spaces("\ta\tb\n ab\tc", 4), "    a   b\n ab c");
        assert_eq!(tabs_to_spaces("日\tx", 4), "日  x");
        assert_eq!(tabs_to_spaces("e\u{301}\tx", 4), "e\u{301}   x");
        assert_eq!(tabs_to_spaces("\r\n\t\r\n", 2), "\r\n  \r\n");
        assert_eq!(tabs_to_spaces("\t", 0), " ");
        assert_eq!(tabs_to_spaces("", 4), "");
    }

    #[test]
    fn only_indentation_turns_into_tabs() {
        assert_eq!(spaces_to_tabs("    a    b\n      c\n  \td\n", 4), "\ta    b\n\t  c\n\td\n");
        assert_eq!(spaces_to_tabs("        ", 4), "\t\t");
        assert_eq!(spaces_to_tabs("x", 4), "x");
    }

    #[test]
    fn trailing_blanks_go_and_line_endings_stay() {
        assert_eq!(trim_trailing("a  \n\t\nb\u{a0}\u{3000}\r\n  c \t"), "a\n\nb\r\n  c");
        assert_eq!(trim_trailing("  \n  "), "\n");
        assert_eq!(trim_trailing("\u{c}\nx"), "\u{c}\nx");
        assert_eq!(trim_trailing(""), "");
    }

    #[test]
    fn the_indentation_is_found_from_the_steps_between_lines() {
        assert_eq!(detect_indent("a\n  b\n    c\n  d\n"), Some((false, 2)));
        assert_eq!(detect_indent("a:\n    b:\n        c\n    d\n"), Some((false, 4)));
        assert_eq!(detect_indent("a {\n\tb\n\t\tc\n}"), Some((true, 4)));
        assert_eq!(detect_indent("a(\n   b\n)\nc(\n   d\n)"), Some((false, 3)));
        assert_eq!(detect_indent("/*\n * text\n * more\n */\na\n    b"), Some((false, 4)));
        assert_eq!(detect_indent("a\r\n  b\r\n"), Some((false, 2)));
    }

    #[test]
    fn a_text_without_indentation_says_nothing() {
        for text in ["", "a\nb\n", "\n\n", " one\n two", "   \n\t\n"] {
            assert_eq!(detect_indent(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_huge_line_of_spaces_is_no_problem() {
        let line = " ".repeat(1_000_000);
        assert_eq!(trim_trailing(&format!("{line}x{line}")).len(), 1_000_001);
        assert_eq!(detect_indent(&line), None);
        assert_eq!(tabs_to_spaces(&"\t".repeat(1_000_000), 1_000_000).len(), 64_000_000);
    }
}
