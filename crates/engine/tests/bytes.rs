//! Files shown as bytes: opening them, moving, copying, finding, and going back to text.
mod common;

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::Ed;
use notebrace_engine::bytes::{BytesView, Shown};
use notebrace_engine::palette::How;
use notebrace_engine::{PaletteKind, Request};
use serde_json::{Value, json};

fn file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().canonicalize().unwrap().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn opened(path: &Path) -> Ed {
    let mut ed = Ed::empty();
    ed.run("file.open", json!({"path": path}));
    ed
}

/// 256 bytes that start like no known file.
fn all_bytes() -> Vec<u8> {
    (0..=255).collect()
}

fn shown(ed: &Ed) -> BytesView {
    *ed.s.bytes(ed.view()).expect("bytes").0
}

/// The offset of the caret and of the other end of the selection.
fn at(ed: &Ed) -> (u64, u64) {
    let v = shown(ed);
    (v.head, v.anchor)
}

fn copied(ed: &mut Ed, form: &str) -> String {
    ed.run("bytes.copy", json!({"as": form}));
    ed.s.clipboard.latest().unwrap().text.clone()
}

fn error(ed: &mut Ed, id: &str, args: Value) -> String {
    ed.s.run(id, &args).expect_err(id).to_string()
}

/// Lets searches and lists go on until `done`, as a window that draws does.
#[track_caller]
fn wait(ed: &mut Ed, done: impl Fn(&Ed) -> bool) {
    let start = Instant::now();
    while !done(ed) {
        assert!(start.elapsed() < Duration::from_secs(20), "still waiting");
        ed.s.tick();
        ed.s.sync_bytes(ed.view());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn restart(ed: &Ed) -> Ed {
    let saved = serde_json::to_string(&ed.s.snapshot()).unwrap();
    let mut next = Ed::empty();
    next.s.restore_saved(serde_json::from_str(&saved).unwrap());
    next
}

#[test]
fn a_file_that_is_no_text_opens_as_bytes_and_goes_to_text_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.bin", b"\0\0\0plain words\xff");
    let mut ed = opened(&path);
    assert_eq!((ed.s.current().unwrap().1.title(), shown(&ed).shown, ed.text().as_str()), ("a.bin".into(), Shown::Hex, ""));
    ed.run("go.offset", json!({"offset": "3"})).cmd("view.asText");
    assert!(!ed.s.shows_bytes(ed.view()) && ed.text().contains("plain words"), "{}", ed.text());
    assert!(ed.marked().contains("|plain"), "at the same place: {}", ed.marked());
    ed.cmd("view.asBytes");
    assert_eq!(at(&ed), (3, 3));
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\0\0plain words\xff");
    // A file that is text goes back to the very same one, with what can be undone.
    let path = file(&dir, "b.txt", "caf\u{e9} one\r\ntwo\r\n".as_bytes());
    let mut ed = opened(&path);
    ed.run("caret.moveTo", json!({"to": "fileEnd"})).type_("x").cmd("file.save");
    ed.run("caret.set", json!({"line": 2, "column": 1})).cmd("view.asBytes");
    assert_eq!((at(&ed).0, shown(&ed).shown), (11, Shown::Hex), "two bytes for the accent and two for the line break");
    assert_eq!(ed.s.bytes(ed.view()).unwrap().1.len(), 17);
    ed.run("caret.move", json!({"by": "characters", "forward": true})).cmd("view.asText");
    assert!(ed.text() == "caf\u{e9} one\ntwo\nx" && ed.marked().contains("t|wo"), "{}", ed.marked());
    ed.cmd("edit.undo");
    assert_eq!(ed.text(), "caf\u{e9} one\ntwo\n");
}

#[test]
fn undo_does_not_lead_to_an_empty_text_that_would_empty_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.bin", b"\0\0\0words\n");
    let mut ed = opened(&path);
    ed.cmd("view.asText").cmd("edit.undo");
    assert_eq!((ed.text().as_str(), ed.s.current().unwrap().1.is_dirty()), ("\0\0\0words\n", false));
    ed.type_("x").cmd("edit.undo").cmd("edit.undo").cmd("file.save");
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\0\0words\n");
    // What was a text before it was bytes is there again with one step.
    let path = file(&dir, "b.txt", b"one\n");
    let mut ed = opened(&path);
    ed.type_("x").cmd("file.save");
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, b"\0\x01\x02").unwrap();
    let view = ed.view();
    ed.wait(|s| s.shows_bytes(view));
    ed.cmd("view.asText").cmd("edit.undo");
    assert_eq!(ed.text(), "xone\n");
    ed.cmd("edit.undo");
    assert_eq!(ed.text(), "one\n");
    ed.cmd("edit.redo").cmd("edit.redo");
    assert_eq!((ed.text().as_str(), ed.s.current().unwrap().1.is_dirty()), ("\0\u{1}\u{2}", false));
}

