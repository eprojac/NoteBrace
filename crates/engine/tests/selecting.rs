//! Caret movement and several selections.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use serde_json::json;

#[test]
fn adding_the_next_one_takes_whole_words() {
    let mut ed = Ed::new("|foo food foo");
    ed.keys("super+d").is("«foo|» food foo").keys("super+d").is("«foo|» food «foo|»").keys("super+d").is("«foo|» food «foo|»");
}

#[test]
fn adding_the_next_one_from_a_selection_takes_parts() {
    let mut ed = Ed::new("«foo|» food foo");
    ed.keys("super+d").is("«foo|» «foo|»d foo").keys("super+d").is("«foo|» «foo|»d «foo|»");
    // What is selected by hand after whole words were looked for is any text again.
    let mut ed = Ed::new("|on on one");
    ed.keys("super+d super+d super+d").is("«on|» «on|» one");
    ed.keys("super+left shift+right shift+right super+d super+d").is("«on|» «on|» «on|»e");
}

#[test]
fn skipping_one() {
    Ed::new("«a|» a a").keys("super+d").keys("super+k super+d").is("«a|» a «a|»");
}

#[test]
fn undoing_a_selection() {
    let mut ed = Ed::new("|foo foo foo");
    ed.keys("super+d super+d super+d").is("«foo|» «foo|» «foo|»").keys("super+u").is("«foo|» «foo|» foo");
    assert_eq!(ed.text(), "foo foo foo");
}

#[test]
fn all_matches() {
    Ed::new("a|b x ab abc").keys("ctrl+super+g").is("«ab|» x «ab|» abc");
}

#[test]
fn split_into_lines() {
    Ed::new("«ab\nc\ndef\n|»").keys("super+shift+l").is("«ab|»\n«c|»\n«def|»\n");
}

#[test]
fn a_caret_on_the_next_lines_keeps_the_column() {
    let mut ed = Ed::new("01234567|89\n01\n0123456789");
    ed.keys("ctrl+shift+down ctrl+shift+down").is("01234567|89\n01|\n01234567|89");
    ed.keys("escape").is("01234567|89\n01\n0123456789");
}

#[test]
fn up_and_down_remember_the_column() {
    let mut ed = Ed::new("01234567|89\n01\n0123456789");
    ed.keys("down").is("0123456789\n01|\n0123456789").keys("down").is("0123456789\n01\n01234567|89");
}

#[test]
fn words_lines_and_ends() {
    let mut ed = Ed::new("one.two  three|");
    ed.keys("alt+left").is("one.two  |three").keys("alt+left").is("one.|two  three").keys("alt+right").is("one.two|  three");
    let mut ed = Ed::new("    ab|c");
    ed.keys("super+left").is("    |abc").keys("super+left").is("|    abc").keys("super+right").is("    abc|");
    Ed::new("ab|c\nd").keys("super+shift+down").is("ab«c\nd|»");
}

#[test]
fn selecting_lines_goes_on() {
    Ed::new("a|\nb\nc").keys("super+l").is("«a\n|»b\nc").keys("super+l").is("«a\nb\n|»c");
}

#[test]
fn brackets_grow() {
    let mut ed = Ed::with("rust", "f(a, [b|, c])");
    ed.cmd("select.brackets").is("f(a, [«b, c|»])").cmd("select.brackets").is("f(a, «[b, c]|»)").cmd("select.brackets").is("f(«a, [b, c]|»)");
}

#[test]
fn jumping_to_the_bracket() {
    let mut ed = Ed::with("rust", "f(a|, b)");
    ed.keys("ctrl+m").is("f(a, b|)");
    ed.keys("ctrl+m").is("f|(a, b)").keys("ctrl+m").is("f(a, b|)");
}

#[test]
fn tags_and_indentation() {
    let mut ed = Ed::with("html", "<p><b>x|y</b></p>");
    ed.keys("super+shift+a").is("<p><b>«xy|»</b></p>").keys("super+shift+a").is("<p>«<b>xy</b>|»</p>");
    let mut ed = Ed::with("python", "a:\n    b|\n\n    c\nd");
    ed.cmd("select.indentation").is("a:\n«    b\n\n    c\n|»d");
}

#[test]
fn inverting() {
    Ed::new("a «b|» c").cmd("select.invert").is("«a |»b« c|»");
}

#[test]
fn ten_thousand_carets_type_fast() {
    let mut ed = Ed::new("|");
    let text = "word word\n".repeat(5000);
    ed.run("text.insert", json!({"characters": text})).run("caret.set", json!({"offset": 0})).keys("ctrl+super+g");
    assert_eq!(ed.s.current().unwrap().0.sels.len(), 10_000);
    let start = std::time::Instant::now();
    ed.type_("x");
    let took = start.elapsed();
    assert!(took.as_millis() < if cfg!(debug_assertions) { 2500 } else { 100 }, "{took:?}");
    assert!(ed.text().starts_with("x x\nx x\n"));
}
