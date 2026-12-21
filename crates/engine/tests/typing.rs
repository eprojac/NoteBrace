//! Typing as people do it: with pauses, over folds, with several carets, and taking it back.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use notebrace_engine::text::{Sel, Selections};
use serde_json::json;

#[track_caller]
fn slowly(language: &str, before: &str, typed: &str, after: &str) {
    Ed::with(language, before).type_slowly(typed).is(after);
}

#[test]
fn enter_after_a_finished_word_starts_a_line() {
    slowly("python", "def f(a):\n    |", "return a\n", "def f(a):\n    return a\n    |");
    slowly("rust", "fn f(n: u32) {\n    |\n}", "let m = n\n", "fn f(n: u32) {\n    let m = n\n    |\n}");
    slowly("javascript", "|", "return i\n", "return i\n|");
    slowly("python", "password\nfoobar\nfoo\n|", "a = foo\n", "password\nfoobar\nfoo\na = foo\n|");
    slowly("python", "password\n|", "pass\n", "password\npass\n|");
    slowly("html", "<p>\n|", "See p\n", "<p>\nSee p\n|");
}

#[test]
fn enter_and_tab_take_a_suggestion_that_is_meant() {
    slowly("python", "password = 1\n|", "a = passw\n", "password = 1\na = password|");
    slowly("python", "password = 1\n|", "a = pas\t", "password = 1\na = password|");
    // Picked from the list, anything goes.
    let mut ed = Ed::with("python", "foobar\nfoo\n|");
    ed.type_slowly("foo").keys("down enter").is("foobar\nfoo\nfoobar|");
    // In a field of a snippet Tab goes on, unless the letters are the start of a word.
    let mut ed = Ed::with("rust", "let quota = 1;\n|");
    ed.type_("fn").keys("tab").type_slowly("x").keys("tab");
    assert!(ed.text().contains("fn x("), "{}", ed.text());
    ed.type_slowly("quo").keys("tab");
    assert!(ed.text().contains("fn x(quota)"), "{}", ed.text());
}

#[test]
fn the_list_stays_at_its_word_when_the_line_moves() {
    slowly("lua", "function render(x)\n\tif x then\n\t\tx()\n\t\t|", "end\n", "function render(x)\n\tif x then\n\t\tx()\n\tend\n\t|");
    slowly("ruby", "def render\n  x\n  |", "end\n", "def render\n  x\nend\n|");
}

