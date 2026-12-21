//! Finds the places of a text in what was made of it.

use std::ops::Range;

/// What is looked through to find the next word that is in both texts.
const LOOK: usize = 200;

/// Two texts with the same words, but for a few that were moved or changed.
pub struct Places<'t> {
    old: &'t str,
    new: &'t str,
    /// The words that are in both.
    words: Vec<(Range<usize>, usize)>,
}

impl<'t> Places<'t> {
    pub fn new(old: &'t str, new: &'t str) -> Self {
        let (a, b) = (words(old), words(new));
        let mut pairs = Vec::with_capacity(a.len().min(b.len()));
        let (mut i, mut j) = (0, 0);
        while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
            if old.get(x.clone()) == new.get(y.clone()) {
                pairs.push((x.clone(), y.start));
                (i, j) = (i + 1, j + 1);
                continue;
            }
            let find = |words: &[Range<usize>], text: &str, from: usize, word: Option<&str>| {
                words.iter().skip(from).take(LOOK).position(|w| text.get(w.clone()) == word)
            };
            match (find(&b, new, j, old.get(x.clone())), find(&a, old, i, new.get(y.clone()))) {
                (Some(m), n) if n.is_none_or(|n| m <= n) => j += m,
                (_, Some(n)) => i += n,
                _ => (i, j) = (i + 1, j + 1),
            }
        }
        Self { old, new, words: pairs }
    }

    /// Where `at` is now: in the same word, behind the same sign, or as far in the margin of its line.
    pub fn of(&self, at: usize) -> usize {
        let (before, behind) = (self.old.get(..at).unwrap_or(self.old), self.old.get(at..).unwrap_or_default());
        let margin = before.get(line_start(before)..).unwrap_or_default();
        let in_margin = is_blank(margin);
        let to = self.behind_sign(before.trim_end().len());
        let here = behind.trim_start_matches([' ', '\t']);
        // What is between the sign before and the next one now.
        let rest = self.new.get(to..).unwrap_or_default();
        let gap = rest.get(..rest.len() - rest.trim_start().len()).unwrap_or_default();
        if here.is_empty() || here.starts_with('\n') {
            // An empty line, if there still is one, or the end of a line.
            let line = gap.find('\n').filter(|_| in_margin && gap.matches('\n').count() > 1);
            return to + line.map_or(0, |i| i + 1);
        }
        let begins_line = to == 0 || gap.contains('\n');
        match before.ends_with(char::is_whitespace) || in_margin {
            true if in_margin && begins_line && here.len() < behind.len() => to + (line_start(gap) + margin.len()).min(gap.len()),
            true => to + gap.len(),
            false => to,
        }
    }

    fn behind_sign(&self, at: usize) -> usize {
        let n = self.words.partition_point(|(old, _)| old.start < at.max(1));
        let limit = self.words.get(n).map_or(self.new.len(), |(_, new)| *new);
        let (mut from, mut to) = (0, 0);
        if let Some((old, new)) = n.checked_sub(1).and_then(|n| self.words.get(n)) {
            if at <= old.end {
                return new + at.saturating_sub(old.start);
            }
            (from, to) = (old.end, new + old.len());
        }
        for sign in self.old.get(from..at).unwrap_or_default().chars().filter(|c| !c.is_whitespace()) {
            let rest = self.new.get(to..limit.max(to)).unwrap_or_default();
            // A comma or a bracket can be gone.
            to += rest.find(sign).map_or(0, |i| i + sign.len_utf8());
        }
        to
    }
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t'))
}

fn line_start(text: &str) -> usize {
    text.rfind('\n').map_or(0, |i| i + 1)
}

/// What consists of letters and digits.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric() || *c == '_') {
        match out.last_mut().filter(|w| w.end == i) {
            Some(word) => word.end = i + c.len_utf8(),
            None => out.push(i..i + c.len_utf8()),
        }
    }
    out
}

/// The old text with the new form of the lines that `ranges` touch.
pub(super) fn only_lines(old: &str, new: &str, ranges: &[Range<usize>]) -> String {
    let (forth, back) = (Places::new(old, new), Places::new(new, old));
    let mut parts: Vec<(Range<usize>, Range<usize>)> = ranges.iter().filter_map(|r| lines_in_both(&forth, &back, r)).collect();
    parts.sort_by_key(|(lines, _)| lines.start);
    let mut out = String::with_capacity(new.len().max(old.len()));
    let mut from = 0;
    for (lines, made) in parts {
        // Two selections can be in one statement.
        if lines.start >= from {
            out.push_str(old.get(from..lines.start).unwrap_or_default());
            out.push_str(new.get(made).unwrap_or_default());
            from = lines.end;
        }
    }
    out.push_str(old.get(from..).unwrap_or_default());
    out
}

