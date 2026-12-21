//! The list of keys: what it says, how long it may be, and the same for every key scheme in docs/keys.md.
mod common;

use common::Ed;
use notebrace_engine::Session;
use notebrace_engine::config::Platform::{self, Linux, Mac, Windows};
use notebrace_engine::config::keys::{self, Binding, KeyScheme, Keymap, Pressed};
use notebrace_engine::menu::as_code;
use notebrace_engine::shortcuts::{self, Row};
use serde_json::json;

/// The areas of the keys that the modes bring begin with this.
const MODES: &str = "Vim: ";

const ABOUT: &str = "# Keys

NoteBrace comes with four key schemes. Choose one in Settings > Key Scheme: its own, which you have unless you choose
another, or the keys you know from VS Code, Sublime Text or Vim. The names of these editors belong to their owners,
and NoteBrace is not connected with them.

The table has every key there is: one row is one thing to learn. Whatever else NoteBrace can do is in the menus and in
the list of all commands, and you can give it a key in your own key file.

An empty cell means that the scheme has no key for it, mostly because that editor has none or cannot do it. The other
way round, a scheme has NoteBrace's own key for a few things that its editor has no key for; the key files say which.

The system or the keyboard may have another use for a key:

- A Mac laptop needs Fn for the F keys.
- On a Mac, four keys of VS Code, `⌥Z`, `⌥⇧A`, `⌥⇧F` and `⌥⇧I`, type a sign on some keyboards. In its scheme they are
  keys.
- A Mac shows all windows with `⌃⇧↑` and `⌃⇧↓`, which Sublime Text has for carets above and below. System Settings >
  Keyboard > Keyboard Shortcuts > Mission Control switches that off.
- On Linux, GNOME keeps `Ctrl+Alt+Shift+Down` and `Alt+F5` of VS Code's scheme, and KDE `Ctrl+F2` and `Alt+F3` of
  Sublime Text's.
- Where `[` and `]` need AltGr or Option, as on a German keyboard, `Tab` and `Shift+Tab` indent selected lines too.
- Where one types Chinese, `Ctrl+Space` may belong to the input method. `Ctrl+I` suggests too; in Sublime Text's scheme
  only `Alt+/` on Linux does.

The keys of Vim itself are below. They need no Command key on a Mac; on Windows and Linux Vim has most letters with
Ctrl, so the app wants Shift with them.

The tables are written from the key files in `crates/config/data/keys`. [CONTRIBUTING.md](../CONTRIBUTING.md) says how.
";

/// An editor with the keys of a scheme on a system, and a person's own.
fn editor(scheme: KeyScheme, platform: Platform, own: &str) -> Session {
    let mut s = Ed::new("|").s;
    (s.prefs.platform, s.prefs.key_scheme) = (platform, scheme);
    s.prefs.keymap = Keymap::new(vec![keys::defaults(scheme, platform).to_vec(), keys::parse(own, platform).0]);
    s
}

fn rows(scheme: KeyScheme, platform: Platform) -> Vec<Row> {
    shortcuts::rows(&editor(scheme, platform, "[]"))
}

#[test]
fn nobody_has_to_learn_more_than_a_hundred_things() {
    for scheme in KeyScheme::ALL {
        for platform in [Mac, Windows, Linux] {
            let rows = rows(*scheme, platform);
            let without: Vec<_> = rows.iter().filter(|row| row.area == shortcuts::OTHERS).collect();
            assert!(without.is_empty(), "{scheme:?} {platform:?}: crates/engine/src/shortcuts.rs has no row for {without:?}");
            assert!((50..=100).contains(&rows.len()), "{scheme:?} {platform:?}: {} rows", rows.len());
            let of_the_app = rows.iter().filter(|row| !row.area.starts_with(MODES)).count();
            assert!(*scheme != KeyScheme::Vim || of_the_app <= 25, "{platform:?}: {of_the_app} rows beside Vim");
        }
    }
}

