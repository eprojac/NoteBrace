//! Whatever is typed or opened: nothing panics, and every range that comes back can be used.

use std::collections::BTreeMap;
use std::path::Path;

use notebrace_tools::transform::data::{Dialect, lay_out, squeeze};
use notebrace_tools::{abbreviation, build, diff, snippet, tag, transform};

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }

    /// Text made of the given pieces, so that special characters meet often.
    fn text(&mut self, pieces: &[&str], longest: usize) -> String {
        (0..self.next(longest + 1)).map(|_| pieces[self.next(pieces.len())]).collect()
    }
}

const SIGNS: &[&str] = &[
    "$", "{", "}", "1", "0", "2", ":", "|", ",", "/", "\\", "a", "NAME", "\t", "\n", "\r\n", " ", "é", "日", "🙂", "e\u{301}", "(", ")", "g", "*",
    "+", ".", "[", "]", "^", "#", "@", "-", "_", "!", "%", "&", ";", "\"", "'", "=", "<", ">", "ul", "li", "m10", "//", "x",
];

#[test]
fn snippets() {
    let mut random = Random(1);
    let mut parsed = 0;
    let cx = snippet::Context { vars: [("NAME".to_string(), "v\n  é\n".to_string())].into(), indent: " \t".into(), tab: "  ".into() };
    for _ in 0..60_000 {
        let body = random.text(&SIGNS[..24], 14);
        if let Ok(snippet) = snippet::parse(&body) {
            parsed += 1;
            let (expansion, mirrors) = snippet.expand_with_transforms(&cx);
            let last = expansion.stops.last().unwrap();
            assert_eq!(last.number, 0, "{body:?}");
            assert!(expansion.stops.iter().filter(|s| s.number != 0).is_sorted_by_key(|s| s.number));
            for range in expansion.stops.iter().flat_map(|s| &s.ranges).chain(mirrors.iter().map(|m| &m.range)) {
                assert!(expansion.text.get(range.clone()).is_some(), "{body:?} {range:?}");
            }
        }
        let plain = snippet::parse(&snippet::escape(&body)).unwrap().expand(&snippet::Context::default());
        assert_eq!(plain.text, body.replace("\r\n", "\n"));
    }
    assert!(parsed > 5_000, "{parsed}");
}

#[test]
fn transforms() {
    let mut random = Random(2);
    for round in 0..20_000 {
        let text = random.text(SIGNS, 30);
        let lines = |text: &str| {
            let mut lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
            lines.sort();
            lines
        };
        for flags in 0..16 {
            let options = transform::SortOptions { case_sensitive: flags & 1 > 0, reverse: flags & 2 > 0, unique: false, numeric: flags & 8 > 0 };
            let sorted = transform::sort_lines(&text, &options);
            assert_eq!(lines(&sorted), lines(&text), "{text:?}");
            assert_eq!(transform::sort_lines(&sorted, &options), sorted, "{text:?} {options:?}");
        }
        assert_eq!(lines(&transform::shuffle_lines(&text, round)), lines(&text));
        for change in [
            transform::upper,
            transform::lower,
            transform::title,
            transform::swap,
            transform::snake,
            transform::camel,
            transform::kebab,
            transform::pascal,
            transform::reverse_lines,
            transform::unique_lines,
            transform::trim_trailing,
        ] {
            change(&text);
        }
        for change in [transform::snake, transform::kebab, transform::trim_trailing, transform::unique_lines] {
            let once = change(&text);
            assert_eq!(change(&once), once, "{text:?}");
        }
        for change in [transform::html_encode, transform::html_decode, transform::url_decode, transform::decode_base64] {
            _ = change(&text);
        }
        for laid in [transform::data::lay_out(&text, " ", ""), transform::data::squeeze(&text)].into_iter().flatten() {
            let black = |text: &str| text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            assert_eq!(black(&laid.0), black(&text), "only white space changes");
        }
        transform::data::squeezed(&text, random.next(2) == 0);
        assert_eq!(transform::html_decode(&transform::html_encode(&text).unwrap()).unwrap(), text);
        assert_eq!(transform::url_decode(&transform::url_encode(&text).unwrap()).unwrap(), text);
        assert_eq!(transform::decode_base64(&transform::encode_base64(&text).unwrap()).unwrap(), text);
        transform::detect_indent(&text);
        let words = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        for width in [0, 1, 7, 20] {
            let tab = random.next(9);
            let wrapped = transform::wrap_paragraph(&text, width, tab);
            assert_eq!(words(&wrapped), words(&text), "{text:?}");
            assert_eq!(wrapped.ends_with('\n'), text.ends_with('\n'), "{text:?}");
            let spaces = transform::tabs_to_spaces(&text, tab);
            let tabs = transform::spaces_to_tabs(&text, tab);
            assert_eq!(transform::tabs_to_spaces(&tabs, tab), spaces, "the same look: {text:?} {tab}");
            assert_eq!(transform::spaces_to_tabs(&tabs, tab), tabs, "{text:?} {tab}");
        }
    }
}

