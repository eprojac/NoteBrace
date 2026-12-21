//! Display columns: a tab runs to the next tab stop, wide characters take two columns, and what is
//! drawn as one character (a letter with its accents, a flag, a family) counts as one.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Columns `c` takes at `column`.
fn char_width(c: char, column: usize, tab: usize) -> usize {
    let tab = tab.max(1);
    if c == '\t' { tab - column % tab } else { c.width().unwrap_or(1) }
}

/// Letters that never join their neighbours: Latin, Greek and Cyrillic, and plain characters.
fn is_simple(c: char) -> bool {
    matches!(c, '\0'..='\x7f' | '\u{c0}'..='\u{2ff}' | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{52f}')
}

/// The character at byte `at` of `text` with everything that belongs to it. Empty at the end.
pub fn cluster_at(text: &str, at: usize) -> &str {
    let Some(rest) = text.get(at..) else { return "" };
    match rest.as_bytes() {
        // Nothing joins two plain characters, and those are most of any text.
        [a, b, ..] if a.is_ascii() && b.is_ascii() => &rest[..1],
        _ => {
            let mut chars = rest.chars();
            match chars.next() {
                Some(c) if is_simple(c) && !c.is_ascii() && chars.next().is_none_or(is_simple) => &rest[..c.len_utf8()],
                _ => rest.graphemes(true).next().unwrap_or(""),
            }
        }
    }
}

/// Columns the character `cluster`, as [`cluster_at`] gives it, takes at `column`.
pub fn cluster_width(cluster: &str, column: usize, tab: usize) -> usize {
    let mut chars = cluster.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => char_width(c, column, tab),
        _ => cluster.width(),
    }
}

/// Goes over the characters at the start of `text`, which begins at `column`, as long as they end
/// at or before the display column `limit`. Returns the byte and the column it got to.
pub fn pass_columns(text: &str, mut column: usize, limit: usize, tab: usize) -> (usize, usize) {
    // Lines of megabytes exist, and most of them are plain: those go by the step.
    const STEP: usize = 64;
    let bytes = text.as_bytes();
    let mut at = 0;
    loop {
        while limit.saturating_sub(column) >= STEP
            && let Some(step) = bytes.get(at..at + STEP)
            && step.iter().fold(true, |plain, b| plain & (0x20..0x7f).contains(b))
            && bytes.get(at + STEP).is_none_or(u8::is_ascii)
        {
            at += STEP;
            column += STEP;
        }
        let end = (at + STEP).min(text.len());
        while at < end {
            let cluster = cluster_at(text, at);
            let w = cluster_width(cluster, column, tab);
            if column + w > limit {
                return (at, column);
            }
            column += w;
            at += cluster.len();
        }
        if at >= text.len() {
            return (at, column);
        }
    }
}

/// The display column of byte `byte` in `line`.
pub fn column_of(line: &str, byte: usize, tab: usize) -> usize {
    let mut end = byte.min(line.len());
    while !line.is_char_boundary(end) {
        end += 1;
    }
    pass_columns(&line[..end], 0, usize::MAX, tab).1
}

/// The byte in `line` at display column `column`; inside a wide character or tab, the nearer edge.
pub fn byte_of_column(line: &str, column: usize, tab: usize) -> usize {
    let (i, at) = pass_columns(line, 0, column, tab);
    let cluster = cluster_at(line, i);
    let w = cluster_width(cluster, at, tab);
    if w > 1 && (column - at) * 2 >= w { i + cluster.len() } else { i }
}

/// Bytes of spaces and tabs at the start of `line`.
pub fn indent_len(line: &str) -> usize {
    line.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count()
}

/// Columns of indentation at the start of `line`.
pub fn indent_columns(line: &str, tab: usize) -> usize {
    column_of(line, indent_len(line), tab)
}

/// Indentation `columns` wide.
pub fn indent_text(columns: usize, tab: usize, use_tabs: bool) -> String {
    let tab = tab.max(1);
    if use_tabs {
        let mut s = "\t".repeat(columns / tab);
        s.push_str(&" ".repeat(columns % tab));
        s
    } else {
        " ".repeat(columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_run_to_the_next_stop_and_wide_characters_take_two() {
        let line = "a\t世b";
        assert_eq!([0, 1, 2, 5, 6].map(|b| column_of(line, b, 4)), [0, 1, 4, 6, 7]);
        assert_eq!([3, 4].map(|b| column_of(line, b, 4)), [6, 6], "inside of a character is after it");
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 99].map(|c| byte_of_column(line, c, 4)), [0, 1, 1, 2, 2, 5, 5, 6]);
    }

    #[test]
    fn what_is_drawn_as_one_character_is_one() {
        for one in ["👍🏽", "👨\u{200d}👩\u{200d}👧", "\u{1f1e9}\u{1f1ea}", "❤\u{fe0f}"] {
            let line = format!("a{one}x");
            let end = 1 + one.len();
            assert_eq!([1, end, end + 1].map(|b| column_of(&line, b, 4)), [1, 3, 4], "{one}");
            assert_eq!([0, 1, 2, 3, 4].map(|c| byte_of_column(&line, c, 4)), [0, 1, end, end, end + 1], "{one}");
        }
        assert_eq!(cluster_at("e\u{301}x", 0), "e\u{301}");
        assert_eq!(cluster_at("ab", 2), "");
    }

    #[test]
    fn long_lines_are_counted_like_short_ones() {
        let wide = |text: &str, from: usize, tab| text.graphemes(true).fold(from, |at, c| at + cluster_width(c, at, tab));
        let slow = |line: &str, byte: usize, tab| wide(&line[..byte], 0, tab);
        let mut line = String::new();
        for i in 0..300 {
            line.push_str(&"plain text ".repeat(i % 23));
            line.push_str(["\t", "世", "e\u{301}", "\u{7}", "", "👨\u{200d}👩\u{200d}👧"][i % 6]);
        }
        for tab in [1, 4, 8] {
            for (i, c) in line.grapheme_indices(true).step_by(211) {
                let column = slow(&line, i, tab);
                assert_eq!(column_of(&line, i, tab), column);
                let back = byte_of_column(&line, column, tab);
                assert_eq!(slow(&line, back, tab), column, "{i} {c:?}");
                for limit in [0, 1, 63, 64, 65, 500] {
                    let (byte, at) = pass_columns(&line[i..], column, column + limit, tab);
                    assert_eq!(at, wide(&line[i..i + byte], column, tab));
                    assert!(at <= column + limit);
                    assert!(line[i + byte..].graphemes(true).next().is_none_or(|c| at + cluster_width(c, at, tab) > column + limit));
                }
            }
        }
    }

    #[test]
    fn indentation_is_measured_in_columns() {
        assert_eq!(indent_columns("  \tx", 4), 4);
        assert_eq!(indent_text(6, 4, true), "\t  ");
        assert_eq!(indent_text(6, 4, false), "      ");
    }
}
