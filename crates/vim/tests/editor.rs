//! What Vim leaves to the editor around it, which the real Vim cannot answer: files, settings, panes,
//! folds, the clipboard, and the calls that the editor makes.

mod common;

use std::ops::Range;

use common::{Plain, chord, press};
use notebrace_config::keys::{Chord, Key, Mods};
use notebrace_text::{Buffer, Edit, Sel, Selections};
use notebrace_vim::{Host, Mode, Options, Place, Taken, Vim, help};
use serde_json::{Value, json};

const TEXT: &str = "one two\nthree four\nfive\n";

fn after(keys: &str) -> (Vim, Plain) {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, keys);
    (vim, host)
}

/// The commands of the editor that the keys ran.
fn ran(keys: &str) -> Vec<(String, Value)> {
    after(keys).1.ran
}

fn command(name: &str, args: Value) -> (String, Value) {
    (name.to_owned(), args)
}

/// What the keys made Vim say.
fn said(keys: &str) -> Vec<String> {
    after(keys).1.said
}

#[test]
fn files_are_saved_opened_and_closed_by_the_editor() {
    assert_eq!(ran(":w\r"), [command("file.save", json!({}))]);
    assert_eq!(ran(":%w\r"), [command("file.save", json!({}))]);
    assert_eq!(ran(":w other.txt\r"), [command("file.saveAs", json!({ "path": "other.txt" }))]);
    assert_eq!(ran(":wa\r"), [command("file.saveAll", json!({}))]);
    assert_eq!(ran(":wq\r"), [command("file.save", json!({})), command("file.close", json!({}))]);
    assert_eq!(ran(":x\r"), [command("file.save", json!({})), command("file.close", json!({}))]);
    assert_eq!(ran(":q\r"), [command("file.close", json!({}))]);
    assert_eq!(ran(":q!\r"), [command("file.close", json!({ "force": true }))]);
    assert_eq!(ran(":qa\r"), [command("app.quit", json!({}))]);
    assert_eq!(ran(":e other.txt\r"), [command("file.open", json!({ "path": "other.txt" }))]);
    assert_eq!(ran(":e!\r"), [command("file.revert", json!({}))]);
    assert_eq!(ran(":bn\r"), [command("tab.next", json!({}))]);
    assert_eq!(ran(":bp\r"), [command("tab.previous", json!({}))]);
    assert_eq!(ran(":sp\r"), [command("tab.secondView", json!({}))]);
    assert_eq!(ran(":vs other.txt\r"), [command("file.open", json!({ "path": "other.txt", "beside": true }))]);
}

#[test]
fn a_text_without_a_file_is_closed_without_saving() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.path = None;
    press(&mut vim, &mut host, ":wq\r");
    assert_eq!(host.ran, [command("file.close", json!({}))]);
    // The editor said why it could not, and Vim says it again.
    assert_eq!(host.said, ["There is nothing to close"]);
}

#[test]
fn commands_that_make_no_sense_are_told() {
    assert_eq!(said(":e\r"), ["The name of a file is missing, or ! to read this one again"]);
    assert_eq!(said(":q now\r"), ["Nothing is known for this: now"]);
    assert_eq!(said(":2w\r"), ["No lines can be given for :write"]);
    assert_eq!(said(":3,2d\r"), ["The first line comes after the last one"]);
    assert_eq!(said(":frob\r"), ["There is no such command: frob"]);
    assert!(ran(":e\r").is_empty());
}

#[test]
fn settings_go_to_the_editor() {
    let set = |name: &str, value: Value| command("settings.set", json!({ "name": name, "value": value, "window": true }));
    assert_eq!(ran(":set nu\r"), [set("line_numbers", json!(true))]);
    assert_eq!(ran(":set nonumber\r"), [set("line_numbers", json!(false))]);
    assert_eq!(ran(":set rnu!\r"), [set("count_from_caret", json!(true))]);
    assert_eq!(ran(":set invwrap\r"), [set("wrap_lines", json!(true))]);
    assert_eq!(ran(":set list\r"), [set("visible_blanks", json!("always"))]);
    assert_eq!(ran(":set nolist\r"), [set("visible_blanks", json!("selected"))]);
    assert_eq!(ran(":set nu list\r"), [set("line_numbers", json!(true)), set("visible_blanks", json!("always"))]);
    // The way back depends on what the editor says the setting is now.
    assert_eq!(ran(":set nu\r:set nu!\r"), [set("line_numbers", json!(true)), set("line_numbers", json!(false))]);
    assert_eq!(ran(":set list\r:set invlist\r").last(), Some(&set("visible_blanks", json!("selected"))));
}

