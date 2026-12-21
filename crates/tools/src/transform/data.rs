//! Laying out data: JSON, JSON Lines, and what JavaScript and Python print or have in their source,
//! which looks like JSON but is none: `{'a': None, 'b': (1, 2)}`, `{ a: undefined, b: [Function: f] }`.
//!
//! Works on the text itself. Only the white space between its pieces changes, so numbers, escapes,
//! quotes, comments, the order of keys and repeated ones stay exactly as they were written. What is not
//! data of any of these kinds is refused, with the place where it stops being that.

use super::detect_indent;

/// Deeper than this is an attack or a mistake.
const DEEPEST: usize = 10_000;
/// Arguments and tuples with nothing nested in them stay on one line up to this length.
const SHORT: usize = 72;

/// What the text was written by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Dialect {
    #[default]
    Json,
    /// One JSON value after another, as in a file of JSON Lines.
    JsonLines,
    JavaScript,
    Python,
    /// Not JSON, and it could be either of the two.
    Loose,
}

impl Dialect {
    /// What a message calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::JsonLines => "JSON Lines",
            Self::JavaScript => "JavaScript data",
            Self::Python => "Python data",
            Self::Loose => "JSON-like data",
        }
    }
}

/// Why a text was not laid out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refused {
    /// The byte the trouble is at.
    pub at: usize,
    pub why: &'static str,
}

impl Refused {
    /// For the user, with the line and the column in characters.
    pub fn message(&self, text: &str) -> String {
        format!("{}: {}", super::line_and_column(text, self.at), self.why)
    }
}

const BOM: char = '\u{feff}';
const NOT_DATA: &str = "this is neither JSON nor anything like it";
const COMMA: &str = "a comma is missing before this";
const NO_VALUE: &str = "something is missing before this";
const OPEN_BRACKET: &str = "this bracket is never closed";
const OPEN_TEXT: &str = "this text never ends";

/// One member or element per line. `unit` is one level of indentation, and every line but the first
/// starts with `base`.
pub fn lay_out(text: &str, unit: &str, base: &str) -> Result<(String, Dialect), Refused> {
    let mut out = String::with_capacity(text.len() + text.len() / 2);
    let dialect = Layout::new(text, Some((unit, base)), &mut out).run()?;
    Ok((out, dialect))
}

/// Without the white space that means nothing, each value on a line of its own.
pub fn squeeze(text: &str) -> Result<(String, Dialect), Refused> {
    let mut out = String::with_capacity(text.len());
    let dialect = Layout::new(text, None, &mut out).run()?;
    Ok((out, dialect))
}

/// The indentation `text` uses, else two spaces.
pub fn unit_of(text: &str) -> String {
    let head = text.get(..text.floor_char_boundary(200_000)).unwrap_or(text);
    match detect_indent(head) {
        Some((true, _)) => "\t".into(),
        Some((false, width)) => " ".repeat(width),
        None => "  ".into(),
    }
}

/// What a text is when it is data squeezed onto one or two lines, which is worth laying out. `head` is
/// its beginning, and there is `more` of it or not.
pub fn squeezed(head: &str, more: bool) -> Option<Dialect> {
    /// Shorter texts are read at a glance.
    const ENOUGH: usize = 100;
    /// It has to become this many lines.
    const ROWS: usize = 6;
    let head = head.trim_start_matches(BOM).trim();
    if head.len() < ENOUGH || head.bytes().filter(|b| *b == b'\n').count() > 1 {
        return None;
    }
    let mut out = String::new();
    let mut layout = Layout::new(head, Some((" ", "")), &mut out);
    let dialect = match layout.go() {
        Ok(()) => layout.dialect(),
        // The rest of it was not looked at.
        Err(Refused { why: OPEN_BRACKET | OPEN_TEXT, .. }) if more => layout.dialect(),
        Err(_) => return None,
    };
    (out.bytes().filter(|b| *b == b'\n').count() >= ROWS || more).then_some(dialect)
}

/// What one piece of a value is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Piece {
    /// Nothing yet, or only a comma, a colon or an equals sign.
    Nothing,
    Text,
    /// A number, or a word such as `true`, `null` and `None`.
    Constant,
    /// A name, or anything else without a space.
    Word,
    /// `+`, `-`, `|` and their kin, which something has to follow.
    Sign,
    /// `...`, which words may follow: `... 900 more items`.
    More,
    /// A bracket with all that is in it.
    Group,
}

/// A bracket and where the text is in it, or the text outside of all brackets.
struct Open {
    at: usize,
    /// The closing bracket. 0 outside of all.
    close: u8,
    /// Its contents stay on its line.
    flat: bool,
    /// Something is in it.
    filled: bool,
    /// The key of the current member is complete.
    keyed: bool,
    /// The last piece of the current member.
    last: Piece,
}

impl Open {
    fn new(at: usize, close: u8, flat: bool) -> Self {
        Self { at, close, flat, filled: false, keyed: false, last: Piece::Nothing }
    }
}

