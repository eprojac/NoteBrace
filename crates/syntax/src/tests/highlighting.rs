//! The token cache follows edits and ends up where a fresh one would.

use std::borrow::Cow;
use std::cell::Cell;
use std::time::{Duration, Instant};

use super::checks::lang;
use super::robustness::{Noise, random_line};
use crate::scope::Scope;
use crate::{Highlighter, LangId, Lines, initial_state, registry};

/// Lines that count how often they are read.
struct Counted {
    lines: Vec<String>,
    reads: Cell<usize>,
}

impl Counted {
    fn new(text: &str) -> Counted {
        Counted { lines: text.split('\n').map(String::from).collect(), reads: Cell::new(0) }
    }

    /// Replaces lines and tells the highlighter.
    fn edit(&mut self, highlighter: &mut Highlighter, first: usize, old: usize, new: &[&str]) {
        self.lines.splice(first..first + old, new.iter().map(|s| s.to_string()));
        highlighter.invalidate(first, old, new.len());
        self.reads.set(0);
    }
}

impl Lines for Counted {
    fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn line(&self, i: usize) -> Cow<'_, str> {
        self.reads.set(self.reads.get() + 1);
        Cow::Borrowed(&self.lines[i])
    }
}

/// Of edits in each language; a run with 4000 was clean too.
const ROUNDS: usize = 300;
const FOREVER: Duration = Duration::MAX;

#[track_caller]
fn same_as_fresh(highlighter: &Highlighter, lines: &Counted) {
    let mut fresh = Highlighter::new(highlighter.lang());
    assert!(fresh.advance(lines, usize::MAX, FOREVER));
    assert_eq!(highlighter.valid_to(), lines.lines.len());
    for line in 0..=lines.lines.len() {
        assert_eq!(highlighter.tokens(line), fresh.tokens(line), "line {line}");
        assert_eq!(highlighter.state_before(line), fresh.state_before(line), "before line {line}");
    }
}

fn highlighted(key: &str, text: &str) -> (Highlighter, Counted) {
    let lines = Counted::new(text);
    let mut highlighter = Highlighter::new(lang(key));
    assert!(highlighter.advance(&lines, usize::MAX, FOREVER));
    (highlighter, lines)
}

