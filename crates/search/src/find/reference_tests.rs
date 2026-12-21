//! Random texts and patterns, compared with the simplest possible search and with the regular
//! expression crates themselves.

use std::ops::Range;
use std::time::Duration;

use super::tests::Dice;
use super::*;
use crate::fold::fold;

/// Letters with surprising cases, marks that join words, signs, line breaks and long characters.
const TRICKY: &[char] = &[
    'a', 'A', 'b', 'k', 'K', '\u{212A}', 's', 'S', 'ſ', 'ß', 'ẞ', 'i', 'I', 'İ', 'ı', 'σ', 'ς', 'Σ', 'θ', 'ϑ', 'ϴ', 'é', 'É', '\u{301}', '漢', '😀',
    '_', ' ', '-', '\n', '1',
];

impl Dice {
    fn text(&mut self, letters: &[char], length: usize) -> String {
        (0..length).map(|_| letters[self.roll(letters.len())]).collect()
    }

    /// A piece of the text with some letters in another case, or something else entirely.
    fn part_of(&mut self, text: &str, letters: &[char], longest: usize) -> String {
        let chars: Vec<char> = text.chars().collect();
        let length = 1 + self.roll(longest);
        if chars.len() < length || self.roll(5) == 0 {
            return self.text(letters, length);
        }
        let start = self.roll(chars.len() - length + 1);
        chars[start..start + length]
            .iter()
            .map(|c| {
                let same: Vec<char> = letters.iter().copied().filter(|l| fold(*l) == fold(*c)).collect();
                if self.roll(3) == 0 { same[self.roll(same.len())] } else { *c }
            })
            .collect()
    }

    fn range(&mut self, text: &str) -> Range<usize> {
        let (a, b) = (self.roll(text.len() + 2), self.roll(text.len() + 2));
        a.min(b)..a.max(b)
    }
}

/// `(case sensitive, whole word)` and how the options are written.
const FLAGS: [(bool, bool); 4] = [(true, false), (false, false), (true, true), (false, true)];

fn plain(pattern: &str, (case_sensitive, whole_word): (bool, bool)) -> Finder {
    Finder::new(pattern, &Options { case_sensitive, whole_word, ..Options::default() }).unwrap()
}

/// Look at every character, one after the other.
fn naive(pattern: &str, text: &str, range: Range<usize>, (case_sensitive, whole_word): (bool, bool)) -> Vec<Range<usize>> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '\u{301}'));
    let uncut = |at: usize| !whole_word || !(word(text[..at].chars().next_back()) && word(text[at..].chars().next()));
    let wanted: Vec<char> = pattern.chars().collect();
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, _) in text.char_indices() {
        if start < range.start || found.last().is_some_and(|last| start < last.end) {
            continue;
        }
        let here: Vec<char> = text[start..].chars().take(wanted.len()).collect();
        let same = here.len() == wanted.len() && here.iter().zip(&wanted).all(|(a, b)| a == b || !case_sensitive && fold(*a) == fold(*b));
        let end = start + here.iter().map(|c| c.len_utf8()).sum::<usize>();
        if same && end <= range.end && uncut(start) && uncut(end) {
            found.push(start..end);
        }
    }
    found
}

#[test]
fn plain_texts_are_found_where_a_naive_search_finds_them() {
    let mut dice = Dice(3);
    for _ in 0..3_000 {
        let length = dice.roll(60);
        let text = dice.text(TRICKY, length);
        let pattern = dice.part_of(&text, TRICKY, 4);
        let range = dice.range(&text);
        for flags in FLAGS {
            let finder = plain(&pattern, flags);
            let all = naive(&pattern, &text, 0..text.len(), flags);
            assert_eq!(finder.find_all(&text), all, "{pattern:?} {flags:?} in {text:?}");
            assert_eq!(finder.count(&text, 3), all.len().min(3));
            assert_eq!(
                finder.find_in(&text, range.clone()),
                naive(&pattern, &text, range.clone(), flags),
                "{pattern:?} {flags:?} in {text:?} {range:?}"
            );
        }
    }
}

#[test]
fn texts_longer_than_the_engine_takes_are_found_where_a_naive_search_finds_them() {
    let mut dice = Dice(5);
    let mut matches = 0;
    for round in 0..600 {
        // Few letters and repeated pieces: the text falls back to shorter starts of itself all the time.
        let letters: &[char] = [&['a', 'b'][..], &['a', 'A', '-'], &['k', '\u{212A}', ' '], &['ß', 'ẞ', '漢', '-']][round % 4];
        let length = 1 + dice.roll(40);
        let piece = dice.text(letters, length);
        let mut text = piece.repeat(12);
        for _ in 0..dice.roll(4) {
            let (at, length) = (dice.roll(text.len()), dice.roll(9));
            text.insert_str(floor_boundary(&text, at), &dice.text(letters, length));
        }
        let pattern = dice.part_of(&text, letters, 200);
        for flags in FLAGS {
            let found = plain(&pattern, flags).try_find_all(&text).unwrap();
            assert_eq!(found, naive(&pattern, &text, 0..text.len(), flags), "{pattern:?} {flags:?} in {text:?}");
            matches += found.len();
        }
    }
    assert!(matches > 1_000, "only {matches} matches");
}

