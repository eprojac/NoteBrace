//! Random commands, keys, clicks and files that change, with checks after each step that the text, what
//! undo makes of it, and everything that points into it still fit together.
//!
//! A few seconds of it run with the other tests. `CHAOS_SECS=300 CHAOS_SEED=7 cargo test -p
//! notebrace-engine --test chaos -- --nocapture` looks longer and elsewhere; what it finds is printed as
//! the shortest steps that still fail. Each run takes the seeds after the one it starts from, so runs side by
//! side want seeds far apart. `CHAOS_SEEDS=2223,2226` runs only those again.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod common;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::Chord;
use notebrace_engine::display::DisplayMap;
use notebrace_engine::document::BufferLines;
use notebrace_engine::holes::{Look, Stand};
use notebrace_engine::palette::How;
use notebrace_engine::text::{Buffer, Sel, Selections};
use notebrace_engine::{DocId, DocKind, Session, syntax};
use serde_json::{Value, json};

thread_local!(static PANIC: RefCell<Option<String>> = const { RefCell::new(None) });

/// What runs now: the seed, the step and what it does, and how many steps have begun.
static NOW: Mutex<(u64, usize, String)> = Mutex::new((0, 0, String::new()));
static BEGUN: AtomicUsize = AtomicUsize::new(0);

/// A step that never ends keeps the test going until something kills it, without a word on what it was.
/// When no step has begun for a minute, this says which one runs and ends the test.
fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            let (mut seen, mut since) = (usize::MAX, Instant::now());
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let begun = BEGUN.load(Ordering::Relaxed);
                if begun != seen {
                    (seen, since) = (begun, Instant::now());
                } else if since.elapsed() > Duration::from_secs(60) {
                    let (seed, step, what) = NOW.lock().unwrap_or_else(PoisonError::into_inner).clone();
                    println!("\nseed {seed}, step {step}: {what} has not ended in a minute");
                    std::process::exit(101);
                }
            }
        });
    });
}

/// Tells the watchdog what begins.
fn begin(step: usize, what: String) {
    let mut now = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    (now.1, now.2) = (step, what);
    BEGUN.fetch_add(1, Ordering::Relaxed);
}

fn hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|i| {
            let at = i.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let mine: Vec<&str> = bt
                .lines()
                .map(str::trim)
                .filter(|l| {
                    (l.contains("crates/") || l.contains("at ./src") || l.contains("at src")) && l.starts_with("at ") && !l.contains("chaos.rs")
                })
                .take(6)
                .collect();
            let what = i
                .payload()
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| i.payload().downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            PANIC.with(|p| *p.borrow_mut() = Some(format!("{at} {} || {}", what.chars().take(160).collect::<String>(), mine.join(" < "))));
        }));
    });
}

pub struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    fn one<'a, T: ?Sized>(&mut self, of: &[&'a T]) -> &'a T {
        of[self.below(of.len())]
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

#[derive(Clone, Debug)]
enum Step {
    Cmd(String, Value),
    Type(String),
    Keys(String),
    /// Selections in 1/10000 of the text: (anchor, head); first press or drag.
    Mouse(Vec<(usize, usize)>, bool),
    Tick,
    Columns(usize),
    PaletteType(String),
    PaletteMove(isize),
    PaletteAccept(u8),
    PaletteCancel,
    RoundTrip,
    /// Undo once and redo once after the last command.
    HotExit,
    /// Another program writes a file that is open.
    Disk(usize, String),
    PanelFocus(bool),
    OutputFocus(bool),
}

const TEXTS: &[(&str, &str)] = &[
    ("plain", ""),
    ("plain", "one two three\nfour five six\n\n  seven eight\n\tnine\tten\nlast"),
    (
        "rust",
        "/// Doc é\nfn main() {\n    let x = \"a{b\";\n    if x == 1 {\n        // comment 世界\n        call(a, [1, 2]);\n\n    }\n}\n\nstruct Foo_Bar {\n    a: u8,\n}\n",
    ),
    (
        "html",
        "<!DOCTYPE html>\n<html>\n  <body class=\"a b\">\n    <p>Text <b>bold</b> &amp; more</p>\n    <script>\n      let a = { b: [1,2] };\n    </script>\n  </body>\n</html>\n",
    ),
    (
        "python",
        "import os\n\ndef f(a, b):\n    \"\"\"Doc\n    string\"\"\"\n    if a:\n        return b\n    else:\n\treturn [x for x in a]\n\nclass A:\n    pass",
    ),
    (
        "markdown",
        "# Title\n\nSome *text* with `code` and a [link](http://x.y).\n\n## Two\n\n- a\n- b\n\n```rust\nfn x() {}\n```\n# End\nlong long long long long long long long long long long long long long long long long long line of words that wraps\n",
    ),
    ("json", "{\"a\": [1, 2, {\"b\": null}], \"é\": \"x\\ny\", \"long\": \"0123456789012345678901234567890123456789\"}"),
    (
        "plain",
        "e\u{301}a\u{300}\u{301} 👨‍👩‍👧 世界\t日本語 \u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7} a\u{200d}b\n\t\t世\té\n👍🏽👍🏽 \u{feff}x\u{a0}y\n\n   \n\t \t\nｆｕｌｌ",
    ),
    (
        "javascript",
        "function a(b) {\n  const s = `x ${b + `y`} z`;\n  return /ab+c/g.test(s) ? { a: 1 } : [1, 2];\n}\n/* block\n   comment */\na('x');\n",
    ),
    ("css", "a:hover { color: #fff; }\n.b > .c {\n  margin: 0 auto;\n}\n/* c */\n"),
    ("plain", "aaaa aaaa aaaa\naaaa\n aaaa\naaaa aaaa"),
    ("ruby", "class A\n  def b\n    if c\n      d\n    end\n  end\nend\n"),
    ("xml", "<a><b x=\"1\"/><c>é<d></d></c></a>"),
    ("plain", "a\n\n\n\nb\n   \n\n"),
    (
        "ini",
        "# a\nAPI_KEY=ab12CD34ef56GH78ij90KL12mn34\nexport DB_PASSWORD=\"pässword 世界\" # why\nHASH=0x00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff\nname=x\nurl=https://me:secret99@example.com/b\n",
    ),
];

