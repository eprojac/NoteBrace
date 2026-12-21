//! Sorting, reversing, shuffling and removing lines.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::util::slice;

/// How [`sort_lines`] compares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortOptions {
    /// Capital letters before small ones. Otherwise letter case does not count.
    pub case_sensitive: bool,
    pub reverse: bool,
    /// Leaves out lines that are exactly the same as an earlier one.
    pub unique: bool,
    /// Numbers count by value: lines that start with a number come first, in numeric order, and
    /// "item 9" comes before "item 10".
    pub numeric: bool,
}

/// Text taken apart into lines, and what is needed to put it together again.
pub(super) struct Lines<'a> {
    pub lines: Vec<&'a str>,
    pub ending: &'static str,
    pub final_ending: bool,
}

impl<'a> Lines<'a> {
    pub fn new(text: &'a str) -> Lines<'a> {
        let final_ending = text.ends_with('\n');
        let mut lines: Vec<&str> = text.split('\n').collect();
        if final_ending {
            lines.pop();
        }
        let ended = if final_ending { lines.len() } else { lines.len().saturating_sub(1) };
        let windows = ended > 0 && lines.iter().take(ended).all(|line| line.ends_with('\r'));
        if windows {
            for line in lines.iter_mut().take(ended) {
                *line = line.strip_suffix('\r').unwrap_or(line);
            }
        }
        Lines { lines, ending: if windows { "\r\n" } else { "\n" }, final_ending }
    }

    fn join(&self) -> String {
        let mut out = self.lines.join(self.ending);
        if self.final_ending && !self.lines.is_empty() {
            out.push_str(self.ending);
        }
        out
    }
}

/// Sorts the lines. Lines that compare equal keep their order; the text ends in a line break
/// afterwards exactly when it did before.
pub fn sort_lines(text: &str, o: &SortOptions) -> String {
    let mut lines = Lines::new(text);
    if o.unique {
        remove_repeated(&mut lines.lines);
    }
    let mut keyed: Vec<(Key, &str)> = lines.lines.iter().map(|line| (Key::new(line, o), *line)).collect();
    keyed.sort_by(|(a, _), (b, _)| if o.reverse { b.cmp(a, o.numeric) } else { a.cmp(b, o.numeric) });
    lines.lines = keyed.into_iter().map(|(_, line)| line).collect();
    lines.join()
}

/// Puts the last line first.
pub fn reverse_lines(text: &str) -> String {
    let mut lines = Lines::new(text);
    lines.lines.reverse();
    lines.join()
}

/// Keeps the first of every group of equal lines, wherever they are.
pub fn unique_lines(text: &str) -> String {
    let mut lines = Lines::new(text);
    remove_repeated(&mut lines.lines);
    lines.join()
}

/// Puts the lines in a random order. The same seed gives the same order.
pub fn shuffle_lines(text: &str, seed: u64) -> String {
    let mut lines = Lines::new(text);
    let mut state = seed;
    for i in (1..lines.lines.len()).rev() {
        let j = (u128::from(random(&mut state)) * (i as u128 + 1)) >> 64;
        lines.lines.swap(i, j as usize);
    }
    lines.join()
}

/// One step of the SplitMix64 generator.
fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn remove_repeated(lines: &mut Vec<&str>) {
    let mut seen = HashSet::with_capacity(lines.len());
    lines.retain(|line| seen.insert(*line));
}

struct Key<'a> {
    number: Option<f64>,
    text: std::borrow::Cow<'a, str>,
}

impl<'a> Key<'a> {
    fn new(line: &'a str, o: &SortOptions) -> Key<'a> {
        let text = if o.case_sensitive { line.into() } else { line.to_lowercase().into() };
        Key { number: if o.numeric { leading_number(line) } else { None }, text }
    }

    fn cmp(&self, other: &Key, numeric: bool) -> Ordering {
        if !numeric {
            return self.text.cmp(&other.text);
        }
        match (self.number, other.number) {
            (Some(a), Some(b)) => a.total_cmp(&b).then_with(|| natural(&self.text, &other.text)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => natural(&self.text, &other.text),
        }
    }
}

/// The number a line starts with: sign, digits, a decimal part.
fn leading_number(line: &str) -> Option<f64> {
    let line = line.trim_start();
    let mut end = 0;
    let (mut digits, mut dot) = (false, false);
    for (i, c) in line.char_indices() {
        match c {
            '-' | '+' if i == 0 => {}
            '0'..='9' => digits = true,
            '.' if !dot => {
                dot = true;
                continue;
            }
            _ => break,
        }
        end = i + 1;
    }
    if !digits {
        return None;
    }
    // Adding zero makes -0 the same as 0.
    slice(line, 0..end).parse::<f64>().ok().map(|n| n + 0.0)
}

/// Compares text with runs of digits taken as whole numbers of any length.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (first, rest_a) = digits(a);
            let (second, rest_b) = digits(b);
            let order = first.len().cmp(&second.len()).then_with(|| first.cmp(second));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (rest_a, rest_b);
        } else if x != y {
            return x.cmp(&y);
        } else {
            (a, b) = (slice(a, x.len_utf8()..a.len()), slice(b, y.len_utf8()..b.len()));
        }
    }
}

