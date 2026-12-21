//! The commands that open and change the user's own files, and what a window alone can have otherwise.
mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};

use common::{Ed, folder};
use notebrace_engine::config::Platform;
use notebrace_engine::syntax::{Scope, Token, registry};
use notebrace_engine::{DocKind, Request, prefs, spell};
use serde_json::json;

/// The user's folder is one for the whole program, so these tests take turns with it.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    common::home();
    let _ = std::fs::remove_dir_all(prefs::folder(""));
    std::fs::create_dir_all(prefs::folder("")).unwrap();
    turn
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn the_users_files_open_beside_the_defaults_with_something_to_start_from() {
    let _turn = alone();
    let rust = registry().by_name("rust").unwrap();
    for (command, left, file, start) in [
        ("settings.text", "Default settings", prefs::settings_file(), "{\n\t|\n}"),
        ("settings.keys", "Default key bindings", prefs::keys_file(Platform::Mac), "[\n\t|\n]"),
        ("settings.language", "Default settings", prefs::language_file(rust), "{\n\t|\n}"),
    ] {
        let mut ed = Ed::with("rust", "fn a() {}|");
        let code = ed.view();
        // Asked for once more, both are still in sight, and the keyboard is in the user's own.
        for _ in 0..2 {
            ed.s.activate(code);
            ed.cmd(command);
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let shown: Vec<String> = ed.s.groups[0].shown.iter().map(|v| ed.s.doc_of(*v).unwrap().title()).collect();
            assert_eq!(shown, [left.to_owned(), name], "{command}");
            assert_eq!(ed.s.current().unwrap().1.path.as_deref(), Some(file.as_path()), "{command}");
            assert!(ed.marked().starts_with("// ") && ed.marked().contains(start), "{command}: {}", ed.marked());
        }
        assert!(!file.exists(), "{command}: nothing is written before it is saved");
        ed.cmd("file.save");
        assert!(file.exists() && ed.s.prefs.problems.is_empty(), "{command}: {:?}", ed.s.prefs.problems);
    }
    // One that has something in it opens as it is.
    std::fs::write(prefs::settings_file(), "{\"text_size\": 20}").unwrap();
    assert_eq!(Ed::empty().cmd("settings.text").text(), "{\"text_size\": 20}");
    // The own entries of the list of commands have a file of their own.
    let mut ed = Ed::empty();
    ed.cmd("settings.palette");
    assert!(ed.text().contains("Wide Tabs") && ed.s.current().unwrap().1.path == Some(prefs::palette_file()));
}

#[test]
fn own_entries_are_read_for_this_system_and_mistakes_are_told() {
    let _turn = alone();
    let here = [(Platform::Mac, "macOS"), (Platform::Windows, "Windows"), (Platform::Linux, "Linux")];
    let entry = |(_, name)| json!({"title": format!("On {name}"), "run": "file.new", "platform": name});
    std::fs::write(prefs::palette_file(), json!(here.map(entry)).to_string()).unwrap();
    let mut ed = Ed::empty();
    for (platform, name) in here {
        ed.s.prefs.platform = platform;
        ed.cmd("settings.reload");
        let titles: Vec<&str> = ed.s.prefs.entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(titles, [format!("On {name}")]);
    }
    ed.messages();
    for (text, problem, kept) in [
        ("{\"title\": \"A\"}", "it must be a list in [ ]", 1),
        ("[ oh", "palette.json: ", 1),
        ("[{\"title\": \"\", \"run\": \"file.new\"}]", "entry 1 needs a \"title\" and a \"run\"", 0),
        ("// nothing yet\n", "", 0),
    ] {
        std::fs::write(prefs::palette_file(), "[{\"title\": \"Mine\", \"run\": \"file.new\", \"with\": {\"text\": \"x\"}}]").unwrap();
        ed.cmd("settings.reload").messages();
        std::fs::write(prefs::palette_file(), text).unwrap();
        let told = ed.cmd("settings.reload").messages().concat();
        assert!(told.contains(problem) && told.is_empty() == problem.is_empty(), "{text}: {told}");
        assert_eq!(ed.s.prefs.entries.len(), kept, "{text}: a broken file does not take away what there was");
    }
}