#[test]
fn settings_are_told() {
    assert_eq!(said(":set nu?\r"), ["nonumber"]);
    assert_eq!(said(":set nu\r:set nu?\r"), ["number"]);
    assert_eq!(said(":set list\r:set list?\r"), ["list"]);
    assert_eq!(said(":set ic?\r:set ic\r:set ic?\r:set noic\r:set ic?\r"), ["noignorecase", "ignorecase", "noignorecase"]);
    assert_eq!(said(":set\r"), ["nonumber  norelativenumber  nowrap  noignorecase  nolist"]);
    assert_eq!(said(":set frob\r"), ["There is no such option: frob"]);
    // `ic` is Vim's own: no setting of the editor is changed.
    assert!(ran(":set ic\r").is_empty());
}

#[test]
fn ignoring_the_case_finds_more() {
    let (vim, host) = after(":set ic\r/FIVE\r");
    assert_eq!(host.carets.newest().head, TEXT.find("five").unwrap_or_default());
    assert_eq!(vim.mode(), Mode::Normal);
}

#[test]
fn folds_tabs_and_panes_belong_to_the_editor() {
    assert_eq!(ran("za"), [command("fold.toggleLine", json!({ "line": 0 }))]);
    assert_eq!(ran("zo"), [command("fold.unfold", json!({}))]);
    assert_eq!(ran("zc"), [command("fold.fold", json!({}))]);
    assert_eq!(ran("zR"), [command("fold.unfoldAll", json!({}))]);
    assert_eq!(ran("zM"), [command("fold.all", json!({}))]);
    assert_eq!(ran("gt"), [command("tab.next", json!({}))]);
    assert_eq!(ran("3gt"), [command("tab.select", json!({ "index": 2 }))]);
    assert_eq!(ran("2gT"), [command("tab.previous", json!({})), command("tab.previous", json!({}))]);
    assert_eq!(ran("gd"), [command("go.definition", json!({}))]);
    assert_eq!(ran("\x17w"), [command("pane.focusNext", json!({ "forward": true }))]);
    assert_eq!(ran("2\x17w"), [command("pane.focus", json!({ "index": 1 }))]);
    assert_eq!(ran("\x17l"), [command("pane.focusNext", json!({ "forward": true }))]);
    assert_eq!(ran("\x17h"), [command("pane.focusNext", json!({ "forward": false }))]);
    assert_eq!(ran("\x17s"), [command("tab.secondView", json!({}))]);
    assert_eq!(ran("v\x17v"), [command("tab.secondView", json!({}))]);
    assert_eq!(ran("\x17c"), [command("pane.close", json!({}))]);
    assert!(ran("\x17x").is_empty());
    assert!(ran("zx").is_empty());
    assert!(ran("gx").is_empty());
}

#[test]
fn a_fold_is_toggled_where_it_begins() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.folds.push(0..2);
    host.carets = Selections::caret(TEXT.find("three").unwrap_or_default());
    press(&mut vim, &mut host, "za");
    assert_eq!(host.ran, [command("fold.toggleLine", json!({ "line": 0 }))]);
}

#[test]
fn comments_are_made_with_the_sign_of_the_language() {
    let (vim, host) = after("gcj");
    assert_eq!(host.text.to_text(), "// one two\n// three four\nfive\n");
    assert_eq!(vim.mark('['), Some([1, 0]));
    let (_, host) = after("gcjgcj");
    assert_eq!(host.text.to_text(), TEXT);
    let mut host = Plain::new("  a\n\n    b\n");
    press(&mut Vim::default(), &mut host, "gcG");
    assert_eq!(host.text.to_text(), "  // a\n\n  //   b\n");
    press(&mut Vim::default(), &mut host, "gcG");
    assert_eq!(host.text.to_text(), "  a\n\n    b\n");
    let mut host = Plain::new("a\n//b\n");
    press(&mut Vim::default(), &mut host, "jgcc");
    assert_eq!(host.text.to_text(), "a\nb\n");
}

