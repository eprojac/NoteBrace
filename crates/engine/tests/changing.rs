//! Commands on text, as tables: what stands there, what is run, what stands there then.
mod common;

use std::sync::Arc;

use common::{Ed, folder};
use notebrace_engine::find::SELECTED;
use notebrace_engine::text::{Sel, Selections};
use serde_json::{Value, json};

/// `text` in `language`, indented with four spaces, after `command`. Carets and selections are marked.
fn after(language: &str, text: &str, command: &str, args: Value) -> String {
    let mut ed = Ed::with(language, text);
    ed.run("view.indentation", json!({"tabs": false, "width": 4})).run(command, args).marked()
}

#[test]
fn the_caret_moves_by_every_unit_and_stops_at_the_ends() {
    let words = "ab |cdEf gh";
    for (text, args, moved) in [
        (words, json!({"by": "words", "forward": true}), "ab cdEf| gh"),
        (words, json!({"by": "words", "forward": false}), "|ab cdEf gh"),
        (words, json!({"by": "subwords", "forward": true}), "ab cd|Ef gh"),
        ("ab cdEf| gh", json!({"by": "subwords", "forward": false}), "ab cd|Ef gh"),
        ("a\nbc|\nd", json!({"by": "lines", "forward": false, "amount": 5}), "|a\nbc\nd"),
        ("a\nbc|\nd", json!({"by": "lines", "forward": true, "amount": 5}), "a\nbc\nd|"),
        // From the end of a selection that way; with it, from the caret.
        ("a«b\nc|»d\nef", json!({"by": "lines", "forward": true}), "ab\ncd\ne|f"),
        ("ab\nc«d\ne|»f", json!({"by": "lines", "forward": false}), "a|b\ncd\nef"),
        ("a«b\nc|»d\nef", json!({"by": "lines", "forward": true, "extend": true}), "a«b\ncd\ne|»f"),
        ("a«bc|»d", json!({"by": "characters", "forward": true}), "abc|d"),
        ("a«bc|»d", json!({"by": "characters", "forward": false}), "a|bcd"),
    ] {
        assert_eq!(after("plain", text, "caret.move", args.clone()), moved, "{text} {args}");
    }
    for (text, to, moved) in [
        ("  ab|c", "lineStart", "  |abc"),
        ("  |abc", "lineStart", "|  abc"),
        ("  a|bc", "hardLineStart", "|  abc"),
        ("  a|bc\n", "hardLineEnd", "  abc|\n"),
        ("f(a, |b)", "bracket", "f(a, b|)"),
        ("f(a, b|)", "bracket", "f|(a, b)"),
        ("f(a, b)|", "bracket", "f|(a, b)"),
        ("no |bracket", "bracket", "no |bracket"),
    ] {
        assert_eq!(after("plain", text, "caret.moveTo", json!({"to": to})), moved, "{text} {to}");
    }
    let mut ed = Ed::new("a|");
    assert_eq!(ed.refused("caret.moveTo", json!({"to": "moon"})), "bad parameters: cannot move to `moon`");
    assert_eq!(ed.refused("caret.move", json!({"by": "miles"})), "bad parameters: cannot move by `miles`");
}

#[test]
fn a_long_line_has_ends_in_every_row_and_a_fold_is_one_step() {
    let mut ed = Ed::new("|aaa bbb ccc ddd");
    let view = ed.view();
    ed.run("view.wrap", json!({"on": true})).s.view_mut(view).unwrap().columns = 8;
    ed.s.sync_view(view);
    for (to, moved) in
        [("lineEnd", "aaa bbb| ccc ddd"), ("lineEnd", "aaa bbb ccc ddd|"), ("lineStart", "aaa bbb |ccc ddd"), ("lineStart", "|aaa bbb ccc ddd")]
    {
        ed.run("caret.moveTo", json!({"to": to})).is(moved);
    }
    let mut ed = Ed::with("rust", "fn a() {|\n    x\n}\n");
    ed.run("fold.toggleLine", json!({"line": 0})).keys("right").is("fn a() {\n    x|\n}\n").keys("left").is("fn a() {|\n    x\n}\n");
    // By pages the view goes along.
    let mut ed = Ed::new(&format!("|{}", "line\n".repeat(100)));
    let view = ed.view();
    ed.s.view_mut(view).unwrap().rows = 11;
    ed.keys("pagedown pagedown");
    let v = ed.s.view(view).unwrap();
    assert_eq!((v.sels.newest().head, v.scroll_row), (100, 20.0));
}