#[test]
fn settings_that_lead_nowhere_are_told() {
    let _turn = alone();
    let mut ed = Ed::empty();
    for (command, args, why) in [
        ("settings.set", json!({"name": "no_such", "value": 1}), "there is no setting `no_such`"),
        ("settings.set", json!({"name": "text_size"}), "`value` is required"),
        ("settings.set", json!({"name": "text_size", "value": "big"}), "text_size"),
        ("settings.switch", json!({"name": "text_size"}), "on or off"),
        ("settings.reset", json!({"name": "no_such"}), "there is no setting `no_such`"),
        ("view.theme", json!({"id": "no such scheme"}), "there is no colour scheme `no such scheme`"),
        ("view.language", json!({"language": "Klingon"}), "nothing"),
    ] {
        if command == "view.language" {
            assert_eq!(ed.refused(command, args), "no file is open");
            continue;
        }
        assert!(ed.refused(command, args).contains(why), "{command}: {why}");
    }
    for (file, text, problem) in [
        (prefs::settings_file(), "{\"language_by_ending\": {\"tpl\": \"klingon\"}}", "no language called \"klingon\" for .tpl"),
        (
            prefs::settings_file(),
            "{\"language_server_commands\": {\"klingon\": \"k\"}}",
            "\"language_server_commands\": there is no language called \"klingon\"",
        ),
        (prefs::settings_file(), "{ oh", "settings.json: "),
        (prefs::language_file(registry().by_name("rust").unwrap()), "{ oh", "rust.json: "),
        (prefs::keys_file(Platform::Mac), "{}", "keys: "),
    ] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        ed.messages();
        let told = ed.cmd("settings.reload").messages().concat();
        assert!(told.contains(problem), "{problem}: {told}");
        std::fs::remove_file(file).unwrap();
    }
    // Another window, or another editor, wrote to the file.
    ed.s.watch();
    let looks = std::cell::Cell::new(0_usize);
    ed.wait(|s| {
        // The first time may be before the thread that watches has looked at the file at all.
        let look = looks.replace(looks.get() + 1);
        if look.is_multiple_of(100) {
            std::fs::write(prefs::settings_file(), format!("{{\"indent_width\": 7}}{}", "\n".repeat(look))).unwrap();
        }
        s.settings().indent_width == 7
    });
}

#[test]
fn a_file_for_own_snippets_is_made_once() {
    let _turn = alone();
    for (command, file) in [("tools.newSnippet", "snippets/my snippets.json"), ("tools.newBuild", "builds/my build.json")] {
        let mut ed = Ed::empty();
        ed.cmd(command);
        assert!(ed.text().starts_with("{\n\t") && ed.s.current().unwrap().1.is_dirty(), "{command}");
        ed.cmd("file.save");
        assert_eq!(
            (ed.s.prefs.problems.as_slice(), read(&prefs::folder(file)).replace("\r\n", "\n") == ed.text()),
            (&[] as &[String], true),
            "{command}"
        );
        std::fs::write(prefs::folder(file), "{}").unwrap();
        assert_eq!(Ed::empty().cmd(command).text(), "{}", "{command}: what is there stays");
        std::fs::remove_file(prefs::folder(file)).unwrap();
    }
}

#[test]
fn a_word_is_right_for_good_or_for_this_window() {
    let _turn = alone();
    let mut ed = Ed::empty();
    for word in ["kerbstone", "kerbstone", "tumbler"] {
        ed.run("spelling.add", json!({"word": word}));
    }
    ed.run("spelling.add", json!({"word": "qwrk", "window": true}));
    assert_eq!(ed.s.settings().spelling_additions, ["kerbstone", "tumbler"]);
    assert_eq!(ed.s.settings().spelling_passes, ["qwrk"]);
    let next = Ed::empty();
    assert_eq!((next.s.settings().spelling_additions.len(), next.s.settings().spelling_passes.len()), (2, 0));
}