/// A space between two Chinese or Japanese characters is the one thing a line break does not keep, so
/// no two pieces make one.
#[test]
fn filling_a_text_twice_changes_nothing() {
    let mut random = Random(6);
    let pieces = [
        "\n",
        "\n",
        "\n\n",
        "\n// ",
        "\n# ",
        "\n * ",
        "\n- ",
        "\n12. ",
        "\n> ",
        "\n  ",
        "\n```\n",
        "\n:param x: ",
        "\n---\n",
        " ",
        " ",
        " ",
        "word",
        "a",
        "longer-word",
        "日本語x",
        "a、日本b",
        "（é",
        "e\u{301}",
        "🙂",
        "\u{a0}",
        "1984.",
        "-",
        "#",
        "//",
        "\r\n",
    ];
    for _ in 0..30_000 {
        let text = random.text(&pieces, 16);
        let width = [1, 8, 12, 20, 40][random.next(5)];
        let once = transform::wrap_paragraph(&text, width, 4);
        assert_eq!(transform::wrap_paragraph(&once, width, 4), once, "{width} {text:?}");
    }
}

#[test]
fn anything_like_data_is_laid_out_the_same_again() {
    const PIECES: &[&str] = &[
        "{",
        "}",
        "[",
        "]",
        "(",
        ")",
        "{",
        "}",
        "[",
        "]",
        ",",
        ",",
        ",",
        ":",
        ":",
        "'a'",
        "\"b\"",
        "`c\n`",
        "1",
        "None",
        "x",
        "// d\n",
        "/* e */",
        "# f\n",
        "\n",
        " ",
        " ",
        "=",
        "=>",
        "...",
        "-",
        "new",
        "<g h>",
        "[Circular *1]",
        ";",
        "é",
    ];
    let mut random = Random(5);
    let mut taken = 0;
    for _ in 0..600_000 {
        let text = random.text(PIECES, 12);
        let Ok((once, dialect)) = lay_out(&text, " ", "") else { continue };
        taken += 1;
        assert_eq!(lay_out(&once, " ", ""), Ok((once.clone(), dialect)), "{text:?}");
        let short = squeeze(&text).unwrap();
        assert_eq!(squeeze(&short.0), Ok(short.clone()), "{text:?}");
        assert_eq!(squeeze(&once).unwrap().1, dialect, "{text:?}");
    }
    assert!(taken > 5_000, "{taken}");
}

#[test]
fn json_survives_both_layouts() {
    fn value(random: &mut Random, depth: usize) -> String {
        let count = random.next(4);
        match random.next(if depth == 0 { 5 } else { 7 }) {
            0 => "null".to_string(),
            1 => "-1.50e+3".to_string(),
            2 => "123456789012345678901234567890".to_string(),
            3 => r#""a\\\"{[,: \u00e9 é""#.to_string(),
            4 => "true".to_string(),
            5 => format!("[{}]", (0..count).map(|_| value(random, depth - 1)).collect::<Vec<_>>().join(" , ")),
            _ => format!("{{{}}}", (0..count).map(|i| format!("\"k{}\" :\n{}", i % 2, value(random, depth - 1))).collect::<Vec<_>>().join(",")),
        }
    }
    let mut random = Random(7);
    for _ in 0..5_000 {
        let text = value(&mut random, 4);
        let lay_out = |text: &str| lay_out(text, "  ", "").unwrap();
        let (pretty, short) = (lay_out(&text), squeeze(&text).unwrap());
        assert_eq!(short.1, Dialect::Json, "{text}");
        assert_eq!(squeeze(&pretty.0).unwrap(), short, "{text}");
        assert_eq!(lay_out(&short.0), pretty, "{text}");
        assert_eq!(lay_out(&pretty.0), pretty, "{text}");
        let value = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert_eq!(value(&pretty.0), value(&text));
        assert!(!short.0.contains('\n'));
    }
}

