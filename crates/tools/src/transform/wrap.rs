//! Filling paragraphs to a width.

use super::indent::width as text_width;
use super::lines::Lines;
use crate::util::slice;

/// Fills every paragraph of the text to `width` columns; `tab` is how wide a tab is.
///
/// Indentation stays, and so do comment and quote prefixes (`//`, `#`, `*` inside a block comment,
/// `>`, `--`, `;`, `%`). Every list item (`-`, `*`, `+`, `1.`) is a paragraph of its own whose
/// further lines hang under its text; so is every field of a Python docstring (`:param x:`). Blank
/// lines, rulers, table rows, fenced code and lines that only open or close a docstring or a comment
/// stay as they are. Words longer than the width are not cut. Lines of Chinese and Japanese are joined
/// without a space.
pub fn wrap_paragraph(text: &str, width: usize, tab: usize) -> String {
    let tab = tab.clamp(1, 64);
    let source = Lines::new(text);
    let starred = in_block_comment(&source.lines, tab);
    let lines: Vec<Line> = source.lines.iter().map(|line| Line::parse(line, starred)).collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut fence: Option<Fence> = None;
    let mut at = 0;
    while let Some(first) = lines.get(at) {
        at += 1;
        if let Some(open) = &fence {
            if first.fence().is_some_and(|close| close.closes(open)) {
                fence = None;
            }
            out.push(first.raw.to_string());
            continue;
        }
        fence = first.fence();
        if fence.is_some() || first.stands_alone() {
            out.push(first.raw.to_string());
            continue;
        }
        let start = at;
        while lines.get(at).is_some_and(|line| first.continues_in(line)) {
            at += 1;
        }
        let rest = lines.get(start..at).unwrap_or_default();
        let head = format!("{}{}", first.prefix, first.marker);
        let hang = if field(first.marker).is_some() {
            rest.first().filter(|second| second.prefix.len() > first.prefix.len()).map_or(format!("{}    ", first.prefix), |s| s.prefix.to_string())
        } else if !first.marker.is_empty() {
            format!("{}{}", first.prefix, " ".repeat(text_width(first.marker)))
        } else if let Some(second) = rest.first() {
            second.prefix.to_string()
        } else if first.opens_comment {
            format!("{} * ", crate::util::leading_space(first.raw))
        } else {
            head.clone()
        };
        let words = words(std::iter::once(first).chain(rest).map(|line| line.text));
        fill(&words, head, &hang, width, tab, &mut out);
    }
    let mut result = out.join(source.ending);
    if source.final_ending && !out.is_empty() {
        result.push_str(source.ending);
    }
    result
}

/// The line that starts or ends a block of code.
struct Fence {
    sign: char,
    length: usize,
    /// Nothing stands behind it, as in the last line of a block.
    bare: bool,
}

impl Fence {
    fn closes(&self, open: &Fence) -> bool {
        self.bare && self.sign == open.sign && self.length >= open.length
    }
}

/// One line taken apart: indentation with comment signs, list marker, text.
struct Line<'a> {
    raw: &'a str,
    prefix: &'a str,
    marker: &'a str,
    text: &'a str,
    /// Starts with `/*`.
    opens_comment: bool,
}