struct Layout<'t> {
    text: &'t str,
    bytes: &'t [u8],
    at: usize,
    /// One level of indentation, and what stands before all of it. Nothing to squeeze.
    unit: Option<(&'t str, &'t str)>,
    out: &'t mut String,
    /// What was written when nothing was read yet.
    begun: usize,
    now: Open,
    /// The brackets around the one `now` is about.
    around: Vec<Open>,
    /// A new line comes before the next piece.
    due: bool,
    /// The line cannot go on, whatever comes: it ends in a comment.
    ended: bool,
    /// The line is a comment that something can follow.
    remark: bool,
    /// There was a bracket.
    data: bool,
    lines: bool,
    /// There was something JSON does not have, and something only Python or JavaScript has.
    loose: bool,
    python: bool,
    script: bool,
}

type Done = Result<(), Refused>;

fn refuse<T>(at: usize, why: &'static str) -> Result<T, Refused> {
    Err(Refused { at, why })
}

impl<'t> Layout<'t> {
    fn new(text: &'t str, unit: Option<(&'t str, &'t str)>, out: &'t mut String) -> Self {
        let at = text.len() - text.trim_start_matches(BOM).len();
        out.push_str(text.get(..at).unwrap_or_default());
        Self {
            text,
            bytes: text.as_bytes(),
            at,
            unit,
            begun: out.len(),
            out,
            now: Open::new(at, 0, false),
            around: Vec::new(),
            due: false,
            ended: false,
            remark: false,
            data: false,
            lines: false,
            loose: false,
            python: false,
            script: false,
        }
    }

    fn run(mut self) -> Result<Dialect, Refused> {
        self.go()?;
        if self.text.ends_with('\n') && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        Ok(self.dialect())
    }

    fn dialect(&self) -> Dialect {
        match (self.python, self.script) {
            (true, false) => Dialect::Python,
            (_, true) => Dialect::JavaScript,
            _ if self.loose => Dialect::Loose,
            _ if self.lines => Dialect::JsonLines,
            _ => Dialect::Json,
        }
    }

    fn go(&mut self) -> Done {
        loop {
            let (spaced, broken) = self.space();
            let Some(byte) = self.bytes.get(self.at).copied() else { break };
            match byte {
                b',' => self.comma()?,
                b':' => self.colon(spaced)?,
                b'=' => self.equals(spaced)?,
                b'}' | b']' | b')' => self.close(byte)?,
                b';' => self.semicolon()?,
                b'/' if self.peek(1) == b'/' => self.comment(broken, false)?,
                b'/' if self.peek(1) == b'*' => self.comment(broken, true)?,
                b'#' => self.comment(broken, false)?,
                _ => self.piece(byte, spaced, broken)?,
            }
        }
        if !self.around.is_empty() {
            return refuse(self.now.at, OPEN_BRACKET);
        }
        if self.now.last == Piece::Nothing && self.now.keyed {
            return refuse(self.bytes.len(), NO_VALUE);
        }
        if self.out.len() == self.begun {
            return refuse(0, "there is no data here");
        }
        // Words or numbers one below the other are a list of them, not data.
        if !self.data && (self.loose || self.lines) {
            return refuse(self.begun, NOT_DATA);
        }
        Ok(())
    }

    fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn is_outside(&self) -> bool {
        self.around.is_empty()
    }

    /// Goes over white space. Tells whether there was some, and whether a line ended in it.
    fn space(&mut self) -> (bool, bool) {
        let (start, mut broken) = (self.at, false);
        loop {
            match self.peek(0) {
                b'\n' => broken = true,
                b' ' | b'\t' | b'\r' | 0x0b | 0x0c => {}
                0xc2 if self.peek(1) == 0xa0 => self.at += 1,
                _ => return (self.at > start, broken),
            }
            self.at += 1;
        }
    }