#[test]
fn without_a_sign_the_editor_makes_comments_and_indents() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.options.line_comment = None;
    press(&mut vim, &mut host, "gcc");
    assert_eq!(host.ran, [command("lines.comment", json!({}))]);
    let (vim, host) = after("j=j");
    assert_eq!(host.ran, [command("lines.reindent", json!({}))]);
    assert_eq!(vim.mark('['), Some([2, 0]));
    assert_eq!(host.carets.newest().head, TEXT.find("three").unwrap_or_default());
    // `.` does it again.
    let (_, host) = after("==j.");
    assert_eq!(host.ran.len(), 2);
}

#[test]
fn the_clipboard_is_a_register() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "\"+yy");
    assert_eq!(host.clipboard, "one two\n");
    host.clipboard = "from elsewhere".into();
    press(&mut vim, &mut host, "\"+P");
    assert_eq!(host.text.to_text(), "from elsewhereone two\nthree four\nfive\n");
    host.clipboard = "a line\n".into();
    press(&mut vim, &mut host, "\"+p");
    assert_eq!(host.text.line(1), "a line");
    // What Vim put there itself it knows as a block.
    press(&mut vim, &mut host, "gg\x16j\"+y\"+P");
    assert_eq!(host.text.line(0), "ffrom elsewhereone two");
    host.clipboard.clear();
    press(&mut vim, &mut host, "\"+p");
    assert_eq!(host.said, ["Nothing is in register +"]);
}

#[test]
fn with_the_setting_everything_goes_through_the_clipboard() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.options.clipboard = true;
    press(&mut vim, &mut host, "yiw");
    assert_eq!(host.clipboard, "one");
    press(&mut vim, &mut host, "jdd");
    assert_eq!(host.clipboard, "three four\n");
    host.clipboard = "x".into();
    press(&mut vim, &mut host, "P");
    assert_eq!(host.text.line(1), "xfive");
    // A named register stays out of it.
    press(&mut vim, &mut host, "\"ayy");
    assert_eq!(host.clipboard, "x");
}

#[test]
fn two_letters_leave_insert_mode() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.options.leave_insert = "jk".into();
    press(&mut vim, &mut host, "ixjk");
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(host.text.line(0), "xone two");
    // The first letter alone is typed.
    press(&mut vim, &mut host, "ajx\x1b");
    assert_eq!(host.text.line(0), "xjxone two");
    // `.` types what was typed, without the letters.
    press(&mut vim, &mut host, "0iajk.");
    assert_eq!(host.text.line(0), "aaxjxone two");
    // Other letters do not count.
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.options.leave_insert = "j".into();
    press(&mut vim, &mut host, "ij");
    assert_eq!(vim.mode(), Mode::Insert);
}

#[test]
fn marks_with_capitals_find_their_file() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "jlmA");
    assert_eq!(vim.mark('A'), Some([2, 1]));
    // Another text comes to the front.
    host.id = 2;
    host.path = Some("/tmp/other.txt".into());
    press(&mut vim, &mut host, "\x1b");
    assert_eq!(vim.mark('A'), None);
    press(&mut vim, &mut host, "`A");
    assert_eq!(host.ran, [command("go.place", json!({ "path": "/tmp/notes.txt", "line": 2, "column": 2 }))]);
    // Without a file it cannot be found.
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.path = None;
    press(&mut vim, &mut host, "mB");
    host.id = 3;
    press(&mut vim, &mut host, "'B");
    assert_eq!(host.said, ["That text is not open any more"]);
    press(&mut vim, &mut host, "d'B");
    assert!(host.ran.is_empty());
}

#[test]
fn jumps_go_back_to_another_file() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "G");
    host.id = 2;
    host.path = Some("/tmp/other.txt".into());
    vim.leave(&mut host);
    press(&mut vim, &mut host, "\x0f");
    assert_eq!(host.ran, [command("go.place", json!({ "path": "/tmp/notes.txt", "line": 1, "column": 1 }))]);
    // Back in the first text, the jump that came there goes forward again.
    host.id = 1;
    host.path = Some("/tmp/notes.txt".into());
    vim.leave(&mut host);
    press(&mut vim, &mut host, "\t");
    assert_eq!(host.ran.len(), 2);
}