#[test]
fn a_text_that_is_too_large_shows_its_bytes_and_goes_on_doing_so() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.log", &b"a line of a log\n".repeat(1000));
    let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    let len = notebrace_engine::files::MAX_FILE_SIZE + 5;
    if f.set_len(len).is_err() {
        return;
    }
    let mut ed = opened(&path);
    let view = ed.view();
    assert!(ed.s.shows_bytes(view) && ed.messages().concat().contains("too large to open as text"));
    // Another program writes more to it.
    std::thread::sleep(Duration::from_millis(20));
    f.seek(SeekFrom::End(0)).unwrap();
    f.write_all(b"more").unwrap();
    ed.wait(|s| s.bytes(view).is_some_and(|(_, b)| b.len() == len + 4));
    ed.cmd("file.revert");
    assert!(ed.s.shows_bytes(view) && ed.messages().is_empty(), "nothing went wrong");
    assert!(error(&mut ed, "view.asText", json!({})).contains("too large"));
    assert!(ed.s.shows_bytes(view));
}

#[test]
fn unsaved_text_stays_and_its_file_shows_as_it_is_on_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.txt", b"saved\n");
    let mut ed = opened(&path);
    ed.type_("not ");
    ed.messages();
    ed.cmd("view.asBytes");
    assert!(ed.messages().concat().contains("on the disk"));
    assert_eq!(ed.s.bytes(ed.view()).unwrap().1.source.bytes(0..9), b"saved\n");
    for (id, args) in [("text.insert", json!({"characters": "x"})), ("edit.undo", json!({})), ("edit.delete", json!({})), ("lines.delete", json!({}))]
    {
        assert!(error(&mut ed, id, args).contains("cannot be changed"), "{id}");
    }
    assert!(error(&mut ed, "fold.all", json!({})).contains("Show as Text"));
    let mut again = restart(&ed);
    again.cmd("view.asText");
    ed.cmd("view.asText");
    assert_eq!((ed.text().as_str(), again.text().as_str()), ("not saved\n", "not saved\n"));
    assert!(ed.s.current().unwrap().1.is_dirty() && again.s.current().unwrap().1.is_dirty());
    // A text without a file has no bytes to show.
    let mut ed = Ed::new("new|");
    assert!(error(&mut ed, "view.asBytes", json!({})).contains("Save it"));
}

#[test]
fn saving_bytes_shown_as_text_asks_when_it_would_change_more_than_was_typed() {
    let dir = tempfile::tempdir().unwrap();
    for (bytes, asks) in [(&b"\0\0\0one\r\ntwo\n"[..], true), (b"\0\0\0one\ntwo\n", false), (b"\0\0\0\x81\xff\xfe", false)] {
        for started_again in [false, true] {
            let path = file(&dir, "a.dat", bytes);
            let mut ed = opened(&path);
            ed.cmd("view.asText");
            if started_again {
                ed = restart(&ed);
            }
            ed.type_("x").s.requests.clear();
            ed.cmd("file.save");
            assert_eq!(ed.s.requests.iter().any(|r| matches!(r, Request::ConfirmLossy(_))), asks, "{bytes:?}");
            assert_eq!(std::fs::read(&path).unwrap() == bytes, asks);
        }
    }
}