#[test]
fn deleting_takes_the_unit_that_is_asked_for() {
    for (text, args, left) in [
        ("ab| cd ef", json!({"by": "words", "forward": true}), "ab| ef"),
        ("ab cdEf|", json!({"by": "subwords", "forward": false}), "ab cd|"),
        ("ab |cdEf", json!({"by": "subwords", "forward": true}), "ab |Ef"),
        ("a|b\nc", json!({"by": "line", "forward": true}), "a|\nc"),
        ("ab|\nc", json!({"by": "line", "forward": true}), "ab|c"),
        ("ab\n|c", json!({"by": "line", "forward": false}), "ab|c"),
        ("ab\ncd|e", json!({"by": "line", "forward": false}), "ab\n|e"),
        // White space in front of a line goes by levels.
        ("|      ab", json!({"forward": true}), "|  ab"),
        ("  |    ab", json!({"forward": true}), "  |  ab"),
        ("      |ab", json!({"forward": false}), "    |ab"),
        ("    |ab", json!({"forward": false}), "|ab"),
    ] {
        assert_eq!(after("plain", text, "edit.delete", args.clone()), left, "{text} {args}");
    }
}

#[test]
fn places_and_pairs_are_changed_as_they_are_told() {
    let mut ed = Ed::new("one two|");
    ed.run("text.replaceRange", json!({"start": 0, "end": 3, "text": "a"})).is("a| two");
    assert_eq!(ed.refused("text.replaceRange", json!({"start": 3, "end": 1, "text": ""})), "bad parameters: `start` is after `end`");
    ed.cmd("edit.setMark").keys("super+right").cmd("edit.swapWithMark").is("a| two").cmd("edit.swapWithMark").is("a two|");
    // Where another character stands, it is typed.
    ed.run("text.stepOver", json!({"character": ")"})).is("a two)|").keys("left");
    ed.run("text.stepOver", json!({"character": ")"})).is("a two)|");
    // Typing over what is there ends at the end of the line.
    let mut ed = Ed::new("a|bc\nd");
    ed.cmd("view.overwrite").type_("xyz").is("axyz|\nd");
    ed.run("edit.paste", json!({"text": "1\n2"})).is("axyz1\n2|\nd");
}

#[test]
fn closing_words_and_brackets_find_their_column() {
    for (language, text, typed, then) in [
        ("rust", "fn a() {\n    b(|\n", ")", "fn a() {\n    b()|\n"),
        ("rust", "fn a() {\n    |\n", "}", "fn a() {\n}|\n"),
        ("rust", "    |\n", "}", "    }|\n"),
        ("rust", "fn a() {\n|\n", "}", "fn a() {\n}|\n"),
        // The word stands right already.
        ("python", "if a:\n    b\n|", "else:", "if a:\n    b\nelse:|"),
        ("python", "if a:\n    b\n    |", "else:", "if a:\n    b\nelse:|"),
        // `</` ends the innermost element, when there is one and the text has elements.
        ("html", "<p><b>a|", "</", "<p><b>a</b>|"),
        ("html", "a|", "</", "a</|"),
        ("html", "<b>a|", "/", "<b>a/|"),
        ("plain", "<b>a|", "</", "<b>a</|"),
    ] {
        let mut ed = Ed::with(language, text);
        ed.type_(typed).keys("escape");
        assert_eq!(ed.marked(), then, "{text:?} {typed}");
    }
    for (setting, command, then) in [("indent_after_brackets", "}", "fn a() {\n    }|\n"), ("indent_new_lines", "\n", "fn a() {\n\n|\n")] {
        let mut ed = Ed::with("rust", "fn a() {\n    |\n");
        ed.set(setting, json!(false)).type_(command);
        assert_eq!(ed.marked(), then, "{setting}");
    }
    let mut ed = Ed::with("rust", "    a|\n");
    ed.set("indent_new_lines", json!(false)).cmd("lines.insertAfter").is("    a\n|\n");
    // A line that is left blank loses its indentation, and undo takes both back in one step.
    let mut ed = Ed::with("rust", "    a|");
    ed.keys("enter").is("    a\n    |").keys("up").is("    |a\n").cmd("edit.undo").is("    a|");
}