const TYPED: &[&str] = &[
    "a",
    "b",
    "e",
    "x",
    " ",
    "\n",
    "\t",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "\"",
    "'",
    "`",
    "<",
    ">",
    "/",
    "</",
    "é",
    "世",
    "👨‍👩‍👧",
    "e\u{301}",
    "\u{301}",
    "if",
    "end",
    "else",
    "fn",
    "for",
    "div",
    "ul>li*3",
    ".",
    ",",
    ";",
    "-",
    "_",
    "1",
    "#",
    "word ",
    "two words",
    "a\nb",
    "p",
    "$",
];

const SNIPPETS: &[&str] = &[
    "($0)",
    "${1:name} ${2:世界}\n\t$1 $0",
    "$1$1",
    "${1:a}${1/(.*)/${1:/upcase}/}",
    "for ${1:i} in ${2:${1}s} {\n\t$0\n}",
    "${1|one,two,三|} $2",
    "$TM_SELECTED_TEXT",
    "x${0:end}y",
    "",
    "$",
    "${1:é}$1$2$0",
    "\\$1 $TM_CURRENT_LINE $1",
    "${1:foo}-${1/o/👍/g}-${1/f/é/}$0",
    "a\r\nb$1",
    "${2:b}${1:a}",
];

const PATTERNS: &[&str] = &[
    "a",
    "aa",
    "e",
    "^",
    "$",
    "\\b",
    "(",
    "\\w+",
    "(a)|(b)",
    "\\s*",
    "世",
    "x*",
    "(?<=a)a",
    "\\n",
    "\n",
    "",
    ".",
    "(\\w+) (\\w+)",
    "[",
    "é",
    "(?i)FN",
    "\\p{L}",
    "a|",
    ".*",
    "(a*)*b",
];
const REPLACEMENTS: &[&str] = &["", "b", "世", "$1", "$0$0", "\\U$1", "\\n", "${2}-$1", "\\", "$", "aa", "\\1\\0", "\\u\\L$0"];

fn files_dir() -> PathBuf {
    common::home().join("files")
}