#[test]
fn commands_that_go_elsewhere_are_jumps() {
    let at = |host: &Plain| host.carets.newest().head;
    for keys in ["gd", ":e other.txt\r", ":bn\r", ":bp\r", "gt", "2gt", "2gT"] {
        let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
        press(&mut vim, &mut host, "jl");
        press(&mut vim, &mut host, keys);
        host.id = 2;
        host.path = Some("/tmp/other.txt".into());
        host.carets = Selections::caret(0);
        press(&mut vim, &mut host, "\x0f");
        assert_eq!((host.id, at(&host)), (1, 9), "{keys}");
    }
    // To a mark in another file: its line, or its place.
    let (mut vim, mut host) = (Vim::default(), Plain::new("one\n  two\n"));
    press(&mut vim, &mut host, "jlllmA");
    host.id = 2;
    host.path = Some("/tmp/other.txt".into());
    press(&mut vim, &mut host, "\x1b'A");
    assert_eq!((host.id, at(&host)), (1, 6));
    host.id = 2;
    host.path = Some("/tmp/other.txt".into());
    press(&mut vim, &mut host, "`A");
    assert_eq!((host.id, at(&host)), (1, 7));
    // Back to where the mark was taken from.
    press(&mut vim, &mut host, "\x0f");
    assert_eq!(host.ran.last(), Some(&command("go.place", json!({ "path": "/tmp/other.txt", "line": 2, "column": 3 }))));
}

#[test]
fn marks_move_with_what_the_editor_changes() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "jma");
    let edits = [Edit::insert(0, "new\n")];
    let before = host.text.clone();
    host.text.apply(&edits);
    vim.edited(1, &before, &host.text, &edits);
    assert_eq!(vim.mark('a'), Some([3, 0]));
    // Marks of a text that is not in front move too.
    host.id = 2;
    press(&mut vim, &mut host, "\x1b");
    let edits = [Edit::delete(0..4)];
    let before = host.text.clone();
    host.text.apply(&edits);
    vim.edited(1, &before, &host.text, &edits);
    vim.edited(7, &before, &host.text, &edits);
    host.id = 1;
    press(&mut vim, &mut host, "\x1b");
    assert_eq!(vim.mark('a'), Some([2, 0]));
}

#[test]
fn what_the_editor_selects_is_selected_in_vim() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.carets = Selections::one(Sel::new(0, 3));
    vim.moved(&mut host);
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(vim.cursor(&host.text), Some(2));
    // Backwards the cursor is at the start.
    host.carets = Selections::one(Sel::new(5, 1));
    vim.moved(&mut host);
    assert_eq!((vim.cursor(&host.text), vim.anchor(&host.text)), (Some(1), 4));
    host.carets = Selections::caret(9);
    vim.moved(&mut host);
    assert_eq!(vim.mode(), Mode::Normal);
    // While typing it is the end of typing.
    press(&mut vim, &mut host, "ix");
    host.carets = Selections::caret(0);
    vim.moved(&mut host);
    assert_eq!(vim.mode(), Mode::Insert);
    host.carets = Selections::one(Sel::new(0, 2));
    vim.moved(&mut host);
    assert_eq!(vim.mode(), Mode::Visual);
}

#[test]
fn leaving_gives_up_what_was_begun() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "2d");
    assert_eq!(vim.pending(), "2d");
    vim.leave(&mut host);
    assert_eq!(vim.pending(), "");
    press(&mut vim, &mut host, "ixy");
    vim.leave(&mut host);
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(host.text.line(0), "xyone two");
    press(&mut vim, &mut host, "vj");
    vim.leave(&mut host);
    assert_eq!(vim.mode(), Mode::Normal);
    press(&mut vim, &mut host, ":s");
    vim.leave(&mut host);
    assert_eq!(vim.command_line(), None);
}

#[test]
fn recording_is_told() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "qa");
    assert_eq!(vim.recording(), Some('a'));
    press(&mut vim, &mut host, "xq");
    assert_eq!(vim.recording(), None);
    assert_eq!(vim.register('a'), Some(("v".to_owned(), "x")));
}