#[test]
fn offsets_are_gone_to_from_the_start_and_from_the_caret() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.bin", &all_bytes()));
    for (text, to) in [("16", 16), ("0x20", 32), ("+0x10", 48), ("-8", 40), ("0", 0), ("255", 255)] {
        ed.run("go.offset", json!({"offset": text}));
        assert_eq!(at(&ed), (to, to), "{text}");
    }
    // The window has yet to scroll there, also when a click comes before it does.
    let view = ed.view();
    let reveal = ed.s.views[&view].reveal;
    ed.s.select_bytes(view, 255, 255, false, None);
    assert!(reveal.is_some() && ed.s.views[&view].reveal == reveal);
    for text in ["256", "+1", "0x100"] {
        assert!(error(&mut ed, "go.offset", json!({"offset": text})).contains("0xFF"), "{text}");
    }
    for text in ["abc", "-300", ""] {
        assert!(error(&mut ed, "go.offset", json!({"offset": text})).contains("leads to no byte"), "{text}");
    }
    assert_eq!(at(&ed), (255, 255));
    ed.cmd("go.back");
    assert_eq!(at(&ed).0, 0);
    ed.cmd("go.forward");
    assert_eq!(at(&ed).0, 255);
    ed.s.requests.clear();
    ed.cmd("go.line");
    assert!(matches!(ed.s.requests.front(), Some(Request::Prompt { command: "go.offset", .. })));
    // Only where bytes show, and an empty file has no last byte to name.
    assert!(!Ed::new("a|").s.is_enabled("go.offset"));
    let mut ed = opened(&file(&dir, "empty.txt", b""));
    ed.cmd("view.asBytes");
    assert_eq!(error(&mut ed, "go.offset", json!({"offset": "0"})), "This file is empty.");
}

#[test]
fn the_caret_moves_and_selects_with_the_usual_keys() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.bin", &all_bytes()));
    ed.keys("right right down");
    assert_eq!(at(&ed), (18, 18));
    ed.keys("shift+right shift+down");
    assert_eq!(at(&ed), (35, 18));
    ed.keys("super+right");
    assert_eq!(at(&ed), (47, 47));
    ed.keys("super+shift+left");
    assert_eq!(at(&ed), (32, 47));
    ed.keys("super+down");
    assert_eq!(at(&ed), (255, 255));
    ed.keys("right down pagedown");
    assert_eq!(at(&ed), (255, 255));
    ed.keys("super+shift+up");
    assert_eq!(at(&ed), (0, 255));
    ed.keys("escape");
    assert_eq!(at(&ed), (0, 0));
    ed.keys("super+a");
    assert_eq!(at(&ed), (255, 0));
    ed.keys("escape up left");
    assert_eq!(at(&ed), (238, 238));
    ed.run("bytes.block", json!({"size": 8})).run("caret.move", json!({"by": "words", "forward": true}));
    assert_eq!(at(&ed).0, 240);
}

#[test]
fn every_form_of_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.bin", b"\0\xde\xad\"hi\"\0\x01"));
    ed.s.select_bytes(ed.view(), 1, 5, false, None);
    ed.keys("super+c");
    assert_eq!(ed.s.clipboard.latest().unwrap().text, "de ad 22 68 69");
    assert!(ed.s.requests.iter().any(|r| *r == Request::SetClipboard("de ad 22 68 69".into())));
    assert_eq!(copied(&mut ed, "c"), "unsigned char bytes[5] = {\n    0xde, 0xad, 0x22, 0x68, 0x69,\n};");
    assert_eq!(copied(&mut ed, "rust"), "let bytes: [u8; 5] = [\n    0xde, 0xad, 0x22, 0x68, 0x69,\n];");
    assert_eq!(copied(&mut ed, "python"), "b\"\\xde\\xad\\\"hi\"");
    assert_eq!(copied(&mut ed, "base64"), "3q0iaGk=");
    ed.s.select_bytes(ed.view(), 4, 5, false, None);
    assert_eq!(copied(&mut ed, "text"), "hi");
    assert!(ed.s.run("bytes.copy", &json!({"as": "morse"})).is_err());
    // A rectangle is its rows, and ends with the file.
    let mut ed = opened(&file(&dir, "b.bin", &all_bytes()[..43]));
    ed.s.select_bytes(ed.view(), 5, 16 * 2 + 7, true, None);
    assert_eq!(copied(&mut ed, "hex"), "05 06 07\n15 16 17\n25 26 27", "{:?}", shown(&ed));
    ed.run("bytes.block", json!({"size": 4}));
    ed.s.select_bytes(ed.view(), 5, 16 * 2 + 9, true, None);
    assert_eq!(copied(&mut ed, "hex"), "04 05 06 07 08 09 0a 0b\n14 15 16 17 18 19 1a 1b\n24 25 26 27 28 29 2a");
}

