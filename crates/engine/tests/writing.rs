//! Snippets, completion, folding, macros, and the conditions of key bindings.
#![allow(clippy::unwrap_used)]
mod common;
use common::Ed;
use serde_json::json;

#[test]
fn snippet_fields_mirror_and_step() {
    let mut ed = Ed::with("javascript", "  |");
    ed.run("text.insertSnippet", json!({"contents": "for (${1:i} = 0; $1 < ${2:n}; $1++) {\n\t$0\n}"}));
    ed.is("  for («i|» = 0; «i|» < n; «i|»++) {\n  \t\n  }");
    ed.type_("k").keys("tab").is("  for (k = 0; k < «n|»; k++) {\n  \t\n  }");
    ed.type_("10").keys("shift+tab").is("  for («k|» = 0; «k|» < 10; «k|»++) {\n  \t\n  }").keys("tab tab");
    let text = ed.marked();
    assert!(text.contains("{\n  \t|"), "{text}");
    assert!(ed.s.current().unwrap().0.snippet.is_none());
    // One whose only field is the last is over as soon as it is in, and Tab is a tab again.
    let mut ed = Ed::new("|");
    ed.run("text.insertSnippet", json!({"contents": "xyzzy$0"})).is("xyzzy|");
    assert!(ed.s.current().unwrap().0.snippet.is_none());
    ed.keys("tab").is("xyzzy\t|");
}

#[test]
fn tab_expands_triggers_and_abbreviations() {
    let mut ed = Ed::with("rust", "|");
    let def = ed.s.prefs.snippets.iter().find(|d| d.languages.iter().any(|l| l == "rust") && d.trigger.len() > 1).unwrap().clone();
    ed.type_(&def.trigger).keys("escape tab");
    assert_ne!(ed.text(), def.trigger);
    let mut ed = Ed::with("html", "ul>li*2|");
    ed.keys("tab");
    assert_eq!(ed.text().matches("<li>").count(), 2, "{}", ed.text());
    Ed::new("xyzzy|").keys("tab").is("xyzzy\t|");
}

#[test]
fn completion_offers_words_and_takes_one() {
    let mut ed = Ed::with("rust", "let harvest = 1;\nlet hat = 2;\n|");
    ed.type_("har").cmd("tools.suggest");
    let c = ed.s.completion.as_ref().unwrap();
    assert_eq!(c.shown[0].item.label, "harvest");
    ed.keys("tab");
    assert!(ed.marked().ends_with("harvest|"), "{}", ed.marked());
    assert!(ed.s.completion.is_none());
}

#[test]
fn completion_opens_by_itself_in_code_only() {
    let mut ed = Ed::with("rust", "let harvest = 1;\n|");
    ed.type_("h").wait(|s| s.completion.is_some());
    ed.type_("a");
    assert_eq!(ed.s.completion.as_ref().unwrap().typed, "ha");
    ed.keys("escape");
    assert!(ed.s.completion.is_none());
    let mut ed = Ed::with("rust", "let harvest = 1;\n// |");
    ed.type_("h");
    assert!(ed.s.complete_at.is_none());
}

#[test]
fn folding_hides_and_shows() {
    let mut ed = Ed::with("rust", "fn a() {\n    if x {\n        |y\n    }\n}\nfn b() {\n}\n");
    ed.keys("super+alt+[");
    let rows = |ed: &mut Ed| {
        let v = ed.view();
        ed.s.sync_view(v);
        ed.s.view(v).unwrap().display.row_count()
    };
    assert_eq!(rows(&mut ed), 7);
    ed.keys("super+alt+[");
    assert_eq!(rows(&mut ed), 5);
    ed.keys("super+k super+0");
    assert_eq!(rows(&mut ed), 8);
    ed.cmd("fold.all");
    assert_eq!(rows(&mut ed), 5);
}

