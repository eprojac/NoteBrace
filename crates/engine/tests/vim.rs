//! The keys of Vim in the editor: who gets a key, and what the text, the carets and the rest of the
//! editor do then. What the keys of Vim mean is tested in its own crate.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
#[path = "vim/speed.rs"]
mod speed;
#[path = "vim/work.rs"]
mod work;

use common::{Ed, folder};
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::{Chord, KeyScheme, Keymap, defaults, parse};
use notebrace_engine::session::After;
use notebrace_engine::text::{Edit, EditKind, Sel, Selections};
use notebrace_engine::view::Reveal;
use notebrace_engine::{Handled, Request, VimMode, syntax};
use serde_json::json;

fn vim(marked: &str) -> Ed {
    vim_in("plain", marked)
}

fn vim_in(language: &str, marked: &str) -> Ed {
    let mut ed = Ed::with(language, marked);
    ed.set("key_scheme", json!("vim"));
    ed.s.tick();
    ed
}

/// Puts these bindings on top of those of the scheme, as the user's own file does.
fn own(ed: &mut Ed, bindings: &str) {
    let (own, problems) = parse(bindings, Platform::Mac);
    assert!(problems.is_empty(), "{problems:?}");
    ed.s.prefs.keymap = Keymap::new(vec![defaults(ed.s.prefs.key_scheme, Platform::Mac).to_vec(), own]);
}

impl Ed {
    /// Presses keys: each character is typed, and `<escape>` or `<esc>`, `<enter>` or `<cr>`, `<ctrl+v>` and
    /// so on are key presses. A `<` that starts no name of a key is typed.
    fn vi(&mut self, keys: &str) -> &mut Self {
        fn name(key: &str) -> &str {
            match key {
                "esc" => "escape",
                "cr" => "enter",
                key => key,
            }
        }
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let named = rest.strip_prefix('<').and_then(|r| r.split_once('>')).map(|(key, after)| (name(key), after));
            if let Some((key, after)) = named.filter(|(key, _)| key.len() > 1 && Chord::parse_for(key, Platform::Mac).is_ok()) {
                self.keys(key);
                rest = after;
            } else {
                self.s.type_text(&c.to_string());
                rest = &rest[c.len_utf8()..];
            }
        }
        self
    }

    fn mode(&self) -> VimMode {
        self.s.vim().expect("Vim is in use").mode()
    }
}

#[test]
fn keys_go_to_vim_and_typing_goes_into_the_text() {
    for (before, keys, after, mode) in [
        ("|abc", "x", "|bc", VimMode::Normal),
        ("a|bc", "ix<escape>", "a|xbc", VimMode::Normal),
        ("a|b", "a(", "ab(|)", VimMode::Insert),
        ("|abc", "vl", "«ab|»c", VimMode::Visual),
        ("|abc", "vlx", "|c", VimMode::Normal),
        ("a|b\ncd", "V", "«ab\n|»cd", VimMode::VisualLine),
        ("|abc", "v<escape>", "|abc", VimMode::Normal),
        ("|abc", "Rxy", "xy|c", VimMode::Replace),
        // Nothing is typed in normal mode, also what Vim does not know.
        ("a|bc", "zZ(9<escape>", "a|bc", VimMode::Normal),
        ("a|bc", "<enter><tab>", "a|bc", VimMode::Normal),
        ("ab|c", "<backspace>", "a|bc", VimMode::Normal),
        // Other keys do what they do in the editor.
        ("a|bc\nde", "<right><down><super+left>", "abc\n|de", VimMode::Normal),
        ("a|bc", "<super+a>", "«abc|»", VimMode::Visual),
        ("a|bc", "i<left>y", "y|abc", VimMode::Insert),
        // What is selected while typing is the editor's: what is typed takes its place.
        ("|a b", "i<super+a>x", "x|", VimMode::Insert),
        ("|a b", "i<super+a><backspace>", "|", VimMode::Insert),
        ("|a b", "i<super+a><delete>y", "y|", VimMode::Insert),
        ("|a b", "i<shift+right>x<escape>.", "|xx b", VimMode::Normal),
        ("|a b", "i<shift+right>(", "(«a|») b", VimMode::Insert),
        ("|a b", "i<shift+right><escape>", "|a b", VimMode::Normal),
        ("ab|", "", "a|b", VimMode::Normal),
    ] {
        let mut ed = vim(before);
        ed.vi(keys);
        assert_eq!((ed.marked().as_str(), ed.mode()), (after, mode), "{before} {keys}");
    }
}