/// Whole lines with the same in them in both texts, which hold `range`.
fn lines_in_both(forth: &Places, back: &Places, range: &Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let (old, new) = (forth.old, forth.new);
    // A last line of which nothing is selected does not count.
    let end = if range.end > range.start && old.get(..range.end).is_some_and(|t| t.ends_with('\n')) { range.end - 1 } else { range.end };
    let mut lines = whole_lines(old, range.start..end);
    // They only become more, so this ends.
    loop {
        let inside = black(old, lines.clone())?;
        let made = whole_lines(new, forth.of(inside.start)..forth.of(inside.end));
        // Lines that were put together or cut apart reach over others.
        let reach = black(new, made.clone())?;
        let wider = whole_lines(old, back.of(reach.start).min(lines.start)..back.of(reach.end).max(lines.end));
        if wider == lines {
            return Some((lines, made));
        }
        lines = wider;
    }
}

/// From the start of the first line to the end of the last, without its line break.
fn whole_lines(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text.get(..range.start).map_or(0, line_start);
    let end = text.get(range.end..).and_then(|t| t.find('\n')).map_or(text.len(), |i| range.end + i);
    start..end.max(start)
}

/// From the first to the last character that is not blank.
fn black(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let part = text.get(range.clone())?;
    let start = range.start + part.len() - part.trim_start().len();
    (!part.trim().is_empty()).then(|| start..start + part.trim().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_stays_in_its_word_or_behind_its_sign() {
        let (old, new) = ("f( a,b ) ;\n  // \u{e9} x\n'str'+1", "f(\n    a,\n    b,\n);\n// \u{e9} x\n\"str\" + 1\n");
        let places = Places::new(old, new);
        for (word, at) in [("a", 0), ("b", 1), ("x", 1), ("\u{e9}", 0), ("str", 2), ("1", 1), (";", 1)] {
            let (before, after) = (old.find(word).unwrap() + at, new.find(word).unwrap() + at);
            assert_eq!(places.of(before), after, "{word} {at}");
        }
        assert_eq!((places.of(0), places.of(old.len())), (0, new.len() - 1));
    }

    #[test]
    fn a_place_in_the_margin_or_in_an_empty_line_stays_there() {
        let (old, new) = ("a {\n  b;\n\n\n\n      c\n\n}", "a {\n    b;\n\n\n    c\n}");
        let places = Places::new(old, new);
        let (b, c) = (new.find("b;").unwrap(), new.find('c').unwrap());
        assert_eq!([4, 5, 6, 8].map(|at| places.of(at)), [b - 4, b - 3, b, b + 2]);
        assert_eq!([9, 10, 11].map(|at| places.of(at)), [b + 3; 3], "an empty line");
        assert_eq!([12, 15, 18, 19].map(|at| places.of(at)), [c - 4, c - 1, c, c + 1]);
        assert_eq!(places.of(20), c + 1, "this empty line is gone");
        assert_eq!(Places::new("  a", "a").of(0), 0);
    }

    #[test]
    fn words_that_changed_places_are_found_again() {
        let (old, new) = ("use b;\nuse a;\nfn c() {}", "use a;\nuse b;\n\nfn c() {}");
        let places = Places::new(old, new);
        assert_eq!(places.of(old.find("c()").unwrap()), new.find("c()").unwrap());
        // Of lines that were sorted, the many that stay together keep their places, and not the one that moved.
        let (old, new) = ("use b;\nuse c;\nuse d;\nuse a;", "use a;\nuse b;\nuse c;\nuse d;");
        assert_eq!(Places::new(old, new).of(old.find("c;").unwrap()), new.find("c;").unwrap());
    }

    #[test]
    fn words_that_are_new_or_written_in_another_way_are_passed_over() {
        for (old, new) in [("a  = b", "let a = b"), ("a = 0xFF + b", "a = 255 + b"), ("a b c", "a c"), ("a 1.50 b", "a 1.5 b")] {
            let last = old.len() - 1;
            assert_eq!(Places::new(old, new).of(last), new.len() - 1, "{old}");
        }
    }

    #[test]
    fn lines_are_taken_as_a_whole() {
        let (old, new) = ("a(1,\n2)\nb( 1)\nc( 1)\n", "a(1, 2)\nb(1)\nc(1)\n");
        let of = |what: &str| {
            let start = old.find(what).unwrap();
            only_lines(old, new, std::slice::from_ref(&(start..start + what.len())))
        };
        assert_eq!(of("b( 1)"), "a(1,\n2)\nb(1)\nc( 1)\n");
        assert_eq!(of("b( 1)\n"), of("b("));
        assert_eq!(of("2)"), "a(1, 2)\nb( 1)\nc( 1)\n", "the statement it belongs to");
        assert_eq!(of(" 1)\nc("), "a(1,\n2)\nb(1)\nc(1)\n");
        assert_eq!(only_lines(old, new, std::slice::from_ref(&(0..old.len()))), new);
        assert_eq!(only_lines(old, new, &[15..16, 5..6, 10..11]), new);
        assert_eq!(only_lines(old, new, &[0..1, 5..6]), "a(1, 2)\nb( 1)\nc( 1)\n", "two selections in one statement");
        assert_eq!(
            only_lines("<a>\n<c>\n</c>\n<e/>\n", "<a>\n  <c>\n  </c>\n  <e/>\n", std::slice::from_ref(&(4..13))),
            "<a>\n  <c>\n  </c>\n<e/>\n"
        );
        assert_eq!(only_lines("a\n\n\nb", "a\n\nb", std::slice::from_ref(&(2..2))), "a\n\n\nb");
    }
}