fn args(r: &mut Rng, id: &str) -> Value {
    let b = r.chance(50);
    let n = *[0usize, 1, 2, 3, 5, 8, 9, 40, 1000, usize::MAX, u32::MAX as usize].get(r.below(11)).unwrap();
    let small = r.below(12);
    let file = |r: &mut Rng| files_dir().join(r.one(&["a.txt", "b.rs", "c.html", "sub/d.py", "new.md", "crlf.txt", "bin.dat"])).display().to_string();
    let hostile = r.chance(3);
    if hostile {
        return match r.below(7) {
            0 => Value::Null,
            1 => json!({"by": 7, "forward": "x", "line": -1, "index": 1.5}),
            2 => json!([1, 2]),
            3 => {
                json!({"line": usize::MAX, "column": usize::MAX, "index": usize::MAX, "width": usize::MAX, "level": usize::MAX, "amount": usize::MAX, "view": usize::MAX, "group": usize::MAX})
            }
            4 => json!({"offset": usize::MAX, "anchor": usize::MAX, "start": usize::MAX, "end": usize::MAX, "text": "x"}),
            5 => json!({"characters": "", "contents": "", "open": "", "close": "", "character": "", "text": "", "tag": "", "format": "%Q%"}),
            _ => json!({"amount": -1e300, "times": 3, "width": 0, "level": 0, "name": "", "language": "", "kind": "", "to": "", "encoding": ""}),
        };
    }
    match id {
        "text.insert" => json!({"characters": r.one(TYPED)}),
        "text.replaceRange" => {
            let a = r.below(300);
            json!({"start": a, "end": a + r.below(40), "text": r.one(TYPED)})
        }
        "text.insertPair" => {
            let (o, c) = [("(", ")"), ("{", "}"), ("\"", "\""), ("'", "'"), ("«", "»")][r.below(5)];
            json!({"open": o, "close": c})
        }
        "text.stepOver" => json!({"character": r.one(&[")", "}", "\"", "]", "'"])}),
        "edit.delete" => json!({"by": r.one(&["characters", "characters", "words", "subwords", "line"]), "forward": b}),
        "caret.move" => json!({"by": r.one(&["characters", "words", "subwords", "lines", "lines", "pages"]), "forward": b, "extend": r.chance(40)}),
        "caret.moveTo" => {
            json!({"to": r.one(&["lineStart", "lineEnd", "hardLineStart", "hardLineEnd", "fileStart", "fileEnd", "bracket"]), "extend": r.chance(40)})
        }
        "caret.set" => {
            if b {
                json!({"line": small, "column": r.below(30)})
            } else {
                json!({"offset": r.below(400), "anchor": r.below(400)})
            }
        }
        "select.addLine" => json!({"forward": b}),
        "edit.redo" => json!({"orRepeat": b}),
        "edit.paste" | "edit.pasteAndIndent" => {
            if b {
                json!({})
            } else {
                json!({"text": r.one(&["x", "one\ntwo", "a\r\nb\r\n", "  if\n    x\n", "世\n", "\n", "\t\ta\n\tb\n"])})
            }
        }
        "edit.pasteFromHistory" => json!({"index": r.below(5)}),
        "edit.setClipboard" => json!({"text": r.one(&["x", "one\ntwo", "a\r\nb\r\n", "", "世"])}),
        "edit.tab" => json!({"literal": r.chance(20)}),
        "lines.sort" => json!({"caseSensitive": b, "reverse": r.chance(50), "unique": r.chance(20)}),
        "lines.wrap" => {
            if b {
                json!({})
            } else {
                json!({"width": n})
            }
        }
        "text.wrapWithTag" => json!({"tag": r.one(&["p", "div class=\"a\"", "é"])}),
        "text.insertDate" => json!({"format": r.one(&["%Y", "%H:%M", "%"])}),
        "text.insertSnippet" => json!({"contents": r.one(SNIPPETS)}),
        "suggestion.accept" => {
            if b {
                json!({})
            } else {
                json!({"index": small})
            }
        }
        "suggestion.next" | "suggestion.previous" => json!({"page": b}),
        "fold.level" => json!({"level": 1 + r.below(4)}),
        "fold.toggleLine" | "bookmark.toggle" => {
            if b {
                json!({"line": small})
            } else if id == "bookmark.toggle" {
                json!({})
            } else {
                json!({"line": n})
            }
        }
        "find.show" => json!({"panel": r.one(&["find", "replace", "files", "live"]), "backwards": b}),
        "find.set" => {
            json!({"pattern": r.one(PATTERNS), "replacement": r.one(REPLACEMENTS), "regex": r.chance(60), "case": r.chance(30), "word": r.chance(20), "preserveCase": r.chance(30), "wrap": r.chance(80), "go": b})
        }
        "find.toggle" => json!({"option": r.one(&["regex", "case", "word", "preserveCase", "wrap", "selection", "highlight", "context"])}),
        "find.sameWord" => json!({"forward": b}),
        "find.replaceInFiles" => json!({"confirmed": b}),
        "go.line" | "go.place" | "go.problemAt" => json!({"line": if b { small } else { n }, "column": r.below(40)}),
        "go.byName" => json!({"text": r.one(&["", ":3", "@", "#a", "a.txt:2", "b.rs@ma", "b.rs#a"])}),
        "go.definition" | "go.uses" => {
            if b {
                json!({})
            } else {
                json!({"symbol": r.one(&["main", "f", "Foo_Bar"]), "beside": r.chance(50)})
            }
        }
        "go.implementation" => json!({"beside": b}),
        "diff.toggleHunk" | "diff.revertHunk" => {
            if b {
                json!({})
            } else {
                json!({"line": small})
            }
        }
        "tab.recent" | "pane.focusNext" | "pane.moveTabNext" => json!({"forward": b}),
        "tab.select" | "pane.focus" | "pane.moveTab" => json!({"index": small % 9}),
        "tab.activate" | "tab.keep" | "tab.toggleShown" => json!({"view": small}),
        "tab.move" => json!({"view": small, "group": r.below(3), "index": r.below(4)}),
        "pane.new" => json!({"moveTab": b}),
        "view.panes" => json!({"panes": r.one(&["one", "one", "two-beside", "three-beside", "two-stacked", "two-by-two"])}),
        "view.language" => json!({"language": r.one(&["rust", "html", "python", "plain", "markdown", "json", "css", "javascript"])}),
        "view.encoding" | "file.reopenWithEncoding" => {
            json!({"encoding": r.one(&["UTF-8", "UTF-16 LE", "Western (Windows 1252)", "Western (ISO 8859-1)", "UTF-8 with BOM"])})
        }
        "view.lineEnding" => json!({"to": r.one(&["unix", "windows", "mac"])}),
        "view.indentation" => json!({"tabs": b, "width": r.below(9), "convert": r.chance(50), "detect": r.chance(20)}),
        "view.theme" => json!({"id": "key-lime-dark", "preview": b}),
        "view.panel" => json!({"panel": r.one(&["output", "find", "replace", "files"])}),
        "view.scrollLines" => json!({"amount": small as f64 - 5.5}),
        "view.wrap" => {
            if b {
                json!({})
            } else {
                json!({"on": true})
            }
        }
        "view.guides" => {
            if b {
                json!({})
            } else {
                json!({"columns": [20, 40]})
            }
        }
        "macro" => {
            json!({"commands": [["edit.newline", {}], ["caret.move", {"by": "words", "forward": false}], ["lines.duplicate", {}], ["text.insert", {"characters": "q"}]]})
        }
        "tools.playMacro" => json!({"times": r.below(4)}),
        "tools.saveMacro" => json!({"name": "m"}),
        "file.new" => {
            if b {
                json!({})
            } else {
                json!({"text": "new é\r\ntext", "language": "rust"})
            }
        }
        "file.open" | "file.create" | "file.createFolder" | "file.duplicate" | "file.saveAs" => {
            json!({"path": file(r), "preview": r.chance(30), "beside": r.chance(20), "line": small})
        }
        "file.rename" => json!({"path": file(r), "to": r.one(&["r.txt", "s.rs"])}),
        "file.openFolder" => json!({"path": files_dir(), "add": b}),
        "file.close" => json!({"force": b}),
        "file.save" => json!({"overwrite": b}),
        "project.open" | "project.save" => json!({"path": files_dir().join("p.notebrace-project")}),
        "project.removeFolder" => json!({"path": files_dir()}),
        "settings.set" => {
            let (name, value) = [
                ("wrap_lines", json!(true)),
                ("wrap_lines", json!("auto")),
                ("wrap_column", json!(small)),
                ("shorten_long_values", json!(b)),
                ("shorten_from", json!(24 + small)),
                ("hide_secrets", json!(b)),
                ("indent_width", json!(small)),
                ("indent_with_spaces", json!(b)),
                ("indent_new_lines", json!(b)),
                ("indent_after_brackets", json!(b)),
                ("clear_unused_indent", json!(b)),
                ("trim_lines_on_save", json!("always")),
                ("end_with_newline_on_save", json!(b)),
                ("close_brackets", json!(b)),
                ("copy_whole_line", json!(b)),
                ("scroll_beyond_end", json!(b)),
                ("wrap_keeps_indent", json!(b)),
                ("shift_tab_outdents", json!(b)),
                ("text_size", json!(n)),
                ("column_guides", json!("x")),
                ("word_breaks", json!("")),
                ("large_file_limit", json!(small * 20)),
                ("find_inside_selected_lines", json!(b)),
                ("keep_unsaved_text", json!(b)),
                ("reopen_last_files", json!(b)),
            ][r.below(22)]
            .clone();
            json!({"name": name, "value": value, "window": true})
        }
        "spelling.add" => json!({"word": "é", "window": b}),
        _ => json!({}),
    }
}

const LEFT_OUT: &[&str] = &[
    "file.trash",
    "file.reveal",
    "app.help",
    "tools.build",
    "tools.pickBuild",
    "tools.chooseBuild",
    "tools.stopBuild",
    "app.quit",
    "window.new",
    "window.close",
    "settings.folder",
];