#[test]
fn shift_tab_is_a_tab_inside_of_a_line_when_the_settings_say_so() {
    for (on, text, then) in
        [(true, "    a|b", "a|b"), (false, "    a|b", "    a\t|b"), (false, "    |ab", "|ab"), (false, "    «a\n    b|»", "«a\nb|»")]
    {
        let mut ed = Ed::new(text);
        ed.set("shift_tab_outdents", json!(on)).keys("shift+tab");
        assert_eq!(ed.marked(), then, "{on} {text}");
    }
    // A level that is not whole goes first, and tabs count as they show.
    for (text, then) in [("      a|", "    a|"), ("  \ta|", "a|"), ("a|", "a|")] {
        assert_eq!(after("plain", text, "lines.unindent", json!({})), then, "{text:?}");
    }
}

#[test]
fn what_is_copied_comes_back_in_its_parts() {
    for (text, pasted, indent, then) in [
        ("a|\nb|", "1\n2", false, "a1|\nb2|"),
        ("a|\nb|", "1\n2\n3", false, "a1\n2\n3|\nb1\n2\n3|"),
        ("    |", "if a:\n  b", true, "    if a:\n      b|"),
        ("    c |", "  if a:\n    b", true, "    c if a:\n      b|"),
    ] {
        let command = if indent { "edit.pasteAndIndent" } else { "edit.paste" };
        assert_eq!(after("plain", text, command, json!({"text": pasted})), then, "{text:?} {pasted:?}");
    }
    // With the setting off, nothing selected copies nothing.
    let mut ed = Ed::new("a|");
    ed.set("copy_whole_line", json!(false)).cmd("edit.copy");
    assert_eq!((ed.asked().len(), ed.refused("edit.paste", json!({}))), (0, "the clipboard is empty".into()));
    // An empty copy is none, and what other programs copied comes first.
    ed.run("edit.setClipboard", json!({"text": ""}));
    assert_eq!(ed.refused("edit.paste", json!({})), "the clipboard is empty");
    ed.s.system_clipboard = Some(Arc::new(|| Some("from\r\nelsewhere".into())));
    ed.cmd("edit.paste").is("afrom\nelsewhere|");
    ed.s.arrived = Some("!".into());
    ed.cmd("edit.paste").is("afrom\nelsewhere!|");
    // What was copied here keeps its parts on its way through the system.
    let mut ed = Ed::new("«a|» «b|»");
    ed.s.system_clipboard = Some(Arc::new(|| Some("a\nb".into())));
    ed.cmd("edit.copy").keys("right").type_("=").cmd("edit.paste").is("a=a| b=b|");
}

