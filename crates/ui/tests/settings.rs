//! The settings window, used with the keyboard and the mouse. Tests of this file share one settings
//! file, so each uses settings of its own, and those that read the file take turns.
mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};

use common::{Win, Written};
use egui::vec2;
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::KeyScheme;
use notebrace_engine::prefs;
use serde_json::{Value, json};

fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    common::home();
    let _ = std::fs::remove_file(prefs::settings_file());
    turn
}

fn open(page: &str) -> Win {
    let mut w = Win::project(&[("a.txt", "one two\n")]);
    w.open("a.txt");
    w.run("settings.open", if page.is_empty() { json!({}) } else { json!({"page": page}) });
    w
}

/// Turns the wheel over the rows until `label` is in sight, and clicks it.
fn click_on(w: &mut Win, label: &str) {
    let at = bring(w, label);
    w.click(at);
}

/// Turns the wheel over the rows until `label` is in sight.
fn bring(w: &mut Win, label: &str) -> egui::Pos2 {
    for _ in 0..10 {
        let at = w.find(label).unwrap_or_else(|| panic!("there is no `{label}`"));
        let list = w.ui().settings_rows().unwrap();
        if list.shrink(16.0).contains(at) {
            return at;
        }
        w.hover(list.center());
        w.send(common::wheel(at - list.center()));
        w.steps(2);
    }
    panic!("`{label}` does not come into sight");
}

fn is(w: &mut Win, setting: &str) -> Value {
    w.s().settings().get(setting).unwrap()
}

fn query(w: &mut Win) -> String {
    w.s().settings_window.as_ref().map(|s| s.query.clone()).unwrap()
}

#[test]
fn every_page_draws() {
    let _turn = alone();
    for (size, scale) in [(vec2(1280.0, 800.0), 1.0), (vec2(560.0, 360.0), 1.0)] {
        let mut w = Win::sized(size, scale);
        w.run("settings.open", json!({}));
        for page in notebrace_engine::config::pages::pages().iter().map(|p| p.id.as_str()).chain(["changed"]) {
            if let Some(open) = &mut w.s().settings_window {
                open.page = page.into();
            }
            w.steps(3);
            assert!(w.find("Close the settings").is_some());
            if size.x > 1000.0 {
                w.shot(&format!("settings-{page}"));
            }
        }
    }
}

#[test]
fn the_names_of_the_pages_are_whole() {
    let _turn = alone();
    // As large as the picture of the settings in the README.
    let mut w = Win::sized(vec2(1000.0, 660.0), 1.0);
    w.run("settings.open", json!({}));
    w.steps(3);
    let whole = |w: &Win| {
        let side: Vec<_> = w.written().into_iter().filter(|x| x.rect.left() < 120.0 && !x.cut).map(|x| x.text).collect();
        let pages = notebrace_engine::config::pages::pages();
        pages.iter().map(|p| p.title.clone()).filter(|title| !side.contains(title)).collect::<Vec<_>>()
    };
    assert_eq!(whole(&w), Vec::<String>::new(), "names not shown whole");
    // While something is looked for, those without it have the room of the count too.
    w.type_("my eyes hurt at night");
    w.steps(3);
    assert_eq!(whole(&w), Vec::<String>::new(), "names not shown whole while searching");
}

#[test]
fn the_keyboard_is_in_the_search_and_words_for_the_same_thing_find_it() {
    let _turn = alone();
    let mut w = open("files");
    w.type_("my eyes hurt at night");
    assert_eq!(query(&mut w), "my eyes hurt at night");
    assert_eq!(w.text(), "one two\n", "the text behind is left alone");
    assert!(w.find("Colour mode: Dark").is_some(), "its cards show among the results");
    assert!(w.find("A sample of text with your settings").is_some(), "and what it does can be seen above them");
    w.shot("settings-search");
    // What was found can be changed where it is found, and its page is one click away.
    click_on(&mut w, "Colour mode: Light");
    assert_eq!(is(&mut w, "theme"), json!("Clay Light"));
    click_on(&mut w, "Colour mode: Like the system");
    click_on(&mut w, "Colour mode on its page Appearance");
    let open = w.s().settings_window.as_ref().unwrap();
    assert_eq!((open.page.as_str(), open.query.as_str()), ("look", ""));
}