#[test]
fn too_much_is_not_copied() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "big.bin", b"\0");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(40 << 20).unwrap();
    let mut ed = opened(&path);
    ed.cmd("select.all");
    assert_eq!(error(&mut ed, "edit.copy", json!({})), "40 MB are selected, which is too much to copy. At most 16 MB can be copied at once.");
    assert!(ed.s.clipboard.latest().is_none());
    let mut empty = opened(&file(&dir, "empty", b""));
    empty.cmd("view.asBytes").cmd("select.all");
    assert!(error(&mut empty, "edit.copy", json!({})).contains("no bytes"));
    empty.keys("right down super+down super+left").run("bytes.show", json!({"as": "map"})).keys("right down");
    assert_eq!(at(&empty), (0, 0));
}

#[test]
fn find_looks_for_bytes_and_text_both_ways() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = vec![0u8; 3 << 20];
    data[100..104].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    data[2 << 20..(2 << 20) + 4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    data[5000..5008].copy_from_slice(b"Password");
    let mut ed = opened(&file(&dir, "a.bin", &data));
    ed.run("find.show", json!({"panel": "find"})).run("find.set", json!({"pattern": "de ad be ef", "go": true}));
    wait(&mut ed, |ed| at(ed).0 == 103);
    assert_eq!(at(&ed), (103, 100));
    let view = ed.view();
    wait(&mut ed, |ed| ed.s.match_position(view) == (Some(1), 2) && !ed.s.bytes(view).unwrap().1.is_counting());
    ed.cmd("find.next");
    wait(&mut ed, |ed| at(ed).1 == 2 << 20);
    assert_eq!(ed.s.match_position(view), (Some(2), 2));
    ed.messages();
    ed.cmd("find.next");
    wait(&mut ed, |ed| at(ed).1 == 100);
    assert_eq!(ed.messages(), ["Found from the top"]);
    ed.cmd("find.previous");
    wait(&mut ed, |ed| at(ed).1 == 2 << 20);
    // Text, whatever its case, unless the case counts.
    ed.run("find.set", json!({"pattern": "password", "go": true}));
    wait(&mut ed, |ed| at(ed) == (5007, 5000));
    wait(&mut ed, |ed| ed.s.bytes(view).unwrap().1.found_in(0..5001).len() == 1);
    ed.run("find.set", json!({"pattern": "password", "case": true})).cmd("find.next");
    wait(&mut ed, |ed| ed.s.next_tick().is_none());
    assert!(ed.messages().contains(&"No match".to_owned()));
    // The switch takes digits for text, and back.
    ed.run("find.set", json!({"pattern": "00 00", "case": false}));
    assert!(ed.s.find.means_bytes());
    ed.run("find.toggle", json!({"option": "bytes"}));
    assert!(!ed.s.find.means_bytes() && ed.s.find.as_bytes == Some(false));
    ed.run("find.toggle", json!({"option": "bytes"}));
    assert!(ed.s.find.means_bytes() && ed.s.find.as_bytes.is_none());
    ed.run("find.set", json!({"pattern": "xyz"})).run("find.toggle", json!({"option": "bytes"}));
    assert!(error(&mut ed, "find.next", json!({})).contains("de ad be ef"));
    ed.run("find.set", json!({"bytes": false, "pattern": ""}));
    // What is selected goes into the field.
    ed.s.select_bytes(view, 101, 102, false, None);
    ed.cmd("find.useSelection");
    assert_eq!((ed.s.find.pattern.as_str(), ed.s.find.means_bytes()), ("ad be", true));
    ed.s.select_bytes(view, 102, 102, false, None);
    ed.cmd("find.useSelection");
    assert_eq!((ed.s.find.pattern.as_str(), ed.s.find.means_bytes()), ("0xbe", true));
    // It was not the user who chose bytes, so a text typed next is a text.
    ed.run("find.set", json!({"pattern": "hello"}));
    assert!(!ed.s.find.means_bytes());
    // Escape in Find While Typing goes back.
    ed.cmd("view.closePanel").run("caret.set", json!({"offset": 7}));
    ed.s.find.pattern.clear();
    ed.run("find.show", json!({"panel": "live"})).run("find.set", json!({"pattern": "be ef", "go": true}));
    wait(&mut ed, |ed| at(ed).1 == 102);
    ed.cmd("view.closePanel");
    assert_eq!(at(&ed), (7, 7));
}

