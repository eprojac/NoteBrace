//! Source code that is laid out: the files in `layout/` against those in `layout/laid/`, and what holds
//! for every text in every language. `LAYOUT_WRITE=1` writes the second ones anew, to be read before they
//! are kept.

use std::path::{Path, PathBuf};

use notebrace_tools::transform::code::{Code, Laid, Places, Style, Trouble, format, format_lines};

const FILES: &[(&str, Code)] = &[
    ("page.html", Code::Html),
    ("style.css", Code::Css),
    ("theme.scss", Code::Scss),
    ("list.less", Code::Less),
    ("app.js", Code::JavaScript),
    ("view.jsx", Code::Jsx),
    ("types.ts", Code::TypeScript),
    ("view.tsx", Code::Tsx),
    ("notes.xml", Code::Xml),
    ("tool.py", Code::Python),
    ("queue.c", Code::C),
    ("shape.cpp", Code::Cpp),
    ("Cart.cs", Code::CSharp),
    ("Shop.java", Code::Java),
    ("Toss.qs", Code::QSharp),
    ("sort.rs", Code::Rust),
];

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/layout")
}

/// The files as Git gave them, which can have other line ends on Windows.
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// No program is taken from the folders of the project, and here that is every disk. So the result
/// does not depend on what is installed. Windows has a letter for each disk, and the programs need not be
/// on the one of the project.
fn style() -> Style {
    let disk = folder().ancestors().last().unwrap().to_path_buf();
    let letters = (b'A'..=b'Z').filter(|_| cfg!(windows)).map(|letter| PathBuf::from(format!("{}:\\", char::from(letter))));
    Style { tabs: false, width: 4, line: 100, path: None, projects: std::iter::once(disk).chain(letters).collect() }
}

fn lay(text: &str, code: Code) -> Result<String, String> {
    let laid = format(text, code, &style()).map_err(|e| e.message(text))?;
    assert_eq!(laid.by, None);
    Ok(laid.text)
}

#[test]
fn every_language_is_laid_out_as_in_its_file() {
    for (name, code) in FILES {
        let text = read(&folder().join(name));
        let laid = lay(&text, *code).unwrap_or_else(|e| panic!("{name}: {e}"));
        let path = folder().join("laid").join(name);
        if std::env::var_os("LAYOUT_WRITE").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &laid).unwrap();
        }
        let wanted = read(&path);
        let differs = laid.lines().zip(wanted.lines()).position(|(a, b)| a != b);
        assert!(laid == wanted, "{name}, first at line {:?}\n{laid}", differs.map(|n| n + 1));
        assert_eq!(lay(&laid, *code).as_ref(), Ok(&laid), "{name} a second time");
    }
}

#[test]
fn ends_of_lines_and_of_the_text_stay() {
    for (name, code) in FILES {
        let text = read(&folder().join(name));
        let laid = lay(&text, *code).unwrap();
        let windows = |text: &str| text.replace('\n', "\r\n");
        assert_eq!(lay(&windows(&text), *code), Ok(windows(&laid)), "{name}");
        assert_eq!(lay(&format!("\u{feff}{text}"), *code), Ok(format!("\u{feff}{laid}")), "{name}");
        assert_eq!(lay(text.trim_end(), *code).as_deref(), Ok(laid.trim_end()), "{name}");
        let mixed = text.replacen('\n', "\r\n", 1);
        assert!(lay(&mixed, *code).unwrap_err().ends_with("the lines from here on end in another way than those before"), "{name}");
        for blank in ["", "\n", "  \n\t\n"] {
            assert_eq!(lay(blank, *code).as_deref(), Ok(blank), "{name}");
        }
    }
}

#[test]
fn tabs_and_widths_are_those_of_the_file() {
    for (name, code) in FILES {
        let text = read(&folder().join(name));
        let with =
            |tabs, width| format(&text, *code, &Style { tabs, width, ..style() }).unwrap_or_else(|e| panic!("{name}: {}", e.message(&text))).text;
        let count = |text: &str, start: &str| text.lines().filter(|l| l.starts_with(start) && !l.starts_with(&format!("{start} "))).count();
        assert!(count(&with(true, 4), "\t") > 1, "{name}");
        assert!(count(&with(false, 2), "  ") > 1 && count(&with(false, 3), "   ") > 1, "{name}");
    }
}