#[test]
fn words_are_checked_where_people_write_to_people() {
    let _turn = alone();
    let rust = registry().by_name("rust").unwrap();
    let plain = notebrace_engine::syntax::LangId::PLAIN;
    let wrong = |line: &str, scope: Scope, lang, prose: bool| -> Vec<String> {
        let tokens = [Token { start: 0, end: line.len() as u32, scope }];
        let known = |word: &str| word == "kerbstone";
        spell::check_line(line, &tokens, lang, prose, "en_US", &known).into_iter().map(|r| line[r].to_owned()).collect()
    };
    let line = "teh kerbstone speling of fooBar x1y my_nme is rigth";
    for (scope, lang, prose, found) in [
        (Scope::Text, plain, true, vec!["teh", "speling", "rigth"]),
        (Scope::Comment, rust, false, vec!["teh", "speling", "rigth"]),
        (Scope::String, rust, true, vec!["teh", "speling", "rigth"]),
        (Scope::String, rust, false, vec![]),
        (Scope::Keyword, rust, true, vec![]),
    ] {
        assert_eq!(wrong(line, scope, lang, prose), found, "{scope:?} {prose}");
    }
    assert!(wrong(&"teh ".repeat(1001), Scope::Text, plain, true).is_empty(), "a line nobody wrote by hand");
}

#[test]
fn own_dictionaries_are_offered_and_a_missing_one_is_told() {
    let _turn = alone();
    let own = prefs::folder("Dictionaries");
    std::fs::create_dir_all(&own).unwrap();
    for name in ["xx_XX.dic", "xx_XX.aff", "en_GB.dic", "read me.txt"] {
        std::fs::write(own.join(name), "0\n").unwrap();
    }
    let tags: Vec<String> = spell::dictionaries("yy_YY").into_iter().map(|(tag, _)| tag).collect();
    assert_eq!(tags[..4], ["en_US", "en_GB", "en_CA", "en_AU"]);
    let count = |tag: &str| tags.iter().filter(|t| *t == tag).count();
    assert_eq!([count("en_GB"), count("xx_XX"), count("yy_YY"), count("read me")], [1, 1, 1, 0], "{tags:?}");
    assert_eq!(spell::problem("en_US"), None);
    let problem = spell::problem("yy_YY").unwrap();
    assert!(problem.contains("there is no dictionary \"yy_YY\"") && problem.contains("yy_YY.aff"), "{problem}");
    // With the check on, the window says it as well.
    let mut ed = Ed::empty();
    ed.run("settings.set", json!({"name": "spelling_language", "value": "yy_YY"})).messages();
    let told = ed.run("settings.set", json!({"name": "check_spelling", "value": true})).messages().concat();
    assert!(told.contains("yy_YY"), "{told}");
}

