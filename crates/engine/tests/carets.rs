//! Commands with several carets in one place, and what becomes of places kept from before an edit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;

use common::Ed;
use serde_json::json;

#[test]
fn a_word_with_two_carets_is_changed_once() {
    Ed::new("he|l|lo wor|ld\nhe|l|lo again").cmd("text.upper").is("HE|L|LO WOR|LD\nHE|L|LO again");
    Ed::new("f|oo_b|ar x|").cmd("text.camel").is("f|ooBa|r x|");
    // A selection and a caret in the same word.
    Ed::new("«he|»llo| x").cmd("text.upper").is("«HE|»llo| x");
    // The new text is shorter than where the second caret was.
    Ed::new("a_|b_c_|d").cmd("text.camel").is("aB|CD|");
    // The caret goes to the edge of a letter that is two bytes there, after a redo too.
    let mut ed = Ed::new("aBéé|é x");
    ed.cmd("text.snake").cmd("edit.undo").cmd("edit.redo").type_("Q").keys("super+z super+z");
    assert_eq!(ed.text(), "aBééé x");
}

#[test]
fn comment_marks_are_set_once_around_a_line() {
    let css = "a { |b: |c }";
    let mut ed = Ed::with("css", css);
    ed.cmd("lines.blockComment").is("/* a { |b: |c } */").cmd("lines.blockComment").is(css);
    Ed::with("html", "|foo |bar\nx|").cmd("lines.comment").is("<!-- |foo |bar -->\n<!-- x| -->");
    // Two carets in a comment, and one in the line after it.
    Ed::with("css", "x /* a|é b|é */ y\nd|").cmd("lines.blockComment").is("x a|é b|é y\n/* d| */");
    // A selection and a caret in the same line share the marks of the line.
    Ed::with("css", "a «b|» c|").cmd("lines.blockComment").is("/* a «b|» c| */");
    Ed::with("css", "«a|» «b|»").cmd("lines.blockComment").is("/* «a|» */ /* «b|» */");
}

#[test]
fn a_snippet_stands_only_behind_its_trigger() {
    let mut ed = Ed::with("rust", "let alpha|\nfn|\n");
    ed.keys("tab");
    assert!(ed.text().starts_with("let alpha"), "{}", ed.text());
    assert!(!ed.text().contains('('), "Tab is a tab when not every caret is behind a trigger: {}", ed.text());
    let mut ed = Ed::with("rust", "fn|\nfn|\n");
    ed.keys("tab");
    assert_eq!(ed.text().matches("fn name(").count(), 2, "{}", ed.text());
    // Suggestions are for carets behind the same letters.
    let mut ed = Ed::new("alphabet\nxyz|\n|");
    ed.type_("al").cmd("tools.suggest");
    assert!(ed.s.completion.is_none());
    let mut ed = Ed::new("alphabet\nal|\nal|");
    ed.cmd("tools.suggest").cmd("suggestion.accept").is("alphabet\nalphabet|\nalphabet|");
}

#[test]
fn a_copy_keeps_the_selection_it_was_made_from() {
    Ed::new("«foo|» b|ar\nnext").cmd("lines.duplicate").is("foo bar\nfoo«foo|» b|ar\nnext");
    Ed::new("a|b\n«c\nd|»e|f").cmd("lines.duplicate").is("ab\na|b\nc\nde\ndef\n«c\nd|»e|f".replace("de\ndef\n«c\nd|»", "def\nd«c\nd|»").as_str());
}

#[test]
fn letters_change_places_once() {
    let mut ed = Ed::new("a|b|cd");
    ed.cmd("edit.swapNeighbours");
    let mut letters: Vec<char> = ed.text().chars().collect();
    letters.sort_unstable();
    assert_eq!(letters, ['a', 'b', 'c', 'd']);
}