    fn new_line(&mut self) {
        (self.due, self.ended) = (false, false);
        if self.out.len() == self.begun {
            return;
        }
        if let Some((unit, base)) = self.unit {
            self.out.push('\n');
            self.out.push_str(base);
            for _ in &self.around {
                self.out.push_str(unit);
            }
        } else if self.is_outside() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    /// Writes what belongs to the piece before it: a comma, a colon.
    fn sign(&mut self, sign: &str) {
        if self.ended {
            self.new_line();
        }
        self.out.push_str(sign);
    }

    /// Copies the text up to `to`.
    fn copy(&mut self, to: usize) {
        self.out.push_str(self.text.get(self.at..to).unwrap_or_default());
        self.at = to;
    }

    fn next_member(&mut self) {
        (self.now.keyed, self.now.last) = (false, Piece::Nothing);
    }

    fn comma(&mut self) -> Done {
        if matches!(self.now.last, Piece::Nothing | Piece::Sign) {
            return refuse(self.at, NO_VALUE);
        }
        if self.is_outside() {
            // Members without the brackets around them. Anything else with commas is a table or prose.
            if !self.now.keyed && self.now.last != Piece::Group {
                return refuse(self.at, NOT_DATA);
            }
            self.loose = true;
        }
        self.next_member();
        self.at += 1;
        self.sign(",");
        self.due = !self.now.flat;
        Ok(())
    }

    fn colon(&mut self, spaced: bool) -> Done {
        if self.now.keyed {
            return refuse(self.at, "this colon is out of place, or a comma is missing before it");
        }
        let in_order = match self.now.close {
            b'}' => true,
            // Node shows an array that has more than elements this way: `[ 1, 2, index: 0 ]`.
            b']' => matches!(self.peek(1), b' ' | b'\n'),
            // `name: {...}`, as logs show data.
            0 => !spaced || self.now.last == Piece::Text,
            _ => false,
        };
        if !in_order {
            return refuse(self.at, NOT_DATA);
        }
        if matches!(self.now.last, Piece::Nothing | Piece::Sign) {
            return refuse(self.at, "the key is missing before this colon");
        }
        self.loose |= self.now.close != b'}' || self.now.last != Piece::Text;
        self.at += 1;
        // In an array the space tells it from `[1:2]`.
        self.sign(if self.unit.is_some() || self.now.close == b']' { ": " } else { ":" });
        (self.now.keyed, self.now.last) = (true, Piece::Nothing);
        Ok(())
    }

    /// `x=1` in the arguments of a call, `'a' => 1` in a map, `data = {...}`.
    fn equals(&mut self, spaced: bool) -> Done {
        let arrow = self.peek(1) == b'>';
        let in_order =
            if arrow { self.now.close == b'}' } else { matches!(self.now.close, 0 | b')') && self.now.last == Piece::Word && self.peek(1) != b'=' };
        if !in_order || self.now.keyed || self.now.last == Piece::Nothing {
            return refuse(self.at, NOT_DATA);
        }
        self.loose = true;
        self.script |= arrow;
        self.python |= self.now.close == b')';
        self.at += if arrow { 2 } else { 1 };
        self.sign(match (arrow, spaced) {
            (true, _) => " => ",
            (false, true) => " = ",
            (false, false) => "=",
        });
        (self.now.keyed, self.now.last) = (true, Piece::Nothing);
        Ok(())
    }

    /// At the end of a statement. Between other things it makes them code.
    fn semicolon(&mut self) -> Done {
        if !self.is_outside() || matches!(self.now.last, Piece::Nothing | Piece::Sign) {
            return refuse(self.at, NOT_DATA);
        }
        (self.script, self.loose) = (true, true);
        self.at += 1;
        self.sign(";");
        self.due = true;
        self.next_member();
        Ok(())
    }

    fn close(&mut self, byte: u8) -> Done {
        if self.now.close != byte {
            return refuse(self.at, if self.is_outside() { "this bracket closes nothing" } else { "another bracket has to close first" });
        }
        if self.now.last == Piece::Sign || self.now.keyed && self.now.last == Piece::Nothing {
            return refuse(self.at, NO_VALUE);
        }
        let Some(outer) = self.around.pop() else { return refuse(self.at, NOT_DATA) };
        let inner = std::mem::replace(&mut self.now, outer);
        self.loose |= inner.filled && inner.last == Piece::Nothing;
        if inner.filled && !inner.flat && self.unit.is_some() || self.ended {
            self.new_line();
        }
        self.due = false;
        self.copy(self.at + 1);
        self.now.last = Piece::Group;
        Ok(())
    }

    /// A comment, kept as it is.
    fn comment(&mut self, broken: bool, block: bool) -> Done {
        self.loose = true;
        if self.peek(0) == b'#' {
            self.python = true
        } else {
            self.script = true
        }
        let rest = self.text.get(self.at..).unwrap_or_default();
        let len = if block {
            match rest.get(2..).and_then(|r| r.find("*/")) {
                Some(i) => i + 4,
                None => return refuse(self.at, "this comment never ends"),
            }
        } else {
            rest.split('\n').next().unwrap_or_default().trim_end().len()
        };
        // One behind something stays there, on the same line.
        if self.ended || broken && self.unit.is_some() {
            self.new_line();
            self.remark = block;
        } else if self.out.len() > self.begun && !self.out.ends_with([' ', '\n']) {
            self.out.push(' ');
        }
        self.copy(self.at + len);
        self.now.filled = true;
        if !block {
            if self.unit.is_some() {
                (self.due, self.ended) = (true, true);
            } else {
                self.out.push('\n');
            }
        }
        Ok(())
    }

    /// Anything but the signs between pieces.
    fn piece(&mut self, byte: u8, spaced: bool, broken: bool) -> Done {
        let opens = matches!(byte, b'{' | b'[' | b'(');
        if self.is_outside() && self.now.last != Piece::Nothing {
            // The next of several values, on a line of its own or right behind a bracket.
            let behind = self.now.last == Piece::Group && matches!(byte, b'{' | b'[') && !self.is_named();
            if broken || behind {
                (self.lines, self.due) = (true, true);
                self.next_member();
            }
        }
        let last = self.now.last;
        let (end, kind) = if opens { (self.at, Piece::Group) } else { self.scan(byte)? };
        if !self.can_follow(last, kind, byte) {
            return refuse(self.at, if self.is_outside() { NOT_DATA } else { COMMA });
        }
        // What a comment stands over stays under it.
        self.due |= std::mem::take(&mut self.remark) && broken;
        if self.due || self.ended {
            self.new_line();
        } else if (last != Piece::Nothing && spaced) || self.out.ends_with("*/") || self.unit.is_some() && self.out.ends_with(',') {
            self.out.push(' ');
        }
        self.now.filled = true;
        if opens {
            return self.open(byte, last);
        }
        self.copy(end);
        // Words may follow three dots: `... 900 more items`.
        self.now.last = if last == Piece::More { last } else { kind };
        Ok(())
    }

    /// Whether what was written last is the name of the bracket that comes: `Map(2) {`,
    /// `[Object: null prototype] {`, `<ref *1> {`.
    fn is_named(&self) -> bool {
        let before = self.out.as_bytes();
        match before.last() {
            Some(b')') => true,
            Some(b']') => before.iter().rposition(|b| *b == b'[').is_some_and(|i| tag_end(before, i) == Some(before.len())),
            _ => false,
        }
    }

    /// Whether `kind` can stand behind `last` without a comma.
    fn can_follow(&mut self, last: Piece, kind: Piece, byte: u8) -> bool {
        match (last, kind) {
            (Piece::Nothing | Piece::More | Piece::Sign, _) | (_, Piece::Sign) | (Piece::Word, Piece::Group) => true,
            // Python joins texts that stand side by side.
            (Piece::Text, Piece::Text) => {
                (self.python, self.loose) = (true, true);
                true
            }
            (Piece::Group, Piece::Group) => byte == b'(' || self.is_named(),
            // `const data = {`, `export default {`, `new Date(0)`.
            (Piece::Word, Piece::Word) => {
                let before = self.out.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
                before == "new" || self.is_outside() && matches!(before, "const" | "let" | "var" | "export" | "default" | "return")
            }
            // `datetime.now().date()`.
            (Piece::Group, Piece::Word) => byte == b'.' && self.out.ends_with(')'),
            _ => false,
        }
    }

    fn open(&mut self, byte: u8, last: Piece) -> Done {
        let start = self.at;
        self.data = true;
        // `[Function: name]` and `[Circular *1]` are one thing.
        if byte == b'['
            && let Some(end) = tag_end(self.bytes, start)
        {
            (self.script, self.loose) = (true, true);
            self.copy(end);
            self.now.last = Piece::Group;
            return Ok(());
        }
        if self.around.len() >= DEEPEST {
            return refuse(start, "there is too much inside each other here");
        }
        let close = match byte {
            b'{' => b'}',
            b'[' => b']',
            _ => b')',
        };
        self.loose |= byte == b'(' || last != Piece::Nothing;
        // A tuple.
        self.python |= byte == b'(' && last == Piece::Nothing;
        self.copy(start + 1);
        let inside = self.at;
        self.space();
        let flat = byte == b'(' && self.is_short();
        self.due = !flat && self.peek(0) != close;
        self.at = inside;
        let outer = std::mem::replace(&mut self.now, Open::new(start, close, flat));
        self.around.push(outer);
        Ok(())
    }

    /// Whether the contents of the round bracket that was just opened are short, with nothing nested.
    fn is_short(&self) -> bool {
        let (mut at, mut len) = (self.at, 0);
        while let Some(byte) = self.bytes.get(at) {
            match byte {
                b')' => return true,
                b'(' | b'[' | b'{' | b'#' => return false,
                b'/' if matches!(self.bytes.get(at + 1), Some(b'/' | b'*')) => return false,
                b'"' | b'\'' | b'`' => {
                    let Some(end) = self.bytes.get(..self.bytes.len().min(at + SHORT)).and_then(|b| text_end(b, at)) else { return false };
                    len += end - at;
                    at = end;
                    continue;
                }
                b' ' | b'\t' | b'\r' | b'\n' => {}
                b',' => len += 2,
                _ => len += 1,
            }
            if len > SHORT || at > self.at + SHORT * 8 {
                return false;
            }
            at += 1;
        }
        false
    }

    /// Where the piece that starts here ends, and what it is.
    fn scan(&mut self, byte: u8) -> Result<(usize, Piece), Refused> {
        let start = self.at;
        match byte {
            b'"' | b'\'' | b'`' => {
                let Some(end) = text_end(self.bytes, start) else { return refuse(start, OPEN_TEXT) };
                self.loose |= byte != b'"';
                self.script |= byte == b'`';
                if end - start >= 6 && self.peek(1) == byte && self.peek(2) == byte {
                    (self.python, self.loose) = (true, true);
                }
                return Ok((end, Piece::Text));
            }
            // `<ref *1>`, `<class 'int'>`, `<Buffer 68 65>`.
            b'<' => {
                self.loose = true;
                let mut depth = 0;
                for (i, b) in self.bytes.get(start..).unwrap_or_default().iter().enumerate().take(4096) {
                    match b {
                        b'<' => depth += 1,
                        b'>' => depth -= 1,
                        b'\n' => break,
                        _ => {}
                    }
                    if depth == 0 {
                        return Ok((start + i + 1, Piece::Word));
                    }
                }
                return refuse(start, NOT_DATA);
            }
            b'/' => {
                let Some(end) = pattern_end(self.bytes, start) else { return refuse(start, NOT_DATA) };
                (self.script, self.loose) = (true, true);
                return Ok((end, Piece::Constant));
            }
            b'.' if self.peek(1) == b'.' && self.peek(2) == b'.' => {
                self.loose = true;
                return Ok((start + 3, Piece::More));
            }
            b'+' | b'-' | b'*' | b'|' | b'%' | b'&' if !self.peek(1).is_ascii_alphanumeric() && self.peek(1) != b'.' => {
                self.loose = true;
                return Ok((start + 1, Piece::Sign));
            }
            b'!' | b'?' | b'\\' | b'>' | b'~' | b'^' => return refuse(start, NOT_DATA),
            _ => {}
        }
        let rest = self.bytes.get(start..).unwrap_or_default();
        // A key ends at the colon. A value can hold some, as 12:30:00 does.
        let is_key = !self.now.keyed && matches!(self.now.close, b'}' | 0);
        let goes_on = |i: usize| rest.get(i + 1).is_some_and(|b| b.is_ascii_alphanumeric());
        let ends = |(i, b): (usize, &u8)| match b {
            b' ' | b'\t' | b'\n' | b'\r' | b',' | b'{' | b'}' | b'[' | b']' | b'(' | b')' | b'"' | b'\'' | b'`' | b';' | b'=' => true,
            b':' => is_key || !goes_on(i),
            b'/' => matches!(rest.get(i + 1), Some(b'/' | b'*')),
            0xc2 => rest.get(i + 1) == Some(&0xa0),
            _ => false,
        };
        let end = start + rest.iter().enumerate().position(ends).unwrap_or(rest.len()).max(1);
        let word = self.text.get(start..end).unwrap_or_default();
        match word {
            "true" | "false" | "null" => return Ok((end, Piece::Constant)),
            "True" | "False" | "None" => {
                (self.python, self.loose) = (true, true);
                return Ok((end, Piece::Constant));
            }
            "undefined" | "NaN" | "Infinity" | "-Infinity" => {
                (self.script, self.loose) = (word == "undefined" || self.script, true);
                return Ok((end, Piece::Constant));
            }
            // `b'bytes'`, `r"raw"` and their kin are one piece.
            _ if word.len() <= 2 && matches!(self.bytes.get(end), Some(b'"' | b'\'')) && word.bytes().all(|b| b"bBrRfFuU".contains(&b)) => {
                (self.python, self.loose) = (true, true);
                let Some(end) = text_end(self.bytes, end) else { return refuse(end, OPEN_TEXT) };
                return Ok((end, Piece::Text));
            }
            _ => {}
        }
        if is_number(word.as_bytes()) {
            return Ok((end, Piece::Constant));
        }
        self.loose = true;
        // `10n`, `1_000`, `2024-01-01T00:00:00.000Z`, `2j`.
        Ok((end, if word.starts_with(|c: char| c.is_ascii_digit()) { Piece::Constant } else { Piece::Word }))
    }
}

/// A number as JSON has them.
fn is_number(word: &[u8]) -> bool {
    let digits = |from: usize| word.get(from..).unwrap_or_default().iter().take_while(|b| b.is_ascii_digit()).count();
    let mut at = usize::from(word.first() == Some(&b'-'));
    let whole = digits(at);
    if whole == 0 || whole > 1 && word.get(at) == Some(&b'0') {
        return false;
    }
    at += whole;
    if word.get(at) == Some(&b'.') {
        let part = digits(at + 1);
        if part == 0 {
            return false;
        }
        at += 1 + part;
    }
    if matches!(word.get(at), Some(b'e' | b'E')) {
        at += 1 + usize::from(matches!(word.get(at + 1), Some(b'+' | b'-')));
        let power = digits(at);
        if power == 0 {
            return false;
        }
        at += power;
    }
    at == word.len()
}

/// The end of the text in quotes that starts at `at`, behind its closing quote.
fn text_end(bytes: &[u8], at: usize) -> Option<usize> {
    let quote = *bytes.get(at)?;
    if quote != b'`' && bytes.get(at + 1) == Some(&quote) && bytes.get(at + 2) == Some(&quote) {
        let mut i = at + 3;
        loop {
            i += memchr::memchr2(quote, b'\\', bytes.get(i..)?)?;
            if bytes.get(i) == Some(&b'\\') {
                i += 2;
            } else if bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote) {
                return Some(i + 3);
            } else {
                i += 1;
            }
        }
    }
    let mut i = at + 1;
    loop {
        // No line ends in a text, but for one in backquotes.
        let rest = bytes.get(i..)?;
        i += if quote == b'`' { memchr::memchr2(quote, b'\\', rest)? } else { memchr::memchr3(quote, b'\\', b'\n', rest)? };
        match bytes.get(i)? {
            b'\\' => i += 2,
            b'\n' => return None,
            _ => return Some(i + 1),
        }
    }
}

