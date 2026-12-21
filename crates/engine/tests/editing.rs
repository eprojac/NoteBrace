//! Typing, lines, undo and the clipboard.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use serde_json::json;

#[test]
fn typing_and_undo_by_runs() {
    let mut ed = Ed::new("|");
    ed.type_("hello").is("hello|").keys("super+z").is("|").keys("super+shift+z").is("hello|");
    ed.type_(" you").keys("super+z").is("hello |");
}

#[test]
fn undo_back_to_the_saved_text_clears_the_mark() {
    let mut ed = Ed::new("|");
    assert!(!ed.s.current().unwrap().1.is_dirty());
    ed.type_("abcde");
    assert!(ed.s.current().unwrap().1.is_dirty());
    ed.keys("super+z").is("|");
    assert!(!ed.s.current().unwrap().1.is_dirty());
}

#[test]
fn every_caret_types_and_one_undo_takes_all_back() {
    let mut ed = Ed::new("a|\nb|\nc|");
    ed.type_("x").is("ax|\nbx|\ncx|").keys("super+z").is("a|\nb|\nc|");
    let mut ed = Ed::new("«a|» «b|» «c|»");
    ed.type_("(").is("(«a|») («b|») («c|»)").keys("super+z").is("«a|» «b|» «c|»");
}

#[test]
fn pairs_close_step_over_and_go_together() {
    let mut ed = Ed::with("rust", "|");
    ed.type_("f(").is("f(|)").type_(")").is("f()|");
    ed.keys("left backspace").is("f|");
    ed.type_("[{").is("f[{|}]").type_("\n").is("f[{\n    |\n}]");
    let mut ed = Ed::with("rust", "|x");
    ed.type_("(").is("(|x");
    let mut ed = Ed::new("|");
    ed.type_("it's").is("it's|");
    ed.type_(" \"a\"").is("it's \"a\"|");
}

#[test]
fn a_new_line_keeps_the_indentation() {
    let mut ed = Ed::with("rust", "    let a = 1;|");
    ed.type_("\nb").is("    let a = 1;\n    b|");
    let mut ed = Ed::with("python", "if a:|");
    ed.type_("\nb").is("if a:\n    b|");
    let mut ed = Ed::with("rust", "fn a() {|");
    ed.type_("\nb;\n}").is("fn a() {\n    b;\n}|");
}

#[test]
fn white_space_left_behind_goes() {
    let mut ed = Ed::with("rust", "    a;|");
    ed.type_("\n\nb").is("    a;\n\n    b|");
}

#[test]
fn duplicate() {
    Ed::new("a|b").keys("super+shift+d").is("ab\na|b");
    Ed::new("«ab|»c").keys("super+shift+d").is("ab«ab|»c");
}

#[test]
fn moving_lines() {
    let mut ed = Ed::new("x\ny\nz|");
    ed.keys("ctrl+super+up").is("x\nz|\ny").keys("ctrl+super+up").is("z|\nx\ny").keys("ctrl+super+up").is("z|\nx\ny");
    ed.keys("ctrl+super+down ctrl+super+down").is("x\ny\nz|").keys("ctrl+super+down").is("x\ny\nz|");
}

#[test]
fn joining_leaves_one_space() {
    Ed::new("if a:|\n    b()").cmd("lines.join").is("if a:| b()");
    Ed::new("«a\nb\nc|»").cmd("lines.join").is("«a b c|»");
}

#[test]
fn swapping_neighbours() {
    Ed::new("ab|cd").keys("ctrl+t").is("acb|d");
    Ed::new("«one|» «two|»").keys("ctrl+t").is("«two|» «one|»");
}

#[test]
fn sorting_the_whole_text() {
    let mut ed = Ed::new("|b\nA\na\nB\n");
    ed.cmd("lines.sort");
    assert_eq!(ed.text(), "A\na\nb\nB\n");
}

#[test]
fn comments_toggle_back() {
    let mut ed = Ed::with("rust", "«// a\nb|»");
    ed.keys("super+/");
    assert_eq!(ed.text(), "// // a\n// b");
    ed.keys("super+/");
    assert_eq!(ed.text(), "// a\nb");
    let mut ed = Ed::with("rust", "    a|\n");
    ed.keys("super+/").is("    // a|\n").keys("super+/").is("    a|\n");
}