/// `next` and `prev` from every place, also inside characters and behind the end.
fn check_steps(finder: &Finder, text: &str) {
    let all = finder.find_all(text);
    for at in 0..=text.len() + 1 {
        for wrap in [false, true] {
            let from = ceil_boundary(text, at);
            let here = from..from;
            let ahead = finder.find_in(text, from..text.len()).into_iter().find(|m| *m != here);
            let around = || all.first().filter(|first| first.start < from).cloned();
            let itself = || finder.find_in(text, here.clone()).into_iter().next();
            let expected = ahead.or_else(|| if wrap { around().or_else(itself) } else { None });
            assert_eq!(finder.next(text, at, wrap), expected, "{} next {at} {wrap} in {text:?}", finder.pattern());

            let before = floor_boundary(text, at);
            let here = before..before;
            let behind = all.iter().rfind(|m| m.end <= before && **m != here);
            let around = || all.iter().rfind(|m| **m != here).or(all.last());
            let expected = behind.or_else(|| if wrap { around() } else { None });
            assert_eq!(finder.prev(text, at, wrap).as_ref(), expected, "{} prev {at} {wrap} in {text:?}", finder.pattern());
        }
    }
}

#[test]
fn steps_go_through_the_same_matches_from_every_place() {
    let mut dice = Dice(9);
    for _ in 0..300 {
        let length = dice.roll(12);
        let text = dice.text(TRICKY, length);
        let pattern = dice.part_of(&text, TRICKY, 2);
        check_steps(&plain(&pattern, (false, false)), &text);
        check_steps(&plain(&pattern, (false, true)), &text);
    }
    for pattern in
        ["^", "$", r"\b", "a*", "x*", r"\A", r"\z", r"\Z", "(?=b)", "(?<=a)", "a|", "|a", r"a\K", r"\s*$", "[ab]+", "(?s).*", "é?", r"^\n?"]
    {
        let finder = Finder::new(pattern, &Options { regex: true, ..Options::default() }).unwrap();
        for text in ["", "a", "é", "aab é\nb\n\n", "\n", "漢a😀b", "ba ab"] {
            check_steps(&finder, text);
        }
    }
}

/// The matches of the regular expression crates, when they can tell. (Their option for lines makes `\A`
/// match at each of them, the flag in the pattern does not.)
fn engines(pattern: &str, text: &str, fold: bool) -> Option<Vec<Range<usize>>> {
    let pattern = format!("{}{pattern}", if fold { "(?mi)" } else { "(?m)" });
    let regex = fancy_regex::RegexBuilder::new(&pattern).backtrack_limit(50_000).build().ok()?;
    regex.find_iter(text).map(|m| m.map(|m| m.range()).ok()).collect()
}

#[test]
fn patterns_that_match_nothing_at_all_move_on_by_characters() {
    let patterns = [
        "^", "$", "^$", r"\b", r"\B", "a*", "x*", "(?:)", "|a", "a|", "(?=a)", "(?!a)", "(?<=é)", r"\s*", "é*", "^ *", " *$", r"\A", r"\z", r"\Z",
        "a*?", "(a|)",
    ];
    for text in ["", "a", "é", "aé漢\n\naa 😀\n", "\n", "\n\n", "xaxx", "e\u{301}"] {
        for pattern in patterns {
            for flags in ["r", "rc"] {
                let fold = flags == "r";
                let finder = Finder::new(pattern, &Options { regex: true, case_sensitive: !fold, ..Options::default() }).unwrap();
                let found = finder.try_find_all(text).unwrap();
                assert_eq!(Some(&found), engines(pattern, text, fold).as_ref(), "{pattern} in {text:?}");
                assert!(found.is_sorted_by(|a, b| a.end <= b.start && a != b), "{pattern} in {text:?}");
            }
        }
    }
}

const ATOMS: &[&str] = &[
    "a",
    "b",
    "k",
    "é",
    "ß",
    r"\n",
    ".",
    r"\w",
    r"\W",
    r"\s",
    r"\d",
    r"\S",
    "^",
    "$",
    r"\b",
    r"\B",
    "[^a]",
    "[a-c]",
    r"[^\n]",
    r"[\w--\d]",
    r"\p{L}",
    "(?i:K)",
    "(?s:.)",
    "(?-i:a)",
    "a{2,4}",
    "[ab]{3}",
    "[ab ]{10,60}",
    r"\w{20}",
    "(?:a|ab|)",
    "b+?",
    "[^b]*",
    ".*",
    "(a)",
    "[[:alpha:]]",
    "",
];