fn sample(lines: usize) -> String {
    (0..lines).map(|i| format!("let a{i} = \"text\"; // {i}")).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_change_inside_of_a_line_reads_only_that_line() {
    let (mut highlighter, mut lines) = highlighted("rust", &sample(1000));
    lines.edit(&mut highlighter, 500, 1, &["let b = 'x';"]);
    assert_eq!(highlighter.valid_to(), 500);
    assert!(highlighter.advance(&lines, 1000, FOREVER));
    assert_eq!(lines.reads.get(), 1);
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn opening_a_comment_changes_everything_below_and_closing_it_changes_it_back() {
    let (mut highlighter, mut lines) = highlighted("rust", &sample(300));
    lines.edit(&mut highlighter, 10, 1, &["/* open"]);
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert_eq!(lines.reads.get(), 290);
    assert_eq!(highlighter.tokens(299)[0].scope, Scope::Comment);
    same_as_fresh(&highlighter, &lines);
    lines.edit(&mut highlighter, 20, 1, &["*/ closed"]);
    highlighter.advance(&lines, usize::MAX, FOREVER);
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn inserted_and_deleted_lines_shift_what_is_known() {
    let (mut highlighter, mut lines) = highlighted("rust", &sample(200));
    let last = highlighter.tokens(199).to_vec();
    lines.edit(&mut highlighter, 50, 0, &["fn a() {", "}", ""]);
    assert_eq!(highlighter.tokens(202), last, "usable before the next advance");
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert!(lines.reads.get() <= 4, "{}", lines.reads.get());
    same_as_fresh(&highlighter, &lines);
    lines.edit(&mut highlighter, 50, 10, &[]);
    assert_eq!(highlighter.tokens(192), last);
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert!(lines.reads.get() <= 1, "{}", lines.reads.get());
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn deleting_the_line_that_closed_a_comment() {
    let (mut highlighter, mut lines) = highlighted("c", "/* a\n*/\nint x;\n/* b */\nint y;");
    lines.edit(&mut highlighter, 1, 1, &[]);
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert_eq!(highlighter.tokens(1)[0].scope, Scope::Comment);
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn many_random_edits_leave_the_same_tokens_as_lexing_afresh() {
    let pieces = ["/*", "*/", "`a ${", "}`", "x = 1;", "", "// c", "'s'", "{", "}", "a / b", "/x/.y", "<b>", "</b>", "\"open"];
    let mut seed = 12345u64;
    let mut random = |limit: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % limit.max(1)
    };
    for key in ["javascript", "markdown", "html", "python", "shell"] {
        let (mut highlighter, mut lines) = highlighted(key, &vec!["x = 1;"; 40].join("\n"));
        for round in 0..300 {
            let count = lines.lines.len();
            let first = random(count + 1);
            let old = random(4).min(count - first);
            let new: Vec<&str> = (0..random(4)).map(|_| pieces[random(pieces.len())]).collect();
            lines.edit(&mut highlighter, first, old, &new);
            match round % 3 {
                0 => {} // several edits before the next look
                1 => _ = highlighter.advance(&lines, random(count + 5), FOREVER),
                _ => {
                    highlighter.advance(&lines, usize::MAX, FOREVER);
                    same_as_fresh(&highlighter, &lines);
                }
            }
        }
    }
}

/// Lines that open or close something for the lines after them, in one language or another.
const OPENERS: &[&str] = &[
    "#if A",
    "#else",
    "#endif",
    "x = <<EOF",
    "x = <<-'A'",
    "EOF",
    "\tA",
    "\"\"\"",
    "key: |",
    "  deeper",
    "    deeper still",
    "- a: >-",
    "```python",
    "> ```js",
    "> let a = `x",
    "> ```",
    "```",
    "<script>",
    "</script>",
    "<style lang=\"scss\">",
    "</style>",
    "<?php /* a",
    "*/ ?>",
    "{- a {- b",
    "-} c",
    "=begin",
    "=end",
    "=pod",
    "=cut",
    "--[==[ a",
    "]==]",
    "\\begin{verbatim}",
    "\\end{verbatim}",
    "define X",
    "endef",
    "a = \"b \\",
    "@@ -1,2 +1,2 @@",
    "# c \\",
    "]]",
    "$$",
];

#[test]
fn edits_in_every_language_leave_the_same_tokens_as_lexing_afresh() {
    for language in registry().languages() {
        let mut noise = Noise(0xD1CE + u64::from(language.id.0));
        let mut lines = Counted { lines: vec!["x = 1;".into(); 30], reads: Cell::new(0) };
        let mut highlighter = Highlighter::new(language.id);
        for round in 0..ROUNDS {
            // As with several cursors: one edit after the other, from the end.
            let mut end = lines.lines.len();
            for _ in 0..noise.below(4) {
                let first = noise.below(end + 1);
                let old = noise.below(if round % 10 == 0 { 20 } else { 3 }).min(end - first);
                let new: Vec<String> = (0..noise.below(4))
                    .map(|_| if noise.below(3) == 0 { random_line(&mut noise, 6) } else { OPENERS[noise.below(OPENERS.len())].to_string() })
                    .collect();
                lines.edit(&mut highlighter, first, old, &new.iter().map(String::as_str).collect::<Vec<_>>());
                end = first;
            }
            if round % 2 == 0 {
                let upto = noise.below(lines.lines.len() + 5);
                assert!(highlighter.advance(&lines, upto, FOREVER));
            }
            if round % 5 == 4 {
                highlighter.advance(&lines, usize::MAX, FOREVER);
                same_as_fresh(&highlighter, &lines);
            }
            if lines.lines.len() > 80 {
                let gone = lines.lines.len() - 30;
                lines.edit(&mut highlighter, 10, gone, &[]);
            }
        }
    }
}

#[test]
fn an_edit_at_ten_thousand_places_is_quick() {
    let (mut highlighter, mut lines) = highlighted("rust", &sample(100_000));
    let started = Instant::now();
    for place in (0..10_000).rev() {
        highlighter.invalidate(place * 10, 1, 2);
    }
    assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
    lines.lines =
        lines.lines.iter().enumerate().flat_map(|(i, line)| [Some(line.clone()), (i % 10 == 0).then(|| "/* new */".to_string())]).flatten().collect();
    lines.reads.set(0);
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert_eq!(lines.reads.get(), 20_000, "nothing else is lexed again");
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn advance_stops_at_the_line_asked_for_and_when_the_time_is_spent() {
    let lines = Counted::new(&sample(5000));
    let mut highlighter = Highlighter::new(lang("rust"));
    assert!(highlighter.advance(&lines, 100, FOREVER));
    assert!((100..200).contains(&highlighter.valid_to()), "{}", highlighter.valid_to());
    assert!(!highlighter.advance(&lines, 5000, Duration::ZERO));
    let first = highlighter.valid_to();
    assert!(first > 100 && first < 5000, "some progress even without time: {first}");
    while !highlighter.advance(&lines, 5000, Duration::ZERO) {}
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn a_document_that_got_shorter_without_a_word_is_cut() {
    let (mut highlighter, mut lines) = highlighted("rust", &sample(50));
    lines.lines.truncate(20);
    assert!(highlighter.advance(&lines, usize::MAX, FOREVER));
    assert_eq!(highlighter.valid_to(), 20);
    assert!(highlighter.tokens(30).is_empty());
}

#[test]
fn the_rest_of_a_line_of_megabytes_is_plain_and_changes_nothing_below_it() {
    let (highlighter, lines) = highlighted("rust", &format!("/* {}\nlet a;", "x".repeat(600_000)));
    let [comment] = highlighter.tokens(0) else { panic!("{:?}", highlighter.tokens(0)) };
    assert_eq!((comment.start, comment.scope), (0, Scope::Comment));
    assert!((500_000..600_000).contains(&comment.end), "{}", comment.end);
    assert_eq!(highlighter.state_before(1), initial_state(lang("rust")));
    assert_eq!(highlighter.tokens(1)[0].scope, Scope::Storage);
    same_as_fresh(&highlighter, &lines);
}

#[test]
fn another_language_starts_over() {
    let (mut highlighter, lines) = highlighted("rust", "fn a() {}\n# b");
    highlighter.set_lang(lang("python"));
    assert_eq!((highlighter.lang(), highlighter.valid_to()), (lang("python"), 0));
    assert!(highlighter.tokens(0).is_empty());
    highlighter.advance(&lines, usize::MAX, FOREVER);
    assert_eq!(highlighter.tokens(1)[0].scope, Scope::Comment);
}

#[test]
fn an_empty_document_and_edits_past_the_end_are_harmless() {
    let mut highlighter = Highlighter::new(LangId::PLAIN);
    let none: Vec<&str> = Vec::new();
    assert!(highlighter.advance(&none, 10, FOREVER));
    highlighter.invalidate(5, 3, 2);
    highlighter.invalidate(usize::MAX, usize::MAX, 0);
    assert_eq!(highlighter.valid_to(), 0);
    assert_eq!(highlighter.state_before(7), initial_state(LangId::PLAIN));
    let (mut highlighter, _) = highlighted("rust", "a\nb\nc");
    highlighter.invalidate(1, usize::MAX, 0);
    assert_eq!(highlighter.valid_to(), 1);
}

#[test]
fn the_state_before_a_line_tells_the_embedded_language() {
    let (highlighter, _) = highlighted("html", "<script>\nlet a;\n</script>\n<p>");
    assert_eq!(highlighter.state_before(0).language(), lang("html"));
    assert_eq!(highlighter.state_before(1).language(), lang("javascript"));
    assert_eq!(highlighter.state_before(3).language(), lang("html"));
}