#[test]
fn a_project_is_saved_changed_and_closed() {
    let _turn = alone();
    let (_dir, root) = folder(&[("src/a.txt", "a"), ("elsewhere/b.txt", "b")]);
    let mut ed = Ed::empty();
    assert_eq!((ed.refused("project.close", json!({})), ed.s.project.name()), ("no folder is open".into(), None));
    ed.run("file.openFolder", json!({"path": root.join("src")}));
    assert_eq!((ed.s.title().as_str(), ed.refused("project.edit", json!({}))), ("src", "the project is not saved in a file".into()));
    // Its file gets the usual ending, and folders outside of its own one keep their whole path.
    std::fs::create_dir(root.join("projects")).unwrap();
    ed.run("project.save", json!({"path": root.join("projects/mine")}));
    let file = root.join("projects/mine.notebrace-project");
    assert!(read(&file).contains(&json!(root.join("src")).to_string()), "{}", read(&file));
    ed.cmd("project.edit");
    assert_eq!((ed.s.current().unwrap().1.path.as_deref(), ed.s.title()), (Some(file.as_path()), "mine.notebrace-project \u{2014} mine".into()));
    // Saving its file opens it again, and says what is wrong in it.
    for (text, problem, folders) in [
        ("{\"folders\": [{\"path\": \"../src\", \"name\": \"Source\"}, {\"path\": \"/\"}]}", "", 2),
        ("{ oh", "mine.notebrace-project", 2),
        ("{\"folders\": [{\"path\": \"../src\", \"name\": \"Source\"}], \"settings\": {\"text_size\": \"big\"}}", "text_size", 1),
    ] {
        ed.cmd("select.all").run("text.insert", json!({"characters": text})).messages();
        let told = ed.cmd("file.save").messages();
        assert_eq!(ed.s.project.folders.len(), folders, "{text}");
        assert_eq!(told.iter().any(|m| !problem.is_empty() && m.contains(problem)), !problem.is_empty(), "{text}: {told:?}");
    }
    let labels: Vec<String> = ed.s.project.folders.iter().map(|f| f.label()).collect();
    assert_eq!(labels, ["Source"]);
    assert_eq!(notebrace_engine::project::Folder::new("/".into()).label(), "/", "the top folder has no name of its own");
    // The same when another program writes to it.
    ed.messages();
    std::fs::write(&file, "[]").unwrap();
    ed.wait(|s| s.requests.iter().any(|r| matches!(r, Request::Message { text, bad: true } if text.contains("mine.notebrace-project"))));
    ed.cmd("project.close");
    assert!(ed.s.project.folders.is_empty() && ed.s.project.file.is_none());
}

#[test]
fn the_view_menu_switches_for_this_window() {
    let _turn = alone();
    let (_dir, root) = folder(&[("a.txt", "some words"), ("noending", "x"), ("b.tpl", "<p>")]);
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": root.join("a.txt")})).run("file.openFolder", json!({"path": root}));
    // Lines wrap as the settings say until the menu says otherwise.
    for (setting, wraps) in [(json!(true), true), (json!(false), false), (json!("auto"), true)] {
        ed.set("wrap_lines", setting.clone());
        let view = ed.view();
        assert_eq!(ed.s.wrap_columns(view).is_some(), wraps, "{setting}");
        ed.cmd("view.wrap");
        assert_eq!(ed.s.wrap_columns(view).is_some(), !wraps, "{setting}");
        assert_eq!(ed.s.view(view).unwrap().wrap, Some(!wraps));
        ed.cmd("view.wrap");
        assert_eq!(ed.s.wrap_columns(view).is_some(), wraps, "{setting}");
    }
    ed.set("wrap_column", json!(30)).run("view.wrap", json!({"on": true}));
    assert_eq!(ed.s.wrap_columns(ed.view()), Some(30));
    // What is asked to show in the side bar brings the side bar along.
    for command in ["view.revealInSideBar", "view.focusSideBar"] {
        ed.set("side_bar", json!(false)).cmd(command);
        assert!(ed.s.settings().side_bar, "{command}");
    }
    assert!(ed.asked().contains(&Request::RevealInSideBar(root.join("a.txt"))));
    // Every file of a kind opens in the language of the one in front, or in one that is named.
    ed.run("file.open", json!({"path": root.join("noending")}));
    assert_eq!(ed.refused("view.languageForEnding", json!({})), "this file's name has no ending");
    ed.run("file.open", json!({"path": root.join("b.tpl")})).run("view.language", json!({"language": "xml"})).cmd("view.languageForEnding");
    assert_eq!(ed.s.settings().language_by_ending.get("tpl").map(String::as_str), Some("xml"));
    ed.run("view.languageForEnding", json!({"language": "html"}));
    assert_eq!(ed.s.current().unwrap().1.language().key, "html");
    assert!(ed.refused("view.languageForEnding", json!({"language": "klingon"})).contains("no language `klingon`"));
    // Schemes can be tried on, chosen for good, or follow the system.
    ed.run("view.theme", json!({"id": "clay-dark", "preview": true}));
    assert!(ed.s.prefs.user.get("theme").is_none() && ed.s.prefs.window.contains_key("theme"));
    ed.run("view.theme", json!({"id": "auto"}));
    assert_eq!((ed.s.settings().theme.as_str(), ed.s.prefs.user.get("theme")), ("auto", Some(&json!("auto"))));
}