#[test]
fn the_input_method_helps_only_where_letters_are_text() {
    let mut ed = vim("|one two");
    for (keys, text) in
        [("", false), ("i", true), ("<escape>f", true), ("<escape>r", true), ("<escape>d", false), ("<escape>R", true), ("<escape>:", false)]
    {
        ed.vi(keys);
        assert_eq!(ed.s.types_text(), text, "{keys}");
    }
    ed.vi("<escape>").set("key_scheme", json!("sublime"));
    assert!(ed.s.types_text());
}

#[test]
fn several_carets_type_at_the_same_time_until_insert_mode_ends() {
    let mut ed = vim("|a a");
    ed.vi("i").cmd("select.addNext").cmd("select.addNext").is("«a|» «a|»").vi("bc").is("bc| bc|");
    ed.vi("<backspace>").is("b| b|").vi("<escape>").is("b |b");
    assert_eq!(ed.mode(), VimMode::Normal);
}

#[test]
fn an_insertion_is_one_step_of_undo() {
    let mut ed = vim("|one");
    ed.vi("ia b (c<enter><left><escape>").vi("u").is("|one");
    // Something taken back with the keys of the editor in between changes nothing about that.
    ed.vi("ixy").cmd("edit.undo").vi("z<escape>").cmd("edit.undo").is("|one");
    assert_eq!(ed.s.current().unwrap().1.history.undo_depth(), 0);
    ed.cmd("edit.redo").is("z|one");
    // White space that only came from a new line does not stay.
    let mut ed = vim("    |a");
    ed.vi("a<enter><escape>").is("    a\n|").vi("u").is("    |a");
}

#[test]
fn the_keys_of_the_user_come_before_those_of_vim() {
    let mut ed = vim("|a\nb");
    own(
        &mut ed,
        r#"[{"keys": "space w", "run": "lines.duplicate", "when": [{"ask": "vim_mode", "is": "normal"}]},
            {"keys": "x", "run": "caret.moveTo", "with": {"to": "fileEnd"}, "when": [{"ask": "vim_mode", "is": "visual_line"}]}]"#,
    );
    ed.vi(" ").vi("w").is("a\n|a\nb");
    assert_eq!(ed.s.type_text("i"), ());
    ed.vi(" w<escape>").is("a\n |wa\nb");
    // A key that a command of Vim waits for is not a new one.
    ed.vi("hf ").is("a\n| wa\nb");
    ed.vi("Vx").is("a\n wa\n|b");
    // The keys of a binding that leads nowhere go to Vim, as those of a mapping there: Space goes on.
    ed.vi("gg").vi(" ").vi("l").is("a\n |wa\nb");
    assert!(!ed.messages().iter().any(|m| m.contains("does nothing")));
}