#[test]
fn a_search_through_gigabytes_goes_on_in_the_background_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "huge.img", b"\0");
    let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    if f.set_len(5 << 30).is_err() {
        return;
    }
    f.seek(SeekFrom::End(-10)).unwrap();
    f.write_all(b"needle").unwrap();
    drop(f);
    let start = Instant::now();
    let mut ed = opened(&path);
    ed.keys("super+down");
    assert_eq!(at(&ed).0, (5 << 30) - 1);
    ed.keys("super+up").run("find.set", json!({"pattern": "needle"}));
    ed.cmd("find.next");
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    let view = ed.view();
    assert!(ed.s.bytes(view).unwrap().1.sought().is_some() && ed.s.next_tick().is_some());
    ed.keys("escape");
    assert!(ed.s.bytes(view).unwrap().1.sought().is_none());
    // Backwards from the start goes round to the end at once.
    ed.cmd("find.previous");
    wait(&mut ed, |ed| at(ed).1 == (5 << 30) - 10);
}

#[test]
fn strings_and_the_map_are_made_when_they_are_looked_at() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = vec![0u8; 100_000];
    data[300..305].copy_from_slice(b"first");
    data[70_000..70_012].copy_from_slice(b"s\0e\0c\0o\0n\0d\0");
    let mut ed = opened(&file(&dir, "a.bin", &data));
    ed.s.sync_bytes(ed.view());
    let view = ed.view();
    assert!(ed.s.bytes(view).unwrap().1.strings.is_empty() && ed.s.bytes(view).unwrap().1.parts.is_empty());
    ed.run("bytes.show", json!({"as": "text"}));
    wait(&mut ed, |ed| ed.s.bytes(view).unwrap().1.strings.len() == 2 && !ed.s.bytes(view).unwrap().1.is_listing());
    ed.keys("down");
    assert_eq!(at(&ed), (300, 304));
    ed.keys("down super+c");
    assert_eq!(ed.s.clipboard.latest().unwrap().text, "second");
    ed.keys("enter");
    assert_eq!((shown(&ed).shown, at(&ed).0), (Shown::Hex, 70_000));
    ed.run("bytes.show", json!({"as": "map"}));
    wait(&mut ed, |ed| ed.s.bytes(view).unwrap().1.parts.len() == 100_000usize.div_ceil(256));
    ed.run("caret.set", json!({"offset": 0})).keys("right right");
    assert_eq!(at(&ed).0, 512);
    assert!(error(&mut ed, "bytes.show", json!({"as": "picture"})).contains("no picture"));
}

#[test]
fn pictures_show_as_pictures_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"));
    assert_eq!(shown(&ed).shown, Shown::Picture);
    ed.run("go.offset", json!({"offset": "12"}));
    assert_eq!((shown(&ed).shown, at(&ed).0), (Shown::Hex, 12));
}