#[test]
fn tags() {
    let mut random = Random(3);
    let pieces = [
        "<",
        ">",
        "/",
        "</",
        "a",
        "B",
        "<a>",
        "</a>",
        "<br>",
        "<b x=",
        "\"",
        "'",
        "{",
        "}",
        "=",
        " ",
        "\n",
        "é",
        "<!--",
        "-->",
        "<script>",
        "</script>",
        "<?",
        "?>",
        "<%",
        "%>",
        "`",
        "\\",
        "/>",
        "<![CDATA[",
        "]]>",
        "<?xml",
        "<>",
        "</>",
    ];
    let mut found = 0;
    for _ in 0..40_000 {
        let text = random.text(&pieces, 20);
        _ = tag::close_tag(&text);
        let offset = random.next(text.len() + 3);
        if let Some((open, close)) = tag::matching_tag(&text, offset) {
            found += 1;
            assert!(open.end < close.start);
            assert!(text[open].eq_ignore_ascii_case(&text[close]), "{text:?}");
        }
        let end = random.next(text.len() + 3);
        if let Some((inner, outer)) = tag::enclosing(&text, offset..end) {
            assert!(outer.start < inner.start && inner.end < outer.end && text.get(inner).is_some() && text.get(outer).is_some());
        }
    }
    assert!(found > 500, "{found}");
}

#[test]
fn abbreviations() {
    let mut random = Random(4);
    let pieces = [
        "ul", "li", "p", "div", "a", ">", "+", "^", "*", "3", "(", ")", ".", "#", "[", "]", "{", "}", "=", "$", "@", "-", "\"", "'", "\\", ":", "é",
        " ", "m", "10", "lorem", "!", "c", "#f",
    ];
    let mut found = 0;
    for _ in 0..60_000 {
        let text = random.text(&pieces, 10);
        for language in ["html", "jsx", "xml", "vue", "css"] {
            if let Some(body) = abbreviation::expand(&text, language) {
                found += 1;
                snippet::parse(&body).unwrap_or_else(|e| panic!("{text:?} {language}: {e}\n{body}"));
            }
        }
    }
    assert!(found > 5_000, "{found}");
}

#[test]
fn builds_and_diffs() {
    let mut random = Random(5);
    let pieces = [
        "error: x",
        "\n",
        "\n",
        " ",
        "-->",
        "a.rs",
        ":",
        "1",
        "2",
        "(",
        ")",
        ",",
        "File \"",
        "\", line ",
        "é",
        "\r\n",
        "make: Entering directory '/x'",
        "    at ",
        "/",
        "Error",
        " in ",
        "warning",
        " on line ",
    ];
    let vars: BTreeMap<String, String> = build::variables(Some(Path::new("/w/é.rs")), None, None);
    for _ in 0..500 {
        let text = random.text(&pieces, 40);
        for system in build::builtin() {
            for problem in build::problems(system, &text, Path::new("/nowhere")) {
                assert!(
                    problem.line > 0 && problem.column > 0 && problem.output_line < text.lines().count() && !problem.message.is_empty(),
                    "{text:?} {problem:?}"
                );
            }
        }
        build::expand(&random.text(&["$", "{", "}", ":", "file", "folder", "\\", "é", "HOME", "$file", "${folder:"], 12), &vars);
        let other = random.text(&pieces, 40);
        diff::hunks(&text, &other);
        diff::unified(&text, &other, "a", "b");
    }
}