#[test]
fn the_closing_quote_of_a_string_comes_alone() {
    for (language, line) in [
        ("python", r#"s = f"{a}""#),
        ("python", r#"s = f"{a:.2f}%""#),
        ("python", "s = f'{a}'"),
        ("python", r#"s = r"\d+""#),
        ("rust", r#"let p = r"\d+";"#),
        ("javascript", "css`a{}`"),
    ] {
        assert_eq!(Ed::with(language, "|").type_(line).text(), line);
    }
    Ed::with("python", "x = \"hello!|").type_("\"").is("x = \"hello!\"|");
    Ed::with("python", "x = 1 |").type_("\"").is("x = 1 \"|\"");
}

#[test]
fn a_line_moves_out_when_it_closes_a_block() {
    let mut ed = Ed::with("python", "def f():\n    if x:\n        y()|");
    ed.type_("\nelif z:\na()\nelse:").is("def f():\n    if x:\n        y()\n    elif z:\n        a()\n    else:|");
    Ed::with("html", "<div>\n\t<p>a</p>\n\t|").type_("</").is("<div>\n\t<p>a</p>\n</div>|");
    Ed::with("html", "<ul>|</ul>").type_("\nx").is("<ul>\n\tx|\n</ul>");
    Ed::with("html", "<br/>|</p>").type_("\n").is("<br/>\n|</p>");
}

#[test]
fn wrapping_a_comment_leaves_the_code_alone() {
    let long = "word ".repeat(20);
    let code = "    let a = 1;\n    let b = 2;\n}";
    let mut ed = Ed::with("rust", &format!("fn f() {{\n    // a| {long}\n{code}"));
    ed.cmd("lines.wrap");
    let text = ed.text();
    assert!(text.ends_with(&format!("\n{code}")) && text.lines().count() == 6, "{text}");
    assert!(text.lines().all(|l| l.len() <= 80));
    assert!(ed.marked().contains("// a| word"), "{}", ed.marked());
    let mut ed = Ed::with("rust", &format!("// {long}\n// {long}last| one\nlet a = 1;"));
    ed.cmd("lines.wrap");
    assert!(ed.marked().ends_with("last| one\nlet a = 1;"), "{}", ed.marked());
    // Carets in one paragraph wrap it once.
    Ed::new("a b|\nc d\ne f|").cmd("lines.wrap").is("a b| c d e f|");
}

#[test]
fn block_comments_keep_to_the_lines_and_to_real_comments() {
    let mut ed = Ed::with("html", "<a>\n«<b>1</b>\n|»<c>2</c>\n</a>");
    ed.cmd("lines.comment").is("<a>\n<!-- «<b>1</b>|» -->\n<c>2</c>\n</a>");
    ed.cmd("lines.comment").is("<a>\n«<b>1</b>|»\n<c>2</c>\n</a>");
    let mut ed = Ed::with("css", "a { background: url(i/*.png); }\nb { co|lor: red; }\n/* note */");
    ed.cmd("lines.comment");
    let text = ed.text();
    assert!(text.contains("\n/* b { color: red; } */\n/* note */"), "{text}");
    let mut ed = Ed::with("rust", "let g = \"src/*.rs\";\nlet a = fo|o;\n/* note */");
    ed.cmd("lines.blockComment").is("let g = \"src/*.rs\";\n/* let a = fo|o; */\n/* note */");
}

#[test]
fn repeat_is_about_the_last_change_even_when_it_was_typing() {
    let mut ed = Ed::new("a\nb|\nc\nd\ne");
    ed.keys("ctrl+shift+k")
        .type_("xyz")
        .run("edit.redo", json!({"orRepeat": true}))
        .run("edit.redo", json!({"orRepeat": true}))
        .is("a\ncxyzxyzxyz|\nd\ne");
}

#[test]
fn fields_end_when_the_caret_goes_away() {
    let mut ed = Ed::with("rust", "fn a() {}\n|\nline three\nline four");
    ed.type_("fn").keys("tab").type_("name").keys("down down down");
    assert!(ed.s.current().unwrap().0.snippet.is_none());
    let here = ed.marked();
    ed.keys("tab");
    assert_eq!(ed.marked().replace(" |", "|"), here);
}

#[test]
fn undo_selection_takes_edits_back_too() {
    let mut ed = Ed::new("«one|» two");
    ed.type_("x").is("x| two").keys("super+u").is("«one|» two").cmd("select.later").is("x| two");
    let mut ed = Ed::new("a |");
    ed.type_("xyz").keys("left left").keys("super+u").is("a xy|z").keys("super+u").is("a xyz|").keys("super+u").is("a |");
    ed.keys("super+u").is("a |").cmd("select.later").cmd("select.later").cmd("select.later").is("a x|yz");
    // What was undone in the plain way is no step.
    let mut ed = Ed::new("a|");
    ed.type_("b").keys("super+z left").is("|a").keys("super+u").is("a|").keys("super+u").is("a|");
}

const A: &str = "def a():\n    one()\n    two()\n";
const B: &str = "def b():\n    x()\n";

/// `A` and `B` with `A` folded and the caret in its first line.
fn folded() -> Ed {
    let mut ed = Ed::with("python", &format!("d|{}{B}", &A[1..]));
    ed.cmd("fold.fold");
    assert_eq!(hidden(&ed), ["\n    one()\n    two()"]);
    ed
}

fn hidden(ed: &Ed) -> Vec<String> {
    ed.s.current().unwrap().0.folds.iter().map(|f| ed.text()[f.clone()].to_owned()).collect()
}

#[test]
fn a_fold_takes_in_whole_characters() {
    // From the start into the middle of the flag, between its two letters, and from there into the next one.
    for (start, end) in [(0, 6), (6, 14)] {
        let mut ed = Ed::new("a \u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7} b");
        let view = ed.view();
        ed.s.set_sels(view, Selections::one(Sel::new(start, end)), None);
        ed.cmd("fold.fold");
        assert_eq!(ed.s.current().unwrap().0.folds, [if start == 0 { 0..10 } else { 2..18 }], "{start}..{end}");
    }
}

#[test]
fn typing_over_half_of_a_character_keeps_the_fold_whole() {
    // Two flags, folded from inside the first: typing over its first letter leaves the second one, which goes
    // with the first letter of the next flag, a character that the fold would cut in two.
    let mut ed = Ed::new("a \u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7} b");
    let view = ed.view();
    ed.s.set_sels(view, Selections::one(Sel::new(6, 2)), None);
    ed.cmd("fold.fold");
    assert_eq!(ed.s.current().unwrap().0.folds, vec![2..10]);
    ed.type_("_");
    assert_eq!(ed.text(), "a _\u{1F1EA}\u{1F1EB}\u{1F1F7} b");
    assert_eq!(ed.s.current().unwrap().0.folds, vec![2..11]);
}

#[test]
fn a_folded_block_is_one_row_to_the_line_commands() {
    let after = |commands: &[&str]| {
        let mut ed = folded();
        commands.iter().for_each(|c| _ = ed.cmd(c));
        ed.text()
    };
    assert_eq!(after(&["lines.moveDown"]), format!("def b():\n{A}    x()\n"));
    assert_eq!(after(&["lines.moveDown", "edit.undo"]), format!("{A}{B}"));
    assert_eq!(after(&["lines.delete"]), B);
    assert_eq!(after(&["lines.duplicate"]), format!("{A}{A}{B}"));
    assert_eq!(after(&["edit.cut"]), B);
    assert_eq!(after(&["edit.cut", "edit.paste"]), format!("{A}{B}"));
    assert_eq!(after(&["select.line", "edit.cut"]), B);
    assert_eq!(after(&["lines.insertAfter"]).lines().nth(3).unwrap().trim(), "");
    // A row that goes past a folded one goes past all of it, and that stays folded.
    let mut ed = folded();
    let was = hidden(&ed);
    ed.run("caret.set", json!({"line": 4, "column": 1})).cmd("lines.moveUp");
    assert_eq!(ed.text(), format!("def b():\n{A}    x()\n"));
    assert_eq!(hidden(&ed), was);
    ed.cmd("lines.moveDown");
    assert_eq!((ed.text(), hidden(&ed)), (format!("{A}{B}"), was));
}

#[test]
fn joining_leaves_one_space_between_words() {
    Ed::new("«one\ntwo\n\nthree\nfour|»").cmd("lines.join").is("«one two three four|»");
    Ed::new("«a b\n\nc d|»").cmd("lines.join").is("«a b c d|»");
    Ed::new("a|\n  b\nc").cmd("lines.join").is("a| b\nc");
}

#[test]
fn carets_close_together_do_not_spoil_the_text() {
    let mut ed = Ed::new("l1|\nl2|\nl3|\nab cd");
    ed.cmd("edit.copy").run("caret.set", json!({"line": 4, "column": 3})).cmd("edit.paste").is("l1\nl2\nl3\nl1\nl2\nl3\nab| cd");
    let mut ed = Ed::new("a|b|c d");
    ed.cmd("edit.swapNeighbours");
    let mut letters: Vec<char> = ed.text().chars().collect();
    letters.sort();
    assert_eq!(letters, [' ', 'a', 'b', 'c', 'd']);
    let mut ed = Ed::new("  |  |");
    ed.keys("enter").type_("x");
    assert!(ed.text().trim_start().starts_with('x'), "{:?}", ed.text());
}

#[test]
fn carets_never_land_inside_a_character() {
    for one in ["👍🏽", "👨\u{200d}👩\u{200d}👧"] {
        Ed::new(&format!("ab|\n{one}x")).keys("down").type_("!").is(&format!("ab\n{one}!|x"));
        Ed::new(&format!("a|b\n{one}x")).keys("ctrl+shift+down").type_("!").is(&format!("a!|b\n{one}!|x"));
    }
}

#[test]
fn enter_after_a_word_of_the_language_starts_a_line() {
    slowly(
        "go",
        "var strings, errors, interval int\n\ntype T struct {\n\t|\n}",
        "Name string\n",
        "var strings, errors, interval int\n\ntype T struct {\n\tName string\n\t|\n}",
    );
    slowly("typescript", "numbers\n|", "let a: number\n", "numbers\nlet a: number\n|");
    slowly("python", "printer = interval\n|", "print\n", "printer = interval\nprint\n|");
    slowly("shell", "echoes\n|", "echo\n", "echoes\necho\n|");
    slowly("swift", "let Integers = 1\n|", "let a: Int\n", "let Integers = 1\nlet a: Int\n|");
    slowly("sql", "integers\n|", "INT\n", "integers\nINT\n|");
    // What is none of them is still completed.
    slowly("rust", "struct Optics;\n|", "Opti\n", "struct Optics;\nOptics|");
}

#[test]
fn several_carets_take_a_suggestion() {
    let mut ed = Ed::with("python", "counter = 1\n|\n|");
    ed.type_("cou").type_slowly("n").keys("tab").is("counter = 1\ncounter|\ncounter|");
}

#[test]
fn taking_the_word_that_stands_there_changes_nothing() {
    let mut ed = Ed::with("python", "foobar = foo = 1\nfoo|");
    let depth = ed.s.current().unwrap().1.history.undo_depth();
    ed.keys("ctrl+space").keys("tab").is("foobar = foo = 1\nfoo|");
    assert_eq!(ed.s.current().unwrap().1.history.undo_depth(), depth);
    assert!(ed.s.completion.is_none());
}

#[test]
fn a_line_moves_back_when_its_word_goes_on() {
    let shell = "if true; then\n    echo a\n    |";
    for word in ["find . -name x", "first=1", "file=1", "done=1"] {
        Ed::with("shell", shell).type_(word).is(&shell.replace('|', &format!("{word}|")));
    }
    Ed::with("shell", shell).type_("fi").is("if true; then\n    echo a\nfi|");
    Ed::with("ruby", "def a\n  x\n  |").type_("end_time = 1").is("def a\n  x\n  end_time = 1|");
    Ed::with("lua", "if x then\n\ty()\n\t|").type_("ending = 1").is("if x then\n\ty()\n\tending = 1|");
    // What comes after the word leaves the line where it is.
    let list = "while read -r line; do\n    echo\n    |";
    for rest in ["done < list", "done | sort", "done; c"] {
        Ed::with("shell", list).type_(rest).is(&list.replace("    |", &format!("{rest}|")));
    }
    let python = "def f(x):\n    if x:\n        a()\n        |";
    for rest in ["else: return 1", "else:  # no x", "elif y: b()"] {
        Ed::with("python", python).type_(rest).is(&python.replace("        |", &format!("    {rest}|")));
    }
    Ed::with("ruby", "def a\n  x\n  |").type_("end.join").is("def a\n  x\nend.join|");
    Ed::with("ruby", "def a\n  x\n  |").type_("end if y").is("def a\n  x\nend if y|");
    Ed::with("lua", "if x then\n\ty()\n\t|").type_("else b()").is("if x then\n\ty()\nelse b()|");
    // As a name the word is another one, typed or taken from the list.
    Ed::with("elixir", "def f(x) do\n  if x,\n    do: 1,\n    |\nend\n").type_("else: 2").is("def f(x) do\n  if x,\n    do: 1,\n    else: 2|\nend\n");
    Ed::with("ruby", "foo(\n  start: 1,\n  |\n)").type_("end: 2").is("foo(\n  start: 1,\n  end: 2|\n)");
    let dates = "end_date = 1\ndef a\n  x\n  |";
    let mut ed = Ed::with("ruby", dates);
    ed.type_slowly("end").keys("down").keys("tab").is(&dates.replace("|", "end_date|"));
    ed.keys("super+z").is("end_date = 1\ndef a\n  x\nend|");
    Ed::with("shell", shell).type_("fi").keys("alt+backspace").type_("x").is("if true; then\n    echo a\n    x|");
    // Lines nobody typed on stay, when the word is wiped and the next line comes up.
    for wipe in ["alt+backspace", "super+backspace"] {
        for join in ["backspace", "delete"] {
            let mut ed = Ed::with("shell", &format!("{shell}\necho tail\n    keep me\n"));
            ed.type_("fi").keys(wipe).keys(join);
            assert!(ed.text().contains("\necho tail\n    keep me\n"), "{wipe} {join}: {}", ed.text());
        }
    }
    // One step to take back, and nothing is moved that typing did not move.
    let mut ed = Ed::with("shell", shell);
    ed.type_("find").keys("super+z").is(shell);
    Ed::with("shell", "if true; then\n    echo a\nfi|").type_("nd").is("if true; then\n    echo a\nfind|");
    Ed::with("shell", shell).type_("fi;").keys("backspace").keys("backspace").type_("or").is("if true; then\n    echo a\n    for|");
    Ed::with("shell", shell).type_("fi").keys("backspace").type_("or").is("if true; then\n    echo a\n    for|");
}

#[test]
fn enter_between_tags_opens_a_line_only_inside_of_an_element() {
    for tag in ["<br>", "<img src=\"a.png\">", "<input disabled>"] {
        Ed::with("html", &format!("<p>{tag}|</p>")).keys("enter").is(&format!("<p>{tag}\n|</p>"));
    }
    Ed::with("html", "<p class=\"a\">|</p>").keys("enter").is("<p class=\"a\">\n\t|\n</p>");
    Ed::with("xml", "<link>|</link>").keys("enter").is("<link>\n\t|\n</link>");
}