/// The end of the regular expression `/.../flags` that starts at `at`.
fn pattern_end(bytes: &[u8], at: usize) -> Option<usize> {
    let (mut i, mut in_set) = (at + 1, false);
    loop {
        match bytes.get(i)? {
            b'\n' => return None,
            b'\\' => i += 1,
            b'[' => in_set = true,
            b']' => in_set = false,
            b'/' if !in_set => return Some(i + 1 + bytes.get(i + 1..)?.iter().take_while(|b| b.is_ascii_lowercase()).count()),
            _ => {}
        }
        i += 1;
    }
}

/// The end of `[Function: f]`, `[Circular *1]`, `[Object: null prototype]` or `[Array]`, which Node shows
/// for things it does not go into, when one starts at `at`.
fn tag_end(bytes: &[u8], at: usize) -> Option<usize> {
    const TAGS: [&[u8]; 13] = [
        b"Object",
        b"Array",
        b"Function",
        b"AsyncFunction",
        b"GeneratorFunction",
        b"AsyncGeneratorFunction",
        b"Circular",
        b"Getter",
        b"Setter",
        b"class ",
        b"Symbol",
        b"Module",
        b"Arguments",
    ];
    let inner = bytes.get(at + 1..)?;
    if !inner.first()?.is_ascii_alphabetic() || !TAGS.iter().any(|t| inner.starts_with(t)) {
        return None;
    }
    let len = inner.iter().take(300).position(|b| matches!(b, b']' | b',' | b'"' | b'\'' | b'{' | b'[' | b'\n'))?;
    (inner.get(len) == Some(&b']')).then_some(at + len + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretty(text: &str) -> String {
        lay_out(text, "  ", "").unwrap_or_else(|e| panic!("{} in {text:?}", e.message(text))).0
    }

    fn why(text: &str) -> String {
        lay_out(text, "  ", "").map_or_else(|e| e.message(text), |(out, _)| panic!("it was taken: {out}"))
    }

    /// The text laid out, with `|` for a new line, and what it was taken for.
    fn kind(text: &str) -> (String, Dialect) {
        let (out, dialect) = lay_out(text, " ", "").unwrap_or_else(|e| panic!("{} in {text:?}", e.message(text)));
        (out.replace('\n', "|"), dialect)
    }

    #[test]
    fn json_gets_one_member_per_line() {
        assert_eq!(
            pretty("{\"a\":[1,2],\"b\":{},\"c\":[ ],\"d\":{\"e\":null}}"),
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {},\n  \"c\": [],\n  \"d\": {\n    \"e\": null\n  }\n}"
        );
        assert_eq!(pretty(" 12 \n"), "12\n");
        assert_eq!(pretty("\u{feff}[true]"), "\u{feff}[\n  true\n]");
        assert_eq!(lay_out("[[1]]", "\t", "  ").unwrap().0, "[\n  \t[\n  \t\t1\n  \t]\n  ]", "under the line it starts on");
    }

    #[test]
    fn values_and_order_stay_exactly_as_written() {
        for text in [r#"{"z":12345678901234567890.10,"a":1E+2,"z":"\u00e9, [x] \" é🙂"}"#, "[-0.5,1e-7]", r#"{"a\\":"\\"}"#] {
            assert_eq!(squeeze(&pretty(text)).unwrap(), (text.into(), Dialect::Json));
        }
    }

    #[test]
    fn json_lines_are_values_one_after_another() {
        assert_eq!(kind("{\"a\":1}\n{\"a\":[]}\n\n3\n"), ("{| \"a\": 1|}|{| \"a\": []|}|3|".into(), Dialect::JsonLines));
        assert_eq!(kind("{\"a\":1}{\"a\":2} [3]"), ("{| \"a\": 1|}|{| \"a\": 2|}|[| 3|]".into(), Dialect::JsonLines));
        let lines = "{\"a\":1}\n[2,{\"b\":3}]\n\"x\"\n";
        assert_eq!(squeeze(&pretty(lines)).unwrap(), (lines.into(), Dialect::JsonLines));
    }

    #[test]
    fn what_python_prints() {
        use Dialect::{Loose, Python};
        assert_eq!(kind("{'a': None, 'b': [True, (1, 2.5)]}"), ("{| 'a': None,| 'b': [|  True,|  (1, 2.5)| ]|}".into(), Python));
        assert_eq!(kind("{'it': \"it's\", 'q': '\\''}"), ("{| 'it': \"it's\",| 'q': '\\''|}".into(), Loose));
        assert_eq!(kind("{1: 'x', (1, 2): {3, 4}}"), ("{| 1: 'x',| (1, 2): {|  3,|  4| }|}".into(), Python));
        assert_eq!(
            kind("[datetime.datetime(2024, 1, 1, tzinfo=datetime.timezone.utc), Decimal('1.0'), b'\\x00', -inf, 2j]"),
            ("[| datetime.datetime(2024, 1, 1, tzinfo=datetime.timezone.utc),| Decimal('1.0'),| b'\\x00',| -inf,| 2j|]".into(), Python)
        );
        assert_eq!(
            kind("defaultdict(<class 'list'>, {'a': [<app.User object at 0x7f>]})"),
            ("defaultdict(| <class 'list'>,| {|  'a': [|   <app.User object at 0x7f>|  ]| }|)".into(), Loose)
        );
        assert_eq!(kind("User(name='x', tags=['a'])"), ("User(| name='x',| tags=[|  'a'| ]|)".into(), Python));
        assert_eq!(kind("data = {'a': 1,}  # note\n"), ("data = {| 'a': 1,|} # note|".into(), Python));
        assert_eq!(kind("(1,)"), ("(1,)".into(), Python));
        assert_eq!(kind("['a' 'b', '''c\n'd' ''']"), ("[| 'a' 'b',| '''c|'d' '''|]".into(), Python));
        assert_eq!(kind(r"{1: '''it\''' is'''}"), (r"{| 1: '''it\''' is'''|}".into(), Python));
        assert_eq!(kind("Result: {'a': 1}"), ("Result: {| 'a': 1|}".into(), Loose));
    }

    #[test]
    fn what_javascript_prints_or_has_in_its_source() {
        use Dialect::{JavaScript, Loose};
        assert_eq!(kind("{ a: undefined, b: [Function: f], 'c-d': 1 }"), ("{| a: undefined,| b: [Function: f],| 'c-d': 1|}".into(), JavaScript));
        assert_eq!(
            kind("<ref *1> { self: [Circular *1], at: 2024-01-01T10:20:30.000Z, m: Map(1) { 'a' => { x: 1 } } }"),
            ("<ref *1> {| self: [Circular *1],| at: 2024-01-01T10:20:30.000Z,| m: Map(1) {|  'a' => {|   x: 1|  }| }|}".into(), JavaScript)
        );
        assert_eq!(kind("[Object: null prototype] { a: 1 }"), ("[Object: null prototype] {| a: 1|}".into(), JavaScript));
        assert_eq!(
            kind("[ 1, <2 empty items>, ... 98 more items, index: 0 ]"),
            ("[| 1,| <2 empty items>,| ... 98 more items,| index: 0|]".into(), Loose)
        );
        assert_eq!(
            kind("Foo { [Symbol(a)]: 10n, b: Uint8Array(2) [ 1, 2 ] }"),
            ("Foo {| [Symbol(a)]: 10n,| b: Uint8Array(2) [|  1,|  2| ]|}".into(), JavaScript)
        );
        assert_eq!(
            kind("const a = {b: `x\n${c}`, d: /[/]x/gi, e: new Date(0), ...rest, f,};"),
            ("const a = {| b: `x|${c}`,| d: /[/]x/gi,| e: new Date(0),| ...rest,| f,|};".into(), JavaScript)
        );
        assert_eq!(kind("module.exports = {a:-1,b:!0}".replace("!0", "0").as_str()), ("module.exports = {| a: -1,| b: 0|}".into(), Loose));
        assert_eq!(kind("\"a\": 1, \"b\": [2]"), ("\"a\": 1,|\"b\": [| 2|]".into(), Loose));
    }

    #[test]
    fn comments_stay_where_they_are() {
        assert_eq!(
            kind("// top\n{ // open\n\"a\": 1, // one\n/* two */ \"b\": /* three */ 2 // end\n, \"c\": 3\n// last\n}").0,
            "// top|{ // open| \"a\": 1, // one| /* two */ \"b\": /* three */ 2 // end| ,| \"c\": 3| // last|}"
        );
        assert_eq!(kind("{\n/** Of a */\na: 1, /* b */ b: 2 }").0, "{| /** Of a */| a: 1, /* b */| b: 2|}");
        assert_eq!(kind("[ # a\n]").0, "[ # a|]");
        assert_eq!(squeeze("// x\n{ // y\n\"a\" : /* z */ 1 }").unwrap().0, "// x\n{ // y\n\"a\": /* z */ 1}");
    }

    #[test]
    fn what_is_no_data_is_refused_with_the_place() {
        assert_eq!(why("{\n\"a\": }"), "line 2, column 6: something is missing before this");
        assert_eq!(why("{\"é日🙂\": 1 x}"), "line 1, column 11: a comma is missing before this");
        assert_eq!(why("{\"a\": 1\n \"b\": 2}"), "line 2, column 2: a comma is missing before this");
        assert_eq!(why("\u{feff}x y"), "line 1, column 3: this is neither JSON nor anything like it");
        assert_eq!(why("[1,\n{"), "line 2, column 1: this bracket is never closed");
        assert_eq!(why("[1}"), "line 1, column 3: another bracket has to close first");
        assert_eq!(why("[1]]"), "line 1, column 4: this bracket closes nothing");
        assert_eq!(why("{\"a\": \"\\"), "line 1, column 7: this text never ends");
        assert_eq!(why("['a\nb']"), "line 1, column 2: this text never ends");
        assert_eq!(why(" \n "), "line 1, column 1: there is no data here");
        for text in [
            "",
            "a, b, c\n1, 2, 3\n",
            "one\ntwo",
            "1\n2\n",
            "Hello (world) again",
            "fn main() { let x = 1; }",
            "if a == [1]:\n    pass",
            "def f(a):\n    return {'a': 1}",
            "a { color: red; }",
            "<p>text</p>",
            "# Title\n\nSome words [link](url).",
            "[,1]",
            "{\"a\" 1}",
            "{: 1}",
            "[1 2]",
            "{a: 1 +}",
            "{\"a\": 1, \"b\":",
        ] {
            assert!(lay_out(text, " ", "").is_err(), "{text:?}");
            assert!(squeeze(text).is_err(), "{text:?}");
        }
        assert_eq!(why(&"[".repeat(1_000_000)), "line 1, column 10001: there is too much inside each other here");
    }

    #[test]
    fn a_message_can_say_what_the_text_is() {
        for (text, name) in [
            ("{\"a\": 1}", "JSON"),
            ("{\"a\": 1}\n{\"a\": 2}", "JSON Lines"),
            ("{a: undefined}", "JavaScript data"),
            ("{'a': None}", "Python data"),
            ("{a: 1}", "JSON-like data"),
        ] {
            assert_eq!(lay_out(text, "  ", "").unwrap().1.name(), name, "{text}");
        }
    }

    #[test]
    fn the_indentation_of_a_text_is_used_again() {
        for (text, unit) in [("{\n\t\"a\": 1\n}", "\t"), ("[\n    1,\n    [\n        2\n    ]\n]", "    "), ("[1, 2]", "  ")] {
            assert_eq!(unit_of(text), unit, "{text}");
        }
        let long = format!("{}\n\t1", "é".repeat(150_000));
        assert_eq!(unit_of(&long), "  ", "only the beginning of a long text is looked at");
    }

    #[test]
    fn spaces_that_do_not_break_are_spaces() {
        assert_eq!(kind("{\"a\":\u{a0}true\u{a0},\u{a0}\"b\": 1}").0, "{| \"a\": true,| \"b\": 1|}");
        assert_eq!(kind("{a:\u{a0}b\u{a0}}").0, "{| a: b|}");
    }

    #[test]
    fn long_texts_do_not_take_long() {
        let begun = std::time::Instant::now();
        // Quotes and backslashes without end, tuples of long texts, and brackets in names.
        pretty(&format!("[\"{}\"]", "\\\"".repeat(2_000_000)));
        pretty(&format!("[{}1]", format!("f('{}', 1), ", "x".repeat(50)).repeat(50_000)));
        pretty(&format!("[{}1]", "x (1) (2), ".repeat(200_000)));
        pretty(&"{\"a\": 1}".repeat(200_000));
        assert!(begun.elapsed().as_secs() < 8, "{:?}", begun.elapsed());
    }

    #[test]
    fn squeezed_data_is_told_from_everything_else() {
        let json = format!("{{{}\"z\":1}}", (0..20).map(|i| format!("\"k{i}\":\"v\",")).collect::<String>());
        assert_eq!(squeezed(&json, false), Some(Dialect::Json));
        assert_eq!(squeezed(&format!("\n{json}\n"), false), Some(Dialect::Json));
        assert_eq!(squeezed(&json.replace('"', "'"), false), Some(Dialect::Loose));
        assert_eq!(squeezed(&json.replace("\"v\"", "None"), false), Some(Dialect::Python));
        assert_eq!(squeezed(&format!("[{json},{}", &json[..9]), true), Some(Dialect::Json), "the beginning of a longer one");
        assert_eq!(squeezed(&format!("[{json},{}", &json[..9]), false), None, "a broken one");
        assert_eq!(squeezed(&format!("{{\"a\":\"{}", "x".repeat(1000)), true), Some(Dialect::Json), "a text that goes on and on");
        assert_eq!(squeezed(&pretty(&json), false), None, "laid out already");
        assert_eq!(squeezed("{\"a\":1,\"b\":2}", false), None, "short");
        assert_eq!(squeezed(&"a line of words and nothing else ".repeat(100), false), None);
        assert_eq!(squeezed(&format!("foo({});", "a".repeat(200)), false), None, "nothing to lay out");
    }
}