#[test]
fn the_list_shows_the_keys_of_the_scheme_in_the_order_of_their_names() {
    let shows = |scheme, platform, own: &str, name: &str| {
        let rows = shortcuts::rows(&editor(scheme, platform, own));
        rows.iter().find(|row| row.name == name).map(|row| format!("{}: {}", row.area, row.keys.join(" ")))
    };
    use KeyScheme::{NoteBrace, Sublime, Vim, VsCode};
    for (scheme, platform, name, keys) in [
        (NoteBrace, Mac, "Undo, redo", "Editing: ⌘Z ⇧⌘Z"),
        (NoteBrace, Linux, "Undo, redo", "Editing: Ctrl+Z Ctrl+Shift+Z"),
        (NoteBrace, Mac, "By characters and lines; this and the next four rows select with Shift", "Moving the caret: ← → ↑ ↓"),
        (NoteBrace, Mac, "Tabs by number; 9 is the last one", "Tabs and panes: ⌘1 … ⌘9"),
        (NoteBrace, Mac, "Delete to the start, the end of the line", "Editing: ⌘⌫ ⌘⌦"),
        (NoteBrace, Mac, "Grow the selection", "Selecting: ⇧⌘E"),
        (Sublime, Windows, "Capital letters, small letters", "Lines and text: Ctrl+K Ctrl+U Ctrl+K Ctrl+L"),
        (VsCode, Mac, "List of all commands", "Tools: ⇧⌘P F1"),
        (VsCode, Mac, "Next, previous place found by a search or a build", "Going places: F4 F8 ⇧F4 ⇧F8"),
        (VsCode, Linux, "Panes by number", "Tabs and panes: Ctrl+1 … Ctrl+8"),
        (Vim, Linux, "File by name", "Going places: Ctrl+Shift+E"),
    ] {
        assert_eq!(shows(scheme, platform, "[]", name).as_deref(), Some(keys), "{scheme:?} {platform:?}");
    }
    let of_a_mac = rows(NoteBrace, Mac).into_iter().find(|row| row.name.starts_with("As in every text field of a Mac")).unwrap();
    assert_eq!(of_a_mac.keys, ["⌃A", "⌃E", "⌃F", "⌃B", "⌃N", "⌃P", "⌃D", "⌃H", "⌃K", "⌃T", "⌃Y"]);
    assert_eq!(shows(NoteBrace, Windows, "[]", &of_a_mac.name), None);

    let own = r#"[
        {"keys": "super+z", "run": "lines.sort"}, {"keys": "super+1", "run": ""}, {"keys": "ctrl+t", "run": "view.theme", "with": {"id": "clay"}},
        {"keys": "ctrl+alt+enter", "run": "edit.newline"}, {"keys": "f5", "run": "nothing.such"}
    ]"#;
    for (name, keys) in [
        ("Undo, redo", "Editing: ⇧⌘Z"),
        ("Tabs by number; 9 is the last one", "Tabs and panes: ⌘2 … ⌘9"),
        ("Sort Lines", "Your own: ⌘Z"),
        (r#"Colours {"id":"clay"}"#, "Your own: ⌃T"),
        ("New Line", "Your own: ⌃⌥↩"),
        ("nothing.such", "Your own: F5"),
    ] {
        assert_eq!(shows(NoteBrace, Mac, own, name).as_deref(), Some(keys), "{:?}", shortcuts::rows(&editor(NoteBrace, Mac, own)));
    }
}

/// The row that a key of the app belongs to. Keys that only help with typing have none.
fn name(s: &mut Session, b: &Binding) -> Option<String> {
    let mut alone = b.clone();
    if let Some(args) = alone.args.as_object_mut() {
        // With Shift, a key that moves the caret selects. The row says so.
        args.remove("extend");
    }
    s.prefs.keymap = Keymap::new(vec![vec![alone]]);
    shortcuts::rows(s).into_iter().find(|row| !row.area.starts_with(MODES)).map(|row| row.name)
}

#[test]
fn a_key_does_what_its_row_says_wherever_the_caret_is() {
    let mut places: Vec<Ed> = [
        ("plain", "one two| three\none two\n"),
        ("plain", "|one\n"),
        ("plain", "one «two|» three\n"),
        ("plain", "one| two\none| two\n"),
        ("plain", "|"),
        ("rust", "let a = \"one| two\"; // three\n"),
        ("rust", "fn one() { two(|) }\n"),
        ("html", "<p class=\"one\">two| three</p>\n"),
    ]
    .map(|(language, text)| Ed::with(language, text))
    .into();
    for panel in ["find", "replace", "files"] {
        let mut ed = Ed::new("one two| three\n");
        ed.run("find.show", json!({"panel": panel})).s.panel_focused = true;
        places.push(ed);
    }
    let mut suggesting = Ed::new("three\nthr|");
    suggesting.cmd("tools.suggest");
    places.push(suggesting);
    for scheme in KeyScheme::ALL {
        for platform in [Mac, Windows, Linux] {
            let mut s = editor(*scheme, platform, "[]");
            let mut map = std::mem::take(&mut s.prefs.keymap);
            let all = map.bindings().to_vec();
            let names: Vec<Option<String>> = all.iter().map(|b| name(&mut s, b)).collect();
            for (b, promised) in all.iter().zip(&names).filter(|(_, name)| name.is_some()) {
                let mut works = false;
                for ed in &places {
                    let pressed = b.keys.iter().map(|step| map.press(*step, &|c| ed.s.holds(c))).last();
                    match &pressed {
                        // The arrow keys go through the suggestions while they are open.
                        Some(Pressed::Run(i)) if names[*i].is_none() && ed.s.completion.is_some() => {}
                        Some(Pressed::Run(i)) => assert_eq!(&names[*i], promised, "{scheme:?} {platform:?}: {b:?} in {}", ed.marked()),
                        other => assert!(!b.when.is_empty(), "{scheme:?} {platform:?}: {b:?} does nothing in {}: {other:?}", ed.marked()),
                    }
                    works |= matches!(pressed, Some(Pressed::Run(i)) if all[i] == *b);
                }
                assert!(works, "{scheme:?} {platform:?}: {b:?} runs nowhere");
            }
        }
    }
}