#[test]
fn small_commands_do_what_they_say_or_say_why_not() {
    let mut ed = Ed::with("rust", "fn a() {|\n    x\n}\n");
    ed.run("fold.toggleLine", json!({"line": 0}));
    assert_eq!(ed.s.current().unwrap().0.folds.len(), 1);
    ed.run("fold.toggleLine", json!({"line": 0}));
    assert!(ed.s.current().unwrap().0.folds.is_empty());
    let mut ed = Ed::new("|");
    assert_eq!(ed.refused("text.insertDate", json!({"format": "%Q"})), "bad parameters: that date format is not understood");
    ed.run("text.insertDate", json!({"format": "%%%Y"}));
    assert!(ed.text().starts_with("%20"), "{}", ed.text());
    // A bracket in a text has no partner, the same one in the code has.
    for (text, then) in [("\"(|\"", "\"(|\""), ("f|(\"(\")", "f(\"(\"|)")] {
        assert_eq!(after("rust", text, "caret.moveTo", json!({"to": "bracket"})), then);
    }
    assert_eq!(notebrace_engine::spell::suggest("recieve", "en_US").first().map(String::as_str), Some("receive"));
}

#[test]
fn earlier_selections_come_back_unless_the_text_went_on() {
    let mut ed = Ed::new("|one two three");
    let view = ed.view();
    let click = |ed: &mut Ed, anchor: usize, head: usize, first: bool| ed.s.select_by_mouse(view, Selections::one(Sel::new(anchor, head)), first);
    click(&mut ed, 4, 4, true);
    click(&mut ed, 4, 7, false);
    ed.is("one «two|» three");
    click(&mut ed, 8, 8, true);
    // Once more at the same place is no other selection.
    click(&mut ed, 8, 8, true);
    ed.cmd("select.earlier").is("one «two|» three").cmd("select.earlier").is("|one two three").cmd("select.earlier").is("|one two three");
    ed.cmd("select.later").is("one «two|» three");
    // Typing is a step as well. One that was undone, here or in another tab with this text, is passed over.
    let mut ed = Ed::new("|one");
    ed.type_("x").keys("super+right").cmd("edit.undo").is("|one").cmd("select.earlier").is("|one");
    let mut ed = Ed::new("|one");
    let view = ed.view();
    ed.keys("super+right").type_("x").cmd("tab.duplicate").cmd("edit.undo").s.activate(view);
    ed.is("one|").cmd("select.earlier").is("|one");
    // A click far away is a jump one can come back from.
    let mut ed = Ed::new(&format!("|top\n{}bottom", "\n".repeat(20)));
    let (view, end) = (ed.view(), ed.text().len());
    ed.s.select_by_mouse(view, Selections::caret(end), true);
    ed.cmd("go.back");
    assert!(ed.marked().starts_with("|top"));
}

#[test]
fn lines_and_selections_are_put_in_order() {
    for (text, command, then) in [
        ("b\na\nb\n|", "lines.unique", "|b\na\n"),
        ("«b|» «a|» «b|»", "lines.unique", "«b|» «a|» |"),
        ("«c|» «a|» «b|»", "lines.sort", "«a|» «b|» «c|»"),
        ("«c|» «a|» «b|»", "lines.reverse", "«b|» «a|» «c|»"),
        ("x\n«c\na\nb|»\ny", "lines.sort", "x\n«a\nb\nc|»\ny"),
        ("«c\na|»\nx\n«d\nb|»", "lines.reverse", "«a\nc|»\nx\n«b\nd|»"),
    ] {
        assert_eq!(after("plain", text, command, json!({})), then, "{text:?} {command}");
    }
    // Shuffled, they are the same ones.
    for text in ["«a|» «b|» «c|» «d|»", "a\nb\nc\nd|"] {
        let text = after("plain", text, "lines.shuffle", json!({})).replace(['«', '|', '»'], "");
        let mut parts: Vec<&str> = text.split_whitespace().collect();
        parts.sort_unstable();
        assert_eq!(parts, ["a", "b", "c", "d"]);
    }
    assert_eq!(after("plain", "a a a\n\n|\n\nb", "lines.wrap", json!({"width": 3})), "a a a\n\n|\n\nb", "between paragraphs");
    // What is selected is one paragraph, the rest of it stays.
    assert_eq!(after("plain", "a a\na\n«b\nb|»\nb", "lines.wrap", json!({"width": 9})), "a a\na\n«b b|»\nb");
}