/// Commands about the text come more often than the ones about files and windows.
fn pick(r: &mut Rng, ids: &[(String, usize)], total: usize) -> String {
    let mut at = r.below(total);
    for (id, w) in ids {
        if at < *w {
            return id.clone();
        }
        at -= w;
    }
    ids[0].0.clone()
}

fn weights(world: bool) -> Vec<(String, usize)> {
    let s = common::Ed::empty().s;
    s.registry
        .all()
        .iter()
        .filter(|c| !LEFT_OUT.contains(&c.id))
        .map(|c| {
            let w = match c.id.split('.').next().unwrap() {
                "text" | "edit" | "caret" | "select" | "lines" | "snippet" | "fold" | "bookmark" => 10,
                "find" | "complete" => 6,
                "diff" | "go" | "macro" => 4,
                "file" | "project" | "prefs" | "app" | "spelling" => {
                    if world {
                        3
                    } else {
                        0
                    }
                }
                _ => 2,
            };
            let w = match c.id {
                "text.insertSnippet" | "tools.suggest" | "suggestion.accept" | "snippet.nextField" => 25,
                "edit.undo" | "edit.redo" | "edit.newline" => 25,
                "caret.move" | "edit.delete" | "select.addLine" | "select.addNext" | "fold.fold" | "fold.level" => 25,
                "tab.closeAll" | "tab.closeOthers" | "tab.closeUnmodified" => 1,
                "select.all" => 3,
                "find.set" => 15,
                "view.wrap" | "tab.duplicate" | "tab.secondView" | "view.language" => 5,
                "settings.set" if !world => 5,
                "file.open" | "file.save" | "file.saveAs" | "file.revert" if world => 8,
                _ => w,
            };
            (c.id.to_owned(), w)
        })
        .filter(|(_, w)| *w > 0)
        .collect()
}

const KEYS: &[&str] = &[
    "enter",
    "tab",
    "shift+tab",
    "escape",
    "backspace",
    "delete",
    "left",
    "right",
    "up",
    "down",
    "shift+left",
    "shift+right",
    "shift+up",
    "shift+down",
    "alt+left",
    "alt+right",
    "super+left",
    "super+right",
    "super+d",
    "super+k super+d",
    "super+shift+l",
    "super+z",
    "super+shift+z",
    "super+u",
    "super+x",
    "super+c",
    "super+v",
    "super+shift+v",
    "ctrl+t",
    "ctrl+space",
    "super+/",
    "super+alt+/",
    "super+enter",
    "super+shift+a",
    "super+l",
    "super+shift+j",
    "ctrl+super+up",
    "ctrl+super+down",
    "super+shift+d",
    "ctrl+shift+k",
    "ctrl+k",
    "super+alt+[",
    "super+k super+1",
    "super+[",
    "super+]",
    "ctrl+m",
    "ctrl+q",
    "ctrl+shift+q",
    "super+f",
    "super+alt+f",
    "super+g",
    "super+e",
];

/// What is typed with the keys of Vim.
const VIM: &[&str] = &[
    "i",
    "I",
    "a",
    "A",
    "o",
    "O",
    "R",
    "v",
    "V",
    "h",
    "j",
    "k",
    "l",
    "w",
    "b",
    "e",
    "W",
    "B",
    "E",
    "0",
    "^",
    "$",
    "gg",
    "G",
    "3G",
    "{",
    "}",
    "%",
    "fa",
    "Fa",
    "t ",
    "T ",
    ";",
    ",",
    "/a\n",
    "?e\n",
    "/(\n",
    "n",
    "N",
    "*",
    "#",
    "H",
    "M",
    "L",
    "zz",
    "zt",
    "zb",
    "ma",
    "'a",
    "`a",
    "gj",
    "gk",
    "gd",
    "d",
    "dd",
    "dw",
    "dG",
    "dj",
    "d2k",
    "cc",
    "cw",
    "yy",
    "yG",
    "y",
    ">>",
    "<<",
    ">",
    "==",
    "guu",
    "gU",
    "g~",
    "gcc",
    "gc",
    "D",
    "C",
    "Y",
    "x",
    "X",
    "s",
    "S",
    "r世",
    "r\n",
    "J",
    "~",
    "p",
    "P",
    "3p",
    "u",
    "u",
    ".",
    "4.",
    "iw",
    "a(",
    "i\"",
    "ip",
    "at",
    "it",
    "\"a",
    "\"A",
    "\"_",
    "\"+",
    "\"0",
    "qa",
    "q",
    "@a",
    "@@",
    "gv",
    "za",
    "zo",
    "zc",
    "zR",
    "zM",
    "gt",
    "gT",
    ":s/a/b/g\n",
    ":%s/\\w/&x/\n",
    ":3\n",
    ":$\n",
    ":2,3d\n",
    ":noh\n",
    ":set nu\n",
    ":set wrap\n",
    ":w\n",
    ":vs\n",
    ":sp\n",
    ":bn\n",
    ":e b.rs\n",
    ":q\n",
    ":q!\n",
    ":x\n",
    ":wq\n",
    "5",
    "2",
];
const VIM_KEYS: &[&str] = &[
    "escape",
    "escape",
    "escape",
    "ctrl+v",
    "ctrl+r",
    "ctrl+r",
    "ctrl+d",
    "ctrl+u",
    "ctrl+f",
    "ctrl+b",
    "ctrl+o",
    "ctrl+i",
    "ctrl+a",
    "ctrl+x",
    "ctrl+w",
    "ctrl+w w",
    "ctrl+w v",
    "ctrl+w c",
    "ctrl+t",
    "enter",
    "backspace",
    "delete",
    "up",
    "home",
];