/// The digits a text starts with, without leading zeros, and what follows them.
fn digits(text: &str) -> (&str, &str) {
    let end = text.bytes().take_while(u8::is_ascii_digit).count();
    (slice(text, 0..end).trim_start_matches('0'), slice(text, end..text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sort(text: &str, change: impl Fn(&mut SortOptions)) -> String {
        let mut o = SortOptions::default();
        change(&mut o);
        sort_lines(text, &o)
    }

    #[test]
    fn sorting_keeps_whether_the_text_ends_in_a_line_break() {
        assert_eq!(sort("b\na\n", |_| {}), "a\nb\n");
        assert_eq!(sort("b\na", |_| {}), "a\nb");
        assert_eq!(sort("", |_| {}), "");
        assert_eq!(sort("\n", |_| {}), "\n");
        assert_eq!(sort("b\n\na\n", |_| {}), "\na\nb\n");
    }

    #[test]
    fn letter_case_counts_only_when_asked_and_equal_lines_keep_their_order() {
        assert_eq!(sort("b\nB\nA\na", |_| {}), "A\na\nb\nB");
        assert_eq!(sort("b\nB\nA\na", |o| o.case_sensitive = true), "A\nB\na\nb");
        assert_eq!(sort("Émile\néa\nz", |_| {}), "z\néa\nÉmile");
    }

    #[test]
    fn reverse_order_and_unique_lines_work_together() {
        assert_eq!(sort("a\nc\nb\nc\n", |o| (o.reverse, o.unique) = (true, true)), "c\nb\na\n");
        assert_eq!(sort("a\nA\na", |o| o.unique = true), "a\nA", "only exact copies go");
    }

    #[test]
    fn numeric_order_uses_values_and_puts_numbers_first() {
        assert_eq!(sort("10\n9\n-3\n2.5\nx\n", |o| o.numeric = true), "-3\n2.5\n9\n10\nx\n");
        assert_eq!(sort("item10\nitem9\nitem010b", |o| o.numeric = true), "item9\nitem10\nitem010b");
        assert_eq!(
            sort("99999999999999999999999\n99999999999999999999998", |o| o.numeric = true),
            "99999999999999999999998\n99999999999999999999999"
        );
        assert_eq!(sort("-\n+\n.\n1", |o| o.numeric = true), "1\n+\n-\n.");
    }

    #[test]
    fn windows_line_endings_stay_with_the_line_breaks() {
        assert_eq!(sort("b\r\na", |_| {}), "a\r\nb");
        assert_eq!(reverse_lines("1\r\n2\r\n3"), "3\r\n2\r\n1");
        assert_eq!(reverse_lines("1\r\n2\n3"), "3\n2\n1\r", "mixed endings are left as they are");
    }

    #[test]
    fn reversing_and_removing_repeated_lines() {
        assert_eq!(reverse_lines("a\nb\nc\n"), "c\nb\na\n");
        assert_eq!(reverse_lines("no break"), "no break");
        assert_eq!(unique_lines("b\na\nb\n日本\n日本"), "b\na\n日本");
        assert_eq!(unique_lines(""), "");
    }

    #[test]
    fn shuffling_is_repeatable_and_loses_nothing() {
        let text: String = (0..100).map(|i| format!("{i}\n")).collect();
        let shuffled = shuffle_lines(&text, 7);
        assert_ne!(shuffled, text);
        assert_eq!(shuffled, shuffle_lines(&text, 7));
        assert_ne!(shuffled, shuffle_lines(&text, 8));
        assert_eq!(sort(&shuffled, |o| o.numeric = true), text);
        assert_eq!(shuffle_lines("", 1), "");
    }

    #[test]
    fn a_large_text_sorts_quickly() {
        let text: String = (0..300_000u64).map(|i| format!("line {}\n", i.wrapping_mul(7_919) % 300_007)).collect();
        let started = std::time::Instant::now();
        sort(&text, |o| o.numeric = true);
        assert!(started.elapsed().as_secs() < 8);
    }
}