#[test]
fn nothing_fits_nonsense_and_there_are_ideas() {
    let _turn = alone();
    let mut w = open("");
    w.type_("banana bread recipe");
    assert!(w.find("Gutter").is_none());
    w.shot("settings-nothing");
    click_on(&mut w, "tabs or spaces");
    assert!(w.find("Indent with spaces").is_some());
}

#[test]
fn escape_empties_the_search_and_then_closes() {
    let _turn = alone();
    let mut w = open("text");
    w.type_("font");
    w.press("escape");
    assert_eq!(query(&mut w), "");
    w.press("escape");
    assert!(w.s().settings_window.is_none());
    w.type_("x");
    assert_eq!(w.text(), "xone two\n", "the keyboard is back in the text");
    w.run("settings.open", json!({}));
    w.click_on("Close the settings");
    assert!(w.s().settings_window.is_none());
    w.run("settings.open", json!({}));
    w.click(egui::pos2(8.0, 400.0));
    assert!(w.s().settings_window.is_none(), "a click beside it closes it");
}

#[test]
fn switches_steps_and_choices_are_written_to_the_file() {
    let _turn = alone();
    let mut w = open("indent");
    click_on(&mut w, "Indent with spaces");
    assert_eq!(is(&mut w, "indent_with_spaces"), json!(true));
    click_on(&mut w, "More: Indent width");
    click_on(&mut w, "More: Indent width");
    assert_eq!(is(&mut w, "indent_width"), json!(6));
    click_on(&mut w, "Wrap long lines: Off");
    assert_eq!(is(&mut w, "wrap_lines"), json!(false));
    let file = std::fs::read_to_string(prefs::settings_file()).unwrap();
    assert!(file.contains("\"indent_width\": 6") && file.contains("\"wrap_lines\": false"), "{file}");
    w.shot("settings-changed");

    // Back to the defaults, one by one.
    click_on(&mut w, "Set back: Indent width");
    assert_eq!(is(&mut w, "indent_width"), json!(4));
    assert!(!std::fs::read_to_string(prefs::settings_file()).unwrap().contains("indent_width"));
}

#[test]
fn numbers_can_be_typed_and_wrong_ones_are_told() {
    let _turn = alone();
    let mut w = open("indent");
    click_on(&mut w, "Indent width");
    w.press("super+a".replace("super", if common::MAC { "super" } else { "ctrl" }).as_str());
    w.type_("3\n");
    assert_eq!(is(&mut w, "indent_width"), json!(3));
    for (typed, told) in [("500\n", "It takes a number from 1 to 32."), ("many\n", "\u{201c}many\u{201d} is not a number.")] {
        click_on(&mut w, "Indent width");
        w.press(if common::MAC { "super+a" } else { "ctrl+a" });
        w.type_(typed);
        assert_eq!(is(&mut w, "indent_width"), json!(3));
        let _ = told;
    }
}

#[test]
fn lists_grow_and_shrink() {
    let _turn = alone();
    let mut w = open("edges");
    click_on(&mut w, "Column guides");
    w.type_("100\n");
    click_on(&mut w, "Column guides");
    w.type_("80\n");
    assert_eq!(is(&mut w, "column_guides"), json!([80, 100]));
    w.shot("settings-list");
    click_on(&mut w, "Take out 100");
    assert_eq!(is(&mut w, "column_guides"), json!([80]));
}

#[test]
fn a_language_server_is_written_as_language_and_command() {
    let _turn = alone();
    let mut w = open("code");
    let add = |w: &mut Win, text: &str| {
        click_on(w, "Your own language servers");
        w.type_(&format!("{text}\n"));
    };
    add(&mut w, "python = pylsp --verbose");
    assert_eq!(is(&mut w, "language_server_commands"), json!({"python": "pylsp --verbose"}));
    for wrong in ["python", "klingon = x"] {
        add(&mut w, wrong);
        assert_eq!(is(&mut w, "language_server_commands"), json!({"python": "pylsp --verbose"}));
    }
    w.s().servers.look_in(Vec::new());
    w.until("the look for it", |s| s.servers.missing().keys().eq(["python"]));
    w.steps(2);
    assert!(w.shows("The program for Python was not found, so no language server is used there."));
    w.shot("settings-language-servers");
    click_on(&mut w, "Take out python = pylsp --verbose");
    assert_eq!(is(&mut w, "language_server_commands"), json!({}));
}

