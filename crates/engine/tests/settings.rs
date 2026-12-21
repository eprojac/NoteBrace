//! The user's own files: settings take effect at once, and what cannot be used is told about.
#![allow(clippy::unwrap_used)]
mod common;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use common::Ed;
use notebrace_engine::files::canonical;
use notebrace_engine::{Request, prefs};
use serde_json::json;

/// The user's folder is one for the whole program, so these tests take turns.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    common::home();
    let user = prefs::folder("");
    let _ = std::fs::remove_dir_all(&user);
    std::fs::create_dir_all(&user).unwrap();
    turn
}

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn file(dir: &tempfile::TempDir, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
    let path = canonical(dir.path()).unwrap().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn indentation_settings_reach_open_files() {
    let _turn = alone();
    let mut ed = Ed::new("|a");
    ed.set("indent_from_file", json!(false)).set("indent_width", json!(2)).set("indent_with_spaces", json!(true));
    ed.keys("tab").is("  |a");
    ed.set("indent_with_spaces", json!(false)).keys("tab").is("  \t|a");
}

#[test]
fn a_chosen_indentation_stays() {
    let _turn = alone();
    let mut ed = Ed::new("|a");
    ed.run("view.indentation", json!({"tabs": false, "width": 3})).set("text_size", json!(20.0));
    ed.keys("tab").is("   |a");
}

#[test]
fn marks_of_changes_go_and_come() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "one\ntwo\n");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path})).type_("x");
    ed.wait(|s| !s.current().unwrap().1.hunks.is_empty());
    ed.set("change_marks", json!(false));
    assert!(ed.s.current().unwrap().1.hunks.is_empty());
    ed.set("change_marks", json!(true)).wait(|s| !s.current().unwrap().1.hunks.is_empty());
}

#[test]
fn excluded_files_leave_the_list_at_once() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    file(&dir, "a.txt", "");
    file(&dir, "b.log", "");
    let mut ed = Ed::empty();
    ed.s.open_folder(dir.path(), false).unwrap();
    let count = |s: &notebrace_engine::Session| s.bg.index.as_ref().filter(|i| i.is_done()).map_or(0, |i| i.files().len());
    ed.wait(|s| count(s) == 2);
    ed.set("hidden_files", json!(["*.log"])).wait(|s| count(s) == 1);
}

#[test]
fn languages_by_the_end_of_the_name() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let (tpl, conf) = (file(&dir, "page.tpl", "<b>"), file(&dir, "Site.Conf", "a=1"));
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": tpl}));
    let key = |ed: &Ed| ed.s.current().unwrap().1.language().key.clone();
    assert_ne!(key(&ed), "html");
    ed.run("view.language", json!({"language": "html"}));
    let menu = format!("{:?}", notebrace_engine::menu::bar(&ed.s, true));
    assert!(menu.contains("Open Every .tpl File as HTML"), "the menu offers it");
    ed.cmd("view.languageForEnding");
    // It is in the user's file and holds for the next start, and for a name in capitals.
    let mut next = Ed::empty();
    next.run("file.open", json!({"path": tpl}));
    assert_eq!(key(&next), "html");
    next.run("file.open", json!({"path": conf}));
    next.run("view.languageForEnding", json!({"extension": "conf", "language": "toml"}));
    assert_eq!(key(&next), "toml", "the open file follows");
    assert!(next.s.settings().language_by_ending.contains_key("tpl"), "the other one is kept");
}

