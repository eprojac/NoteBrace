//! The public functions on a Linux desktop that is there only for the test: its folders, an installed
//! NoteBrace and another app are in a temporary folder.
//!
//! The functions read the places of a desktop from the environment, so each test starts this program
//! again, for itself alone, with an environment of its own.
#![cfg(all(unix, not(target_os = "macos")))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use notebrace_kinds::{Ability, Opener, ability, give_back, make_default, opener, remember_in, types_to_change};

/// Names the folder of the desktop, and tells the second program that it is the one to do the test.
const DESKTOP: &str = "NOTEBRACE_TEST_DESKTOP";
const CHOICES: &str = "[Default Applications]\ntext/rust=org.example.Notes.desktop\n";

/// Runs `inside` on a desktop of its own. `change` can change the desktop and the environment first.
fn on_a_desktop(test: &str, change: impl FnOnce(&Path, &mut Command), inside: impl FnOnce(&Path)) {
    if let Some(folder) = std::env::var_os(DESKTOP) {
        return inside(Path::new(&folder));
    }
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    for name in ["home/.config", "share/applications", "share/mime", "bin"] {
        fs::create_dir_all(at(name)).unwrap();
    }
    for (file, name) in [("com.eprojac.notebrace", "NoteBrace"), ("org.example.Notes", "Notes")] {
        let entry = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true %F\nMimeType=text/plain;\n");
        fs::write(at("share/applications").join(format!("{file}.desktop")), entry).unwrap();
    }
    fs::write(at("share/mime/globs2"), "50:text/rust:*.rs\n50:text/markdown:*.md\n").unwrap();
    fs::write(at("home/.config/mimeapps.list"), CHOICES).unwrap();

    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", test, "--nocapture"]).env(DESKTOP, folder.path()).env("HOME", at("home"));
    again.env("XDG_DATA_DIRS", at("share")).env("XDG_CONFIG_DIRS", at("settings")).env("XDG_CURRENT_DESKTOP", "Test");
    for name in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "SNAP", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS"] {
        again.env_remove(name);
    }
    change(folder.path(), &mut again);
    let out = again.output().unwrap();
    let said = [out.stdout, out.stderr].map(|text| String::from_utf8_lossy(&text).into_owned()).concat();
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}

fn list(endings: &[&str]) -> Vec<String> {
    endings.iter().map(|ending| (*ending).to_owned()).collect()
}

#[test]
fn files_go_to_notebrace_and_back() {
    on_a_desktop(
        "files_go_to_notebrace_and_back",
        |_, _| (),
        |folder| {
            let (notes, rust) = (Opener::Other("Notes".to_owned()), list(&["rs"]));
            let choices = || fs::read_to_string(folder.join("home/.config/mimeapps.list")).unwrap();
            assert_eq!((ability(), opener("rs"), opener("md")), (Ability::Direct, notes.clone(), Opener::Nobody));
            assert!(make_default(&rust).unwrap_err().contains("no place to remember"));
            assert_eq!(choices(), CHOICES, "what could not be given back is not taken");

            remember_in(folder.join("kinds.json"));
            assert_eq!(types_to_change(&list(&["rs", "md", "notebracetest"])), 3);
            let outcome = make_default(&list(&["rs", "notebracetest"])).unwrap();
            assert_eq!((outcome.done, outcome.refused), (list(&["rs", "notebracetest"]), vec![]));
            assert_eq!((opener("rs"), opener("notebracetest"), types_to_change(&rust)), (Opener::Ours, Opener::Ours, 0));
            assert_eq!(make_default(&rust).unwrap().done, rust, "there is nothing left to do");

            assert_eq!(give_back(&list(&["rs", "notebracetest"])).unwrap().done, list(&["rs", "notebracetest"]));
            assert_eq!((opener("rs"), opener("notebracetest")), (notes, Opener::Nobody));
            assert!(!choices().contains("notebrace"), "{}", choices());
        },
    );
}

#[test]
fn a_desktop_that_fails_half_way_is_quoted() {
    // It writes down the choice for one of the types.
    let only_this = |folder: &Path, again: &mut Command| {
        let program = folder.join("bin/xdg-mime");
        let writes = "echo text/markdown=com.eprojac.notebrace.desktop >>\"$XDG_CONFIG_HOME/mimeapps.list\"";
        fs::write(&program, format!("#!/bin/sh\n{writes}\necho The disk is full >&2\nexit 4\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        again.env("PATH", folder.join("bin"));
    };
    on_a_desktop("a_desktop_that_fails_half_way_is_quoted", only_this, |folder| {
        remember_in(folder.join("kinds.json"));
        let outcome = make_default(&list(&["rs", "md"])).unwrap();
        assert_eq!((outcome.done, outcome.refused), (list(&["md"]), vec![("rs".to_owned(), "The disk is full".to_owned())]));
        assert_eq!((opener("rs"), opener("md")), (Opener::Other("Notes".to_owned()), Opener::Ours));
        // This one needs a type of its own first, and a program that is not there either.
        assert_eq!(make_default(&list(&["notebracetest"])), Err("The command update-mime-database is missing".to_owned()));
    });
}

#[test]
fn a_sandbox_changes_nothing() {
    let in_a_snap = |_: &Path, again: &mut Command| _ = again.env("SNAP", "/");
    on_a_desktop("a_sandbox_changes_nothing", in_a_snap, |folder| {
        remember_in(folder.join("kinds.json"));
        let Ability::No(why) = ability() else { panic!("{:?}", ability()) };
        assert!(why.contains("sandbox"), "{why}");
        assert_eq!((make_default(&list(&["rs"])), give_back(&list(&["rs"]))), (Err(why.clone()), Err(why)));
        assert_eq!(fs::read_to_string(folder.join("home/.config/mimeapps.list")).unwrap(), CHOICES);
    });
}

#[test]
fn without_a_home_folder_nothing_is_known() {
    let homeless = |_: &Path, again: &mut Command| _ = again.env_remove("HOME");
    on_a_desktop("without_a_home_folder_nothing_is_known", homeless, |_| {
        assert_eq!((opener("rs"), types_to_change(&list(&["rs"]))), (Opener::Unknown, 0));
        assert!(matches!(ability(), Ability::No(why) if why.contains("no home folder")));
    });
}