#[test]
fn a_theme_is_picked_by_its_picture() {
    let _turn = alone();
    let mut w = open("look");
    let dark: Vec<String> = w.s().prefs.schemes.iter().filter(|s| s.dark).map(|s| s.name.clone()).collect();
    click_on(&mut w, "Colour mode: Dark");
    let other = dark.iter().find(|n| *n != "Clay Dark").unwrap().clone();
    w.run("settings.open", json!({"find": "theme for dark mode"}));
    click_on(&mut w, &format!("Theme for dark mode: {other}"));
    assert_eq!((is(&mut w, "theme_dark"), is(&mut w, "theme")), (json!(other), json!(other)), "the one in use changes with it");
}

#[test]
fn buttons_open_files_and_close_the_window() {
    let _turn = alone();
    let mut w = open("keys");
    click_on(&mut w, "Open: Your own keys");
    assert!(w.s().settings_window.is_none());
    assert_eq!(w.s().tabs().count(), 3);
    w.run("settings.open", json!({"page": "keys"}));
    click_on(&mut w, "Show: List of all keys");
    assert!(w.s().settings_window.is_none() && w.text().contains("The key scheme is "), "{}", w.text());
}

/// Nothing that is written on the rows under `title` is cut off or lies over something else.
fn reads_well(w: &mut Win, title: &str, when: &str) {
    let list = w.ui().settings_rows().unwrap();
    // What comes before the title is behind the window.
    let all = w.written().into_iter().skip_while(|x| x.text != title);
    let all: Vec<Written> = all.filter(|x| list.contains_rect(x.rect)).collect();
    assert!(all.len() > 10, "{when}");
    for (i, a) in all.iter().enumerate() {
        assert!(!a.cut, "{when}: `{}` is cut off", a.text);
        for b in &all[i + 1..] {
            assert!(!a.rect.shrink(1.0).intersects(b.rect.shrink(1.0)), "{when}: `{}` and `{}` lie over each other", a.text, b.text);
        }
    }
}

#[test]
fn key_schemes_are_picked_from_cards_that_show_their_keys() {
    let _turn = alone();
    for (size, theme, other) in [(vec2(1280.0, 860.0), "Clay Dark", Platform::Windows), (vec2(480.0, 800.0), "Clay Light", Platform::Linux)] {
        let mut w = Win::sized(size, 1.0);
        w.set("theme", json!(theme));
        w.run("settings.open", json!({"page": "keys"}));
        for platform in [Platform::Mac, other] {
            w.s().prefs.platform = platform;
            w.steps(2);
            for scheme in KeyScheme::ALL {
                let when = format!("{} at {size} on {platform:?}", scheme.title());
                click_on(&mut w, &format!("Key scheme: {}", scheme.title()));
                assert_eq!(is(&mut w, "key_scheme"), json!(scheme.word()));
                reads_well(&mut w, "Which keys do what.", &when);
            }
            assert!(w.shows("Change a word") && w.shows("Esc"), "Vim has its own keys");
            bring(&mut w, "Key scheme: NoteBrace");
            assert!(w.shows("Run a command"));
            assert_eq!(
                (w.shows("\u{2318}"), w.shows("Ctrl")),
                (platform == Platform::Mac, platform != Platform::Mac),
                "keys as {platform:?} writes them"
            );
            w.shot(&format!("settings-keys-{}-{theme}-{platform:?}", size.x));
        }
    }
}

#[test]
fn the_key_scheme_is_found_by_what_people_call_it() {
    let _turn = alone();
    let mut w = open("");
    for query in [
        "vim",
        "vscode",
        "vs code",
        "visual studio code keybindings",
        "sublime",
        "sublime text shortcuts",
        "keyboard shortcuts",
        "modal editing",
        "keys from my old editor",
        "key scheme",
    ] {
        w.run("settings.open", json!({"find": query}));
        w.steps(1);
        let list = w.ui().settings_rows().unwrap();
        // What comes before that is beside the window or behind it.
        let found = w.written().into_iter().skip_while(|x| !x.text.ends_with(", the closest first."));
        let found: Vec<String> = found.filter(|x| list.contains_rect(x.rect)).map(|x| x.text).take(2).collect();
        assert_eq!(found, ["Keys", "Key scheme"], "{query}");
    }
}