#[test]
fn keys_that_vim_does_not_know_are_left_to_the_editor() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    let alt = Chord::new(Mods { alt: true, ..Mods::NONE }, Key::Char('x'));
    assert_eq!(vim.press(alt, &mut host), Taken::No);
    let shift_up = Chord::new(Mods { shift: true, ..Mods::NONE }, Key::Up);
    assert_eq!(vim.press(shift_up, &mut host), Taken::No);
    assert_eq!(vim.press(Chord::new(Mods::CTRL, Key::Char('1')), &mut host), Taken::No);
    assert_eq!(vim.press(chord('\x05'), &mut host), Taken::No);
    host.options.ctrl_keys = false;
    assert_eq!(vim.press(chord('\x04'), &mut host), Taken::No);
    assert_eq!(vim.press(chord('x'), &mut host), Taken::Yes);
}

#[test]
fn the_list_for_people_is_short() {
    let rows: usize = help().iter().map(|(_, keys)| keys.len()).sum();
    assert!(rows <= 100, "{rows} rows");
    assert!(help().iter().all(|(area, keys)| !area.is_empty() && keys.iter().all(|(keys, what)| !keys.is_empty() && !what.is_empty())));
}

/// A host that only has what it must have, so that the rest is as the trait says.
struct Bare(Plain);

impl Host for Bare {
    fn text(&self) -> &Buffer {
        self.0.text()
    }
    fn text_id(&self) -> u64 {
        self.0.text_id()
    }
    fn path(&self) -> Option<String> {
        self.0.path()
    }
    fn options(&self) -> Options {
        self.0.options()
    }
    fn carets(&self) -> Selections {
        self.0.carets()
    }
    fn set_carets(&mut self, carets: Selections) {
        self.0.set_carets(carets);
    }
    fn edit(&mut self, edits: Vec<Edit>, after: Selections) -> bool {
        self.0.edit(edits, after)
    }
    fn begin(&mut self) {
        self.0.begin();
    }
    fn end(&mut self) {
        self.0.end();
    }
    fn undo(&mut self) -> Option<Range<usize>> {
        self.0.undo()
    }
    fn redo(&mut self) -> Option<Range<usize>> {
        self.0.redo()
    }
    fn indent_at(&self, at: usize) -> String {
        self.0.indent_at(at)
    }
    fn press(&mut self, chord: Chord) {
        self.0.press(chord);
    }
    fn clipboard(&mut self) -> String {
        self.0.clipboard()
    }
    fn set_clipboard(&mut self, text: String) {
        self.0.set_clipboard(text);
    }
    fn shown(&self) -> Range<usize> {
        self.0.shown()
    }
    fn scroll_to(&mut self, line: usize, place: Place) {
        self.0.scroll_to(line, place);
    }
    fn by_rows(&self, from: usize, rows: isize) -> usize {
        self.0.by_rows(from, rows)
    }
    fn run(&mut self, command: &str, args: Value) -> Result<(), String> {
        self.0.run(command, args)
    }
    fn setting(&self, name: &str) -> Value {
        self.0.setting(name)
    }
    fn say(&mut self, text: &str) {
        self.0.say(text);
    }
    fn mark_found(&mut self, pattern: Option<&str>) {
        self.0.mark_found(pattern);
    }
}

#[test]
fn a_host_may_leave_rows_folds_and_the_height_to_the_trait() {
    let text: String = (0..40).map(|n| format!("line {n}\n")).collect();
    let mut host = Bare(Plain::new(&text));
    let mut vim = Vim::default();
    for c in "jgjgk\x04ozz\x1b".chars() {
        if vim.press(chord(c), &mut host) == Taken::No {
            host.press(chord(c));
        }
    }
    // Half of the lines that are shown: 23 of them.
    assert_eq!(host.0.text.line_of(host.0.carets.newest().head), 13);
}

/// The whole text of the host.
fn all(host: &Plain) -> String {
    host.text.slice_cow(0..host.text.len()).into_owned()
}

#[test]
fn a_text_that_cannot_change_stays_as_it_is() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    host.locked = true;
    press(&mut vim, &mut host, "x");
    assert_eq!(all(&host), TEXT);
}

#[test]
fn the_oldest_command_lines_are_forgotten() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    for n in 1..=205 {
        press(&mut vim, &mut host, &format!(":{n}\r"));
    }
    press(&mut vim, &mut host, ":");
    press(&mut vim, &mut host, &"\u{f700}".repeat(300));
    assert_eq!(vim.command_line().map(|(line, _)| line.to_owned()), Some(":6".to_owned()));
}