#[test]
fn letters_that_begin_a_binding_are_typed_when_it_leads_nowhere() {
    let mut ed = vim("|ab");
    own(&mut ed, r#"[{"keys": "j j", "run": "lines.duplicate", "when": [{"ask": "vim_mode", "is": "insert"}]}]"#);
    ed.vi("ijx").is("jx|ab").vi("j<escape>").is("jx|jab");
    assert_eq!(ed.mode(), VimMode::Normal);
    ed.vi("ajj").is("jxjab\njxj|ab");
    // Keys that Vim does not take still lead nowhere.
    own(&mut ed, r#"[{"keys": "super+k super+j", "run": "lines.duplicate"}, {"keys": "ctrl+k ctrl+j", "run": "lines.duplicate"}]"#);
    assert_eq!(ed.vi("<escape><super+k><super+q>").messages().last().unwrap(), "⌘K ⌘Q does nothing");
    assert_eq!(ed.vi("<ctrl+k><ctrl+q>").messages().last().unwrap(), "⌃K ⌃Q does nothing");
    ed.is("jxjab
jx|jab");
}

#[test]
fn control_belongs_to_vim_or_to_the_editor() {
    let mut ed = vim("a|bc\nabc");
    let (scheme, _) = parse(r#"[{"keys": "ctrl+v", "run": "caret.moveTo", "with": {"to": "fileEnd"}}]"#, Platform::Mac);
    ed.s.prefs.keymap = Keymap::new(vec![scheme]);
    ed.vi("<ctrl+v>");
    assert_eq!(ed.mode(), VimMode::VisualBlock);
    ed.vi("<escape>").set("vim_ctrl_keys", json!(false));
    ed.vi("<ctrl+v>").is("abc\nab|c");
    assert_eq!(ed.mode(), VimMode::Normal);
}

#[test]
fn without_the_ctrl_keys_of_vim_the_letters_need_no_shift() {
    let mut ed = vim("|abc");
    ed.s.prefs.platform = Platform::Linux;
    ed.s.prefs.keymap = Keymap::new(vec![defaults(KeyScheme::Vim, Platform::Linux).to_vec()]);
    ed.vi("<ctrl+a>").is("|abc").vi("<ctrl+shift+a>").is("«abc|»").vi("<escape><escape>");
    ed.set("vim_ctrl_keys", json!(false));
    ed.vi("<ctrl+a><ctrl+c>").is("«abc|»").vi("<escape>i<ctrl+v>");
    assert_eq!(ed.text(), "ababcc");
    // Those that have a key of their own keep it, and fields have the same keys.
    ed.s.panel_focused = true;
    ed.s.press_in_field(Chord::parse_for("ctrl+n", Platform::Linux).unwrap());
    assert_eq!(ed.s.views.len(), 2);
}

#[test]
fn escape_closes_a_panel_once_vim_has_nothing_to_end() {
    let mut ed = vim("|abc");
    ed.cmd("view.panel");
    for begun in ["ix", "vl", "d", ":w"] {
        ed.vi(begun).keys("escape");
        assert!(ed.s.panel.is_some() && ed.mode() == VimMode::Normal, "{begun}");
    }
    ed.keys("escape");
    assert!(ed.s.panel.is_none());
}

#[test]
fn suggestions_take_their_keys_first() {
    let list = |ed: &mut Ed| {
        ed.vi("a al");
        ed.s.open_completion(true);
        assert!(ed.s.completion.is_some());
    };
    let mut ed = vim("alpha|");
    list(&mut ed);
    ed.vi("<down><up><tab>").is("alpha alpha|");
    ed.vi("<escape>");
    // Escape closes them and leaves insert mode at once.
    list(&mut ed);
    ed.vi("<escape>").is("alpha alpha a|l");
    assert!(ed.s.completion.is_none() && ed.mode() == VimMode::Normal);
}

#[test]
fn the_fields_of_a_snippet_are_filled_in_insert_mode() {
    let mut ed = vim("|");
    ed.vi("i").run("text.insertSnippet", json!({"contents": "${1:one} = ${2:two} end$0"})).is("«one|» = two end");
    ed.vi("ab<tab>").is("ab = «two|» end").vi("<backspace>(c<tab>").is("ab = (c) end|");
    assert_eq!(ed.mode(), VimMode::Insert);
    ed.vi("<escape>9u").is("|");
}

#[test]
fn letters_can_leave_insert_mode() {
    let mut ed = vim("|a");
    ed.set("vim_leave_insert", json!("jk"));
    ed.vi("ixjjk").is("x|ja");
    assert_eq!(ed.mode(), VimMode::Normal);
    // Text that comes in one piece is typed too.
    ed.s.type_text("i");
    ed.s.type_text("\u{e9}t\u{e9}");
    ed.is("x\u{e9}t\u{e9}|ja");
}

/// What a key types, and what it types on a US keyboard.
#[test]
fn a_keyboard_without_latin_letters_works_by_the_place_of_its_keys() {
    let key = |ed: &mut Ed, typed: &str, place: char| ed.s.type_on(typed, Some(place));
    let mut ed = vim("|ab\u{43e}c");
    // The sign on the 4 is another one there, but no letter has told yet what keyboard it is.
    key(&mut ed, ";", '$');
    ed.is("|ab\u{43e}c");
    key(&mut ed, "\u{434}", 'l');
    ed.is("a|b\u{43e}c");
    key(&mut ed, ";", '$');
    ed.is("ab\u{43e}|c");
    key(&mut ed, "\u{440}", 'h');
    key(&mut ed, "\u{440}", 'h');
    // What to find and what to put in is text.
    key(&mut ed, "\u{430}", 'f');
    key(&mut ed, "\u{43e}", 'j');
    ed.is("ab|\u{43e}c");
    key(&mut ed, "\u{43a}", 'r');
    key(&mut ed, "\u{448}", 'i');
    ed.is("ab|\u{448}c");
    key(&mut ed, "\u{448}", 'i');
    key(&mut ed, "\u{448}", 'i');
    ed.is("ab\u{448}|\u{448}c").keys("escape");
    // The name of a command is Latin, what follows it is as it is typed.
    for (typed, place) in [("\u{416}", ':'), ("\u{44b}", 's'), (".", '/'), ("\u{448}", 'i')] {
        key(&mut ed, typed, place);
    }
    assert_eq!(ed.s.vim().unwrap().command_line(), Some((":s/\u{448}", 5)));
    ed.keys("escape");
    for (typed, place) in [(".", '/'), ("\u{448}", 'i')] {
        key(&mut ed, typed, place);
    }
    assert_eq!(ed.s.vim().unwrap().command_line(), Some(("/\u{448}", 3)));
    ed.keys("enter").is("ab\u{448}|\u{448}c");
    // Registers and marks have Latin names.
    for (typed, place) in [("\u{43a}", 'q'), ("\u{444}", 'a')] {
        key(&mut ed, typed, place);
    }
    assert_eq!(ed.s.vim().unwrap().recording(), Some('a'));
    key(&mut ed, "\u{43a}", 'q');
    // Letters with accents are Latin ones: signs are what they are.
    key(&mut ed, "\u{e9}", '2');
    key(&mut ed, "$", ']');
    ed.is("ab\u{448}\u{448}|c");
}

#[test]
fn the_mouse_sets_and_selects() {
    let mut ed = vim("|one two\nthree");
    let view = ed.view();
    let point = |ed: &mut Ed, anchor: usize, head: usize, first: bool| ed.s.select_by_mouse(view, Selections::one(Sel::new(anchor, head)), first);
    point(&mut ed, 4, 4, true);
    ed.is("one |two\nthree");
    point(&mut ed, 4, 6, false);
    ed.is("one «tw|»o\nthree");
    assert_eq!((ed.mode(), ed.s.vim_cursor(view)), (VimMode::Visual, Some(5)));
    // Behind the end of a line is its last character, and nothing scrolls under the mouse.
    ed.s.view_mut(view).unwrap().scroll_row = 1.5;
    point(&mut ed, 7, 7, true);
    ed.is("one tw|o\nthree");
    assert_eq!(ed.s.view(view).unwrap().scroll_row, 1.5);
    ed.vi("i");
    point(&mut ed, 13, 13, true);
    assert_eq!(ed.mode(), VimMode::Insert);
    ed.is("one two\nthree|");
    // What was begun at the bottom ends where someone presses.
    for begun in ["<escape>:w", "/t", "d"] {
        ed.vi(begun);
        point(&mut ed, 9, 9, true);
        ed.is("one two\nt|hree");
        assert!(ed.mode() == VimMode::Normal && ed.s.vim().unwrap().pending().is_empty(), "{begun}");
    }
    // A press in a view that is not in front yet counts once it is.
    ed.cmd("file.new");
    ed.s.select_by_mouse(view, Selections::caret(1), true);
    assert_eq!(ed.mode(), VimMode::Normal);
}

#[test]
fn jumps_put_the_caret_at_the_start_of_what_they_select() {
    let mut ed = vim("|one two one");
    let select = |ed: &mut Ed| {
        let view = ed.view();
        ed.s.set_sels(view, Selections::one(Sel::new(4, 7)), Some(Reveal::Centre));
    };
    select(&mut ed);
    ed.s.tick();
    ed.is("one |two one");
    // Not while a panel or a list shows what it found.
    ed.s.panel_focused = true;
    select(&mut ed);
    ed.s.tick();
    ed.is("one «two|» one");
    ed.s.panel_focused = false;
    ed.vi("x").is("one |wo one");
    // In insert mode and in the line for commands the selection stays.
    ed.vi("i");
    select(&mut ed);
    ed.s.tick();
    ed.is("one «wo |»one");
}

#[test]
fn nothing_hangs_when_another_text_or_scheme_comes() {
    let mut ed = vim("|abc");
    let first = ed.view();
    let calm = |ed: &Ed| (ed.mode(), ed.s.vim().unwrap().pending().to_owned()) == (VimMode::Normal, String::new());
    for begun in ["ix", "d", "vl", ":w", "R"] {
        ed.vi(begun).cmd("file.new");
        assert!(calm(&ed), "{begun}");
        ed.run("file.close", json!({"force": true})).vi("<escape>");
        assert_eq!(ed.view(), first);
    }
    assert_eq!(ed.text(), "xabc");
    // The insertion that ended there is one step.
    ed.vi("u").is("|abc");
    // Closed while it is typed into.
    ed.cmd("file.new").vi("ixy").run("file.close", json!({"force": true}));
    ed.s.tick();
    assert!(calm(&ed));
    ed.is("|abc");
    // The window is left: a command ends, typing goes on later.
    ed.vi("d").s.vim_drops_command();
    assert!(calm(&ed));
    ed.vi(":w").s.vim_drops_command();
    assert!(calm(&ed));
    ed.vi("i").s.vim_drops_command();
    assert_eq!(ed.mode(), VimMode::Insert);
    ed.vi("ab").set("key_scheme", json!("notebrace"));
    assert!(ed.s.vim().is_none());
    ed.is("a|babc").cmd("edit.undo").is("|abc");
    ed.vi("x").is("x|abc").set("key_scheme", json!("vim"));
    assert_eq!(ed.mode(), VimMode::Normal);
    // A key of the user goes to another tab, and a command of Vim back.
    let tab = ed.view();
    ed.vi("vl");
    own(&mut ed, r#"[{"keys": "g", "run": "file.new"}]"#);
    ed.vi("g");
    assert!(calm(&ed) && ed.view() != tab);
    ed.s.view_mut(tab).unwrap().sels = Selections::one(Sel::new(1, 3));
    ed.vi(":bn<enter>").is("x|abc");
    assert!(calm(&ed) && ed.view() == tab);
}

#[test]
fn the_line_at_the_bottom_takes_every_key() {
    let mut ed = vim("|one\ntwo");
    own(&mut ed, r#"[{"keys": "t", "run": "file.new"}]"#);
    ed.vi("/t");
    assert_eq!(ed.mode(), VimMode::Command);
    // Found while it is typed.
    assert_eq!(ed.s.marks(ed.view(), 0..7), vec![4..5]);
    // Keys for the text do nothing to it. Pasting goes into the line, in one line.
    ed.vi("<super+a><super+x>").is("one\n|two");
    ed.s.arrived = Some("w\to\n".into());
    ed.vi("<super+v>");
    assert_eq!(ed.s.vim().unwrap().command_line(), Some(("/tw o", 5)));
    ed.vi("<left><backspace><enter>").is("one\n|two");
    assert_eq!(ed.s.marks(ed.view(), 0..7), vec![4..7]);
    ed.vi(":noh<enter>");
    assert!(ed.s.marks(ed.view(), 0..7).is_empty());
    assert!(ed.messages().is_empty());
    ed.vi("/[<enter>");
    assert!(ed.s.marks(ed.view(), 0..7).is_empty(), "no pattern yet");
    // Other commands of the editor run from there too.
    ed.vi(":<super+n>");
    assert_eq!((ed.s.tabs().count(), ed.mode()), (2, VimMode::Normal));
}

#[test]
fn texts_that_do_not_change_large_files_and_bytes() {
    let mut ed = vim("|one");
    ed.s.show_text("Help", "some text", syntax::LangId::PLAIN, true);
    ed.vi("lx").is("s|ome text");
    assert_eq!(ed.messages(), ["This text cannot be changed"]);
    let (_dir, root) = folder(&[]);
    std::fs::write(root.join("a.bin"), (0..=255u8).collect::<Vec<u8>>()).unwrap();
    ed.run("file.open", json!({"path": root.join("a.bin")}));
    assert!(ed.s.vim().is_none());
    ed.vi("i:x<escape>");
    ed.cmd("file.close").vi("l");
    assert_eq!(ed.mode(), VimMode::Normal);
    // A large file has neither colours nor wrapped lines, and the same keys.
    std::fs::write(root.join("large.txt"), "one\ntwo\nthree\n").unwrap();
    ed.set("large_file_limit", json!(5)).run("file.open", json!({"path": root.join("large.txt")}));
    assert!(ed.s.current().unwrap().1.is_large());
    ed.vi("jddp").is("one\nthree\n|two\n").vi("gg/thr<enter>").is("one\n|three\ntwo\n").vi("u").is("one\n|three\n");
    // Without any text only commands make sense.
    let mut ed = Ed::empty();
    ed.set("key_scheme", json!("vim")).vi("xrxvlj<escape>i<escape>:w<enter>");
    assert_eq!(ed.messages(), ["No file is open"]);
}

#[test]
fn enter_opens_a_result_and_copied_text_is_one_for_all() {
    let (_dir, root) = folder(&[("a.txt", "one\nneedle\n")]);
    let mut ed = vim("|x");
    ed.s.find.pattern = "needle".into();
    ed.run("file.openFolder", json!({"path": root})).cmd("find.inFiles").wait(|s| !s.bg.is_searching());
    let at = ed.text().rfind(" needle").unwrap();
    let view = ed.view();
    ed.s.set_sels(view, Selections::caret(at), None);
    ed.keys("enter");
    ed.s.tick();
    ed.is("one\n|needle\n");
    assert_eq!(ed.mode(), VimMode::Normal);
    // What is deleted goes to the system only when that is wanted.
    ed.asked();
    ed.vi("x");
    assert_eq!(ed.asked(), []);
    ed.set("vim_clipboard", json!(true)).vi("x");
    assert_eq!(ed.asked(), [Request::SetClipboard("e".into())]);
    ed.cmd("edit.paste").is("one\ne|edle\n");
}

#[test]
fn with_no_file_open_vim_does_not_type() {
    let (_dir, root) = folder(&[("a.txt", "one\n")]);
    let mut ed = vim_in("html", "|");
    ed.vi(":x<cr>");
    assert!(ed.tabs().is_empty());
    // Before, Vim went into insert mode on no text, and the second Enter took a line away from line 0.
    ed.vi("i\"").keys("enter enter");
    assert_eq!(ed.mode(), VimMode::Normal);
    // Escape with nothing left to end in Vim says nothing either, in Vim or in the other schemes.
    assert_eq!(ed.messages(), ["There is no register \r"]);
    ed.vi("<esc>");
    ed.set("key_scheme", json!("notebrace")).keys("escape").set("key_scheme", json!("vim"));
    assert_eq!(ed.messages(), Vec::<String>::new());
    ed.vi(&format!(":e {}<cr>", root.join("a.txt").display())).vi("A two<esc>");
    ed.is("one tw|o\n");
}

#[test]
fn ctrl_u_at_two_carets_in_one_line_deletes_back_to_the_one_before() {
    // Before, both deleted from the start of the line, and the two deletions overlapped.
    let mut ed = vim("abcd e|f\n");
    ed.vi("a");
    let view = ed.view();
    ed.s.select_by_mouse(view, Selections::from_vec(vec![Sel::caret(2), Sel::caret(3)]).unwrap(), true);
    assert_eq!(ed.mode(), VimMode::Insert);
    ed.keys("ctrl+u").is("|d ef\n");
    // The click began another insertion, so u brings back what was there before Ctrl-U.
    ed.vi("x<esc>u").is("abc|d ef\n");
}

#[test]
fn the_enter_of_a_recorded_command_is_a_line_break_in_the_text() {
    // Register i holds `:s/a/b/g` and the Enter after it, which Vim keeps as a carriage return.
    let mut ed = vim_in("rust", "|");
    ed.vi("qi:s/a/b/g<cr>q");
    ed.vi("A<ctrl+r>i<esc>");
    ed.is(":s/a/b/g\n|");
    ed.vi("\"ip");
    assert!(!ed.text().contains('\r'), "{:?}", ed.text());
}

#[test]
fn shift_and_delete_neither_cut_nor_count_in_vim() {
    // On Windows that key comes as a cut, which the other schemes do with it; in Vim Ctrl+X counts down.
    let mut ed = vim("|5 apples\n");
    ed.keys("shift+delete");
    ed.is("|5 apples\n");
    assert_eq!(ed.asked(), []);
}

#[test]
fn what_vim_copies_out_of_a_file_with_secrets_is_listed_with_stars() {
    let (_dir, root) = folder(&[(".env", "DB_PASSWORD=plum-tree-42\n")]);
    let mut ed = vim("|");
    ed.run("file.open", json!({"path": root.join(".env")}));
    ed.vi("\"+yy");
    assert_eq!(ed.asked(), [Request::SetClipboard("DB_PASSWORD=plum-tree-42\n".into())]);
    let shown = &ed.s.clipboard.latest().unwrap().shown;
    assert!(shown.starts_with("DB_PASSWORD=") && !shown.contains("plum"), "{shown}");
}

#[test]
fn a_substitution_on_a_fold_of_the_last_line_break_ends() {
    // The fold takes in the end of the text, which the editor counts as one line more than Vim. Before, `:s`
    // looked at that line again and again and never ended.
    let mut ed = vim_in("css", "a {\n  b: c;\n}\n|\n");
    let view = ed.view();
    ed.s.set_sels(view, Selections::one(Sel::new(14, 15)), None);
    ed.cmd("fold.fold");
    assert_eq!(ed.s.view(view).unwrap().folds, vec![14..15]);
    ed.vi(":s/a/b/g<cr>");
    assert_eq!(ed.text(), "a {\n  b: c;\n}\n\n");
    ed.vi(":%s/b/x/g<cr>");
    assert_eq!(ed.text(), "a {\n  x: c;\n}\n\n");
}

#[test]
fn what_vim_asks_of_the_editor_it_does() {
    let (_dir, root) = folder(&[("a.txt", "one {\n  two\n}\n"), ("b.txt", "b"), ("c.txt", "c\nsecond\n")]);
    let mut ed = vim("|");
    ed.run("file.openFolder", json!({"path": root})).run("file.open", json!({"path": root.join("a.txt")}));
    let folds = |ed: &Ed| ed.s.view(ed.view()).unwrap().folds.len();
    for (keys, count) in [("zc", 1), ("zo", 0), ("za", 1), ("zR", 0), ("zM", 1), ("za", 0)] {
        ed.vi(keys);
        assert_eq!(folds(&ed), count, "{keys}");
    }
    let set = |ed: &Ed, name: &str| ed.s.settings().get(name).unwrap();
    for (line, name, value) in [
        ("set nonu", "line_numbers", json!(false)),
        ("set rnu", "count_from_caret", json!(true)),
        ("set nowrap", "wrap_lines", json!(false)),
        ("set list", "visible_blanks", json!("always")),
    ] {
        ed.vi(&format!(":{line}<enter>"));
        assert_eq!(set(&ed, name), value, "{line}");
    }
    // Files and tabs.
    ed.vi(":e b.txt<enter>").vi(":e c.txt<enter>").vi(":e new.txt<enter>");
    assert_eq!(ed.tabs(), ["a.txt", "b.txt", "c.txt", "new.txt"]);
    let front = |ed: &Ed| ed.s.current().unwrap().1.title();
    for (keys, name) in [("gt", "a.txt"), ("gT", "new.txt"), ("2gt", "b.txt"), (":bn<enter>", "c.txt"), (":bp<enter>", "b.txt")] {
        ed.vi(keys);
        assert_eq!(front(&ed), name, "{keys}");
    }
    let on_disk = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    ed.vi("4gtinew<escape>:w<enter>").vi("2gtx:wq<enter>");
    assert_eq!((on_disk("new.txt").trim_end(), on_disk("b.txt").trim_end(), ed.tabs().len()), ("new", "", 3));
    ed.vi("1gtx:wa<enter>:e c.txt<enter>x:q!<enter>");
    assert_eq!((on_disk("a.txt"), on_disk("c.txt"), ed.tabs().len()), ("ne {\n  two\n}\n".into(), "c\nsecond\n".into(), 2));
    ed.asked();
    ed.vi(":qa<enter>");
    assert_eq!(ed.asked(), [Request::Quit]);
    assert!(!ed.messages().iter().any(|text| text.contains("nknown")));
}

#[test]
fn the_windows_of_vim_are_the_texts_that_show() {
    let mut ed = vim("|abc");
    let one = ed.view();
    ed.vi(":vs<enter>");
    let two = ed.view();
    assert_ne!(one, two);
    ed.vi("x<ctrl+w>w");
    assert_eq!((ed.view(), ed.text()), (one, "bc".into()));
    // Into the next pane, and round.
    ed.vi("<ctrl+w>h").cmd("pane.new").cmd("file.new");
    let three = ed.view();
    for (key, view) in [("l", one), ("j", two), ("w", three), ("k", two)] {
        ed.vi("<ctrl+w>").vi(key);
        assert_eq!(ed.view(), view, "{key}");
    }
    // One of two texts in a pane closes alone, with both commands. The last one of a pane leaves its place.
    ed.vi("<ctrl+w>c");
    assert_eq!(ed.s.tabs().collect::<Vec<_>>(), [one, three]);
    ed.vi(":sp<enter>:q<enter>");
    assert_eq!((ed.s.tabs().count(), ed.s.groups.len()), (2, 2));
    ed.vi("<ctrl+w>c");
    assert_eq!((ed.s.tabs().count(), ed.s.groups.len()), (2, 1));
    // The panel with the output is one that closes, and not the text behind it.
    ed.cmd("view.panel").s.output_focused = true;
    ed.vi(":q<enter>");
    assert_eq!((ed.s.panel, ed.s.tabs().count()), (None, 2));
}

#[test]
fn secrets_stay_hidden_in_messages() {
    let mut ed = vim("|a");
    ed.set("hide_secrets", json!(true));
    ed.vi(":").type_(concat!("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789")).vi("<enter>");
    let said = ed.messages().concat();
    assert!(said.contains("********") && !said.contains("abcdefgh"), "{said}");
}

#[test]
fn a_selection_stays_while_text_comes_in_and_where_a_panel_shows_its_finds() {
    let mut ed = vim("|one two");
    let view = ed.view();
    ed.vi("vll").is("«one|» two");
    ed.s.edit(view, vec![Edit::insert(7, " more")], After::Follow, EditKind::Other);
    ed.s.tick();
    ed.is("«one|» two more");
    assert_eq!((ed.mode(), ed.s.vim_cursor(view)), (VimMode::Visual, Some(2)));
    // The caret of Vim is not where the panel went.
    ed.s.panel_focused = true;
    ed.s.set_sels(view, Selections::one(Sel::new(4, 7)), None);
    ed.s.tick();
    assert_eq!(ed.s.vim_cursor(view), None);
}

#[test]
fn marks_go_with_what_other_commands_change() {
    let mut ed = vim("ab|c");
    ed.vi("m");
    let view = ed.view();
    ed.s.edit(view, vec![Edit::insert(0, "xx")], After::Follow, EditKind::Other);
    ed.vi("h`").is("xxab|c");
}

#[test]
fn the_caret_moves_by_rows_and_scrolls_no_further_than_needed() {
    let lines: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
    let mut ed = vim(&format!("|{}", lines.join("\n")));
    let view = ed.view();
    ed.s.view_mut(view).unwrap().rows = 10;
    let top = |ed: &Ed| ed.s.view(view).unwrap().scroll_row;
    ed.vi(&"j".repeat(9));
    assert_eq!(top(&ed), 0.0);
    ed.vi("j");
    assert_eq!(top(&ed), 1.0);
    ed.vi(&"k".repeat(10));
    assert_eq!(top(&ed), 0.0);
    ed.vi("/line 50<enter>");
    assert_eq!(top(&ed), 45.0);
    // Half of what fits, also where less than that is left.
    ed.vi("/line 98<enter><ctrl+u>");
    assert!(ed.marked().contains("|line 93"), "{}", ed.marked());
    // At the ends it goes no further.
    ed.vi("/line 99<enter>j").is(&format!("{}\n|line 99", lines[..99].join("\n")));
    assert_eq!(ed.s.press(Chord::character('j')), Handled::Ran);
}

#[test]
fn dot_types_the_keys_again_where_typing_took_the_place_of_everything() {
    // Before, `.` put the cursor in front of the text and broke.
    let mut ed = vim_in("rust", "fn main() {\n    let a = 1;\n|}\n");
    ed.cmd("edit.cut").vi("Ij").cmd("select.indentation").vi("\"0<esc>");
    assert_eq!(ed.text(), "\"0\"");
    // The editor steps over a quote that is there already.
    ed.vi("4.");
    assert_eq!((ed.text().as_str(), ed.mode()), ("j\"0j\"0j\"0j\"00\"", VimMode::Normal));
}

#[test]
fn enter_where_the_text_cannot_change_takes_no_line_away() {
    // Before, the second Enter took the indentation away from the line in front of line 0.
    let mut ed = vim_in("html", "|");
    ed.cmd("app.keyList");
    let keys = ed.text();
    ed.vi("I").keys("enter enter");
    assert_eq!((ed.mode(), ed.s.title().as_str()), (VimMode::Insert, "Keys"));
    assert_eq!(ed.text(), keys);
}