#[test]
fn mistakes_in_the_users_files_are_told_with_the_file() {
    let _turn = alone();
    let rust = notebrace_engine::syntax::registry().by_key("rust").unwrap();
    put(&prefs::language_file(rust), r#"{"indent_width": 7}"#);
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.rs", "fn a() {}");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    assert_eq!(ed.s.current().unwrap().1.settings.indent_width, 7);
    // A file half written keeps what was in force.
    put(&prefs::language_file(rust), r#"{"indent_width": 8"#);
    ed.s.reload_prefs();
    assert_eq!(ed.s.current().unwrap().1.settings.indent_width, 7);
    assert!(ed.s.prefs.problems.iter().any(|p| p.contains("rust.json")), "{:?}", ed.s.prefs.problems);
    put(&prefs::language_file(rust), r#"{"tab_sise": 8, "indent_width": 9}"#);
    ed.s.reload_prefs();
    assert_eq!(ed.s.current().unwrap().1.settings.indent_width, 9);
    assert!(ed.s.prefs.problems.iter().any(|p| p.contains("rust.json") && p.contains("tab_sise")), "{:?}", ed.s.prefs.problems);
    let wrong = json!({
        "check_spelling": true,
        "spelling_language": "xx_YY",
        "language_by_ending": {"q": "nothing"},
        "language_server_commands": {"nowhere": "x", "rust": "y"},
    });
    put(&prefs::settings_file(), &wrong.to_string());
    ed.s.reload_prefs();
    for word in ["xx_YY", "\"nothing\"", "\"nowhere\""] {
        assert!(ed.s.prefs.problems.iter().any(|p| p.contains(word)), "{word}: {:?}", ed.s.prefs.problems);
    }
    assert!(!ed.s.prefs.problems.iter().any(|p| p.contains("\"rust\"")), "{:?}", ed.s.prefs.problems);
}

#[test]
fn own_entries_and_macros_are_in_the_palette() {
    let _turn = alone();
    let entries = r#"[
        {"title": "Wide Tabs", "run": "view.indentation", "with": {"width": 8}},
        {"title": "Nowhere", "run": "no.such"},
        {"run": "file.new"},
    ]"#;
    put(&prefs::palette_file(), entries);
    let mut ed = Ed::new("a|");
    assert!(ed.s.prefs.problems.iter().any(|p| p.contains("palette.json") && p.contains("entry 3")), "{:?}", ed.s.prefs.problems);
    ed.s.macros.steps = vec![("text.insert".into(), json!({"characters": "b"}))];
    ed.run("tools.saveMacro", json!({"name": "add b"}));
    ed.cmd("tools.commands");
    let labels: Vec<String> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect();
    assert!(labels.iter().any(|l| l == "Wide Tabs") && labels.iter().any(|l| l == "Macro: add b"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "Nowhere"));
    ed.s.palette_cancel();
    ed.run("macro", json!({"name": "add b"})).is("ab|");
    assert!(format!("{:?}", notebrace_engine::menu::bar(&ed.s, true)).contains("Saved Macros"));
}

#[test]
fn a_file_tells_what_is_special_about_it() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let mut ed = Ed::empty();
    let mut says = |name: &str, bytes: &[u8]| {
        let path = file(&dir, name, bytes);
        ed.messages();
        ed.run("file.open", json!({"path": path}));
        ed.messages().join("\n")
    };
    assert!(says("mixed.txt", b"a\r\nb\nc\r\n").contains("mixed line endings"));
    assert_eq!(says("plain.txt", b"a\nb\n"), "");
}

#[test]
fn text_that_is_not_unicode_takes_the_encoding_of_the_settings() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "old.txt", b"na\xefve caf\xe9\n");
    let mut ed = Ed::empty();
    ed.s.set_for_user("older_file_encoding", &json!("ISO-8859-15")).unwrap();
    ed.run("file.open", json!({"path": path}));
    let doc = ed.s.current().unwrap().1;
    assert_eq!(doc.encoding.name(), "Western (ISO 8859-15)");
    assert_eq!(ed.text(), "na\u{ef}ve caf\u{e9}\n");
}

#[test]
fn a_build_picked_by_hand_runs_where_it_does_not_fit() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", "");
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    ed.s.project.builds = vec![serde_json::from_value(json!({"name": "Other", "shell": "echo it runs", "selector": "source.python"})).unwrap()];
    ed.run("tools.build", json!({"name": "Other"})).wait(|s| s.bg.build.is_none());
    assert!(ed.s.output_text().contains("it runs"), "{}", ed.s.output_text());
}