fn step(r: &mut Rng, ids: &[(String, usize)], total: usize, world: bool, vim: bool) -> Step {
    if vim && r.chance(60) {
        return if r.chance(70) { Step::Type(r.one(VIM).to_owned()) } else { Step::Keys(r.one(VIM_KEYS).to_owned()) };
    }
    match r.below(100) {
        0..=17 => Step::Type(r.one(TYPED).to_owned()),
        18..=27 => Step::Keys(r.one(KEYS).to_owned()),
        28..=37 => {
            let n = 1 + if r.chance(60) { 0 } else { r.below(4) };
            let sels = (0..n)
                .map(|_| {
                    let a = r.below(10_001);
                    (a, if r.chance(50) { a } else { (a + r.below(600)).saturating_sub(300).min(10_000) })
                })
                .collect();
            Step::Mouse(sels, r.chance(70))
        }
        38 => Step::Tick,
        39 => Step::Columns([1, 10, 14, 23, 40, 100][r.below(6)]),
        40 => Step::PaletteType(
            r.one(&["", ":4", ":99:99", "@", "@a", "#a", "#世", "sort", "a.txt", "b.rs:2", "fold", "wrap", "b.rs@m", "x"]).to_owned(),
        ),
        41 => {
            let n = if r.chance(5) { 6 } else { 4 };
            Step::PaletteMove([1, -1, 10, -10, isize::MAX, isize::MIN][r.below(n)])
        }
        42 => Step::PaletteAccept(r.below(3) as u8),
        43 => Step::PaletteCancel,
        44 => Step::RoundTrip,
        45 => Step::HotExit,
        46 if world => Step::Disk(r.below(6), r.one(&["", "short", "other\r\ntext\r\n", "a\nb\nc\nd\ne\n", "世界\n"]).to_owned()),
        47 => Step::PanelFocus(r.chance(50)),
        48 if r.chance(30) => Step::OutputFocus(r.chance(50)),
        _ => {
            let id = pick(r, ids, total);
            let a = args(r, &id);
            Step::Cmd(id, a)
        }
    }
}

struct World {
    s: Session,
    first: BTreeMap<DocId, String>,
}

fn set_up(lang: &str, text: &str) -> World {
    let home = common::home();
    for e in std::fs::read_dir(&home).unwrap().flatten() {
        if e.path().is_dir() { _ = std::fs::remove_dir_all(e.path()) } else { _ = std::fs::remove_file(e.path()) }
    }
    let f = files_dir();
    std::fs::create_dir_all(f.join("sub")).unwrap();
    std::fs::write(f.join("a.txt"), "one\ntwo two\nthree\n").unwrap();
    std::fs::write(f.join("b.rs"), "fn main() {\n    let a = 1;\n}\n").unwrap();
    std::fs::write(f.join("c.html"), "<p>\n  é\n</p>").unwrap();
    std::fs::write(f.join("sub/d.py"), "def f():\n\treturn 1\n").unwrap();
    std::fs::write(f.join("crlf.txt"), "a\r\nb\r\n\r\nc").unwrap();
    std::fs::write(f.join("bin.dat"), [0u8, 1, 2, 255, 0, 7]).unwrap();
    // Vim writes a name with no folder where the program runs, as from a shell: here, not in the crate.
    std::env::set_current_dir(&f).unwrap();
    let mut ed = common::Ed::with(lang, "");
    let view = ed.view();
    ed.s.close_view(view);
    let lang = if lang == "plain" { syntax::LangId::PLAIN } else { syntax::registry().by_name(lang).expect("language") };
    let doc = ed.s.new_doc(DocKind::File, text, lang);
    let view = ed.s.add_view(doc, 0);
    ed.s.activate(view);
    World { s: ed.s, first: BTreeMap::new() }
}

fn bound(b: &Buffer, at: usize) -> bool {
    at <= b.len() && b.clamp(at) == at
}

fn sels_ok(b: &Buffer, s: &Selections) -> Result<(), String> {
    if s.is_empty() {
        return Err("no selection".into());
    }
    for x in s.iter() {
        if !bound(b, x.anchor) || !bound(b, x.head) {
            return Err(format!("{x:?} in a text of {} bytes", b.len()));
        }
    }
    for w in s.all().windows(2) {
        if w[1].start() < w[0].end() || w[1].start() == w[0].start() {
            return Err(format!("overlap {:?}", w));
        }
    }
    Ok(())
}

