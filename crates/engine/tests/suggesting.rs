//! Snippets by name and by field, what the list of suggestions offers, and what key bindings can ask.
mod common;

use common::{Ed, folder};
use notebrace_engine::completion::ItemKind;
use notebrace_engine::config::keys::{Chord, Condition, Test};
use notebrace_engine::context::Handled;
use notebrace_engine::{Panel, Request};
use notebrace_syntax::SymbolKind;
use serde_json::{Value, json};

/// The labels in the open list, each with its letter and where it comes from.
fn offered(ed: &Ed) -> Vec<(String, char, String)> {
    let list = ed.s.completion.as_ref().map(|c| c.shown.as_slice()).unwrap_or_default();
    list.iter().map(|s| (s.item.label.clone(), s.item.kind.letter(), s.item.detail.clone())).collect()
}

#[test]
fn a_snippet_is_put_in_by_its_name() {
    let mut ed = Ed::with("rust", "|");
    let mut own = ed.s.prefs.snippets[0].clone();
    let mut add = |trigger: &str, language: &str, body: &str| {
        (own.trigger, own.label, own.body) = (trigger.into(), format!("The {trigger}"), body.into());
        own.languages = if language.is_empty() { vec![] } else { vec![language.into()] };
        ed.s.prefs.snippets.push(own.clone());
    };
    add("zz", "python", "for Python");
    add("zz", "rust", "for Rust");
    add("yy", "python", "only for Python");
    // The one for the language, else any of that name; by its trigger or by what lists call it.
    for (name, body) in [("zz", "for Rust"), ("yy", "only for Python"), ("The zz", "for Rust")] {
        ed.run("text.insertSnippet", json!({"name": name}));
        assert_eq!(ed.text(), body, "{name}");
        ed.cmd("edit.undo");
    }
    assert_eq!(ed.refused("text.insertSnippet", json!({"name": "nobody"})), "bad parameters: there is no snippet `nobody`");
    assert_eq!(ed.refused("text.insertSnippet", json!({})), "bad parameters: `contents` or `name` is required");
    assert_eq!(ed.refused("snippet.expand", json!({})), "no snippet is called that");
    ed.type_("zz").keys("escape").cmd("snippet.expand").is("for Rust|");
}

#[test]
fn fields_have_choices_and_ends() {
    let mut ed = Ed::with("rust", "|");
    ed.run("text.insertSnippet", json!({"contents": "let ${1|one,two|} = ${2:x};$0"}));
    assert_eq!(offered(&ed), [("one".into(), 'w', String::new()), ("two".into(), 'w', String::new())]);
    // Before the first there is none.
    ed.cmd("suggestion.next").cmd("suggestion.accept").cmd("snippet.previousField");
    ed.is("let «two|» = x;").cmd("snippet.nextField").is("let two = «x|»;").cmd("snippet.nextField").is("let two = x;|");
    ed.cmd("snippet.nextField").cmd("snippet.previousField").is("let two = x;|");
    assert!(ed.s.current().unwrap().0.snippet.is_none());
}

#[test]
fn abbreviations_expand_where_they_make_sense() {
    let mut ed = Ed::with("html", "<p>ul>li|");
    ed.cmd("tools.expandAbbreviation");
    assert!(ed.text().starts_with("<p><ul>") && ed.text().contains("<li>"), "{}", ed.text());
    assert_eq!(Ed::with("html", "|").refused("tools.expandAbbreviation", json!({})), "there is no abbreviation at the caret");
}

