//! What the menus hold.
mod common;

use common::{Ed, folder};
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::{self, KeyScheme, Keymap};
use notebrace_engine::menu::{self, Entry, Item};
use serde_json::json;

/// All entries with a command, also those in the menus below.
fn items(entries: &[Entry]) -> Vec<&Item> {
    entries
        .iter()
        .flat_map(|e| match e {
            Entry::Item(i) => vec![i],
            Entry::Sub(_, below) => items(below),
            Entry::Line => vec![],
        })
        .collect()
}

#[test]
fn files_and_folders_opened_lately_stand_apart() {
    let (_dir, root) = folder(&[("a.txt", "a")]);
    let recent = |ed: &Ed| {
        let file = menu::bar(&ed.s, false).remove(0);
        let below = file.entries.into_iter().find_map(|e| match e {
            Entry::Sub(_, below) if items(&below).iter().any(|i| i.command == "file.clearRecent") => Some(below),
            _ => None,
        });
        let name = |e: &Entry| match e {
            Entry::Item(i) if i.command == "file.open" => i.args["path"].as_str().unwrap().rsplit(['/', '\\']).next().unwrap().to_owned(),
            Entry::Item(i) => i.command.to_owned(),
            _ => "-".to_owned(),
        };
        below.unwrap().iter().map(name).collect::<Vec<_>>()
    };
    let mut ed = Ed::empty();
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(recent(&ed), ["-", "file.clearRecent"]);
    ed.run("file.openFolder", json!({"path": root}));
    assert_eq!(recent(&ed), [name.as_str(), "-", "file.clearRecent"]);
    ed.run("file.open", json!({"path": root.join("a.txt")}));
    assert_eq!(recent(&ed), ["a.txt", "-", name.as_str(), "-", "file.clearRecent"]);
}

#[test]
fn what_is_on_has_a_tick_in_the_menu() {
    let mut ed = Ed::new("|");
    let ticks = |ed: &Ed, command: &str| -> Vec<bool> {
        menu::bar(&ed.s, false).iter().flat_map(|m| items(&m.entries)).filter(|i| i.command == command).filter_map(|i| i.checked).collect()
    };
    for command in ["view.lineNumbers", "view.wrap", "view.focusMode", "view.panel"] {
        let before = ticks(&ed, command);
        assert_eq!(before.len(), 1, "{command}");
        ed.cmd(command);
        assert_eq!(ticks(&ed, command), [!before[0]], "{command}");
    }
    assert!(ticks(&ed, "file.save").is_empty());
}

#[test]
fn every_entry_of_a_right_click_works_where_it_is_offered() {
    let (_dir, root) = folder(&[("a.bin", "\u{1}\0\u{2}"), ("a.txt", "one\ntwo\n")]);
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": root.join("a.bin")}));
    let entries = menu::bytes(&ed.s);
    let entries = items(&entries);
    assert!(entries.iter().filter(|i| i.command == "bytes.copy").count() == 6);
    ed.cmd("select.all");
    for item in entries {
        assert!(ed.s.is_enabled(item.command), "{}", item.command);
    }
    // In a line that changed, the menu of a text has what was there before.
    ed.run("file.open", json!({"path": root.join("a.txt")}));
    let has = |ed: &Ed| items(&menu::text(&ed.s)).iter().any(|i| i.command == "diff.revertHunk");
    assert!(!has(&ed));
    ed.type_("x").wait(|s| !s.current().unwrap().1.hunks.is_empty());
    assert!(has(&ed));
    ed.keys("super+down");
    assert!(!has(&ed));
}

/// The help on a system, with its default keys and those of the user, on one line.
fn help(platform: Platform, own: &str) -> String {
    let mut ed = Ed::new("|text");
    ed.s.prefs.platform = platform;
    ed.s.prefs.keymap = Keymap::new(vec![keys::defaults(KeyScheme::NoteBrace, platform).to_vec(), keys::parse(own, platform).0]);
    let page = ed.cmd("app.help").text();
    for line in page.lines().filter(|line| !line.starts_with("```")) {
        assert!(["**", "`"].iter().all(|sign| line.matches(sign).count() % 2 == 0), "bold and code end in their line: {line}");
    }
    page.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_help_teaches_the_keys_of_this_computer() {
    let mac = help(Platform::Mac, "[]");
    for text in ["**Go > Open by Name** (`⌘P`) opens", "**Settings > Settings** (`⌘,`)", "Hold Command and click", "Drag with Option held for"] {
        assert!(mac.contains(text), "{text}");
    }
    for platform in [Platform::Windows, Platform::Linux] {
        let page = help(platform, "[]");
        for text in
            ["**Go > Open by Name** (`Ctrl+P`) opens", "**Settings > Settings as Text** shows", "Hold Ctrl and click", "Drag with Alt and Shift held"]
        {
            assert!(page.contains(text), "{text}");
        }
        assert!(!page.contains(['⌘', '⌥', '{', '}']) && !page.contains("Option"), "{page}");
    }
    let own = help(Platform::Linux, r#"[{"keys": "alt+p", "run": "go.byName"}]"#);
    assert!(own.contains("**Go > Open by Name** (`Alt+P`)"));
}

#[test]
fn the_help_names_menu_entries_there_are() {
    let (_dir, root) = folder(&[("a.bin", "\u{1}\0\u{2}")]);
    let mut ed = Ed::new("|text");
    let mut there = Vec::new();
    for _ in ["a text", "bytes"] {
        for menu in menu::bar(&ed.s, false) {
            there.extend(items(&menu.entries).iter().map(|i| format!("{} > {}", menu.title, i.label.trim_end_matches('…'))));
        }
        ed.run("file.open", json!({"path": root.join("a.bin")}));
    }
    let page = help(Platform::Linux, "[]");
    let named: Vec<&str> = page.split("**").skip(1).step_by(2).filter(|name| name.contains(" > ")).collect();
    assert!(named.len() > 20, "{named:?}");
    for name in named {
        assert!(there.iter().any(|entry| entry == name), "{name}");
    }
}