fn check(w: &mut World) -> Result<(), (String, String)> {
    let fail = |k: &str, m: String| Err((k.to_owned(), m));
    let s = &mut w.s;
    if s.focused >= s.groups.len() || s.groups.len() != s.layout.len() {
        return fail("groups", format!("focused {} of {} groups, layout {}", s.focused, s.groups.len(), s.layout.len()));
    }
    let mut seen = BTreeSet::new();
    for g in &s.groups {
        for t in &g.tabs {
            if !seen.insert(*t) {
                return fail("tabs", format!("{t:?} twice"));
            }
            if !s.views.contains_key(t) {
                return fail("tabs", format!("{t:?} has no view"));
            }
        }
        if g.active.is_none() != g.tabs.is_empty()
            || g.active.is_some_and(|a| !g.tabs.contains(&a) || !g.shown.contains(&a))
            || g.shown.iter().any(|v| !g.tabs.contains(v))
        {
            return fail("tabs", format!("{g:?}"));
        }
    }
    let samples: Vec<_> = s.settings_window.iter().flat_map(|w| w.samples()).collect();
    for (id, v) in &s.views {
        if !seen.contains(id) && s.output != Some(*id) && !samples.contains(&id) {
            return fail("views", format!("{id:?} is in no group"));
        }
        if !s.docs.contains_key(&v.doc) {
            return fail("views", format!("{id:?} has no text"));
        }
    }
    for d in s.docs.keys() {
        if !s.views.values().any(|v| v.doc == *d) {
            return fail("docs", format!("{d:?} has no view"));
        }
    }
    for d in s.docs.values() {
        if d.history.is_saved() && d.kind == DocKind::File && !(d.read_only && d.path.is_none()) && d.buffer.text() != d.saved.text() {
            return fail("saved mark", format!("not dirty, but {:?} is not the saved {:?}", d.buffer.text(), d.saved.text()));
        }
        if d.buffer.text().contains('\r') {
            return fail("carriage return", format!("{:?}", d.buffer.text()));
        }
    }
    let ids: Vec<_> = s.views.keys().copied().collect();
    for id in ids {
        let before = {
            let (v, _) = s.pair(id).unwrap();
            v.folds.clone()
        };
        s.sync_view(id);
        s.refresh_found(id);
        let wrap = s.wrap_columns(id);
        let (v, d) = s.pair(id).unwrap();
        let b = &d.buffer;
        if before != v.folds {
            return fail("folds", format!("{before:?} were outside the text of {}", b.len()));
        }
        if let Err(e) = sels_ok(b, &v.sels) {
            return fail("selections", e);
        }
        if v.folds.iter().any(|f| f.start >= f.end || !bound(b, f.start) || !bound(b, f.end)) || v.folds.windows(2).any(|w| w[1].start < w[0].end) {
            return fail("folds", format!("{:?} in {}", v.folds, b.len()));
        }
        if v.bookmarks.iter().any(|m| !bound(b, *m)) || v.bookmarks.windows(2).any(|w| w[1] <= w[0]) {
            return fail("bookmarks", format!("{:?} in {}", v.bookmarks, b.len()));
        }
        if v.mark.is_some_and(|m| !bound(b, m)) {
            return fail("mark", format!("{:?} in {}", v.mark, b.len()));
        }
        if v.auto_blank.iter().any(|m| !bound(b, *m)) {
            return fail("auto blank", format!("{:?} in {}", v.auto_blank, b.len()));
        }
        if let Some(f) = &v.snippet {
            for r in f.stops.iter().flatten().chain(f.mirrors.iter().map(|m| &m.1.range)) {
                if r.start > r.end || !bound(b, r.start) || !bound(b, r.end) {
                    return fail("snippet", format!("{r:?} in {}", b.len()));
                }
            }
            if f.current >= f.stops.len() {
                return fail("snippet", format!("{} of {}", f.current, f.stops.len()));
            }
        }
        for r in v.found.iter().chain(&v.find_area) {
            if r.start > r.end || !bound(b, r.start) || !bound(b, r.end) {
                return fail("found", format!("{r:?} in {}", b.len()));
            }
        }
        if !v.scroll_row.is_finite() || v.scroll_row < 0.0 {
            return fail("scroll", format!("{}", v.scroll_row));
        }
        // The map kept up to date and one made from nothing.
        let mut fresh = DisplayMap::default();
        let look = if d.is_large() { Look::default() } else { s.look(d) };
        fresh.sync(b, &mut v.folds.clone(), wrap, v.columns, d.indent.width, d.settings.wrap_keeps_indent, &look, v.sels.all());
        if fresh.row_count() != v.display.row_count() {
            return fail("display", format!("{} rows, new {}", v.display.row_count(), fresh.row_count()));
        }
        for i in 0..fresh.row_count() {
            if fresh.row(b, i) != v.display.row(b, i) {
                return fail("display", format!("row {i}: {:?} new {:?}", v.display.row(b, i), fresh.row(b, i)));
            }
        }
        if b.len() < 3000 {
            let mut last = 0;
            for at in std::iter::successors(Some(0), |a| (*a < b.len()).then(|| b.next_grapheme(*a))) {
                let i = v.display.row_of(b, at);
                if i != fresh.row_of(b, at) || i < last || i >= fresh.row_count() {
                    return fail("display", format!("offset {at}: row {i} after {last}, new {}", fresh.row_of(b, at)));
                }
                last = i;
                let row = v.display.row(b, i);
                if at < row.start || at > row.end {
                    return fail("display row", format!("offset {at} is not on its row {row:?}, folds {:?}", v.folds));
                }
                let c = v.display.column(b, &row, at);
                let back = v.display.offset_at(b, &row, c);
                // Among stars the nearer end of the secret counts, which can be the one further right.
                let stars = |(range, stand): (std::ops::Range<usize>, Stand)| stand == Stand::Stars && back == range.end;
                let nearer = v.display.hole_at(b, &row, c).is_some_and(stars);
                if !bound(b, back) || (!nearer && v.display.column(b, &row, back) > c) {
                    return fail("display column", format!("offset {at} column {c} back {back} row {row:?}"));
                }
            }
        }
    }
    // Colours made step by step and at once.
    let docs: Vec<DocId> = s.docs.keys().copied().collect();
    for id in docs {
        let d = s.docs.get_mut(&id).unwrap();
        // A large text has no colours.
        if d.buffer.len() > 20_000 || d.is_large() {
            continue;
        }
        let mut n = 0;
        while !d.highlight_to(usize::MAX) {
            n += 1;
            if n > 500 {
                return fail("highlight", "never done".into());
            }
        }
        let mut fresh = syntax::Highlighter::new(d.lang());
        while !fresh.advance(&BufferLines(&d.buffer), d.buffer.line_count(), Duration::from_secs(1)) {}
        for l in 0..d.buffer.line_count() {
            if fresh.tokens(l) != d.highlighter.tokens(l) {
                return fail(
                    "colours",
                    format!("{} line {l} {:?}: {:?} new {:?}", d.language().key, d.buffer.line(l), d.highlighter.tokens(l), fresh.tokens(l)),
                );
            }
            let len = d.buffer.line_len(l);
            let line = d.buffer.line(l).into_owned();
            if fresh.tokens(l).iter().any(|t| {
                t.start > t.end || t.end as usize > len || !line.is_char_boundary(t.start as usize) || !line.is_char_boundary(t.end as usize)
            }) {
                return fail("tokens", format!("{} line {line:?}: {:?}", d.language().key, fresh.tokens(l)));
            }
        }
    }
    if let Some(p) = &s.palette {
        for i in &p.items {
            if i.positions.iter().any(|x| !i.label.is_char_boundary(*x) || *x > i.label.len()) {
                return fail("palette", format!("{i:?}"));
            }
        }
    }
    if let Some(c) = &s.completion
        && (c.selected >= c.shown.len() || s.view(c.view).is_none())
    {
        return fail("completion", format!("{} of {}", c.selected, c.shown.len()));
    }
    Ok(())
}