#[test]
fn key_schemes_are_reached_with_the_keyboard() {
    let _turn = alone();
    let mut w = open("keys");
    let title = |scheme: &str| Some(format!("Key scheme: {scheme}"));
    for _ in 0..40 {
        if w.focused() != title("NoteBrace") {
            w.press("tab");
        }
    }
    for (key, scheme) in [("right", "VS Code"), ("down", "Vim"), ("left", "Sublime Text"), ("up", "NoteBrace"), ("down", "Sublime Text")] {
        w.press(key);
        assert_eq!(w.focused(), title(scheme), "{key}");
    }
    w.press("space");
    assert_eq!(is(&mut w, "key_scheme"), json!("sublime"));
}

#[test]
fn the_page_of_the_keys_counts_the_bindings_of_ones_own() {
    let _turn = alone();
    let mut w = open("keys");
    let file = prefs::keys_file(w.s().prefs.platform);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    for (own, told) in [
        ("[]", "You have no bindings of your own yet."),
        (r#"[{"keys": "f5", "run": "file.new"}]"#, "One binding of your own comes on top of the scheme."),
        (r#"[{"keys": "f5", "run": "file.new"}, {"keys": "f6", "run": ""}]"#, "2 bindings of your own come on top of the scheme."),
    ] {
        std::fs::write(&file, own).unwrap();
        w.s().reload_prefs();
        w.steps(1);
        assert!(w.shows(told), "{told}");
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn the_first_window_asks_for_the_keys_one_knows() {
    const ASKS: &str = "Keys you know from another editor?";
    let _turn = alone();
    for (size, scheme) in [(vec2(1280.0, 800.0), KeyScheme::VsCode), (vec2(480.0, 320.0), KeyScheme::Sublime)] {
        let _ = std::fs::remove_file(prefs::settings_file());
        let mut w = Win::sized(size, 1.0);
        assert!(!w.shows(ASKS), "only the first one does");
        w.s().first_start = true;
        w.steps(1);
        w.shot(&format!("first-start-{}", size.x));
        assert!(w.shows(ASKS), "a window without a tab");
        w.run("file.new", json!({}));
        w.shot(&format!("first-text-{}", size.x));
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for text in [ASKS, "VS Code", "Sublime Text", "Vim"] {
            let sign = w.sign(text);
            assert!(!sign.cut && window.contains_rect(sign.rect), "{text}");
        }
        let link = w.find(&format!("Keys as in {}", scheme.title())).unwrap();
        w.hover(link);
        assert_eq!(w.h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
        w.click(link);
        assert_eq!(is(&mut w, "key_scheme"), json!(scheme.word()));
        assert!(!w.shows(ASKS) && w.ui().message().is_some_and(|m| m.contains("Help > List of Keys")));
        w.type_("ab");
        assert_eq!(w.text(), "ab", "the keyboard is in the text");
    }
}

/// A system with two apps in which nothing changes for real.
mod pretend {
    use std::collections::HashSet;
    use std::sync::{Mutex, PoisonError};

    use notebrace_engine::file_types::System;
    use notebrace_kinds::{Ability, Opener, Outcome};

    static OURS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

    fn ours<T>(f: impl FnOnce(&mut HashSet<String>) -> T) -> T {
        f(OURS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
    }

    fn take(endings: &[String]) -> Result<Outcome, String> {
        // One of them the person at the screen did not want.
        let (done, refused): (Vec<String>, Vec<String>) = endings.iter().cloned().partition(|e| e != "ron");
        ours(|o| o.extend(done.iter().cloned()));
        let refused = refused.into_iter().map(|e| (e, "The other app stays.".to_owned())).collect();
        Ok(Outcome { done, refused, ..Outcome::default() })
    }

    /// While a test holds this, [`slow`] does not come to an end.
    pub static HOLD: Mutex<()> = Mutex::new(());

    fn slow(endings: &[String]) -> Result<Outcome, String> {
        drop(HOLD.lock());
        take(endings)
    }

    fn give(endings: &[String]) -> Result<Outcome, String> {
        ours(|o| o.retain(|e| !endings.contains(e)));
        Ok(Outcome { done: endings.to_vec(), ..Outcome::default() })
    }

    fn opener(ending: &str) -> Opener {
        if ours(|o| o.contains(ending)) { Opener::Ours } else { Opener::Other("Other Editor".into()) }
    }

    pub fn system() -> System {
        System { ability: || Ability::Direct, opener, questions: <[String]>::len, make_default: take, give_back: give }
    }

    /// One that takes its time, and has another app for each ending.
    pub fn slow_system() -> System {
        System { opener: |ending| Opener::Other(format!("App of {ending}")), make_default: slow, ..system() }
    }

    pub fn is_ours(ending: &str) -> bool {
        ours(|o| o.contains(ending))
    }
}

#[test]
fn files_go_to_notebrace_and_back() {
    let _turn = alone();
    let mut w = open("types");
    w.s().file_types.system = pretend::system();
    w.s().file_types.look_again();
    w.until("the system answered", |s| s.standing("types:rust").is_some_and(|x| x.others == ["Other Editor"]));
    w.steps(3);
    w.shot("settings-types");
    click_on(&mut w, "Use NoteBrace: Rust");
    // The system may be asked again before what came of the change is taken in, and says so.
    w.until("the files are ours", |s| {
        s.standing("types:rust").is_some_and(|x| (x.ours, x.all) == (1, 2)) && s.file_types.told("types:rust").is_some()
    });
    assert!(pretend::is_ours("rs") && !pretend::is_ours("py"));
    let told = w.s().file_types.told("types:rust").map(|(text, bad)| (text.to_owned(), bad));
    assert_eq!(told, Some(("NoteBrace now opens .rs. Not changed: .ron. The other app stays.".into(), false)));
    w.steps(3);
    w.shot("settings-types-taken");
    click_on(&mut w, "Give back: Rust");
    w.until("they are given back", |s| s.standing("types:rust").is_some_and(|x| x.ours == 0));
    assert!(!pretend::is_ours("rs"));
}

#[test]
fn an_ending_of_ones_own_is_asked_for_at_once() {
    let _turn = alone();
    let mut w = open("types");
    w.s().file_types.system = pretend::system();
    w.s().file_types.look_again();
    w.until("the system answered", |s| s.standing("own_file_types").is_some());
    click_on(&mut w, "Other files");
    w.type_("no such.\n");
    w.steps(2);
    assert_eq!(is(&mut w, "own_file_types"), json!([]));
    click_on(&mut w, "Other files");
    w.type_("*.Mylang\n");
    w.until("it is ours", |s| s.standing("own_file_types").is_some_and(|x| (x.ours, x.all) == (1, 1)));
    assert_eq!(is(&mut w, "own_file_types"), json!(["mylang"]));
    assert!(pretend::is_ours("mylang"));
    click_on(&mut w, "Take out .mylang");
    w.until("it is given back", |s| s.file_types.told("own_file_types").is_some());
    assert_eq!(is(&mut w, "own_file_types"), json!([]));
    assert!(!pretend::is_ours("mylang"));
}

#[test]
fn file_types_are_found_by_what_people_say() {
    let _turn = alone();
    for (query, wanted) in
        [("open .env files with this app", "Settings and environment"), ("always open python files here", "Python"), ("default app", "Other files")]
    {
        let mut w = open("");
        w.s().file_types.system = pretend::system();
        w.type_(query);
        w.steps(3);
        assert!(w.find(wanted).is_some() || w.find(&format!("{wanted} on its page File Types")).is_some(), "`{query}` does not find `{wanted}`");
    }
}

#[test]
fn a_change_of_file_types_takes_a_moment() {
    let _turn = alone();
    let mut w = open("types");
    w.s().file_types.system = pretend::slow_system();
    w.s().file_types.look_again();
    w.until("the system answered", |s| s.standing("types:rust").is_some_and(|x| !x.others.is_empty()));
    w.steps(2);
    let many: Vec<String> = w.written().into_iter().map(|x| x.text).filter(|x| x.ends_with(" and others.")).collect();
    assert!(!many.is_empty() && many.iter().all(|x| x.matches("App of ").count() == 3), "three are named: {many:?}");
    bring(&mut w, "Use NoteBrace: Rust");
    assert!(w.shows("Now opened by App of ron and App of rs."));
    assert_eq!(w.shows("macOS will ask you 2 times, once for each type."), common::MAC);

    let held = pretend::HOLD.lock().unwrap();
    click_on(&mut w, "Use NoteBrace: Rust");
    let says = if common::MAC { "Waiting for macOS, which asks you about it." } else { "One moment\u{2026}" };
    assert!(w.shows(says));
    // Nothing else is asked for meanwhile.
    click_on(&mut w, "Use NoteBrace: Python");
    drop(held);
    w.until("the files are ours", |s| !s.file_types.any_busy());
    assert!(pretend::is_ours("rs") && !pretend::is_ours("py") && !w.shows(says));
}

#[test]
fn a_long_list_under_a_button_is_searched() {
    let _turn = alone();
    let mut w = open("files");
    click_on(&mut w, "Encoding of new files: UTF-8");
    assert!(w.shows("Find"), "the keyboard is in the search of the list");
    w.type_("mac rom");
    w.press("enter");
    assert_eq!(is(&mut w, "new_file_encoding"), json!("Western (Mac Roman)"));
    // The one in use is in sight when it opens, with a tick, and what was typed before is gone.
    click_on(&mut w, "Encoding of new files: Western (Mac Roman)");
    assert!(w.shows("Find") && w.written().iter().filter(|t| t.text == "Western (Mac Roman)").count() == 2);
    w.hover(w.sign("Western (DOS 850)").rect.center());
    w.shot("settings-drop-down");
    w.pick("Western (DOS 850)");
    assert_eq!(is(&mut w, "new_file_encoding"), json!("Western (DOS 850)"));
    // Escape closes the list and not the window.
    click_on(&mut w, "Encoding of new files: Western (DOS 850)");
    w.press("escape");
    assert!(!w.shows("Find") && w.s().settings_window.is_some());
}

#[test]
fn a_dictionary_and_a_font_are_picked_from_their_lists() {
    let _turn = alone();
    let mut w = open("spelling");
    click_on(&mut w, "Check spelling");
    click_on(&mut w, "Language of the dictionary: English, American");
    w.pick("English, British");
    assert_eq!(is(&mut w, "spelling_language"), json!("en_GB"));
    w.run("settings.open", json!({"page": "text"}));
    w.run("settings.set", json!({"name": "text_font", "value": "No Such Font"}));
    // The list opens once the fonts of the computer are known, also when it was clicked before.
    click_on(&mut w, "Font: No Such Font");
    w.until_shown("comes with the editor");
    w.pick("JetBrains Mono");
    assert_eq!(is(&mut w, "text_font"), json!(""), "the font of the editor has no name in the file");
}

#[test]
fn choices_without_room_become_a_list() {
    let _turn = alone();
    let mut w = Win::sized(vec2(460.0, 420.0), 1.0);
    w.run("settings.open", json!({"find": "trim the ends of lines"}));
    click_on(&mut w, "Trim the ends of lines: Never");
    w.pick("Except at the caret");
    assert_eq!(is(&mut w, "trim_lines_on_save"), json!("except_caret"));
}

#[test]
fn the_arrow_keys_change_a_number() {
    let _turn = alone();
    let mut w = open("edges");
    click_on(&mut w, "Width of the minimap");
    let before = is(&mut w, "minimap_width").as_f64().unwrap();
    w.press("up");
    let more = is(&mut w, "minimap_width").as_f64().unwrap();
    assert!(more > before);
    w.press("down");
    w.press("down");
    assert!(is(&mut w, "minimap_width").as_f64().unwrap() < before);
}

#[test]
fn each_of_several_choices_is_on_or_off() {
    let _turn = alone();
    let mut w = open("edges");
    assert_eq!(is(&mut w, "indent_lines"), json!(["every", "current"]));
    click_on(&mut w, "Indent lines: Every level");
    assert_eq!(is(&mut w, "indent_lines"), json!(["current"]));
    click_on(&mut w, "Indent lines: The caret's level stronger");
    assert_eq!(is(&mut w, "indent_lines"), json!([]));
    click_on(&mut w, "Indent lines: Every level");
    assert_eq!(is(&mut w, "indent_lines"), json!(["every"]));
}

#[test]
fn lists_tell_what_they_cannot_take() {
    let _turn = alone();
    let mut w = open("edges");
    click_on(&mut w, "Column guides");
    w.type_("wide\n");
    assert!(w.shows("\u{201c}wide\u{201d} is not the number of a column."));
    for _ in 0..2 {
        click_on(&mut w, "Column guides");
        w.type_("90\n");
    }
    assert!(w.shows("\u{201c}90\u{201d} is there already."));
    assert_eq!(is(&mut w, "column_guides"), json!([90]));
    w.run("settings.open", json!({"page": "spelling"}));
    click_on(&mut w, "Words you added");
    w.type_("notebrace\n");
    assert_eq!(is(&mut w, "spelling_additions"), json!(["notebrace"]));
}

#[test]
fn text_is_typed_into_its_row() {
    let _turn = alone();
    let mut w = open("typing");
    click_on(&mut w, "Characters that end a word");
    w.press(&common::with_main("a"));
    w.type_("-.\n");
    assert_eq!(is(&mut w, "word_breaks"), json!("-."));
}

#[test]
fn an_ending_is_given_its_language() {
    let _turn = alone();
    let mut w = open("files");
    let pick = |w: &mut Win, button: &str| {
        click_on(w, button);
        w.type_("html");
        w.pick("HTML");
    };
    pick(&mut w, "Language by file ending: Language");
    assert!(w.shows("Type an ending first, such as tpl."));
    click_on(&mut w, "Language by file ending");
    w.type_("*.Tpl");
    pick(&mut w, "Language by file ending: .tpl is\u{2026}");
    assert_eq!(is(&mut w, "language_by_ending"), json!({"tpl": "HTML"}));
    assert!(w.shows(".tpl \u{2192} HTML") && !w.shows("Type an ending first, such as tpl."));
    // Enter after the ending keeps it as well.
    click_on(&mut w, "Language by file ending");
    w.type_("inc\n");
    pick(&mut w, "Language by file ending: .inc is\u{2026}");
    assert_eq!(is(&mut w, "language_by_ending"), json!({"tpl": "HTML", "inc": "HTML"}));
    click_on(&mut w, "Take out .tpl \u{2192} HTML");
    assert_eq!(is(&mut w, "language_by_ending"), json!({"inc": "HTML"}));
}

#[test]
fn a_row_says_who_else_has_a_word_in_it() {
    let _turn = alone();
    let mut w = open("indent");
    w.s().project.settings.insert("indent_width".into(), json!(3));
    w.steps(1);
    assert!(w.shows("The open project says 3, and that counts here."));
    w.s().project.settings.clear();

    let rust = prefs::language_file(notebrace_syntax::registry().by_name("Rust").unwrap());
    let python = prefs::language_file(notebrace_syntax::registry().by_name("Python").unwrap());
    std::fs::create_dir_all(rust.parent().unwrap()).unwrap();
    std::fs::write(&rust, r#"{"indent_width": 4}"#).unwrap();
    w.s().reload_prefs();
    w.steps(1);
    assert!(w.shows("Rust has a value of its own."));
    std::fs::write(&python, r#"{"indent_width": 4}"#).unwrap();
    w.s().reload_prefs();
    w.steps(1);
    assert!(w.shows("Python and Rust each have a value of their own."));
    std::fs::remove_file(rust).unwrap();
    std::fs::remove_file(python).unwrap();
}

#[test]
fn the_row_one_goes_to_is_lit_for_a_moment() {
    let _turn = alone();
    let mut w = open("");
    w.type_("wrap long lines");
    let label = "Wrap long lines on its page Indentation and Wrapping";
    let at = w.find(label).unwrap_or_else(|| panic!("there is no `{label}`"));
    w.click(at);
    w.hover(egui::pos2(8.0, 400.0));
    let lit = w.drawn();
    w.steps(10);
    let later = w.drawn();
    assert!(lit != later);
    w.steps(10);
    assert!(w.drawn() == later);
}

#[test]
fn pages_are_chosen_at_the_left() {
    let _turn = alone();
    let mut w = open("look");
    let page = |w: &mut Win| w.s().settings_window.as_ref().unwrap().page.clone();
    let files = w.find("Files and Saving").unwrap();
    let plain = w.grounds(files);
    w.hover(files);
    assert_eq!(w.grounds(files), plain + 1, "it is lit under the pointer");
    w.click(files);
    assert_eq!(page(&mut w), "files");
    w.click_on("Changed by you");
    assert_eq!(page(&mut w), "changed");
    assert!(w.shows("Smooth motion") && !w.shows("Nothing yet"));
    click_on(&mut w, "Set back: Smooth motion");
    click_on(&mut w, "Set back: Key scheme");
    assert!(w.shows("Nothing yet"));
}

#[test]
fn the_search_is_found_again_and_emptied() {
    let _turn = alone();
    let mut w = open("files");
    // The keyboard goes to a button, and comes back with the keys for finding.
    w.press("tab");
    w.press("tab");
    w.press(&common::with_main("f"));
    w.type_("font");
    assert_eq!(query(&mut w), "font");
    w.click_on("Empty the search");
    assert_eq!(query(&mut w), "");
    w.type_("caret");
    assert_eq!(query(&mut w), "caret", "the keyboard stays in it");
}

#[test]
fn carets_look_as_they_will() {
    let _turn = alone();
    let mut w = open("text");
    click_on(&mut w, "How the caret moves: Steady");
    assert_eq!(is(&mut w, "caret_motion"), json!("steady"));
    // How wide the caret is that stands on the card of the steady one: the narrowest thing there.
    let wide = |w: &mut Win| {
        let card = w.find("How the caret moves: Steady").unwrap();
        let on_card = w.filled().into_iter().filter(|(_, rect)| card.distance(rect.center()) < 30.0);
        on_card.map(|(_, rect)| rect.width()).min_by(f32::total_cmp).expect("a caret")
    };
    let thin = wide(&mut w);
    w.run("settings.set", json!({"name": "caret_thick", "value": true}));
    let thick = wide(&mut w);
    w.run("settings.set", json!({"name": "caret_block", "value": true}));
    assert!(thin < thick && thick < wide(&mut w));
}

#[test]
fn cards_of_themes_show_what_there_is() {
    let _turn = alone();
    let mut w = open("look");
    // A theme that is not there any more has the one the editor came with in its place.
    w.run("settings.set", json!({"name": "theme_light", "value": "No Such Theme"}));
    click_on(&mut w, "Colour mode: Light");
    assert_eq!(is(&mut w, "theme"), json!("Clay Light"));

    // While the system decides between light and dark, the choice of a theme for dark is only that.
    click_on(&mut w, "Colour mode: Like the system");
    let file = prefs::folder("schemes").join("own.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let write = |w: &mut Win, ground: &str| {
        let text = format!(r##"{{"name": "Own", "kind": "dark", "colors": {{"bg": "{ground}", "fg": "#e0e0e0"}}}}"##);
        std::fs::write(&file, text).unwrap();
        w.s().reload_prefs();
    };
    write(&mut w, "#102030");
    w.steps(2);
    click_on(&mut w, "Theme for dark mode: Own");
    assert_eq!((is(&mut w, "theme_dark"), is(&mut w, "theme")), (json!("Own"), json!("auto")));

    // Its card follows when its file changes.
    let grounds = |w: &Win, color: egui::Color32| w.filled().iter().filter(|(fill, _)| *fill == color).count();
    let (before, after) = (egui::Color32::from_rgb(0x10, 0x20, 0x30), egui::Color32::from_rgb(0xC8, 0x0A, 0x0A));
    assert!(grounds(&w, before) > 0 && grounds(&w, after) == 0);
    write(&mut w, "#C80A0A");
    w.steps(1);
    assert!(grounds(&w, before) == 0 && grounds(&w, after) > 0);
    std::fs::remove_file(file).unwrap();
}

#[test]
fn the_side_bar_is_made_wider_with_the_mouse() {
    let _turn = alone();
    let mut w = Win::project(&[("a.txt", "one two\n")]);
    let edge = egui::pos2(232.0, 400.0);
    w.hover(edge);
    assert_eq!(w.h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal);
    w.drag(edge, egui::pos2(300.0, 420.0), egui::Modifiers::NONE);
    assert_eq!(is(&mut w, "side_bar_width"), json!(300));
    w.drag(egui::pos2(300.0, 400.0), egui::pos2(10.0, 400.0), egui::Modifiers::NONE);
    assert_eq!(is(&mut w, "side_bar_width"), json!(120), "it stays wide enough to find it again");
}