#[test]
fn suggestions_come_from_texts_snippets_tags_and_the_project() {
    let (_dir, root) = folder(&[("a.rs", "fn harvest_all() {}\nstruct Harp;\n"), ("b.md", "# Harbour\n")]);
    let mut ed = Ed::with("rust", "fn harmless() {}\nlet harness = 1;\n|");
    ed.run("file.openFolder", json!({"path": root}));
    ed.wait(|s| s.bg.symbols.progress() == (2, 2));
    // Another text in the same language, and one in another.
    let rust = notebrace_syntax::registry().by_key("rust").unwrap();
    let front = ed.view();
    for (lang, word) in [(rust, "harsh"), (notebrace_syntax::LangId::PLAIN, "harvester")] {
        let other = ed.s.new_doc(notebrace_engine::DocKind::File, &format!("{word} = 1\n"), lang);
        ed.s.add_view(other, 0);
    }
    ed.s.activate(front);
    ed.type_("har").cmd("tools.suggest");
    let mut all = offered(&ed);
    all.sort();
    let has = |label: &str, letter: char, detail: &str| all.contains(&(label.into(), letter, detail.into()));
    assert!(has("harmless", 'f', "") && has("harness", 'w', "") && has("harsh", 'w', "harsh = 1"), "{all:?}");
    assert!(has("harvest_all", 'f', "a.rs") && all.iter().any(|(label, ..)| label == "Harp"), "{all:?}");
    assert!(!all.iter().any(|(label, ..)| ["Harbour", "harvester"].contains(&label.as_str())), "{all:?}");
    // Asking once more goes to the next one; a number takes the one it names.
    ed.cmd("tools.suggest");
    let list = ed.s.completion.as_ref().unwrap();
    let (selected, third) = (list.selected, list.shown[2].item.label.clone());
    ed.run("suggestion.accept", json!({"index": 2}));
    assert_eq!((selected, ed.marked().lines().last()), (1, Some(format!("{third}|").as_str())));
    // The body of a snippet goes in, not its name.
    let mut ed = Ed::with("rust", "|");
    let def = ed.s.prefs.snippets.iter().find(|d| d.languages == ["rust"] && d.trigger.len() > 2).unwrap().clone();
    ed.type_(&def.trigger).cmd("tools.suggest");
    let place = offered(&ed).iter().position(|o| *o == (def.trigger.clone(), 's', def.label.clone())).unwrap();
    ed.run("suggestion.accept", json!({"index": place}));
    assert_ne!(ed.text(), def.trigger);
    // Names of elements after their bracket.
    let mut ed = Ed::with("html", "<bo|");
    ed.cmd("tools.suggest");
    assert!(offered(&ed).contains(&("body".into(), '<', String::new())));
    let label = |kind: ItemKind| kind.label();
    assert_eq!([ItemKind::Word, ItemKind::Snippet, ItemKind::Tag].map(label), ["word", "snippet", "tag"]);
    assert_eq!(label(ItemKind::Symbol(SymbolKind::Function)), SymbolKind::Function.label());
}

#[test]
fn there_is_nothing_to_suggest_in_a_number_or_in_a_text_that_stays() {
    for (text, read_only) in [("harness 12|", false), ("harness har|", true)] {
        let mut ed = Ed::new(text);
        let id = ed.s.current().unwrap().1.id;
        ed.s.docs.get_mut(&id).unwrap().read_only = read_only;
        ed.cmd("tools.suggest");
        assert_eq!((offered(&ed), ed.messages()), (vec![], vec!["No completions here".to_owned()]), "{text}");
    }
    // The list that opened by itself goes with the last letter; the one that was asked for stays.
    let mut ed = Ed::with("rust", "harness\n|");
    ed.type_("h").wait(|s| s.completion.is_some());
    ed.keys("backspace");
    assert_eq!(offered(&ed), []);
    ed.type_("h").cmd("tools.suggest").keys("backspace");
    assert!(!offered(&ed).is_empty());
}

#[test]
fn the_best_suggestion_comes_first_when_the_settings_say_so() {
    let first = |order: &str| {
        let mut ed = Ed::with("rust", "let alpha_bat = 1;\nlet bat = 1;\nlet a_bat = 2;\n|");
        ed.set("suggestion_order", json!(order)).type_("a").cmd("tools.suggest").cmd("suggestion.next");
        let chosen = ed.s.completion.as_ref().unwrap().current().unwrap().label.clone();
        ed.type_("_b");
        (chosen, ed.s.completion.as_ref().unwrap().current().unwrap().label.clone())
    };
    let (chosen, then) = first("fixed");
    assert_eq!(chosen, then);
    assert_eq!(first("best_first").1, "a_bat");
}