impl<'a> Line<'a> {
    fn parse(whole: &'a str, starred: bool) -> Line<'a> {
        let raw = whole.trim_end();
        let mut at = spaces(raw);
        let mut opens_comment = false;
        let mut star = starred;
        // A hostile line of nothing but quote signs is text after a while.
        for _ in 0..16 {
            let rest = slice(raw, at..raw.len());
            let length = match leader(rest) {
                Some(length) => length,
                None if rest.starts_with("/*") && !rest.starts_with("/*/") => {
                    opens_comment = true;
                    if rest.starts_with("/**") { 3 } else { 2 }
                }
                None if star && alone(rest, 1) && rest.starts_with('*') => {
                    star = false;
                    1
                }
                None => break,
            };
            at += length;
            at += spaces(slice(raw, at..raw.len()));
        }
        let rest = slice(raw, at..raw.len());
        let marker = marker(rest);
        Line { raw: whole, prefix: slice(raw, 0..at), marker: slice(rest, 0..marker), text: slice(rest, marker..rest.len()), opens_comment }
    }

    fn fence(&self) -> Option<Fence> {
        let sign = self.text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let rest = self.text.trim_start_matches(sign);
        let length = self.text.len() - rest.len();
        // "```code```" is code inside of a line.
        (length >= 3 && !(sign == '`' && rest.contains('`'))).then(|| Fence { sign, length, bare: rest.trim().is_empty() })
    }

    /// Blank lines, rulers, table rows and the marks around a comment or docstring are never filled.
    fn stands_alone(&self) -> bool {
        let line = self.raw.trim();
        self.text.is_empty()
            || self.text.starts_with('|')
            || matches!(line, "*/" | "\"\"\"" | "'''" | "<!--" | "-->")
            || (line.len() >= 3 && line.bytes().all(|b| b"-=*_~#/+".contains(&b)))
    }

    /// True when `next` belongs to the paragraph this line starts.
    fn continues_in(&self, next: &Line) -> bool {
        if next.stands_alone() || next.fence().is_some() || next.opens_comment || !next.marker.is_empty() {
            return false;
        }
        let signs = next.prefix.trim();
        if !signs.is_empty() && next.text.starts_with(['@', '\\']) {
            return false;
        }
        if self.opens_comment {
            return signs.is_empty() || signs == "*";
        }
        self.prefix.split_whitespace().eq(next.prefix.split_whitespace())
    }
}

/// Bytes of whitespace a text starts with.
fn spaces(text: &str) -> usize {
    crate::util::leading_space(text).len()
}

/// True when a blank or nothing follows the first `length` bytes.
fn alone(text: &str, length: usize) -> bool {
    text.as_bytes().get(length).is_none_or(u8::is_ascii_whitespace)
}

/// The length of a comment or quote sign at the start of the text.
fn leader(text: &str) -> Option<usize> {
    if text.starts_with("//") {
        return Some(if text.starts_with("///") || text.starts_with("//!") { 3 } else { 2 });
    }
    let sign = text.bytes().next()?;
    let run = text.bytes().take_while(|b| *b == sign).count();
    let fits = match sign {
        b'#' | b'>' | b';' | b'%' => alone(text, run),
        b'-' => matches!(run, 2 | 3) && alone(text, run),
        _ => false,
    };
    fits.then_some(run)
}

/// Names of the fields in a Python docstring.
const FIELDS: &str = " param parameter arg argument key keyword type raises raise except exception var ivar cvar vartype \
return returns rtype yield yields ytype ";

/// The length of `:param name:` and the like at the start of the text.
fn field(text: &str) -> Option<usize> {
    let length = text.strip_prefix(':')?.find(':')?;
    let name = slice(text, 1..1 + length);
    let word = name.split(' ').next().filter(|word| !word.is_empty())?;
    (FIELDS.contains(&format!(" {word} ")) && name.len() < 200).then_some(length + 2)
}

/// The length of a list marker or field name at the start of the text, with the blanks after it.
fn marker(text: &str) -> usize {
    let sign = match text.chars().next() {
        Some(c @ ('-' | '*' | '+' | '•')) => c.len_utf8(),
        Some('0'..='9') => {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 9 || !matches!(text.as_bytes().get(digits), Some(b'.' | b')')) {
                return 0;
            }
            digits + 1
        }
        Some(':') => match field(text) {
            Some(length) => length,
            None => return 0,
        },
        _ => return 0,
    };
    if alone(text, sign) { sign + spaces(slice(text, sign..text.len())) } else { 0 }
}

/// Whether `* ` at the start of a line is the left edge of a block comment and not a list: the text
/// shows the start or the end of a comment, or the stars stand in an odd column, under the `/*`.
fn in_block_comment(lines: &[&str], tab: usize) -> bool {
    let mut stars = lines.iter().filter(|line| {
        let text = line.trim_start();
        text.starts_with('*') && alone(text, 1)
    });
    let edge = |line: &&str| line.trim_start().starts_with("/*") || line.trim_end().ends_with("*/");
    let odd = |line: &&str| {
        let space = crate::util::leading_space(line);
        space.bytes().fold(0, |column, b| if b == b'\t' { column + tab - column % tab } else { column + 1 }) % 2 == 1
    };
    lines.iter().any(edge) || stars.clone().next().is_some() && stars.all(odd)
}

/// Pieces between which a line may break.
struct Word {
    text: String,
    width: usize,
    /// Whether a space goes before it when it stays on the same line.
    space: bool,
}

fn words<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut last: Option<char> = None;
    for line in lines {
        let mut first_of_line = true;
        // A no-break space beside a plain one keeps nothing together.
        let words = line.split(|c: char| c.is_whitespace() && !keeps_together(c)).map(str::trim);
        for word in words.filter(|word| !word.is_empty()) {
            let first = word.chars().next();
            // Chinese and Japanese text runs on across a line break without a space.
            let runs_on = first_of_line && last.is_some_and(is_cjk) && first.is_some_and(is_cjk);
            first_of_line = false;
            last = word.chars().next_back();
            if is_sign(word)
                && let Some(before) = out.last_mut()
            {
                // A dash or a number at the start of a line would turn it into a list item.
                before.text.push(' ');
                before.text.push_str(word);
                continue;
            }
            let mut space = !runs_on;
            let mut start = 0;
            let mut chars = word.char_indices().peekable();
            while let Some((at, c)) = chars.next() {
                let next = chars.peek().map(|(_, next)| *next);
                if next.is_none_or(|next| may_break(c, next)) {
                    let end = at + c.len_utf8();
                    let piece = slice(word, start..end);
                    match out.last_mut() {
                        Some(before) if start > 0 && is_sign(piece) => before.text.push_str(piece),
                        _ => out.push(Word { text: piece.to_string(), width: 0, space }),
                    }
                    space = false;
                    start = end;
                }
            }
        }
    }
    for word in &mut out {
        word.width = text_width(&word.text);
    }
    out
}