#[test]
fn insert_and_delete_lines() {
    let mut ed = Ed::with("rust", "    a|b\nc");
    ed.keys("super+enter").is("    ab\n    |\nc").type_("x");
    ed.keys("super+shift+enter").is("    ab\n    |\n    x\nc");
    Ed::new("a\nb|\nc").keys("ctrl+shift+k").is("a\nc|");
}

#[test]
fn deleting_by_words_and_lines() {
    Ed::new("one two|").keys("alt+backspace").is("one |");
    Ed::new("one two|\nx").keys("super+backspace").is("|\nx");
    Ed::new("|one two\nx").keys("ctrl+k").is("|\nx").keys("ctrl+y").is("one two|\nx");
}

#[test]
fn indent_and_unindent() {
    let mut ed = Ed::with("rust", "«a\nb|»");
    ed.keys("tab");
    assert_eq!(ed.text(), "    a\n    b");
    ed.keys("shift+tab");
    assert_eq!(ed.text(), "a\nb");
    Ed::with("rust", "ab|").keys("tab").is("ab  |");
}

#[test]
fn case_of_words_and_selections() {
    Ed::new("he|llo you").keys("super+k super+u").is("HE|LLO you");
    Ed::new("«hello_big world|»").cmd("text.camel").is("«helloBigWorld|»");
}

#[test]
fn the_clipboard_keeps_the_parts() {
    let mut ed = Ed::new("«1|» «2|» «3|»\na b c");
    ed.keys("super+c").run("caret.set", json!({"offset": 7}));
    ed.cmd("select.line").keys("super+v").is("1 2 3\n1\n2\n3|");
    let mut ed = Ed::new("«1|» «2|» «3|»\na b c");
    ed.keys("super+c");
    let view = ed.view();
    ed.s.set_sels(view, common::parse("1 2 3\na| b| c|").1, None);
    ed.keys("super+v").is("1 2 3\na1| b2| c3|");
}

#[test]
fn copying_nothing_copies_the_line() {
    let mut ed = Ed::new("on|e\ntwo");
    ed.keys("super+c down super+v").is("one\none\ntw|o");
    Ed::new("on|e\ntwo").keys("super+x").is("|two");
}

#[test]
fn deleting_steps_over_whole_characters() {
    Ed::new("e\u{301}|").keys("backspace").is("|");
    Ed::new("👩‍👩‍👧|").keys("backspace").is("|");
}

#[test]
fn repeated_redo_repeats_the_last_change() {
    let mut ed = Ed::new("a\nb\nc|");
    ed.run("edit.redo", json!({"orRepeat": true})).is("a\nb\nc|");
    ed.cmd("lines.duplicate").run("edit.redo", json!({"orRepeat": true})).is("a\nb\nc\nc\nc|");
}

#[test]
fn marks() {
    let mut ed = Ed::new("a|bcd");
    ed.cmd("edit.setMark").keys("right right").cmd("edit.selectToMark").is("a«bc|»d");
    let mut ed = Ed::new("a|bcd");
    ed.cmd("edit.setMark").keys("right right").cmd("edit.deleteToMark").is("a|d");
}

#[test]
fn text_tools() {
    let mut ed = Ed::new("«{\"a\":[1,2]}|»");
    ed.cmd("text.beautify");
    assert!(ed.text().contains("\n"), "{}", ed.text());
    Ed::new("«a b|»").cmd("text.encodeUrl").is("«a%20b|»").cmd("text.decodeUrl").is("«a b|»");
    // What was decoded may have the line breaks of Windows or of old Macs. The text keeps one kind.
    Ed::new("«YQ0KYg1j|»").cmd("text.decodeBase64").is("«a\nb\nc|»");
    Ed::new("«a%0D%0Ab|»").cmd("text.decodeUrl").is("«a\nb|»");
    let mut ed = Ed::new("b  \n\na\t|");
    ed.cmd("lines.trimTrailing");
    assert_eq!(ed.text(), "b\n\na");
}

#[test]
fn tags() {
    let mut ed = Ed::with("html", "<div><b>x|");
    ed.cmd("text.closeTag").is("<div><b>x</b>|");
    let mut ed = Ed::with("html", "a «b|» c");
    ed.cmd("text.wrapWithTag");
    assert_eq!(ed.text(), "a <p>b</p> c");
    ed.type_("i");
    assert_eq!(ed.text(), "a <i>b</i> c");
}