/// What has to be the same whoever laid it out: for our own layout all but the white space. A library can
/// put, leave out or change some signs, write `0.5` for `.5`, and put a comment on the other side of a sign.
/// The code itself compares all that one by one; here it is left out.
fn bare(text: &str, code: Code) -> String {
    let may_change = match code {
        _ if is_ours(code) => "",
        Code::TypeScript | Code::Tsx => ";,\"'()\\.0*/\u{e9}|&",
        _ => ";,\"'()\\.0*/\u{e9}",
    };
    let text: String = text.chars().filter(|c| !c.is_whitespace() && !may_change.contains(*c)).collect();
    match code {
        _ if is_ours(code) => text,
        // `{' '}` is a space.
        Code::Jsx | Code::Tsx => text.to_lowercase().replace("{}", ""),
        _ => text.to_lowercase(),
    }
}

/// Our own layout never comes to an end too early.
fn is_ours(code: Code) -> bool {
    matches!(code, Code::C | Code::Cpp | Code::CSharp | Code::Java | Code::QSharp | Code::Rust | Code::Xml)
}

fn check(old: &str, code: Code, made: Result<Laid, Trouble>, what: &str) -> Option<String> {
    match made {
        Ok(laid) => {
            assert_eq!(bare(&laid.text, code), bare(old, code), "{what} {code:?} {old:?}");
            Some(laid.text)
        }
        Err(e) => {
            let message = e.message(old);
            assert!(!is_ours(code) || !message.contains("has a mistake of its own"), "{what} {code:?} {message} {old:?}");
            assert!(e.at.is_none_or(|at| old.is_char_boundary(at)), "{what} {code:?} {message} {old:?}");
            None
        }
    }
}

/// Words, numbers, white space and single signs.
fn pieces(text: &str) -> Vec<&str> {
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        }
    };
    let mut out = Vec::new();
    let mut start = 0;
    for (i, pair) in text.char_indices().zip(text.chars().skip(1)).map(|((i, a), b)| (i + a.len_utf8(), (a, b))) {
        if kind(pair.0) != kind(pair.1) || kind(pair.0) == 0 {
            out.push(&text[start..i]);
            start = i;
        }
    }
    out.push(&text[start..]);
    out
}