#[test]
fn settings_are_switched_for_this_window() {
    let _turn = alone();
    let mut ed = Ed::new("|");
    let on = ed.s.settings().line_numbers;
    ed.run("settings.switch", json!({"name": "line_numbers"}));
    assert_eq!(ed.s.settings().line_numbers, !on);
    assert!(ed.s.run("settings.switch", &json!({"name": "indent_width"})).is_err());
    assert!(ed.s.run("settings.set", &json!({"name": "wrap_lines", "value": "off", "window": true})).is_err(), "only true, false and auto");
    assert!(!prefs::settings_file().exists());
}

#[test]
fn a_tab_leaves_with_its_text() {
    let _turn = alone();
    let mut ed = Ed::new("one|");
    ed.type_(" two").cmd("tab.toNewWindow");
    assert!(ed.s.active_view().is_none());
    let moved = ed.s.requests.iter().find_map(|r| match r {
        Request::TabToNewWindow(moved) => Some(moved.0.clone()),
        _ => None,
    });
    let mut other = Ed::empty();
    other.s.restore_saved((*moved.unwrap()).clone());
    other.is("one two|");
    assert!(other.s.current().unwrap().1.is_dirty());
    other.cmd("edit.undo");
    assert!(!other.text().contains("two"), "undo went along: {}", other.text());
}

#[test]
fn ctrl_tab_goes_back_in_the_order_of_use() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let mut ed = Ed::empty();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        let path = file(&dir, name, name);
        ed.run("file.open", json!({"path": path}));
    }
    let front = |ed: &Ed| ed.s.current().unwrap().1.title();
    ed.run("tab.recent", json!({"forward": true}));
    assert_eq!(front(&ed), "c.txt");
    ed.run("tab.recent", json!({"forward": true}));
    assert_eq!(front(&ed), "b.txt", "while the key is held it goes further back");
    ed.s.end_walk();
    ed.run("tab.recent", json!({"forward": true}));
    assert_eq!(front(&ed), "d.txt", "then the last one is the first again");
}

