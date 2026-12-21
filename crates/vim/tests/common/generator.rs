//! Random keys over small texts.
#![allow(dead_code)]

use crate::common::Case;

/// Stands between two commands, and before what is typed after one. Not among the keys in the end: whoever
/// makes a case shorter sees what belongs together.
pub const NEXT: char = '\u{2063}';
pub const TYPES: char = '\u{2064}';

/// Numbers that are the same for the same seed.
pub struct Random(u64);

const TEXTS: &[&str] = &[
    "one two three\nfour, five. six\n\nseven",
    "let sum = add(a, b[1]);\n\tif (sum > 10) {\n\t\tprint(\"big (sum)\");\n\t}\n",
    "  alpha  beta\n\tgamma delta\n    \nend.",
    "a\nb\nc\nd\ne\nf",
    "First one. Second two!  Third?\nNext line. Last.\n\nNew part. End.",
    "x = {a: [1, 2], b: 'it', c: \"q\"}\ny = x",
    "na\u{308}hte é ü\n日本 text 漢字\nplain",
    "1 -2 0x0f 007 99\nrow 9 col 10\n0b101 x-1",
    "<ul>\n  <li>one</li>\n  <li>two</li>\n</ul>",
    "",
    "foo bar foo\nbar foo bar\nFoo BAR foo",
    "\tab\tcd\n a\tb\n        long line here\nshort",
    "// note\n  // more\ncode here",
    "aaa bbb ccc ddd eee fff ggg\naaa bbb ccc ddd eee fff ggg",
];