fn act(w: &mut World, step: &Step) -> Result<(), (String, String)> {
    let s = &mut w.s;
    let first_of = |s: &Session, first: &mut BTreeMap<DocId, String>| {
        for d in s.docs.values() {
            first.entry(d.id).or_insert_with(|| if d.history.can_undo() { "\u{0}?".into() } else { d.buffer.text().to_string() });
        }
    };
    first_of(s, &mut w.first);
    match step {
        // The palette has the keyboard while it is open.
        Step::Cmd(..) | Step::Type(_) | Step::Keys(_) | Step::Mouse(..) | Step::RoundTrip | Step::PanelFocus(_) | Step::OutputFocus(_)
            if s.palette.is_some() =>
        {
            match step {
                Step::Type(t) => {
                    let q = s.palette.as_ref().unwrap().query.clone() + t.trim_end();
                    s.palette_type(&q);
                }
                Step::Cmd(..) => {}
                _ => s.palette_cancel(),
            }
        }
        Step::Cmd(id, a) => {
            let was = s.current().ok().map(|(v, d)| (v.id, d.id, d.buffer.text()));
            let spec_edits = s.registry.get(id).is_some_and(|c| c.edits);
            let r = s.run(id, a);
            if let Err(e) = &r
                && e.to_string().contains("could not finish")
            {
                return Err(("panic".into(), PANIC.with(|p| p.borrow_mut().take()).unwrap_or_default()));
            }
            if let Some((view, doc, text)) = was
                && spec_edits
                && s.view(view).is_some()
                && s.docs.get(&doc).is_some_and(|d| d.buffer.text() != text)
                && !["edit.undo", "edit.redo", "text.insert", "edit.delete", "text.insertPair", "text.stepOver"].contains(&id.as_str())
                && s.active_view() == Some(view)
            {
                let after = s.docs[&doc].buffer.text();
                s.undo(view);
                let got = s.docs[&doc].buffer.text();
                if got != text && !["snippet.leave"].contains(&id.as_str()) && text.lines().all(|l| l.is_empty() || !l.trim().is_empty()) {
                    return Err(("one undo".into(), format!("{id} {a}: {text:?} -> {after:?} -undo-> {got:?}")));
                }
                s.redo(view);
                let got = s.docs[&doc].buffer.text();
                if got != after {
                    return Err(("one redo".into(), format!("{id} {a}: {after:?} redo gives {got:?}")));
                }
            }
        }
        Step::Type(t) => {
            for c in unicode_segments(t) {
                match c.as_str() {
                    "\n" => _ = s.press(Chord::parse_for("enter", Platform::Mac).unwrap()),
                    "\t" => _ = s.press(Chord::parse_for("tab", Platform::Mac).unwrap()),
                    c => s.type_text(c),
                }
            }
        }
        Step::Keys(k) => {
            for k in k.split(' ') {
                s.press(Chord::parse_for(k, Platform::Mac).unwrap());
            }
        }
        Step::Mouse(at, first) => {
            if let Some(id) = s.active_view()
                && let Some((_, d)) = s.pair(id)
            {
                let b = &d.buffer;
                let place = |x: usize| b.clamp((b.len() as u64 * x as u64 / 10_000) as usize);
                let sels = Selections::from_vec(at.iter().map(|(a, h)| Sel::new(place(*a), place(*h))).collect()).unwrap();
                s.select_by_mouse(id, sels, *first);
            }
        }
        Step::Tick => {
            std::thread::sleep(Duration::from_millis(3));
            s.tick();
        }
        Step::Columns(n) => {
            for v in s.views.values_mut() {
                v.columns = *n;
            }
        }
        Step::PaletteType(t) => s.palette_type(t),
        Step::PaletteMove(n) => s.palette_move(*n),
        Step::PaletteAccept(h) => {
            let item = s.palette.as_ref().and_then(|p| p.current().cloned());
            let label = item.map(|i| format!("{:?}", i.action)).unwrap_or_default();
            if !LEFT_OUT.iter().any(|l| label.contains(l)) {
                s.palette_accept([How::Here, How::Beside, How::Keep][*h as usize]);
            }
        }
        Step::PaletteCancel => s.palette_cancel(),
        Step::RoundTrip => {
            if let Some(id) = s.active_view()
                && s.pair(id).is_some_and(|(_, d)| !d.read_only && d.kind == DocKind::File)
            {
                while s.redo(id) {}
                let doc = s.view(id).unwrap().doc;
                let last = s.docs[&doc].buffer.text();
                while s.undo(id) {}
                let first = s.docs[&doc].buffer.text();
                if let Some(f) = w.first.get(&doc)
                    && f != "\u{0}?"
                    && **f != *first
                {
                    return Err(("undo all".into(), format!("{first:?} is not {f:?}")));
                }
                while s.redo(id) {}
                let again = s.docs[&doc].buffer.text();
                if again != last {
                    return Err(("redo all".into(), format!("{again:?} is not {last:?}")));
                }
            }
        }
        Step::HotExit => {
            let saved = s.snapshot();
            let text = serde_json::to_string(&saved).map_err(|e| ("kept text".to_owned(), e.to_string()))?;
            let back = serde_json::from_str(&text).map_err(|e| ("kept text".to_owned(), e.to_string()))?;
            let mut t = common::Ed::empty().s;
            t.restore_saved(back);
            if s.settings().keep_unsaved_text {
                let mut want: Vec<String> =
                    s.docs.values().filter(|d| d.is_dirty() && !(d.read_only && d.path.is_none())).map(|d| d.buffer.text().to_string()).collect();
                let mut have: Vec<String> = t.docs.values().map(|d| d.buffer.text().to_string()).collect();
                want.sort();
                have.sort();
                for x in &want {
                    if let Some(i) = have.iter().position(|h| h == x) {
                        have.remove(i);
                    } else {
                        return Err(("kept text".into(), format!("{x:?} is not in {have:?}")));
                    }
                }
            }
            let mut t = World { s: t, first: BTreeMap::new() };
            check(&mut t).map_err(|(k, m)| (format!("kept text {k}"), m))?;
        }
        Step::Disk(i, text) => {
            let f = files_dir().join(["a.txt", "b.rs", "c.html", "sub/d.py", "new.md", "crlf.txt"][*i]);
            _ = std::fs::write(&f, text);
            // What the watcher would say, without waiting for it.
            let end = Instant::now() + Duration::from_millis(60);
            while Instant::now() < end {
                s.tick();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Step::PanelFocus(on) => s.panel_focused = *on,
        Step::OutputFocus(on) => s.output_focused = *on,
    }
    if let Some(p) = PANIC.with(|p| p.borrow_mut().take()) {
        return Err(("panic".into(), p));
    }
    first_of(s, &mut w.first);
    Ok(())
}

fn unicode_segments(t: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in t.chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) && !out.is_empty() || c == '\u{200d}' || out.last().is_some_and(|l| l.ends_with('\u{200d}')) {
            out.last_mut().unwrap().push(c);
        } else {
            out.push(c.into());
        }
    }
    out
}