#[test]
fn selections_grow_split_and_multiply() {
    let code = "let a = \"one \\n two\"; // end";
    for (language, text, command, then) in [
        // First what is of one kind, then with its relatives, then the brackets around.
        ("rust", "f(\"one| \\n two\");", "select.scope", "f(«\"one |»\\n two\");"),
        ("rust", "f(«\"one |»\\n two\");", "select.scope", "f(«\"one \\n two\"|»);"),
        ("rust", "f(\"one \\n« two\"|»);", "select.scope", "f(«\"one \\n two\"|»);"),
        ("rust", "f(«\"one \\n two\"|»);", "select.scope", "f«(\"one \\n two\")|»;"),
        ("rust", "f(«a,\nb|»)", "select.scope", "f«(a,\nb)|»"),
        // Within a line its words, else its lines.
        ("plain", "«one two-three |»four", "select.splitIntoLines", "«one|» «two|»«-|»«three|» four"),
        ("plain", "o«ne\ntwo\nth|»ree", "select.splitIntoLines", "o«ne|»\n«two|»\n«th|»ree"),
        // The lines at least as deep, and then one level out.
        ("plain", "a\n    b|\n    c\nd", "select.indentation", "a\n«    b\n    c\n|»d"),
        ("plain", "a\n  b\n«    c\n    d\n|»  e\nf", "select.indentation", "a\n«  b\n    c\n    d\n  e\n|»f"),
        ("plain", "«a\n|»", "select.indentation", "«a\n|»"),
    ] {
        assert_eq!(after(language, text, command, json!({})), then, "{text:?} {command}");
    }
    assert!(after("rust", &format!("{code}|"), "select.scope", json!({})).contains("// end"));
    // A caret more skips folded lines, and there is none above the first.
    let mut ed = Ed::with("rust", "fn a() {|\n    x\n}\nb");
    ed.run("fold.toggleLine", json!({"line": 0}));
    ed.run("select.addLine", json!({"forward": true})).is("fn a() {|\n    x\n}|\nb");
    ed.cmd("select.single").run("select.addLine", json!({"forward": false})).is("fn a() {|\n    x\n}\nb");
    let mut ed = Ed::new(&format!("«a|»{}", "a".repeat(SELECTED)));
    assert_eq!(ed.refused("select.allMatches", json!({})), "it is there over a million times, too often to select");
}

#[test]
fn nothing_is_left_of_a_change_that_is_taken_back() {
    // Every text of up to three lines, with and without a break at its end.
    let mut texts = vec![String::new()];
    for lines in 1..=3_u32 {
        for n in 0..2_u32.pow(lines) {
            let text: Vec<&str> = (0..lines).map(|i| if n >> i & 1 == 1 { "a" } else { "b" }).collect();
            texts.extend([text.join("\n"), text.join("\n") + "\n"]);
        }
    }
    let (_dir, root) = folder(&[("a.txt", "")]);
    let path = root.join("a.txt");
    for old in texts.iter().filter(|t| t.len() <= 4) {
        std::fs::write(&path, old).unwrap();
        let mut ed = Ed::empty();
        ed.run("file.open", json!({"path": path})).run("text.insert", json!({"characters": "x"}));
        ed.wait(|s| s.current().unwrap().1.hunks_rev.is_some());
        for new in &texts {
            let len = ed.text().len();
            ed.run("text.replaceRange", json!({"start": 0, "end": len, "text": new}));
            let mut steps = 0;
            while ed.s.run("go.nextChange", &json!({})).is_ok() {
                let line = ed.s.current().unwrap().1.hunks[0].new.start;
                ed.run("diff.revertHunk", json!({"line": line}));
                steps += 1;
                assert!(steps < 4, "{old:?} {new:?}");
            }
            assert_eq!(ed.text(), *old, "from {new:?}");
        }
    }
}