#[test]
fn bytes_come_back_as_they_were_after_closing_and_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.bin", &all_bytes()));
    ed.run("bytes.row", json!({"bytes": 8})).run("bytes.block", json!({"size": 2})).run("bytes.order", json!({"little": true}));
    ed.run("bytes.show", json!({"as": "bits"}));
    ed.s.select_bytes(ed.view(), 20, 30, false, None);
    let want = shown(&ed);
    let same = |v: BytesView| (v.shown, v.columns, v.head, v.anchor) == (want.shown, want.columns, want.head, want.anchor);
    assert!(same(shown(&restart(&ed))));
    let saved = ed.s.tab_alone(ed.view()).unwrap();
    let mut other = Ed::empty();
    other.s.restore_saved(serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap());
    assert!(same(shown(&other)), "in a window of its own");
    ed.cmd("file.close").cmd("file.reopenClosed");
    assert!(same(shown(&ed)));
    // A new tab has the same rows.
    ed.run("file.open", json!({"path": file(&dir, "b.bin", &all_bytes())}));
    assert_eq!((shown(&ed).columns, shown(&ed).shown), (want.columns, Shown::Hex));
    // The file is shorter now, and another one is gone.
    std::fs::write(dir.path().join("a.bin"), [0, 1, 2]).unwrap();
    std::fs::remove_file(dir.path().join("b.bin")).unwrap();
    let next = restart(&ed);
    assert_eq!((next.s.tabs().count(), at(&next)), (1, (2, 2)));
    // Something else is there now, which is no picture.
    let picture = file(&dir, "d.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    let mut ed = opened(&picture);
    assert_eq!(shown(&ed).shown, Shown::Picture);
    ed.cmd("file.close");
    std::fs::write(&picture, [0, 1, 2]).unwrap();
    ed.cmd("file.reopenClosed");
    assert_eq!(shown(&ed).shown, Shown::Hex);
    // A text that was shown as bytes is so again.
    let mut ed = opened(&file(&dir, "c.txt", b"text\n"));
    ed.cmd("view.asBytes");
    assert_eq!(shown(&restart(&ed)).shown, Shown::Hex);
}

#[test]
fn a_file_that_changes_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, "a.rs", &all_bytes());
    let mut ed = opened(&path);
    ed.keys("super+down");
    let view = ed.view();
    let bytes = |ed: &Ed| ed.s.bytes(view).map(|(_, b)| b.source.bytes(0..300)).unwrap_or_default();
    let write = |new: &[u8]| {
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, new).unwrap();
    };
    write(&[0, 9, 9]);
    ed.wait(|s| s.bytes(view).is_some_and(|(_, b)| b.len() == 3));
    assert_eq!((bytes(&ed), at(&ed)), (vec![0, 9, 9], (2, 2)));
    // Empty for a moment, as files are that are being written.
    write(&[]);
    ed.wait(|s| s.bytes(view).is_some_and(|(_, b)| b.is_empty()));
    write(&[0, 0]);
    ed.wait(|s| s.bytes(view).is_some_and(|(_, b)| b.len() == 2));
    std::fs::remove_file(&path).unwrap();
    ed.wait(|s| s.doc_of(view).unwrap().missing);
    write(&[0, 0, 0, 3]);
    ed.wait(|s| !s.doc_of(view).unwrap().missing && s.bytes(view).is_some_and(|(_, b)| b.len() == 4));
    // It is text now, and then bytes again.
    write(b"words\n");
    ed.wait(|s| !s.shows_bytes(view));
    assert_eq!(ed.text(), "words\n");
    assert_eq!(ed.s.current().unwrap().1.language().key, "rust", "found by its name once it is text");
    write(&[0, 1, 2]);
    ed.wait(|s| s.shows_bytes(view));
    assert!(ed.text().is_empty() && ed.s.current().unwrap().1.read_only);
    // One that turns out to be large goes without colours.
    let large = file(&dir, "large.rs", &[0, 1, 2]);
    ed.set("large_file_limit", json!(5)).run("file.open", json!({"path": large}));
    let view = ed.view();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&large, b"fn large() {}\n").unwrap();
    ed.wait(|s| !s.shows_bytes(view));
    assert_eq!((ed.text().as_str(), ed.s.current().unwrap().1.language().key.as_str()), ("fn large() {}\n", "plain"));
    // A text shown as bytes follows too.
    let text = file(&dir, "b.txt", b"one\n");
    ed.run("file.open", json!({"path": text})).cmd("view.asBytes");
    let view = ed.view();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&text, b"one two\n").unwrap();
    ed.wait(|s| s.bytes(view).is_some_and(|(_, b)| b.len() == 8));
    ed.cmd("view.asText");
    assert_eq!(ed.text(), "one two\n");
}