/// A part of a file of the language with some pieces changed, or pieces that follow each other by chance.
fn random_text(random: &mut Random, text: &str, all: &[&str]) -> String {
    const BETWEEN: &[&str] = &["", "", " ", "\n", "  ", "\t", "\n\n\n\n", "/*\u{e9}*/", "\"", "'", "\\", "{", "}", "(", ")", "<", ">", "#"];
    if random.next(4) == 0 {
        return (0..random.next(40)).flat_map(|_| [all[random.next(all.len())], BETWEEN[random.next(BETWEEN.len())]]).collect();
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let (from, count) = if random.next(2) == 0 { (0, lines.len()) } else { (random.next(lines.len()), 1 + random.next(12)) };
    let part = lines[from..(from + count).min(lines.len())].concat();
    let mut words: Vec<&str> = pieces(&part);
    for _ in 0..random.next(4).saturating_sub(1) {
        let (at, other) = (random.next(words.len()), random.next(words.len()));
        match random.next(5) {
            0 => words[at] = "",
            1 => words.swap(at, other),
            2 => words.insert(at, all[random.next(all.len())]),
            _ => words.insert(at, BETWEEN[random.next(BETWEEN.len())]),
        }
    }
    let spaces = random.next(3);
    let mut space = |word: &str| {
        if word.trim().is_empty() && !word.is_empty() && spaces == 0 { Some(["\n", " ", "\t", "   ", "\n\n"][random.next(5)]) } else { None }
    };
    words.into_iter().map(|w| space(w).unwrap_or(w)).collect()
}

#[test]
fn any_text_says_the_same_afterwards() {
    let rounds = std::env::var("LAYOUT_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(400);
    std::thread::scope(|scope| {
        for (n, (name, code)) in FILES.iter().enumerate() {
            scope.spawn(move || {
                let mut random = Random(n as u64 + 1);
                // What the libraries change in letters: they sort the ones behind `/a/` and put texts together.
                let text =
                    read(&folder().join(name)).replace("/ab+c/gi.test", "test").replace("\"a\" \\\n          'b'", "'a'").replace("u'u'", "'u'");
                let all = pieces(&text);
                let mut laid = 0;
                for _ in 0..rounds {
                    let old = random_text(&mut random, &text, &all);
                    let style = Style { tabs: random.next(3) == 0, width: [2, 4, 8][random.next(3)], line: [40, 100][random.next(2)], ..style() };
                    let Some(new) = check(&old, *code, format(&old, *code, &style), "whole") else { continue };
                    laid += 1;
                    assert_eq!(check(&new, *code, format(&new, *code, &style), "twice").as_ref(), Some(&new), "{code:?} {old:?}");
                    let places = Places::new(&old, &new);
                    assert!(old.char_indices().all(|(i, _)| new.is_char_boundary(places.of(i))) && places.of(old.len()) <= new.len());
                    let mut ends = [random.next(old.len() + 1), random.next(old.len() + 1)].map(|at| old.floor_char_boundary(at));
                    ends.sort_unstable();
                    let lines = ends[0]..ends[1];
                    if let Some(part) = check(&old, *code, format_lines(&old, *code, &style, std::slice::from_ref(&lines)), "lines") {
                        let begin = old[..lines.start].rfind('\n').map_or(0, |i| i + 1);
                        assert!(!new.starts_with(&old[..begin]) || part.starts_with(&old[..begin]), "{code:?} {lines:?} {old:?}");
                    }
                }
                assert!(laid * 12 > rounds, "{name}: only {laid} of {rounds} could be laid out");
            });
        }
    });
}

#[test]
fn what_is_nested_too_deeply_is_refused() {
    for (name, code) in FILES {
        for (open, close) in [("(", ")"), ("{", "}"), ("[", "]"), ("<a>", "</a>"), ("-", ""), ("if a:\n", ""), ("a(b,{c:", "})")] {
            for depth in [900, 100_000] {
                let text = format!("a = {}1{}\n", open.repeat(depth), close.repeat(depth));
                check(&text, *code, format(&text, *code, &style()), name);
            }
        }
    }
}

#[test]
fn a_text_that_is_too_long_is_refused() {
    let text = "a b\n".repeat(2_600_000);
    assert_eq!(lay(&text, Code::Css).unwrap_err(), "the text is longer than 10 MB, which is the most that is beautified");
}

/// `LAYOUT_LIST` names a file with the paths of real code. Nothing may say something else afterwards.
#[test]
#[ignore = "real files from this computer"]
fn real_files() {
    let list = std::env::var("LAYOUT_LIST").expect("LAYOUT_LIST");
    let code_of = |path: &str| {
        let ending = path.rsplit('.').next().unwrap_or_default();
        Some(match ending {
            "htm" => Code::Html,
            "mjs" | "cjs" => Code::JavaScript,
            "svg" => Code::Xml,
            "pyi" => Code::Python,
            "h" | "hpp" | "cc" | "hh" | "cxx" => Code::Cpp,
            _ => FILES.iter().find(|(name, _)| name.rsplit('.').next() == Some(ending))?.1,
        })
    };
    let (mut laid, mut same, mut refused) = (0, 0, 0);
    for path in read(Path::new(&list)).lines() {
        let (Some(code), Ok(text)) = (code_of(path), std::fs::read_to_string(path)) else { continue };
        let text = text.replace("\r\n", "\n");
        let (tabs, width) = notebrace_tools::transform::detect_indent(&text).unwrap_or((false, 4));
        let style = Style { tabs, width, path: Some(path.into()), projects: Vec::new(), ..style() };
        match format(&text, code, &style) {
            Ok(Laid { text: new, .. }) => {
                laid += 1;
                same += usize::from(new == text);
                assert_eq!(format(&new, code, &style).map(|l| l.text), Ok(new), "{path}");
            }
            Err(e) => {
                refused += 1;
                println!("{path}: {}", e.message(&text));
            }
        }
    }
    println!("{laid} laid out, of which {same} were already; {refused} refused");
}