/// Spaces that never become a line break.
fn keeps_together(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}' | '\u{2060}')
}

/// Whether a line that starts with this word would be a list item, a quote or a comment.
fn is_sign(word: &str) -> bool {
    let line = Line::parse(word, false);
    let starts_field = word.strip_prefix(':').is_some_and(|name| !name.is_empty() && FIELDS.contains(&format!(" {name} ")));
    !line.prefix.is_empty() || !line.marker.is_empty() || starts_field
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{2fdf}' | '\u{3001}'..='\u{312f}' | '\u{31a0}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff60}' | '\u{20000}'..='\u{3fffd}')
}

/// Whether a line may break between two characters of one word: around Chinese and Japanese
/// characters, but not before closing or after opening punctuation.
fn may_break(a: char, b: char) -> bool {
    (is_cjk(a) || is_cjk(b))
        && !keeps_together(a)
        && !keeps_together(b)
        && !"（「『【〈《〔［｛([{".contains(a)
        && !"、。，．・：；？！）」』】〉》〕］｝ー々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ…‥)]},.!?:;%\u{3099}\u{309a}\u{fe0f}\u{fe00}"
            .contains(b)
}

fn fill(words: &[Word], head: String, hang: &str, width: usize, tab: usize, out: &mut Vec<String>) {
    let start_column = |prefix: &str| {
        prefix.split('\t').enumerate().fold(0, |column, (i, piece)| (if i == 0 { 0 } else { column + tab - column % tab }) + text_width(piece))
    };
    let hang_column = start_column(hang);
    let mut column = start_column(&head);
    let mut line = head;
    let mut empty = true;
    for word in words {
        let space = usize::from(word.space && !empty);
        if !empty && column + space + word.width > width {
            let full = std::mem::replace(&mut line, hang.to_string());
            out.push(full.trim_end().to_string());
            column = hang_column;
            empty = true;
        }
        if word.space && !empty {
            line.push(' ');
            column += 1;
        }
        line.push_str(&word.text);
        column += word.width;
        empty = false;
    }
    out.push(line.trim_end().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(text: &str, width: usize) -> String {
        let once = wrap_paragraph(text, width, 4);
        assert_eq!(wrap_paragraph(&once, width, 4), once, "wrapping twice changes nothing");
        once
    }

    #[test]
    fn lines_of_a_paragraph_are_joined_and_filled() {
        assert_eq!(wrap("one two three\nfour  five six\n\nseven\neight", 13), "one two three\nfour five six\n\nseven eight");
        assert_eq!(wrap("", 10), "");
        assert_eq!(wrap("a b\n", 1), "a\nb\n");
        assert_eq!(wrap("a verylongwordhere b", 4), "a\nverylongwordhere\nb");
    }

    #[test]
    fn indentation_stays_and_a_first_line_may_differ() {
        assert_eq!(wrap("\tone two three", 12), "\tone two\n\tthree");
        assert_eq!(wrap("  one two\nthree four", 9), "  one two\nthree\nfour");
    }

    #[test]
    fn comment_signs_are_repeated_on_every_line() {
        assert_eq!(wrap("    // one two three four", 17), "    // one two\n    // three four");
        assert_eq!(wrap("# one two\n# three four five", 16), "# one two three\n# four five");
        assert_eq!(wrap("/// one two three\n///\n/// four", 11), "/// one two\n/// three\n///\n/// four");
        assert_eq!(wrap("//! a b c", 7), "//! a b\n//! c");
        assert_eq!(wrap("> > quoted words here", 14), "> > quoted\n> > words here");
        assert_eq!(wrap("-- select the rows", 13), "-- select the\n-- rows");
        assert_eq!(wrap("--- Adds two\n--- numbers.", 20), "--- Adds two\n--- numbers.");
        assert_eq!(wrap("--- Adds two\n--- numbers.", 40), "--- Adds two numbers.");
    }

    #[test]
    fn different_prefixes_are_different_paragraphs() {
        assert_eq!(wrap("// a\nb\n# c\n> d\n> e", 40), "// a\nb\n# c\n> d e");
    }

    #[test]
    fn list_items_hang_under_their_text() {
        assert_eq!(wrap("- one two three\n- four\n  five six", 11), "- one two\n  three\n- four five\n  six");
        assert_eq!(wrap("* one two\n* three", 5), "* one\n  two\n* three");
        assert_eq!(wrap("10. one two three", 11), "10. one two\n    three");
        assert_eq!(wrap("// - one two three", 12), "// - one two\n//   three");
        assert_eq!(wrap("  - [ ] one two", 10), "  - [ ]\n    one\n    two");
    }

    #[test]
    fn stars_of_a_block_comment_are_not_a_list() {
        assert_eq!(wrap("/**\n * one two three\n * four\n */", 13), "/**\n * one two\n * three four\n */");
        assert_eq!(wrap(" * one two three\n * four", 13), " * one two\n * three four");
        assert_eq!(wrap("/* one two three four */", 13), "/* one two\n * three four\n * */");
        assert_eq!(wrap("/** one two\n * three */", 40), "/** one two three */");
        assert_eq!(wrap("/**\n * - one two three\n * @param x the\n * value\n */", 40), "/**\n * - one two three\n * @param x the value\n */");
    }

    #[test]
    fn rulers_tables_and_fenced_code_stay() {
        let text = "Title\n-----\n\n| a | b |\n|---|---|\n```\nlet  x = 1;\nlet y;\n```\n///////\n";
        assert_eq!(wrap(text, 5), text);
        let code = "/// ```\n/// let x = 1; // long\n/// ```\n/// a b\n/// c";
        assert_eq!(wrap(code, 12), "/// ```\n/// let x = 1; // long\n/// ```\n/// a b c");
        assert_eq!(wrap("~~~\n```\na  b\n```\n~~~\na\nb", 5), "~~~\n```\na  b\n```\n~~~\na b", "a fence ends with its own sign");
        assert_eq!(wrap("````md\n```\na  b\n````\na\nb", 5), "````md\n```\na  b\n````\na b", "and is as long as it was");
        assert_eq!(wrap("```a``` b\nc", 20), "```a``` b c");
    }

    #[test]
    fn docstrings_keep_their_marks_and_fields() {
        assert_eq!(wrap("\"\"\"\nOne two\nthree.\n\"\"\"", 20), "\"\"\"\nOne two three.\n\"\"\"");
        assert_eq!(
            wrap("  :param a: the first\n     one\n  :param b: x\n  :return: y", 40),
            "  :param a: the first one\n  :param b: x\n  :return: y"
        );
        assert_eq!(wrap(":param int a: one two three\n\n:smile: x\ny", 20), ":param int a: one\n    two three\n\n:smile: x y");
        assert_eq!(wrap(":param a: one\n   two three", 14), ":param a: one\n   two three");
        assert_eq!(wrap("<!--\none\ntwo\n-->", 20), "<!--\none two\n-->");
        assert_eq!(wrap("a\n: b", 20), "a : b");
    }

    #[test]
    fn a_sign_never_moves_to_the_start_of_a_line() {
        assert_eq!(wrap("aaa bbb - ccc", 8), "aaa\nbbb -\nccc");
        assert_eq!(wrap("in the year 1984. It", 11), "in the\nyear 1984.\nIt");
        assert_eq!(wrap("日本語12. はい", 6), "日本\n語12.\nはい");
    }

    #[test]
    fn widths_count_columns_and_japanese_breaks_between_characters() {
        assert_eq!(wrap("日本語の文章です。はい", 10), "日本語の文\n章です。は\nい");
        assert_eq!(wrap("日本語です。", 10), "日本語で\nす。");
        assert_eq!(wrap("日本\n語", 10), "日本語");
        assert_eq!(wrap("e\u{301}a e\u{301}b 🙂 c", 5), "e\u{301}a e\u{301}b\n🙂 c");
        assert_eq!(wrap("a\u{a0}b c", 3), "a\u{a0}b\nc");
        assert_eq!(wrap("第\u{a0}日本語", 5), "第\u{a0}日\n本語");
    }

    #[test]
    fn windows_line_endings_stay() {
        assert_eq!(wrap("one two\r\nthree\r\n", 5), "one\r\ntwo\r\nthree\r\n");
    }

    #[test]
    fn large_texts_take_linear_time() {
        let started = std::time::Instant::now();
        wrap_paragraph(&"word ".repeat(400_000), 80, 4);
        wrap_paragraph(&"x".repeat(2_000_000), 80, 4);
        wrap_paragraph(&"> ".repeat(500_000), 80, 4);
        wrap_paragraph(&"- ".repeat(500_000), 80, 4);
        wrap_paragraph(&"// a b\n".repeat(200_000), 80, 4);
        assert!(started.elapsed().as_secs() < 10);
    }
}
