//! Finding and moving among the bytes of a file, and its readable parts.
mod common;

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::Ed;
use notebrace_engine::bytes::{BytesView, Shown};
use serde_json::json;

/// A file of its own in a folder that goes with the first value.
fn file(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = notebrace_engine::files::canonical(dir.path()).unwrap().join(name);
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn opened(path: &Path) -> Ed {
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    ed
}

fn shown(ed: &Ed) -> BytesView {
    *ed.s.bytes(ed.view()).expect("bytes").0
}

/// The caret and the other end of what is selected.
fn at(ed: &Ed) -> (u64, u64) {
    (shown(ed).head, shown(ed).anchor)
}

/// Goes on as a window does that draws, until `done`.
#[track_caller]
fn wait(ed: &mut Ed, done: impl Fn(&Ed) -> bool) {
    let start = Instant::now();
    while !done(ed) {
        assert!(start.elapsed() < Duration::from_secs(30), "still waiting");
        ed.s.tick();
        ed.s.sync_bytes(ed.view());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// 3000 bytes with a word at 100 and at 2000.
fn two_words() -> Vec<u8> {
    let mut bytes = vec![0u8; 3000];
    bytes[100..104].copy_from_slice(b"word");
    bytes[2000..2004].copy_from_slice(b"word");
    bytes
}

#[test]
fn typing_in_the_field_goes_to_the_first_match_and_back_when_there_is_none() {
    let (_dir, path) = file("a.bin", &two_words());
    let mut ed = opened(&path);
    ed.run("caret.set", json!({"offset": 50})).run("find.show", json!({"panel": "live"}));
    let type_in = |ed: &mut Ed, pattern: &str| _ = ed.run("find.set", json!({"pattern": pattern, "go": true}));
    type_in(&mut ed, "wor");
    wait(&mut ed, |ed| at(ed) == (102, 100));
    type_in(&mut ed, "worse");
    wait(&mut ed, |ed| at(ed) == (50, 50));
    assert!(ed.messages().is_empty(), "nothing is said while one types");
    type_in(&mut ed, "word");
    wait(&mut ed, |ed| at(ed) == (103, 100));
    type_in(&mut ed, "");
    wait(&mut ed, |ed| at(ed) == (50, 50));
    // Enter stays at what typing found and closes the field.
    type_in(&mut ed, "word");
    wait(&mut ed, |ed| at(ed) == (103, 100));
    let found = ed.s.run("find.next", &json!({"stay": true})).unwrap();
    assert_eq!((found, at(&ed), ed.s.panel), (json!({"start": 100, "end": 104}), (103, 100), None));
    // Who went elsewhere meanwhile stays there when the field closes.
    ed.run("find.show", json!({"panel": "live"}));
    type_in(&mut ed, "wo");
    wait(&mut ed, |ed| at(ed).1 == 100);
    ed.run("caret.set", json!({"offset": 7})).cmd("view.closePanel");
    assert_eq!(at(&ed), (7, 7));
}

#[test]
fn a_match_shows_in_rows_and_its_marks_go_with_the_panel() {
    let (_dir, path) = file("a.bin", &two_words());
    let mut ed = opened(&path);
    let view = ed.view();
    ed.cmd("find.show").run("find.set", json!({"pattern": "word"})).run("bytes.show", json!({"as": "map"}));
    ed.cmd("find.next");
    wait(&mut ed, |ed| at(ed).1 == 100);
    assert_eq!(shown(&ed).shown, Shown::Hex);
    wait(&mut ed, |ed| ed.s.bytes(view).unwrap().1.found().len() == 2);
    ed.cmd("view.closePanel");
    ed.s.sync_bytes(view);
    assert!(ed.s.bytes(view).unwrap().1.found().is_empty());
    ed.run("caret.set", json!({"offset": 200, "anchor": 100}));
    assert_eq!(ed.refused("find.useSelection", json!({})), "Select up to 64 bytes to look for them.");
}

#[test]
fn what_is_far_away_is_found_while_one_goes_on() {
    let (_dir, path) = file("huge.img", b"\0");
    let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    let far = 600 << 20;
    f.seek(SeekFrom::Start(far)).unwrap();
    f.write_all(b"needle").unwrap();
    drop(f);
    let mut ed = opened(&path);
    ed.run("find.set", json!({"pattern": "needle"})).cmd("find.next");
    wait(&mut ed, |ed| at(ed) == (far + 5, far));
    assert!(ed.s.bytes(ed.view()).unwrap().1.sought().is_none());
    ed.cmd("go.back");
    assert_eq!(at(&ed), (0, 0));
}

#[test]
fn a_version_that_was_written_since_is_read_before_anything_is_shown_of_it() {
    let (_dir, path) = file("a.bin", &vec![0; 300_000]);
    let mut ed = opened(&path);
    let view = ed.view();
    std::fs::write(&path, vec![1; 300_009]).unwrap();
    // Reading on tells that the file is another one; nobody has to watch it for that.
    ed.s.bytes(view).unwrap().1.source.bytes(250_000..250_003);
    ed.s.tick();
    let bytes = ed.s.bytes(view).unwrap().1;
    assert_eq!((bytes.len(), bytes.source.bytes(0..3)), (300_009, vec![1, 1, 1]));
}

#[test]
fn bytes_scroll_and_do_not_take_a_new_line() {
    let (_dir, path) = file("a.bin", &two_words());
    let mut ed = opened(&path);
    let view = ed.view();
    ed.s.view_mut(view).unwrap().rows = 10;
    let top = |ed: &Ed| ed.s.view(view).unwrap().scroll_row;
    let last = (ed.s.rows_of_bytes(view) - 10) as f64;
    for (by, row) in [(-5.0, 5.0), (2.0, 3.0), (100.0, 0.0), (-100_000.0, last)] {
        ed.run("view.scrollLines", json!({"amount": by}));
        assert_eq!(top(&ed), row, "{by}");
    }
    ed.s.view_mut(view).unwrap().reveal = None;
    ed.cmd("go.centre");
    assert_eq!(ed.s.view(view).unwrap().reveal, Some(notebrace_engine::view::Reveal::ForceCentre));
    assert_eq!(ed.refused("edit.newline", json!({})), "bytes are only shown here and cannot be changed");
    // A row of another width makes another rectangle, but the same stretch.
    ed.run("caret.set", json!({"offset": 40, "anchor": 2}));
    let mut v = shown(&ed);
    v.set_width(v.width + 8);
    assert_eq!((v.head, v.anchor), (40, 2));
    for (rect, selected) in [(false, (40, 2)), (true, (40, 40))] {
        ed.s.select_bytes(view, 2, 40, rect, None);
        ed.run("bytes.block", json!({"size": 4}));
        assert_eq!((at(&ed), shown(&ed).rect), (selected, false), "blocks of another size leave no rectangle of them");
    }
}

#[test]
fn readable_parts_are_listed_as_far_as_one_scrolls() {
    let words = 30_000;
    let (_dir, path) = file("a.bin", &b"word\0\0\0\0".repeat(words));
    let mut ed = opened(&path);
    let view = ed.view();
    let count = |ed: &Ed| ed.s.bytes(view).unwrap().1.strings.len();
    ed.run("bytes.show", json!({"as": "text"}));
    wait(&mut ed, |ed| count(ed) > 0 && !ed.s.bytes(view).unwrap().1.is_listing());
    let (first, bytes) = (count(&ed), ed.s.bytes(view).unwrap().1);
    assert!(first < words && bytes.has_more_strings() && !bytes.is_cut(), "{first}");
    assert_eq!(ed.s.rows_of_bytes(view), first as u64);
    ed.run("view.scrollLines", json!({"amount": -50_000.0}));
    wait(&mut ed, |ed| count(ed) == words && !ed.s.bytes(view).unwrap().1.is_listing());
    assert!(!ed.s.bytes(view).unwrap().1.has_more_strings());
    ed.keys("down down");
    assert_eq!(at(&ed), (16, 19));
    // Where nothing can be read there is nowhere to go.
    let (_dir, path) = file("b.bin", &[0; 50]);
    let mut ed = opened(&path);
    let view = ed.view();
    ed.run("bytes.show", json!({"as": "text"}));
    ed.s.sync_bytes(view);
    wait(&mut ed, |ed| !ed.s.bytes(view).unwrap().1.is_listing());
    ed.keys("down");
    assert_eq!((at(&ed), ed.s.rows_of_bytes(view)), ((0, 0), 0));
    // The map of the whole is read in the background too.
    ed.run("bytes.show", json!({"as": "map"}));
    ed.s.sync_bytes(view);
    wait(&mut ed, |ed| ed.s.bytes(view).unwrap().1.summed().is_none());
    assert_eq!(ed.s.bytes(view).unwrap().1.parts.len(), 1);
}

#[test]
fn bytes_of_a_file_that_is_gone_show_as_the_text_that_was_typed() {
    let (_dir, path) = file("a.txt", b"one\n");
    let mut ed = opened(&path);
    ed.type_("my ").cmd("tab.duplicate").cmd("view.asBytes");
    let saved = ed.s.snapshot();
    std::fs::remove_file(&path).unwrap();
    let mut again = Ed::empty();
    again.s.restore_saved(saved);
    assert!(!again.s.shows_bytes(again.view()));
    assert_eq!(again.text(), "my one\n");
    // One of the two tabs goes back to the text, the other one keeps the bytes.
    ed.cmd("tab.duplicate");
    let other = ed.view();
    assert!(ed.s.shows_bytes(other));
    ed.cmd("view.asText").cmd("tab.previous");
    assert!(!ed.s.shows_bytes(other) && ed.s.shows_bytes(ed.view()));
}

#[test]
fn bytes_without_a_secret_show_while_secrets_are_hidden() {
    let (_dir, path) = file("a.bin", &two_words());
    let mut ed = opened(&path);
    ed.set("hide_secrets", json!(true));
    let view = ed.view();
    assert!(!ed.s.hides_bytes(view));
    ed.run("bytes.copy", json!({"as": "hex"}));
}