#[test]
fn macros_record_and_play() {
    let mut ed = Ed::new("|a\nb\nc");
    ed.keys("ctrl+q").type_("- ").keys("down super+left ctrl+q");
    ed.is("- a\n|b\nc").keys("ctrl+shift+q").is("- a\n- b\n|c");
    ed.run("macro", json!({"commands": [["text.insert", {"characters": "z"}], "lines.duplicate"]})).is("- a\n- b\nzc\nz|c");
    ed.keys("super+z");
    assert_eq!(ed.text(), "- a\n- b\nc");
}

#[test]
fn two_step_keys() {
    let mut ed = Ed::new("ab|");
    ed.keys("super+k");
    assert_eq!(ed.messages(), ["⌘K …"]);
    ed.keys("super+u").is("AB|");
    ed.keys("super+k super+q").is("AB|");
    assert!(ed.messages().last().unwrap().contains("does nothing"));
}

#[test]
fn bookmarks() {
    let mut ed = Ed::new("a\nb|\nc\nd");
    ed.cmd("bookmark.toggle")
        .keys("down down")
        .cmd("bookmark.toggle")
        .keys("f2")
        .is("a\n|b\nc\nd")
        .keys("f2")
        .is("a\nb\nc\n|d")
        .keys("f2")
        .is("a\n|b\nc\nd");
}