#[test]
fn a_paragraph_with_two_carets_is_wrapped_once() {
    let mut ed = Ed::new("|one two three\nfour five six\n|seven eight nine\n\nnext");
    ed.cmd("lines.wrap");
    assert_eq!(ed.text(), "one two three four five six seven eight nine\n\nnext");
}

#[test]
fn undoing_a_selection_takes_back_the_edit() {
    let first = "1) π|ριωετ μιρ";
    let mut ed = Ed::new(first);
    ed.keys("super+backspace super+u").is(first).type_("Q").keys("super+z").is(first);
    Ed::new("alpha «beta|»").type_("x").keys("super+u").is("alpha «beta|»");
}

#[test]
fn find_goes_back_to_a_place_that_is_there() {
    let mut ed = Ed::new(&format!("{}|", "one two three\n".repeat(10)));
    ed.cmd("find.show").cmd("select.all").run("edit.delete", json!({"by": "characters"})).type_("ok");
    ed.run("find.set", json!({"pattern": "zzz"}));
    ed.s.find_changed(true);
    ed.type_("Q").is("okQ|");
}

#[test]
fn the_palette_goes_back_to_a_place_that_is_there() {
    let mut ed = Ed::new(&format!("{}|", "one two three\n".repeat(20)));
    let view = ed.view();
    ed.cmd("go.byName");
    // The file was written by another program meanwhile.
    let len = ed.text().len();
    let edit = notebrace_engine::text::Edit::replace(0..len, "δa");
    ed.s.edit(view, vec![edit], notebrace_engine::session::After::Follow, notebrace_engine::text::EditKind::Other);
    ed.s.palette_cancel();
    ed.type_("W");
    assert!(["Wδa", "δaW"].contains(&ed.text().as_str()), "{}", ed.text());
}

#[test]
fn numbers_out_of_all_proportion_do_no_harm() {
    let mut ed = Ed::with("html", "|");
    for (id, args) in [
        ("fold.toggleLine", json!({"line": usize::MAX})),
        ("go.line", json!({"line": usize::MAX, "column": usize::MAX})),
        ("text.insert", json!({"characters": "\n"})),
        ("bookmark.toggle", json!({"line": usize::MAX})),
        ("lines.wrap", json!({"width": usize::MAX})),
    ] {
        if let Err(e) = ed.s.run(id, &args) {
            assert!(!e.to_string().contains("could not finish"), "{id}: {e}");
        }
    }
}

#[test]
fn join_takes_the_line_below_every_caret() {
    Ed::new("a|\nb|\nc|\nd\ne").cmd("lines.join").is("a| b| c| d\ne");
    Ed::new("a|\nb\nc|\nd").cmd("lines.join").is("a| b\nc| d");
    Ed::new("«a\nb\nc|»\nd").cmd("lines.join").is("«a b c|»\nd");
    Ed::new("«a\nb|»\nc|\nd").cmd("lines.join").is("«a b|»\nc| d");
    Ed::new("a\nb|").cmd("lines.join").is("a\nb|");
}

#[test]
fn undoing_a_selection_after_an_undo_leaves_older_edits() {
    let mut ed = Ed::new("foo foo foo foo\n|bar");
    ed.type_("OLD ").run("caret.set", json!({"offset": 1})).keys("super+d super+d super+d");
    ed.is("«foo|» «foo|» «foo|» foo\nOLD bar").type_("X").keys("super+z").is("«foo|» «foo|» «foo|» foo\nOLD bar");
    ed.keys("super+u").is("«foo|» «foo|» foo foo\nOLD bar");
    ed.keys("super+u super+u").is("f|oo foo foo foo\nOLD bar");
    let mut ed = Ed::new("|");
    ed.type_("abc").keys("left left").type_("Z").keys("super+z").is("a|bc");
    ed.keys("super+u").is("ab|c");
    // What was taken back by Undo Selection itself comes again.
    let mut ed = Ed::new("a b|");
    ed.keys("left").type_("X").keys("super+u").is("a |b").cmd("select.later").is("a X|b");
}