#[test]
fn indentation_is_worked_out_set_and_turned_into_the_other() {
    let _turn = alone();
    let mut ed = Ed::new("a\n  b\n    c|");
    ed.run("view.indentation", json!({"tabs": true, "width": 8})).messages();
    ed.run("view.indentation", json!({"detect": true}));
    let indent = ed.s.current().unwrap().1.indent;
    assert_eq!((indent.tabs, indent.width, ed.messages()), (false, 2, vec!["2 spaces".to_owned()]));
    ed.run("view.indentation", json!({"tabs": true, "convert": true})).is("a\n\tb\n\t\tc|");
    ed.run("view.indentation", json!({"tabs": false, "width": 4, "convert": true})).is("a\n    b\n        c|");
    for (tabs, width, label) in [(true, 8, "Tabs, 8 wide"), (false, 1, "1 space"), (false, 16, "16 spaces")] {
        ed.run("view.indentation", json!({"tabs": tabs, "width": width}));
        assert_eq!(ed.s.current().unwrap().1.indent.label(), label);
    }
}

#[test]
fn the_title_names_the_text_and_the_project() {
    let _turn = alone();
    let (_dir, root) = folder(&[("a.txt", "a")]);
    let mut ed = Ed::empty();
    assert_eq!(ed.s.title(), "NoteBrace");
    ed.cmd("file.new");
    assert_eq!(ed.s.title(), "untitled");
    let folder = root.file_name().unwrap().to_string_lossy().into_owned();
    ed.run("file.openFolder", json!({"path": root}));
    assert_eq!(ed.s.title(), format!("untitled \u{2014} {folder}"));
    ed.run("file.close", json!({"force": true}));
    assert_eq!(ed.s.title(), folder);
    let text = ed.s.new_doc(DocKind::File, "\n  first words of a text that goes on and on for long\n", notebrace_engine::syntax::LangId::PLAIN);
    assert_eq!(ed.s.docs[&text].title(), "first words of a text that goes on a");
}

#[test]
fn the_keys_are_those_of_the_chosen_scheme() {
    let _turn = alone();
    use notebrace_engine::config::keys::{KeyScheme, defaults};
    let mut ed = Ed::new("a|");
    for (word, scheme) in
        [("vscode", KeyScheme::VsCode), ("vim", KeyScheme::Vim), ("sublime", KeyScheme::Sublime), ("notebrace", KeyScheme::NoteBrace)]
    {
        ed.s.set_for_user("key_scheme", &json!(word)).unwrap();
        assert_eq!(ed.s.prefs.key_scheme, scheme);
        assert_eq!(ed.s.prefs.keymap.bindings(), defaults(scheme, ed.s.prefs.platform));
    }
    // The person's own come on top of them, and are counted.
    let file = prefs::keys_file(ed.s.prefs.platform);
    for (own, count) in [("[{\"keys\": \"f5\", \"run\": \"file.new\"}]", 1), ("[]", 0)] {
        std::fs::write(&file, own).unwrap();
        ed.s.reload_prefs();
        assert_eq!(ed.s.prefs.own_keys(), count);
    }
    std::fs::remove_file(file).unwrap();
    // One window can have others, until some are chosen for good in it.
    ed.set("key_scheme", json!("vim"));
    assert_eq!(ed.s.prefs.keymap.bindings(), defaults(KeyScheme::Vim, ed.s.prefs.platform));
    ed.s.set_for_user("key_scheme", &json!("notebrace")).unwrap();
    assert_eq!(ed.s.prefs.keymap.bindings(), defaults(KeyScheme::NoteBrace, ed.s.prefs.platform));
    // A project cannot choose what the keys of its reader do.
    ed.s.project.settings.insert("key_scheme".into(), json!("vim"));
    ed.s.reload_prefs();
    assert_eq!(ed.s.prefs.key_scheme, KeyScheme::NoteBrace);
}