/// Every command, with no arguments and some odd ones, on several texts. Nothing may panic, and
/// undo must lead back to the first text.
#[test]
fn no_command_breaks_the_text() {
    let texts = ["|", "a|", "«fn a() {\n\tlet x = \"é世\";|»\n}\n", "|<div>\n  <p>a «|b»</p>\n</div>", "x|\r\n\n\n  |y\u{301}\n\t«z|»"];
    let odd = [
        json!({}),
        json!({"by": "words", "forward": true}),
        json!({"to": "lineEnd", "extend": true}),
        json!({"level": 1, "index": 0, "line": 99, "width": 0}),
        json!({"characters": "é\n", "open": "{", "close": "}", "character": "}"}),
    ];
    let ids: Vec<&str> = Ed::empty().s.registry.all().iter().map(|c| c.id).collect();
    // These write outside the window, or wait for someone.
    let skip = |id: &str| {
        id.starts_with("settings.")
            || matches!(id, "file.trash" | "file.save" | "file.saveAll" | "tools.newSnippet" | "tools.newBuild" | "view.theme" | "tools.saveMacro")
    };
    let mut broken = Vec::new();
    for text in texts {
        for lang in ["rust", "html", "plain"] {
            let mut ed = Ed::with(lang, text);
            let first = ed.text();
            for id in ids.iter().filter(|i| !skip(i)) {
                for args in &odd {
                    if let Err(e) = ed.s.run(id, args)
                        && e.to_string().contains("could not finish")
                    {
                        broken.push(format!("{id} {args} on {text:?} as {lang}"));
                    }
                    ed.s.requests.clear();
                    if ed.s.current().is_err() || ed.s.current().unwrap().1.buffer.len() > 100_000 {
                        ed = Ed::with(lang, text);
                    }
                    let (view, doc) = ed.s.current().unwrap();
                    let len = doc.buffer.len();
                    assert!(view.sels.iter().all(|s| s.start() <= s.end() && s.end() <= len && doc.buffer.clamp(s.head) == s.head), "{id} {args}");
                }
            }
            let mut ed = Ed::with(lang, text);
            let view = ed.view();
            for id in ids.iter().filter(|i| {
                !skip(i)
                    && !i.starts_with("file.")
                    && !i.starts_with("tab.")
                    && !i.starts_with("pane.")
                    && !i.starts_with("app.")
                    && !i.starts_with("go.")
            }) {
                let _ = ed.s.run(id, &json!({"characters": "q", "by": "characters"}));
                ed.s.activate(view);
            }
            while ed.s.undo(view) {}
            assert_eq!(ed.s.doc_of(view).unwrap().buffer.text().as_ref(), first, "undo of everything on {text:?} as {lang}");
        }
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

/// Keys of the default key files run commands that exist, with arguments they take.
#[test]
fn every_binding_and_menu_entry_names_a_command() {
    use notebrace_engine::config::Platform;
    use notebrace_engine::config::keys::{self, KeyScheme};
    use notebrace_engine::menu::{self, Entry};
    let ed = Ed::new("a|");
    let known = |id: &str| ed.s.registry.get(id).is_some();
    for scheme in KeyScheme::ALL {
        for b in [Platform::Mac, Platform::Linux].iter().flat_map(|platform| keys::defaults(*scheme, *platform)) {
            assert!(b.command.is_empty() || known(&b.command), "{}", b.command);
        }
    }
    fn walk(entries: &[Entry], f: &mut dyn FnMut(&menu::Item)) {
        for e in entries {
            match e {
                Entry::Item(i) => f(i),
                Entry::Sub(_, inner) => walk(inner, f),
                Entry::Line => {}
            }
        }
    }
    let mut missing = Vec::new();
    for m in menu::bar(&ed.s, true).into_iter().chain(menu::bar(&ed.s, false)) {
        walk(&m.entries, &mut |i| {
            if !known(i.command) {
                missing.push(i.command);
            }
        });
    }
    walk(&menu::text(&ed.s), &mut |i| assert!(known(i.command), "{}", i.command));
    walk(&menu::tab(&ed.s), &mut |i| assert!(known(i.command), "{}", i.command));
    assert!(missing.is_empty(), "{missing:?}");
    // Two commands never share an id.
    let mut ids: Vec<_> = ed.s.registry.all().iter().map(|c| c.id).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n);
}

#[test]
fn places_that_show_a_field_changed_follow_the_typing() {
    let mut ed = Ed::with("rust", "|");
    ed.run("text.insertSnippet", json!({"contents": "${1:name} ${1/(.*)/\\U$1/} ${2:x}"}));
    ed.is("«name|» NAME x");
    ed.type_("a").is("a| A x").type_("bc").is("abc| ABC x");
    ed.keys("backspace").is("ab| AB x").keys("tab").is("ab AB «x|»");
    ed.type_("y").is("ab AB y|");
    ed.cmd("edit.undo").cmd("edit.undo").cmd("edit.undo");
    assert!(!ed.text().contains("AB"), "{}", ed.text());
    ed.cmd("edit.undo").cmd("edit.undo");
    assert_eq!(ed.text(), "");
    // Also one that has nothing in it yet.
    ed.run("text.insertSnippet", json!({"contents": "$1=${1/(.*)/\\U$1/}"})).type_("a").is("a|=A").type_("b").is("ab|=AB");
}

#[test]
fn completion_goes_by_pages() {
    let words: String = (0..40).map(|i| format!("word{i:02} ")).collect();
    let mut ed = Ed::with("rust", &format!("{words}\n|"));
    ed.type_("wor").cmd("tools.suggest").keys("pagedown");
    assert_eq!(ed.s.completion.as_ref().unwrap().selected, 10);
    ed.keys("down pagedown pagedown pagedown pagedown");
    let c = ed.s.completion.as_ref().unwrap();
    assert_eq!(c.selected, c.shown.len() - 1);
    ed.keys("pageup");
    assert_eq!(ed.s.completion.as_ref().unwrap().selected, ed.s.completion.as_ref().unwrap().shown.len() - 11);
}

#[test]
fn a_line_of_megabytes_keeps_the_next_one_right() {
    let tokens = |text: &str, line: usize| {
        let mut ed = Ed::with("rust", text);
        let id = ed.s.current().unwrap().0.id;
        let (_, doc) = ed.s.pair_mut(id).unwrap();
        while !doc.highlight_to(line + 1) {}
        doc.highlighter.tokens(line).to_vec()
    };
    let long = format!("let s = \"{}\nlet x = 1;\n|", "word ".repeat(120_000));
    assert!(tokens(&long, 0).last().unwrap().end <= 512 * 1024);
    assert_eq!(tokens(&long, 1), tokens("let x = 1;\n|", 0));
}