#[test]
fn what_is_not_here_is_told() {
    assert!(said(":s/o/\\=1/\r").iter().any(|said| said.contains("Nothing is calculated")));
    assert!(said("/two/e\r").iter().any(|said| said.contains("Nothing is known for this: e")));
    // A recording that plays itself.
    assert!(said("qaqqa@aq@a").iter().any(|said| said.contains("never came to an end")));
    // A pattern too large to be worked out.
    let told = said("/\\(\\(a\\{999}\\)\\{999}\\)\\{999}\r");
    assert!(told.iter().any(|said| said.contains("too much")), "{told:?}");
}

#[test]
fn marks_with_capitals_move_with_what_the_editor_changes() {
    let (mut vim, mut host) = (Vim::default(), Plain::new(TEXT));
    press(&mut vim, &mut host, "jmA");
    let edits = [Edit::insert(0, "new\n")];
    let before = host.text.clone();
    host.text.apply(&edits);
    vim.edited(1, &before, &host.text, &edits);
    assert_eq!(vim.mark('A'), Some([3, 0]));
    // And with what Vim changes.
    press(&mut vim, &mut host, "ggdd");
    assert_eq!(vim.mark('A'), Some([2, 0]));
}

#[test]
fn long_texts_and_lines_are_gone_through_in_pieces() {
    let text = format!("needle\n{}end\n", "x\n".repeat(700_000));
    let (mut vim, mut host) = (Vim::default(), Plain::new(&text));
    press(&mut vim, &mut host, "G?needle\r");
    assert_eq!(host.carets.newest().head, 0);
    let text = format!("b\n{}\n", "a".repeat(1_100_000));
    let (mut vim, mut host) = (Vim::default(), Plain::new(&text));
    press(&mut vim, &mut host, "lj");
    assert_eq!(host.carets.newest().head, 2);
}

#[test]
fn typing_in_a_block_that_ends_or_begins_in_a_tab() {
    let (mut vim, mut host) = (Vim::default(), Plain::new("\tab\tcd\nx\tyz\n  \tq\nabcdefghijkl\n"));
    press(&mut vim, &mut host, "j\x16jlAX\x1b");
    assert_eq!(all(&host), "\tab\tcd\nx\tyXz\n  \tqX\nabcdefghijkl\n");
    let (mut vim, mut host) = (Vim::default(), Plain::new("abcdefghij\na\tb\nabcdefghij\n"));
    press(&mut vim, &mut host, "ll\x16jjIX\x1b");
    assert_eq!(all(&host), "abXcdefghij\na X  b\nabXcdefghij\n");
    let (mut vim, mut host) = (Vim::default(), Plain::new("abcdefghij\na\tb\nabcdefghij\n"));
    press(&mut vim, &mut host, "ll\x16jjAX\x1b");
    assert_eq!(all(&host), "abcXdefghij\na  X b\nabcXdefghij\n");
}

#[test]
fn what_the_editor_adds_while_typing_is_done_again() {
    let (mut vim, mut host) = (Vim::default(), Plain::new("a\nb\nc\n"));
    host.helps = true;
    press(&mut vim, &mut host, "i(x\x1bj0.");
    assert_eq!(all(&host), "(x)a\n(x)b\nc\n");
    press(&mut vim, &mut host, "j03i(\x1b");
    assert_eq!(all(&host), "(x)a\n(x)b\n((()))c\n");
}

#[test]
fn rows_of_a_line_that_wraps() {
    let (mut vim, mut host) = (Vim::default(), Plain::new("abcdefghij\nk\n"));
    host.wrap = Some(4);
    press(&mut vim, &mut host, "gj");
    assert_eq!(host.carets.newest().head, 4);
    // This host has no rows below the last one of a line.
    press(&mut vim, &mut host, "gjgj");
    assert_eq!(host.carets.newest().head, 8);
    press(&mut vim, &mut host, "gkgk");
    assert_eq!(host.carets.newest().head, 0);
}

#[test]
fn a_word_goes_at_every_caret() {
    let (mut vim, mut host) = (Vim::default(), Plain::new("ab cd\nef gh\n"));
    press(&mut vim, &mut host, "jA");
    (host.carets, host.carets_stay) = (Selections::with_newest(vec![Sel::caret(5), Sel::caret(11)], 1), true);
    press(&mut vim, &mut host, "\x17");
    assert_eq!(all(&host), "ab \nef \n");
}