#[test]
fn secrets_stay_hidden_among_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let env = file(&dir, ".env", b"DB_PASSWORD=plum-Orchard-42\n");
    let key = file(&dir, "server.key", b"\x30\x82\0\x01secret part of a key");
    let config = file(&dir, "a.json", b"{\"password\": \"plum-Orchard-42\"}\n");
    let plain = file(&dir, "b.json", b"{\"port\": 3000}\n");
    // A large text is not looked through for them, so nothing of it shows.
    for (path, limit, hidden) in [(&env, 1000, true), (&key, 1000, true), (&config, 1000, true), (&plain, 1000, false), (&plain, 5, true)] {
        let mut ed = opened(path);
        ed.set("large_file_limit", json!(limit));
        ed.s.set_for_window("hide_secrets", json!(true));
        if !ed.s.shows_bytes(ed.view()) {
            ed.cmd("view.asBytes");
        }
        let view = ed.view();
        assert_eq!(ed.s.hides_bytes(view), hidden, "{path:?}");
        ed.cmd("select.all");
        for form in ["hex", "text", "c", "rust", "python", "base64"] {
            assert_eq!(ed.s.run("bytes.copy", &json!({"as": form})).is_err(), hidden);
        }
        assert_eq!(ed.s.run("edit.copy", &json!({})).is_err(), hidden);
        assert_eq!(ed.s.run("find.useSelection", &json!({})).is_err(), hidden);
        ed.run("find.show", json!({"panel": "find"})).run("find.set", json!({"pattern": "o", "go": true}));
        assert_eq!(ed.s.run("find.next", &json!({})).is_err(), hidden);
        for form in ["text", "map", "hex"] {
            ed.run("bytes.show", json!({"as": form}));
            for _ in 0..20 {
                ed.s.tick();
                ed.s.sync_bytes(view);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let bytes = ed.s.bytes(view).unwrap().1;
        assert_eq!((bytes.strings.is_empty(), bytes.found().is_empty()), (hidden, hidden), "{path:?}");
        // Switched off, everything shows.
        ed.s.set_for_window("hide_secrets", json!(false));
        assert!(!ed.s.hides_bytes(view));
        ed.run("bytes.copy", json!({"as": "hex"}));
    }
}

#[test]
fn text_commands_are_not_offered_and_places_in_text_lead_to_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.txt", b"one\ntwo\nthree\n"));
    ed.cmd("view.asBytes").cmd("tools.commands");
    let labels: Vec<String> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect();
    assert!(labels.iter().any(|l| l == "View: Show as Text") && labels.iter().any(|l| l == "Bytes: Copy as C Array"));
    assert!(!labels.iter().any(|l| l == "Lines: Join Lines" || l == "View: Show as Bytes" || l == "Edit: Undo"));
    ed.s.palette_cancel();
    let view = ed.view();
    ed.run("go.place", json!({"line": 2, "column": 2}));
    assert!(!ed.s.shows_bytes(view) && ed.marked() == "one\nt|wo\nthree\n", "{}", ed.marked());
    // Looking at a line in the list and leaving it shows the bytes again.
    ed.cmd("view.asBytes");
    ed.s.show_palette(PaletteKind::ByName(":3".into()));
    ed.s.palette_cancel();
    assert!(ed.s.shows_bytes(view));
    // A symbol leads to the text as well, not to the byte with the same number.
    let mut ed = opened(&file(&dir, "a.rs", b"fn one() {}\r\n\r\nfn two() {}\r\n"));
    ed.cmd("view.asBytes");
    ed.s.show_palette(PaletteKind::ByName("@two".into()));
    ed.s.palette_accept(How::Here);
    assert!(ed.marked().contains("fn |two"), "{}", ed.marked());
    assert!(!ed.s.shows_bytes(ed.view()));
}

#[test]
fn two_tabs_of_one_file_show_it_each_in_its_own_way() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = opened(&file(&dir, "a.txt", b"one\ntwo\n"));
    let text = ed.view();
    ed.cmd("tab.duplicate").cmd("view.asBytes");
    let bytes = ed.view();
    assert!(ed.s.shows_bytes(bytes) && !ed.s.shows_bytes(text));
    ed.s.activate(text);
    ed.type_("x").cmd("file.save");
    ed.s.activate(bytes);
    ed.wait(|s| s.bytes(bytes).is_some_and(|(_, b)| b.source.bytes(0..3) == b"xon"));
    ed.cmd("file.close");
    assert!(ed.s.doc_of(text).unwrap().bytes.is_none(), "nobody looks at them any more");
}