#[test]
fn a_key_scheme_is_chosen_from_a_list_or_by_its_name() {
    let _turn = alone();
    use notebrace_engine::config::keys::KeyScheme;
    use notebrace_engine::palette::How;
    let mut ed = Ed::new("a|");
    ed.run("settings.keyScheme", json!({"scheme": "vim"}));
    assert_eq!(ed.s.prefs.key_scheme, KeyScheme::Vim);
    let told = |ed: &mut Ed| {
        ed.s.requests.drain(..).filter_map(|r| if let Request::Message { text, bad } = r { Some((text, bad)) } else { None }).next_back()
    };
    assert_eq!(told(&mut ed), Some(("Key scheme: Vim. Help > List of Keys shows what every key does.".into(), false)));
    assert_eq!(ed.refused("settings.keyScheme", json!({"scheme": "my own"})), "bad parameters: there is no key scheme `my own`");

    // The list starts at the one in use, with words about each.
    ed.cmd("settings.keyScheme");
    let list = ed.s.palette.as_ref().unwrap();
    assert_eq!(list.current().map(|i| i.label.as_str()), Some("Vim"));
    assert!(list.items.len() == KeyScheme::ALL.len() && list.items.iter().all(|i| !i.detail.is_empty()));
    ed.s.palette_type("code");
    ed.s.palette_accept(How::Here);
    assert_eq!((ed.s.prefs.key_scheme, ed.s.palette.is_none()), (KeyScheme::VsCode, true));
    // The list of commands has each by its name.
    ed.cmd("tools.commands");
    ed.s.palette_type("sublime");
    ed.s.palette_accept(How::Here);
    assert_eq!(ed.s.prefs.key_scheme, KeyScheme::Sublime);
    // The page with the keys names the scheme it shows.
    ed.cmd("app.keyList");
    assert!(ed.text().contains("The key scheme is Sublime Text."), "{}", ed.text());
    ed.run("settings.keyScheme", json!({"scheme": "vim"})).cmd("app.keyList");
    assert!(ed.text().contains("The key scheme is Vim.") && ed.text().contains("## File"), "{}", ed.text());
    ed.run("settings.keyScheme", json!({"scheme": "notebrace"}));
}

#[test]
fn the_first_window_asks_for_keys_until_something_is_there() {
    let _turn = alone();
    let (_dir, root) = folder(&[("a.txt", "a")]);
    type Step<'a> = (&'a str, &'a dyn Fn(&mut Ed));
    let steps: [Step<'_>; 3] = [
        ("a file is open", &|ed| _ = ed.run("file.open", json!({"path": root.join("a.txt")}))),
        ("something was written", &|ed| _ = ed.type_("x")),
        ("a scheme is chosen", &|ed| _ = ed.run("settings.keyScheme", json!({"scheme": "notebrace"}))),
    ];
    for (why, step) in steps {
        let mut ed = Ed::empty();
        assert!(!ed.s.asks_for_keys(), "a later window");
        ed.s.first_start = true;
        assert!(ed.s.asks_for_keys());
        ed.cmd("file.new").cmd("settings.open");
        assert!(ed.s.asks_for_keys(), "the samples of the settings are no files of the person");
        ed.s.close_settings();
        step(&mut ed);
        assert!(!ed.s.asks_for_keys(), "{why}");
        ed.s.prefs.user = json!({});
        ed.s.docs.clear();
        assert!(!ed.s.asks_for_keys(), "and never again: {why}");
    }
}