/// Runs the steps; the first failure is `(step, kind, message)`.
fn go(lang: &str, text: &str, steps: &[Step]) -> Option<(usize, String, String)> {
    begin(0, format!("setting up {lang}"));
    let mut w = set_up(lang, text);
    PANIC.with(|p| p.borrow_mut().take());
    for (i, step) in steps.iter().enumerate() {
        begin(i, format!("{step:?}"));
        let start = Instant::now();
        let r = catch_unwind(AssertUnwindSafe(|| act(&mut w, step).and_then(|()| check(&mut w))));
        let took = start.elapsed();
        match r {
            Err(_) => return Some((i, "panic outside".into(), PANIC.with(|p| p.borrow_mut().take()).unwrap_or_default())),
            Ok(Err((k, m))) => return Some((i, k, m)),
            Ok(Ok(())) => {}
        }
        if took > Duration::from_secs(10) {
            return Some((i, "slow".into(), format!("{took:?}")));
        }
    }
    None
}

fn signature(kind: &str, msg: &str, step: &Step) -> String {
    if kind.starts_with("panic") {
        let at = msg.split(" || ").nth(1).unwrap_or(msg);
        return format!("{kind} {}", at.split(" < ").take(4).map(|a| a.rsplit("crates/").next().unwrap_or(a)).collect::<Vec<_>>().join(" < "));
    }
    let what = match step {
        Step::Cmd(id, _) => id.clone(),
        Step::Keys(k) => k.clone(),
        other => format!("{other:?}").split('(').next().unwrap().to_owned(),
    };
    format!("{kind} after {what}")
}

fn shrink(lang: &str, text: &str, steps: Vec<Step>, want: &str) -> (String, Vec<Step>) {
    let same = |text: &str, steps: &[Step]| go(lang, text, steps).is_some_and(|(i, k, m)| signature(&k, &m, &steps[i]) == want);
    let mut steps = steps;
    let mut text = text.to_owned();
    let end = Instant::now() + Duration::from_secs(25);
    let mut size = steps.len() / 2;
    while size > 0 {
        let mut at = 0;
        while at < steps.len() && Instant::now() < end {
            let mut t = steps.clone();
            t.drain(at..(at + size).min(t.len()));
            if same(&text, &t) { steps = t } else { at += size }
        }
        size /= 2;
    }
    let mut size = text.chars().count() / 2;
    while size > 0 {
        let mut at = 0;
        while at < text.chars().count() && Instant::now() < end {
            let t: String = text.chars().enumerate().filter(|(i, _)| *i < at || *i >= at + size).map(|(_, c)| c).collect();
            if same(&t, &steps) { text = t } else { at += size }
        }
        size /= 2;
    }
    let mut at = 0;
    while at < steps.len() && Instant::now() < end {
        let mut t = steps.clone();
        t.remove(at);
        if same(&text, &t) { steps = t } else { at += 1 }
    }
    (text, steps)
}

#[test]
fn nothing_breaks_in_any_order() {
    hook();
    watch();
    let env = |n: &str, d: u64| std::env::var(n).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (from, secs, len) = (env("CHAOS_SEED", 1), env("CHAOS_SECS", 6), env("CHAOS_STEPS", 120) as usize);
    // Every other run works on files too.
    let kinds = [false, true].map(|world| {
        let ids = weights(world);
        let total = ids.iter().map(|i| i.1).sum::<usize>();
        (world, ids, total)
    });
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let end = Instant::now() + Duration::from_secs(secs);
    let listed: Vec<u64> = std::env::var("CHAOS_SEEDS").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let seeds: Box<dyn Iterator<Item = u64>> =
        if listed.is_empty() { Box::new((from..).take_while(|_| Instant::now() < end)) } else { Box::new(listed.into_iter()) };
    let (mut runs, mut ran, mut last) = (0, 0usize, from);
    for seed in seeds {
        (runs, last) = (runs + 1, seed);
        NOW.lock().unwrap_or_else(PoisonError::into_inner).0 = seed;
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next();
        }
        let (world, ids, total) = &kinds[(seed % 2) as usize];
        let (lang, text) = TEXTS[r.below(TEXTS.len())];
        // Every third one has the keys of Vim.
        let vim = seed % 3 == 0;
        let scheme = Step::Cmd("settings.set".into(), json!({"name": "key_scheme", "value": "vim", "window": true}));
        let steps = vim.then_some(scheme).into_iter().chain((0..len).map(|_| step(&mut r, ids, *total, *world, vim)));
        let steps: Vec<Step> = steps.collect();
        ran += len;
        if let Some((i, kind, message)) = go(lang, text, &steps) {
            let sig = signature(&kind, &message, &steps[i]);
            let n = seen.entry(sig.clone()).or_default();
            *n += 1;
            if *n == 1 {
                println!("\nseed {seed}, {lang}, step {i}: {sig}\n   {message}");
                let (text, steps) = shrink(lang, text, steps[..=i].to_vec(), &sig);
                println!("   shortest: {lang} {text:?}");
                for s in &steps {
                    match s {
                        Step::Cmd(id, a) => println!("   {id} {a}"),
                        other => println!("   {other:?}"),
                    }
                }
                println!("   gives {}", go(lang, &text, &steps).map(|x| x.2).unwrap_or_default());
            }
        }
    }
    println!("{runs} runs up to seed {last}, {ran} steps");
    let mut all: Vec<_> = seen.into_iter().collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.1));
    assert!(all.is_empty(), "{all:#?}");
}
