//! Any text in any language: no panic, tokens in order on character boundaries, the same result
//! every time, and time in proportion to the length.

use std::time::{Duration, Instant};

use super::checks::{check, lang};
use crate::registry::{LangId, registry};
use crate::scope::Token;
use crate::symbols::symbols;
use crate::{initial_state, lex_line};

/// A small generator of repeatable noise.
pub(super) struct Noise(pub u64);

impl Noise {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

/// What opens, closes and confuses: pieces of many languages.
const PIECES: &[&str] = &[
    "\"",
    "'",
    "`",
    "\"\"\"",
    "'''",
    "```",
    "~~~",
    "$",
    "${",
    "#{",
    "{{",
    "}}",
    "{%",
    "%{",
    "\\",
    "\\\"",
    "\\\\",
    "/",
    "//",
    "/*",
    "*/",
    "/**",
    "#",
    "--",
    "--[[",
    "]]",
    "<!--",
    "-->",
    "<",
    ">",
    "</",
    "/>",
    "<?php",
    "?>",
    "<script>",
    "</script>",
    "<style>",
    "</style>",
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    "=",
    "==",
    "=>",
    "->",
    ":",
    "::",
    ";",
    ",",
    ".",
    "..",
    "|",
    "&",
    "!",
    "?",
    "@",
    "%",
    "^",
    "~",
    "*",
    "**",
    "_",
    "__",
    "-",
    "+",
    "<<EOF",
    "<<-'A'",
    "<<~B",
    "EOF",
    "A",
    "B",
    "%w[",
    "q{",
    "s/a/b/",
    "m(",
    "tr{a}{b}",
    "r#\"",
    "\"#",
    "b'x'",
    "0x1F",
    "1.5e3",
    "1_000",
    "$x",
    "@x",
    "a",
    "x1",
    "Foo",
    "BAR",
    "if",
    "else",
    "fn",
    "def",
    "class",
    "end",
    "do",
    "for",
    "in",
    "select",
    "begin",
    "return",
    "import",
    "from",
    "let",
    "var",
    "type",
    "é",
    "名前",
    "🙂",
    "e\u{301}",
    "\u{200d}",
    "\u{feff}",
    " ",
    "  ",
    "\t",
    "    ",
    "\r",
    "\u{0}",
    "\u{85}",
    "```rust",
    "```js",
    "$$",
    "@\"",
    "\"@",
    "\\begin{verbatim}",
    "\\end{verbatim}",
    "=pod",
    "=cut",
    "---",
    "===",
    "|-",
    ">-",
    "- ",
    "* ",
    "1. ",
    "# ",
    "#[",
    "#if 0",
    "#endif",
    "R\"x(",
    ")x\"",
];

pub(super) fn random_line(noise: &mut Noise, most: usize) -> String {
    let count = noise.below(most);
    (0..count).map(|_| PIECES[noise.below(PIECES.len())]).collect()
}

#[test]
fn random_text_is_lexed_the_same_way_twice_in_every_language() {
    for language in registry().languages() {
        let mut noise = Noise(0x9E37_79B9 + u64::from(language.id.0));
        let (mut tokens, mut again): (Vec<Token>, Vec<Token>) = Default::default();
        for _ in 0..12 {
            let mut state = initial_state(language.id);
            for _ in 0..40 {
                let line = random_line(&mut noise, 24);
                let next = lex_line(&state, &line, &mut tokens);
                check(&line, &tokens);
                assert_eq!(next, lex_line(&state, &line, &mut again), "{} {line:?}", language.key);
                assert_eq!(tokens, again);
                state = next;
            }
        }
    }
}

#[test]
fn random_files_have_an_outline_of_their_own_words() {
    for language in registry().languages() {
        let mut noise = Noise(77 + u64::from(language.id.0));
        for _ in 0..4 {
            let text: Vec<String> = (0..60).map(|_| random_line(&mut noise, 12)).collect();
            let lines: Vec<&str> = text.iter().map(|l| l.as_str()).collect();
            let mut last = 0;
            for symbol in symbols(language.id, &lines) {
                assert_eq!(&lines[symbol.line][symbol.start..symbol.end], symbol.name, "{}", language.key);
                assert!(!symbol.name.is_empty() && symbol.line + 1 >= last, "{}", language.key);
                last = symbol.line;
            }
        }
    }
}

#[test]
fn empty_lines_and_odd_characters_are_fine_everywhere() {
    let mut tokens = vec![];
    for language in registry().languages() {
        let mut state = initial_state(language.id);
        for line in ["", " ", "\r", "\u{feff}", "\u{0}", "é", "名前 = 值", "🙂👨‍👩‍👧", "e\u{301}x", "\u{2028}", "x\r", "\u{10ffff}", "\t\t"]
        {
            state = lex_line(&state, line, &mut tokens);
            check(line, &tokens);
        }
        let empty: [&str; 0] = [];
        assert!(symbols(language.id, &empty.to_vec()).is_empty());
        assert!(symbols(language.id, &vec![""]).is_empty());
    }
}

#[test]
fn more_conditions_inside_each_other_than_are_told_apart_end_where_they_began() {
    let start = initial_state(lang("c"));
    let after = |state, line, times| (0..times).fold(state, |state, _| lex_line(&state, line, &mut Vec::new()));
    let inside = after(start.clone(), "#if A", 200);
    assert_eq!(after(inside.clone(), "#if A", 1), inside, "what is remembered has an end");
    assert_eq!(after(after(inside, "#else", 200), "#endif", 200), start);
}

/// Lines made of one piece repeated, by which a careless rule looks at the whole line each time.
const HOSTILE: &[&str] = &[
    "a", "a ", "é", "🙂", " ", "\t", "0", "1 ", "_", "\"", "'", "`", "\\", "\\\"", "(", "()", "{", "{}", "[", "<", "<a ", "<a>", "</", "/", "/*",
    "*", "**a", "*a ", "#", "#{", "${", "$(", "$", "@", "@a(", "a.", "a:", "a=", "a,", "a::", "a<", "a(", "a[", "a{", "=", "-", "--", "- ", ":", ";",
    "|", "~", "!", "&", "&a", "%", "%(", "?", "<<A ", "r#", "b'", "\"a\" ", "`a` ", "[a](", "![", "a\\ ", "{a:", "a ->", "fn a", "def a", "class ",
];

fn one_line(key: LangId, piece: &str, bytes: usize) -> Duration {
    let line = piece.repeat(bytes / piece.len());
    let mut tokens = Vec::new();
    let started = Instant::now();
    let state = lex_line(&initial_state(key), &line, &mut tokens);
    let first = started.elapsed();
    check(&line, &tokens);
    // What it left open must not make the next line slow either.
    let started = Instant::now();
    lex_line(&state, &line, &mut tokens);
    first.max(started.elapsed())
}

#[test]
fn long_hostile_lines_take_time_in_proportion() {
    for language in registry().languages() {
        for piece in HOSTILE {
            let time = one_line(language.id, piece, 10_000);
            assert!(time < Duration::from_secs(2), "{} took {time:?} for {piece:?}", language.key);
        }
    }
}

/// `cargo test -p notebrace-syntax --lib -- --ignored --nocapture slowest` lists the worst cases.
#[test]
#[ignore = "a measurement"]
fn slowest_hostile_lines() {
    let mut all = Vec::new();
    for language in registry().languages() {
        one_line(language.id, "x ", 4000); // build the regexes first
        for piece in HOSTILE {
            all.push((one_line(language.id, piece, 200_000), language.key.as_str(), *piece));
        }
    }
    all.sort();
    let total: Duration = all.iter().map(|(time, _, _)| *time).sum();
    println!("{} cases of 200 KB, {:.0} ms each on average", all.len(), total.as_secs_f64() * 1e3 / all.len() as f64);
    for (time, key, piece) in all.iter().rev().take(40) {
        println!("{:>8.0} ms  {key} {piece:?}", time.as_secs_f64() * 1e3);
    }
}

#[test]
fn a_megabyte_on_one_line_is_lexed_to_its_end() {
    let piece = "{\"key\": [1, 2.5, true, \"text \\n\"]}, ";
    let line = piece.repeat(1_000_000 / piece.len());
    let mut tokens = Vec::new();
    for key in ["json", "javascript", "rust", "python"] {
        let started = Instant::now();
        lex_line(&initial_state(lang(key)), &line, &mut tokens);
        check(&line, &tokens);
        assert!(tokens.last().is_some_and(|t| t.end as usize > line.len() - 10), "{key}");
        assert!(started.elapsed() < Duration::from_secs(5), "{key}");
    }
}

#[test]
fn the_outline_of_a_megabyte_on_one_line_is_quick() {
    let line = "function f(a){return a/2}var x={b:\"c\"};".repeat(25_000);
    let started = Instant::now();
    let list = symbols(lang("javascript"), &vec![line.as_str()]);
    assert_eq!(list.len(), 25_000);
    assert!(list.iter().all(|s| s.depth == 0 && s.name == "f"));
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn deep_nesting_is_followed_back_out() {
    for (open, close) in [("{", "}"), ("(", ")"), ("[", "]")] {
        let depth = 100_000;
        let mut tokens = Vec::new();
        let state = lex_line(&initial_state(lang("javascript")), &open.repeat(depth), &mut tokens);
        let state = lex_line(&state, &format!("{};", close.repeat(depth)), &mut tokens);
        assert_eq!(state, lex_line(&initial_state(lang("javascript")), ";", &mut tokens), "{open}");
    }
}

#[test]
fn contexts_nested_without_end_do_not_pile_up() {
    // Each level is another context: template, code, template ...
    let mut state = initial_state(lang("javascript"));
    let mut tokens = Vec::new();
    for _ in 0..200 {
        state = lex_line(&state, &"`${{".repeat(200), &mut tokens);
    }
    assert!(state.depth() <= 400);
    let line = "`${{".repeat(1000);
    let started = Instant::now();
    lex_line(&state, &line, &mut tokens);
    check(&line, &tokens);
    assert!(started.elapsed() < Duration::from_secs(2));
}
