//! Pictures of the window in its main states. They are only looked at by people; the test is that
//! drawing them works.
mod common;

use common::Win;
use egui::{Event, pos2, vec2};
use serde_json::json;

const CODE: &str = include_str!("../../text/src/columns.rs");
const TS: &str = include_str!("data/sample.ts");
const MD: &str = include_str!("data/sample.md");

fn sample() -> Win {
    let mut w = Win::sized(vec2(1280.0, 800.0), 2.0);
    w.ui().title_inset = 78.0;
    let mut w = w.with_files(&[
        ("src/columns.rs", CODE),
        ("src/app.ts", TS),
        ("README.md", MD),
        ("src/ui/button.tsx", "export const A = 1;\n"),
        ("package.json", "{\n  \"name\": \"sample\",\n  \"private\": true\n}\n"),
        ("docs/notes.md", "# Notes\n"),
    ]);
    let root = w.root.clone();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&root)
            .output();
        // Without Git the changes are those since the file was saved; on Windows it is often missing.
        assert!(done.is_ok() || cfg!(windows), "{done:?}");
    };
    git(&["init"]);
    git(&["add", "."]);
    git(&["commit", "-m", "first"]);
    w.s().open_folders.insert(root.join("src"));
    w.open("README.md");
    w.open("src/app.ts");
    w.open("src/columns.rs");
    w
}

#[test]
fn main_window() {
    let mut w = sample();
    w.shot("empty-caret");
    w.run("go.line", json!({"line": 14}));
    w.run("text.insert", json!({"characters": "    let wide = 2; // changed\n"}));
    w.run("go.line", json!({"line": 13}));
    w.run("select.word", json!({}));
    w.run("select.addNext", json!({}));
    std::thread::sleep(std::time::Duration::from_millis(400));
    w.steps(4);
    w.shot("code");
    w.run("view.theme", json!({"id": "clay-light", "preview": true}));
    w.shot("light");
}

#[test]
fn lists_and_panels() {
    let mut w = sample();
    w.press(if common::MAC { "super+shift+p" } else { "ctrl+shift+p" });
    w.type_("fold");
    w.shot("palette-commands");
    w.press("escape");
    w.press(if common::MAC { "super+p" } else { "ctrl+p" });
    w.type_("ap");
    w.shot("palette-files");
    w.press("escape");
    w.run("find.show", json!({"panel": "replace"}));
    w.type_("column");
    w.shot("replace");
    w.run("find.show", json!({"panel": "files"}));
    w.press("enter");
    w.until("the search ends", |s| !s.bg.is_searching());
    w.shot("find-in-files");
    w.run("view.closePanel", json!({}));
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.open("src/app.ts");
    w.shot("two-columns");
    w.s().ask(notebrace_engine::Request::About);
    w.steps(3);
    w.shot("about");
}

#[test]
fn empty_window() {
    let mut w = Win::sized(vec2(1000.0, 640.0), 2.0);
    w.shot("empty");
    w.ui().in_window_menu = true;
    w.steps(2);
    w.h.input_mut().events.push(Event::PointerMoved(pos2(20.0, 12.0)));
    w.click(pos2(20.0, 12.0));
    w.shot("menu");
}

#[test]
fn changes_problems_and_output() {
    let mut w = sample();
    w.run("go.line", json!({"line": 7}));
    w.run("lines.delete", json!({}));
    w.run("text.insert", json!({"characters": "    let tab = 1;\n    let more = 2;\n"}));
    w.until("the changes are known", |s| s.current().is_ok_and(|(_, d)| !d.hunks.is_empty()));
    w.run("diff.toggleHunk", json!({"line": 6}));
    w.shot("hunk");
    let root = w.root.clone();
    let text = format!("compiling\n{}:15:9: error: something is wrong here\ndone\n", root.join("src/columns.rs").display());
    std::fs::write(root.join("built.txt"), text).unwrap();
    let show = if cfg!(windows) { "type" } else { "cat" };
    w.s().project.builds = vec![
        serde_json::from_value(
            json!({"name": "Check", "shell": format!("{show} \"{}\"", root.join("built.txt").display()), "problem_pattern": "^(.+?):(\\d+):(\\d+): (.*)$"}),
        )
        .unwrap(),
    ];
    w.run("tools.build", json!({}));
    w.until("the build ends", |s| s.bg.build.is_none() && !s.bg.problems.is_empty());
    w.shot("output");
    w.run("view.closePanel", json!({}));
    w.run("view.focusMode", json!({}));
    w.shot("focus");
}

#[test]
fn wrapped_and_marked() {
    let mut w = sample();
    let long = "A long line of prose that goes on and on until it has to be wrapped at the edge of the window, because nobody wants to scroll to the side to read a sentense. ".repeat(4);
    std::fs::write(w.root.join("long.md"), format!("# Title\n\n{long}\n\n- one\n    - {long}\n\n\tTabbed   text\n中文字 and 🍋 emoji é\n")).unwrap();
    w.open("long.md");
    w.set("visible_blanks", json!("always"));
    w.set("check_spelling", json!(true));
    w.set("column_guides", json!([80]));
    w.run("go.line", json!({"line": 3, "column": 130}));
    w.shot("wrap");
}

#[test]
fn definitions_and_questions() {
    let mut w = sample();
    w.until("symbols are read", |s| s.bg.symbols.progress().0 > 0 && s.bg.symbols.progress().0 == s.bg.symbols.progress().1);
    let p = w.ui().place_of(17, 20.0).unwrap();
    w.hover(p);
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.steps(1);
    }
    w.shot("definition");
    w.type_("x");
    w.run("file.close", json!({}));
    w.shot("question");
    w.press("escape");
    w.run("file.rename", json!({}));
    w.shot("prompt");
    w.press("escape");
    w.set("side_bar", json!(false));
    w.run("tab.secondView", json!({}));
    w.run("go.symbol", json!({}));
    w.shot("symbols");
}