#[test]
fn regular_expressions_find_what_the_crates_find_in_texts_of_many_pieces() {
    let atoms = ATOMS;
    let mut dice = Dice(21);
    let mut compared = 0;
    for round in 0..2_500 {
        let pattern: String = (0..1 + dice.roll(4))
            .map(|_| {
                let one = atoms[dice.roll(atoms.len())];
                match dice.roll(6) {
                    0 => format!("(?:{one})*"),
                    1 => format!("(?:{one}|{})", atoms[dice.roll(atoms.len())]),
                    2 if round % 2 == 0 => format!("(?={one})"),
                    3 if round % 2 == 0 => format!("(?!{one})"),
                    _ => one.to_string(),
                }
            })
            .collect();
        let fold = dice.roll(2) == 0;
        let Ok(finder) = Finder::new(&pattern, &Options { regex: true, case_sensitive: !fold, ..Options::default() }) else {
            assert!(pattern.is_empty() || engines(&pattern, "", fold).is_none(), "{pattern} is refused");
            continue;
        };
        let letters: &[char] = [&['a', 'b', ' ', '\n'][..], &['a', 'B', 'K', 'é', '1', 'a', 'b', '漢'], &['a']][round % 3];
        let text = dice.text(letters, 400);
        let Some(expected) = engines(&pattern, &text, fold) else { continue };
        if pattern.is_empty() {
            continue;
        }
        let found = finder.search(&text, 0..text.len(), &Limits { time: Duration::from_millis(20), ..Limits::default() });
        if found.stopped.is_none() {
            assert_eq!(found.ranges, expected, "{pattern:?} {fold} in {text:?}");
            compared += 1;
        }
    }
    assert!(compared > 1_200, "only {compared} comparisons");
}

#[test]
fn groups_are_the_same_for_one_match_and_for_all_and_in_the_crate() {
    let atoms = [
        "a",
        "b",
        "(a)",
        "(b+)",
        "(a*)",
        "(a|b)",
        "(ab)?",
        r"\K",
        "(?=(b))",
        "(?!a)",
        "(?<=(a))",
        "(?>(a+)|b)",
        r"\1?",
        ".",
        r"(\w)",
        r"\b",
        "(a)|",
        "^",
        "(?<n>b)",
    ];
    let mut dice = Dice(77);
    let mut compared = 0;
    for _ in 0..8_000 {
        let pattern: String = (0..1 + dice.roll(5)).map(|_| atoms[dice.roll(atoms.len())]).collect();
        let Ok(finder) = Finder::new(&pattern, &Options { regex: true, case_sensitive: true, ..Options::default() }) else { continue };
        let Ok(regex) = fancy_regex::Regex::new(&format!("(?m){pattern}")) else { continue };
        let length = dice.roll(14);
        let text = dice.text(&['a', 'b', 'a', 'b', ' ', 'é', '\n'], length);
        let template: String = (0..=finder.groups).map(|i| format!("${{{i}}}|")).collect();
        let edits = finder.replacements(&text, 0..text.len(), &template, &Limits::default()).unwrap();
        for (found, new) in &edits {
            assert_eq!(finder.expand(&text, found, &template), *new, "{pattern} at {found:?} in {text:?}");
        }
        // After an empty match at the end of `\K` the crate skips a character, which Perl does not.
        if pattern.contains(r"\K") {
            continue;
        }
        let expected: Vec<(Range<usize>, String)> = regex
            .captures_iter(&text)
            .map(Result::unwrap)
            .map(|groups| {
                let all = groups.iter().map(|group| format!("{}|", group.map_or("", |group| group.as_str())));
                (groups.get(0).unwrap().range(), all.collect())
            })
            .collect();
        assert_eq!(edits, expected, "{pattern} in {text:?}");
        compared += edits.len();
    }
    assert!(compared > 4_000, "only {compared} comparisons");
}

/// An empty look-ahead changes nothing but the engine.
#[test]
fn both_engines_find_the_same_in_any_range() {
    let mut dice = Dice(33);
    let mut compared = 0;
    for round in 0..1_200 {
        let pattern: String = (0..1 + dice.roll(3)).map(|_| ATOMS[dice.roll(ATOMS.len())]).collect();
        let options = Options { regex: true, case_sensitive: round % 2 == 0, whole_word: round % 3 == 0, ..Options::default() };
        let one = Finder::new(&format!("(?:{pattern})"), &options).unwrap();
        let other = Finder::new(&format!("(?:{pattern})(?=)"), &options).unwrap();
        assert!(matches!((&one.engine, &other.engine), (Engine::Linear(_), Engine::Backtrack { .. })));
        let length = dice.roll(120);
        let text = dice.text(&['a', 'b', ' ', '\n', 'K', 'é', '1', '漢'], length);
        for _ in 0..4 {
            let range = dice.range(&text);
            let range = range.start.min(text.len())..range.end.min(text.len());
            let found = one.find_in(&text, range.clone());
            assert_eq!(found, other.find_in(&text, range.clone()), "{pattern:?} in {text:?} {range:?} {options:?}");
            assert!(found.iter().all(|found| range.start <= found.start && found.end <= range.end), "{pattern:?} in {text:?} {range:?}: {found:?}");
            compared += found.len();
        }
    }
    assert!(compared > 4_000, "only {compared} comparisons");
}