#[test]
fn a_file_for_one_language_says_how_it_is_indented() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    put(&prefs::folder("languages").join("python.json"), r#"{"indent_width": 2, "indent_with_spaces": true}"#);
    put(&prefs::folder("languages").join("go.json"), r#"{"indent_width": 3}"#);
    put(&prefs::folder("languages").join("javascript.json"), r#"{"indent_width": 2, "indent_with_spaces": true}"#);
    let mut ed = Ed::empty();
    let mut tab = |name: &str| {
        ed.run("file.open", json!({"path": file(&dir, name, "x = 1\n")})).keys("tab");
        ed.text()
    };
    assert_eq!(tab("a.py"), "  x = 1\n");
    assert_eq!(tab("a.go"), "\tx = 1\n", "its own tabs, as wide as the file says");
    assert_eq!(tab("a.rs"), "    x = 1\n", "how the language is usually indented");
    // A text that gets its language with its name, by Save As or by Rename.
    let mut ed = Ed::empty();
    let path = canonical(dir.path()).unwrap();
    ed.cmd("file.new").run("file.saveAs", json!({"path": path.join("n.js")})).keys("tab");
    assert_eq!(ed.text(), "  ");
    ed.cmd("file.new").run("file.saveAs", json!({"path": path.join("n.py")})).keys("tab");
    assert_eq!(ed.text(), "  ");
    ed.run("file.open", json!({"path": file(&dir, "r.txt", "x\n")})).run("file.rename", json!({"to": "r.js"})).keys("tab");
    assert_eq!(ed.text(), "  x\n");
}

#[test]
fn a_macro_written_by_hand_stays_where_it_is() {
    let _turn = alone();
    let path = prefs::folder("macros").join("Bang-Line.json");
    put(&path, "// my macro\n[[\"text.insert\", {\"characters\": \"!\"}],]\n");
    let mut ed = Ed::new("a|");
    ed.run("macro", json!({"name": "Bang-Line"})).is("a!|");
    put(&path, "[[\"text.insert\", ");
    let wrong = ed.s.run("macro", &json!({"name": "Bang-Line"})).unwrap_err().to_string();
    assert!(wrong.contains("Bang-Line.json"), "{wrong}");
    assert!(path.exists());
    assert!(ed.s.run("macro", &json!({"name": "None"})).unwrap_err().to_string().contains("no macro"));
}

#[test]
fn a_mistake_in_the_settings_of_a_project_is_told() {
    let _turn = alone();
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "p.notebrace-project", r#"{"folders": [], "settings": {"indent_width": "x"}}"#);
    let mut ed = Ed::empty();
    let told = ed.s.run("project.open", &json!({"path": path})).unwrap_err().to_string();
    assert!(told.contains("p.notebrace-project") && told.contains("indent_width"), "{told}");
    assert_eq!(ed.s.project.file.as_ref(), Some(&path), "it is open all the same");
}

#[test]
fn the_settings_window_opens_on_a_page_and_makes_room() {
    let _turn = alone();
    let mut ed = Ed::new("a|");
    let views = ed.s.views.len();
    assert!(ed.s.run("settings.open", &json!({"page": "nothing"})).unwrap_err().to_string().contains("no page"));
    ed.run("settings.open", json!({"page": "indent"}));
    assert_eq!(ed.s.settings_window.as_ref().map(|w| w.page.as_str()), Some("indent"));
    ed.run("settings.open", json!({"find": "night"})).run("settings.set", json!({"name": "indent_width", "value": 3}));
    let window = ed.s.settings_window.as_ref().unwrap();
    assert_eq!((window.page.as_str(), window.query.as_str()), ("indent", "night"), "it stays open, and where it was");
    let sample = ed.s.sample_for("indent_width").unwrap();
    assert_eq!(ed.s.doc_of(sample).unwrap().indent.width, 3, "the sample follows the settings");
    assert!(ed.s.dirty_docs().is_empty() && ed.s.tabs().count() == 1);

    // What closes a tab closes only the window in front of it. Everything else goes ahead.
    ed.cmd("file.close");
    assert!(ed.s.settings_window.is_none() && ed.s.tabs().count() == 1);
    assert_eq!(ed.s.views.len(), views, "the samples are gone");
    ed.cmd("settings.open").run("text.insert", json!({"characters": "b"})).is("ab|");
    assert!(ed.s.settings_window.is_none());
}

#[test]
fn samples_show_what_each_setting_does() {
    let _turn = alone();
    let mut ed = Ed::empty();
    assert_eq!(ed.s.sample_for("minimap"), None);
    ed.cmd("settings.open");
    let mut shown = |setting: &str| {
        let view = ed.s.sample_for(setting).unwrap();
        let (view, doc) = ed.s.pair(view).unwrap();
        (doc.language().key.clone(), doc.buffer.slice(view.sels.newest().range()), doc.buffer.slice(0..view.sels.newest().head))
    };
    assert_eq!(shown("mark_same_text").1, "sum");
    assert!(shown("visible_blanks").1.contains("\tsum += "));
    assert!(shown("minimap").2.ends_with("discount("), "beside a bracket");
    let (language, _, before) = shown("mark_tags");
    assert!(language == "html" && before.ends_with("<u"));
}

#[test]
fn a_setting_goes_back_to_the_default() {
    let _turn = alone();
    let mut ed = Ed::empty();
    put(&prefs::settings_file(), "{\n  // mine\n  \"text_size\": 20,\n  \"tab_bar\": false,\n}\n");
    put(&prefs::folder("languages").join("python.json"), r#"{"indent_width": 2}"#);
    ed.cmd("settings.reload").run("settings.set", json!({"name": "tab_bar", "value": true, "window": true}));
    let voices = ed.s.voices("tab_bar");
    assert_eq!((voices.yours, voices.window, voices.project), (Some(json!(false)), Some(json!(true)), None));
    assert_eq!(ed.s.voices("indent_width").languages, ["Python"]);

    ed.run("settings.reset", json!({"name": "tab_bar"})).run("settings.reset", json!({"name": "minimap"}));
    assert!(ed.s.settings().tab_bar && ed.s.voices("tab_bar") == Default::default());
    assert_eq!(std::fs::read_to_string(prefs::settings_file()).unwrap(), "{\n  // mine\n  \"text_size\": 20,\n}\n");
    assert!(ed.s.run("settings.reset", &json!({"name": "nothing"})).is_err());
}
