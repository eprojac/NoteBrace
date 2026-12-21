//! The program that the scripts in `packaging` ask for their parts of the list.

use std::process::{Command, Output, Stdio};

use notebrace_kinds::package;

fn kinds(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kinds")).args(arguments).output().unwrap()
}

#[test]
fn each_word_prints_the_part_for_one_system() {
    for (word, part, holds) in [
        ("plist", package::info_plist(), "CFBundleDocumentTypes"),
        ("desktop", package::desktop_entry(), "[Desktop Entry]"),
        ("mime", package::mime_package(), "<mime-info"),
    ] {
        let out = kinds(&[word]);
        assert!(out.status.success() && out.stderr.is_empty(), "{word}");
        assert!(part.contains(holds), "{word}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), part, "{word}");
    }
}

#[test]
fn any_other_word_explains_the_program_and_fails() {
    for arguments in [&[][..], &["plists"]] {
        let out = kinds(arguments);
        assert_eq!((out.status.code(), out.stdout.len()), (Some(2), 0));
        assert!(String::from_utf8(out.stderr).unwrap().starts_with("Usage: kinds plist"));
    }
}

#[test]
fn a_part_that_nobody_takes_is_a_failure() {
    // A script must not go on with half of a file.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_kinds")).arg("plist").stdout(Stdio::from(writer)).status().unwrap();
    assert_eq!(status.code(), Some(1));
}