const MOTIONS: &[&str] = &[
    "h",
    "j",
    "k",
    "l",
    "w",
    "W",
    "b",
    "B",
    "e",
    "E",
    "0",
    "^",
    "$",
    "gg",
    "G",
    "%",
    "{",
    "}",
    "fa",
    "fe",
    "to",
    "Fa",
    "Te",
    "t ",
    "f ",
    "f(",
    "t)",
    "f\t",
    ";",
    ",",
    "n",
    "N",
    "*",
    "#",
    "gj",
    "gk",
    "''",
    "``",
    "'.",
    "`.",
    "`[",
    "`]",
    "'a",
    "`a",
    "'<",
    "`>",
    " ",
    "\r",
    "\u{f7ff}",
    "\u{f700}",
    "\u{f701}",
    "\u{f702}",
    "\u{f703}",
    "\u{f729}",
    "\u{f72b}",
    "H",
    "M",
    "L",
    "/foo\r",
    "?o\r",
    "/\\<t\r",
    "//\r",
    "/e\\zs.\r",
];
const OBJECTS: &[&str] = &[
    "iw", "aw", "iW", "aW", "ip", "ap", "i\"", "a\"", "i'", "a'", "i(", "a(", "ib", "ab", "i{", "a{", "iB", "aB", "i[", "a[", "i<", "a<", "it", "at",
    "i)", "a]",
];
const OPERATORS: &[&str] = &["d", "d", "d", "c", "c", "y", "y", ">", "<", "g~", "gu", "gU"];
const CHANGES: &[&str] = &[
    "x", "X", "D", "J", "p", "P", ".", ".", "~", "rx", "r\r", "r\t", "ré", "u", "u", "\x12", "dd", "yy", "Y", ">>", "<<", "g~~", "guu", "gUU",
    "\x01", "\x18", "ma", "\x0f", "\t", "dvj", "dVw", "d\x16j", "dve", "gv", "xp", "ddp", "\u{f728}",
];
const TYPING: &[&str] = &["i", "a", "I", "A", "o", "O", "cc", "C", "S", "s", "R", "cw", "ciw", "c$"];
const TYPED: &[&str] = &[
    "x",
    "foo",
    "a b",
    "\r",
    "\t",
    "\u{f7ff}",
    "\u{f7ff}\u{f7ff}",
    "\x17",
    "\x15",
    "\x14",
    "\x04",
    "\x12\"",
    "\x12a",
    "\x0fw",
    "\x0fx",
    "\x0f$",
    "\u{f702}",
    "\u{f703}",
    "\u{f700}",
    "\u{f701}",
    "\u{f728}",
    "é",
    "  ",
    "\u{f729}",
    "\u{f72b}",
    "\x0fD",
    "\x0f~",
    "(1)",
];
const VISUAL: &[&str] = &["v", "v", "V", "\x16", "\x16"];
const ON_SELECTED: &[&str] = &[
    "d", "x", "c", "y", "p", "P", "r-", "~", "u", "U", "J", ">", "<", "I", "A", "C", "D", "X", "Y", "S", "R", "s", "o", "$", "\x1b", "gv", "\x01",
    "\x18", "v", "V", "\x16", "\"ay", "\"ad", "gu", "gU", "g~",
];
const COMMANDS: &[&str] = &[
    "s/o/0/",
    "s/o/0/g",
    "%s/a/<&>/g",
    "s/\\(\\w\\+\\) \\(\\w\\+\\)/\\2 \\1/",
    "%s/\\s\\+$//",
    "d",
    "d a",
    ".,+1d",
    "2,3d",
    "$d",
    "1d",
    "2",
    "$",
    "0",
    ".+1",
    "-",
    "'a,.d",
    "/o/d",
    "?e?d",
    "/o/,$s/e/E/",
    "noh",
    "set ic",
    "set noic",
    "%s/e/\\r/",
    "%s/\\n/,/",
    "s/a\\|e/[&]/g",
    "s/\\<./\\u&/g",
    "%s/x*/-/g",
    "s/$/!/",
    "s/^/> /",
    "'<,'>d",
    "'<,'>s/a/A/g",
    "9d",
    "s/\\v(a|o)+/#/g",
    "%s/\\(.\\)\\1/<\\1>/g",
    "s/nomatch/x/",
    "s/l*/\\U&x/g",
    "s//x/",
    "%s/O/0/gi",
    "s#o#/#",
    "nosuch",
    "%s/o/0/gc\rynya",
    "%s/a/b\\r/gc\rynl",
    "%s/e/ee/c\rnyq",
    "s/a/b/c\r\x1b",
];
const LONG: &[&str] = &[
    "\x04", "\x15", "\x06", "\x02", "\u{f72c}", "\u{f72d}", "H", "M", "L", "zt", "zz", "30Gzb", "G", "gg", "j", "k", "30G", "45G", "\x0f", "\t",
    "dL", "dH", "3H", "2L",
];

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn of<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }

    fn count(&mut self) -> String {
        match self.below(8) {
            0 => format!("2{NEXT}"),
            1 => format!("3{NEXT}"),
            _ => String::new(),
        }
    }

    fn motion(&mut self) -> String {
        let (count, motion) = (self.count(), self.of(MOTIONS));
        // After a digit a zero is one more.
        if motion == "0" { motion.to_owned() } else { count + motion }
    }

    /// A motion or a text object behind an operator, which it belongs to.
    fn after_operator(&mut self) -> String {
        let motion = if self.below(3) == 0 { self.count() + self.of(OBJECTS) } else { self.motion() };
        motion.replace(NEXT, "")
    }

    /// One command of any kind, with what belongs to it.
    fn piece(&mut self) -> String {
        match self.below(24) {
            0..=4 => self.motion(),
            5..=8 => self.count() + self.of(CHANGES),
            9..=11 => {
                let reg = if self.below(5) == 0 { self.of(&["\"a", "\"A", "\"_", "\"0"]) } else { "" };
                let motion = self.after_operator();
                let op = self.of(OPERATORS);
                let typed = if op == "c" { self.typed() } else { String::new() };
                format!("{}{reg}{op}{motion}{typed}", self.count())
            }
            12..=14 => {
                let (count, typing, typed) = (self.count(), self.of(TYPING), self.typed());
                // With a count the arrows up and down go to a column from before the insertion there.
                if count.is_empty() {
                    typing.to_owned() + &typed
                } else {
                    count + typing + &typed.replace(['\u{f700}', '\u{f701}', '\x1b'], "") + "\x1b"
                }
            }
            15..=18 => {
                // With a count it depends on what was selected before.
                let mut out = self.of(VISUAL).to_owned();
                for _ in 0..self.below(3) {
                    out.push(NEXT);
                    out += &if self.below(3) == 0 { self.count() + self.of(OBJECTS) } else { self.motion() };
                }
                if self.below(4) > 0 {
                    let op = self.of(ON_SELECTED);
                    // Where A puts the cursor depends there on what was selected before.
                    let op = if op == "A" && (!out.starts_with('\x16') || out.contains(NEXT)) { "I" } else { op };
                    out.push(NEXT);
                    let count = self.count();
                    out += &count;
                    out += op;
                    if ["c", "I", "A", "C", "S", "R", "s"].contains(&op) {
                        // What the real one does with an indentation in a block makes no sense.
                        let typed = self.typed().replace(['\x14', '\x04'], "");
                        out += &if count.is_empty() { typed } else { typed.replace(['\u{f700}', '\u{f701}', '\x1b'], "") + "\x1b" };
                    }
                }
                out
            }
            19 | 20 => {
                let command = self.of(COMMANDS);
                // What is selected writes a range into the line, which another one cannot follow.
                let clear = if command.starts_with(|c: char| c.is_ascii_alphabetic()) { "" } else { "\x15" };
                format!(":{clear}{command}\r")
            }
            21 => {
                let inside = self.motion() + self.of(CHANGES);
                format!("qa{inside}q{NEXT}{}@a", self.count()).replace(NEXT, "")
            }
            22 => format!(
                "{}{}",
                self.of(&["\"ap", "\"aP", "\"ayy", "\"0p", "@@", "\"ayw", "\"Ayw", "\"Add", "\"_dd"]),
                NEXT.to_string() + &self.motion()
            ),
            _ => self.count() + self.of(CHANGES) + &NEXT.to_string() + self.of(CHANGES),
        }
    }

    fn typed(&mut self) -> String {
        let mut out = String::new();
        for _ in 0..1 + self.below(3) {
            out.push(TYPES);
            out += self.of(TYPED);
        }
        if self.below(6) > 0 {
            out.push(TYPES);
            out.push('\x1b');
        }
        out
    }

    /// Scrolling in a text that is longer than the window.
    fn long_case(&mut self) -> Case {
        let lines: Vec<String> = (1..=20 + self.below(80)).map(|n| format!("{}{n} line", " ".repeat(n % 4))).collect();
        let c = [1 + self.below(lines.len()), self.below(5)];
        let k = (0..1 + self.below(5)).map(|_| self.count() + self.of(LONG)).collect::<Vec<_>>().join(&NEXT.to_string());
        Case { t: lines.join("\n"), c, k, ..Case::default() }
    }

    pub fn case(&mut self) -> Case {
        if self.below(40) == 0 {
            return self.long_case();
        }
        let t = self.of(TEXTS);
        let lines: Vec<&str> = t.split('\n').collect();
        let line = self.below(lines.len());
        let chars: Vec<usize> = lines[line].char_indices().filter(|(_, c)| *c != '\u{308}').map(|(i, _)| i).collect();
        let col = chars.get(self.below(chars.len())).copied().unwrap_or(0);
        let k: String = (0..1 + self.below(4)).map(|_| self.piece()).collect::<Vec<_>>().join(&NEXT.to_string());
        // Escape and this bracket are what a terminal answers with, and the real one waits for more of it.
        let k = k.replace("\x1b]", "\x1bh]").replace(&format!("\x1b{NEXT}]"), "\x1bh]");
        let o = match self.below(6) {
            0 => "et",
            1 => "ai",
            2 => "ts=8 sw=8",
            _ => "",
        };
        // Text from a register comes as it is, and not as if it was typed.
        let o = if k.contains('\x12') && o != "ts=8 sw=8" { "" } else { o };
        Case { t: t.into(), c: [line + 1, col], k, o: o.into(), ..Case::default() }
    }
}