#[test]
fn the_page_with_the_keys_says_whose_they_are() {
    let mut ed = Ed::empty();
    ed.s = editor(KeyScheme::VsCode, Linux, r#"[{"keys": "f9", "run": "lines.sort"}]"#);
    let page = ed.cmd("app.keyList").text();
    assert!(page.starts_with("# Keys\n\nThe key scheme is VS Code."), "{page}");
    for part in ["\n## Files\n\n- `Ctrl+N` New file\n", "\n- `F3` `Shift+F3` Next, previous match\n", "\n## Your own\n\n- `F9` Sort Lines\n"] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    ed.s = editor(KeyScheme::NoteBrace, Mac, "[]");
    assert!(ed.cmd("app.keyList").text().contains("\n- `` ⌃` `` Panel below the text\n"));
}

/// The cell of a row for Windows and Linux. A key that only one of them has says so.
fn both(windows: &[String], linux: &[String]) -> String {
    if windows == linux {
        return in_a_table(windows);
    }
    let one = |keys: &[String], system| if keys.is_empty() { String::new() } else { format!("{} ({system})", in_a_table(keys)) };
    let (windows, linux) = (one(windows, "Windows"), one(linux, "Linux"));
    if windows.is_empty() || linux.is_empty() { windows + &linux } else { format!("{windows}, {linux}") }
}

fn in_a_table(keys: &[String]) -> String {
    keys.iter().map(|key| as_code(&key.replace('|', "\\|"))).collect::<Vec<_>>().join(" ")
}

fn line(cells: &[String]) -> String {
    format!("| {} |\n", cells.join(" | ")).replace("|  |", "| |").replace("|  |", "| |")
}

fn page() -> String {
    let schemes: Vec<[Vec<Row>; 3]> = KeyScheme::ALL.iter().map(|scheme| [Mac, Windows, Linux].map(|platform| rows(*scheme, platform))).collect();
    let (of_modes, of_the_app): (Vec<&Row>, Vec<&Row>) = schemes.iter().flatten().flatten().partition(|row| row.area.starts_with(MODES));

    let mut page = ABOUT.to_owned();
    let head = KeyScheme::ALL.iter().flat_map(|scheme| [format!("{}<br>macOS", scheme.title()), format!("{}<br>Windows, Linux", scheme.title())]);
    let head: Vec<String> = std::iter::once(String::new()).chain(head).collect();
    page += &format!("\n{}{}", line(&head), line(&vec!["---".to_owned(); head.len()]));
    for area in each(of_the_app.iter().map(|row| row.area.as_str())) {
        let mut title = vec![String::new(); head.len()];
        title[0] = format!("**{area}**");
        page += &line(&title);
        for name in each(of_the_app.iter().filter(|row| row.area == area).map(|row| row.name.as_str())) {
            let keys = |rows: &[Row]| rows.iter().find(|row| row.name == name).map(|row| row.keys.clone()).unwrap_or_default();
            let cells = schemes.iter().flat_map(|[mac, windows, linux]| [in_a_table(&keys(mac)), both(&keys(windows), &keys(linux))]);
            page += &line(&std::iter::once(name.to_owned()).chain(cells).collect::<Vec<_>>());
        }
    }
    if !of_modes.is_empty() {
        page += "\n## Vim's own keys\n\n| | |\n| --- | --- |\n";
    }
    for area in each(of_modes.iter().map(|row| row.area.as_str())) {
        page += &line(&[format!("**{}**", area.trim_start_matches(MODES)), String::new()]);
        for (keys, name) in each(of_modes.iter().filter(|row| row.area == area).map(|row| (&row.keys, &row.name))) {
            page += &line(&[in_a_table(keys), name.clone()]);
        }
    }
    page
}

/// Everything once, in the order in which it comes first.
fn each<T: PartialEq>(all: impl Iterator<Item = T>) -> Vec<T> {
    let mut once = Vec::new();
    for one in all {
        if !once.contains(&one) {
            once.push(one);
        }
    }
    once
}

#[test]
fn the_document_shows_the_keys_of_every_scheme() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/keys.md");
    let page = page();
    if std::env::var_os("NOTEBRACE_WRITE_DOCS").is_some() {
        std::fs::write(path, &page).unwrap();
    }
    let there = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
    for (written, wanted) in there.lines().zip(page.lines()) {
        assert_eq!(written, wanted, "docs/keys.md is out of date: run this test with NOTEBRACE_WRITE_DOCS=1");
    }
    assert_eq!(there.lines().count(), page.lines().count());
    let things = |line: &&str| line.starts_with("| ") && !["| |", "| **", "| ---"].iter().any(|other| line.starts_with(other));
    let table = page.split("\n## ").next().unwrap().lines().filter(things).count();
    assert!((50..=100).contains(&table), "one table of {table} rows, and no longer than a person reads");
}