#[test]
fn key_bindings_ask_about_the_caret_and_the_window() {
    let mut ed = Ed::with("rust", "let a = \"text\"; // «note|»");
    let holds = |ed: &mut Ed, ask: &str, value: Value| {
        let view = ed.view();
        ed.s.sync_view(view);
        let first = ed.s.current_id().unwrap();
        while !ed.s.doc_of_mut(first).unwrap().highlight_to(1) {}
        ed.s.holds(&Condition { ask: ask.into(), test: Test::Is, value, every_caret: true })
    };
    for (ask, yes, no) in [
        ("nothing_selected", json!(false), json!(true)),
        ("carets", json!(1), json!(2)),
        ("selected_text", json!("note"), json!("text")),
        ("after_caret", json!(""), json!("x")),
        ("scope", json!("comment"), json!("string")),
        ("scope_at_line_end", json!("comment"), json!("string")),
        ("language", json!("rust"), json!("python")),
        ("read_only", json!(false), json!(true)),
        ("popup_open", json!(false), json!(true)),
        ("palette_open", json!(false), json!(true)),
        ("panel", json!(""), json!("find")),
        ("recording_macro", json!(false), json!(true)),
        ("side_bar_open", json!(ed.s.settings().side_bar), json!(!ed.s.settings().side_bar)),
        ("group_has_several", json!(false), json!(true)),
        ("setting.tab_bar", json!(ed.s.settings().tab_bar), json!(!ed.s.settings().tab_bar)),
    ] {
        assert!(holds(&mut ed, ask, yes) && !holds(&mut ed, ask, no), "{ask}");
    }
    assert!(!holds(&mut ed, "weather", json!("fine")), "a question nobody knows");
    ed.cmd("find.show").cmd("tools.recordMacro").cmd("tab.secondView").cmd("go.line");
    for (ask, value) in [
        ("panel", json!("find")),
        ("panel_open", json!(true)),
        ("recording_macro", json!(true)),
        ("last_command", json!("go.line")),
        ("palette_open", json!(true)),
        ("group_has_several", json!(true)),
    ] {
        assert!(holds(&mut ed, ask, value), "{ask}");
    }
    assert_eq!(ed.s.panel, Some(Panel::Find));
    // Within a text, and on an empty line of a comment.
    for (text, scope) in [("a(\"b|c\")", "string"), ("/*\n|\n*/", "comment")] {
        let mut ed = Ed::with("rust", text);
        assert!(holds(&mut ed, "scope", json!(scope)), "{text:?}");
    }
    // With no file open only questions about the window have an answer.
    let ed = Ed::empty();
    let asks = |ask: &str, value| ed.s.holds(&Condition { ask: ask.into(), test: Test::Is, value, every_caret: false });
    assert!(!asks("carets", json!(0)) && asks("suggestions_open", json!(false)));
}

#[test]
fn keys_work_without_a_file_and_leave_a_field_its_own() {
    let mut ed = Ed::empty();
    ed.keys("super+n");
    assert_eq!(ed.tabs(), ["untitled"]);
    let key = |k: &str| Chord::parse_for(k, notebrace_engine::config::Platform::Mac).unwrap();
    // In a field the keys that write or move in a text are the field's, and the others work.
    ed.type_("ab");
    assert_eq!((ed.s.press_in_field(key("super+a")), ed.s.press_in_field(key("super+shift+d"))), (Handled::No, Handled::No));
    ed.is("ab|").asked();
    assert_eq!(ed.s.press_in_field(key("super+shift+p")), Handled::Ran);
    assert!(ed.s.palette.is_some() && !ed.asked().contains(&Request::FocusEditor));
    ed.s.palette_cancel();
    // Escape ends the steps of a longer binding without a word about it.
    ed.messages();
    assert_eq!(ed.s.press(key("super+k")), Handled::Waiting);
    assert_eq!(ed.messages(), ["\u{2318}K \u{2026}"]);
    assert_eq!(ed.s.press(key("escape")), Handled::Ran);
    assert_eq!(ed.messages(), [""]);
}
