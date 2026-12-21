//! What a line shows something shorter for: the middle of a very long word, and secrets while they
//! are to stay hidden. The text itself is never changed, and copying takes all of it.

use std::ops::Range;
use std::sync::Arc;

use notebrace_text::Buffer;

use crate::display::DisplayMap;
use crate::secrets::{Judge, Known, Place, State};

/// What shows in place of the text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Stand {
    /// Three dots. They open when they are clicked or a caret goes into them.
    Dots,
    /// Stars, always as many, so that they do not tell how long a secret is.
    Stars,
}

/// What stars stand for a secret in places where text cannot be drawn over.
pub const STARS: &str = "********";

impl Stand {
    /// Columns it takes.
    pub fn columns(self) -> usize {
        match self {
            Stand::Dots => crate::display::FOLD_COLUMNS,
            Stand::Stars => STARS.len(),
        }
    }
}

/// A part of a line, in bytes from its start.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hole {
    pub start: usize,
    pub end: usize,
    pub stand: Stand,
}

/// How to find the secrets of a text.
#[derive(Clone, Default, Debug)]
pub struct Hide {
    pub place: Place,
    pub known: Arc<Known>,
    /// Those in lines that come from other files, found where they stand there.
    pub found: Arc<Vec<Range<usize>>>,
    /// A program still writes the last line: a secret may have begun there.
    pub growing: bool,
}

/// What to look for in the lines of a text.
#[derive(Clone, Default, Debug)]
pub struct Look {
    /// Shorten words from this many characters on.
    pub shorten: Option<usize>,
    pub hide: Option<Hide>,
    /// There is so much text that only what shows is looked at.
    pub large: bool,
}

impl PartialEq for Look {
    fn eq(&self, other: &Self) -> bool {
        // What was found in other files only changes together with the lines it is in.
        let same = match (&self.hide, &other.hide) {
            (Some(a), Some(b)) => a.place == b.place && a.growing == b.growing && Arc::ptr_eq(&a.known, &b.known),
            (None, None) => true,
            _ => false,
        };
        same && self.shorten == other.shorten && self.large == other.large
    }
}

impl Hide {
    fn judge(&self) -> Judge<'_> {
        Judge { place: self.place, known: &self.known, every: true }
    }
}

impl Look {
    /// Hides the secrets of a text of this kind.
    pub fn hiding(place: Place, known: Arc<Known>) -> Look {
        Look { hide: Some(Hide { place, known, ..Hide::default() }), ..Look::default() }
    }

    /// `text` with blanks where secrets are, as long as it was.
    pub(crate) fn blanked(&self, text: &str) -> String {
        let Some(hide) = &self.hide else { return text.to_owned() };
        let mut out = String::with_capacity(text.len());
        let mut state = State::default();
        for line in text.split_inclusive('\n') {
            let (secrets, next) = hide.judge().read(line.trim_end_matches('\n'), state);
            state = next;
            let mut at = 0;
            for secret in secrets {
                out.push_str(line.get(at..secret.start).unwrap_or_default());
                out.extend(std::iter::repeat_n(' ', secret.len()));
                at = secret.end;
            }
            out.push_str(line.get(at..).unwrap_or_default());
        }
        out
    }

    /// What the first line of `buffer` leaves open for lines far below it, as the head of a table does.
    pub(crate) fn start(&self, buffer: &Buffer) -> State {
        let head = self.hide.as_ref().filter(|_| buffer.line_len(0) <= crate::secrets::HEAD);
        head.map_or(State::default(), |hide| hide.judge().start(&buffer.line(0)))
    }

    /// The holes of line `line` of `buffer`, from the left, and what it leaves open when the lines before
    /// it left `state` open. Very long lines are for [`Reader`].
    pub(crate) fn read(&self, buffer: &Buffer, line: usize, state: State) -> (Vec<Hole>, State) {
        if buffer.is_long(line) {
            return (Vec::new(), State::default());
        }
        let text = buffer.line(line);
        let (mut secrets, mut next) = (Vec::new(), state);
        if let Some(hide) = &self.hide {
            (secrets, next) = hide.judge().read(&text, state);
            let (start, end) = (buffer.line_start(line), buffer.line_end(line));
            let found = hide.found.get(hide.found.partition_point(|f| f.end <= start)..).unwrap_or_default();
            let found = found.iter().take_while(|f| f.start < end).map(|f| f.start.max(start) - start..f.end.min(end) - start);
            secrets.extend(found);
            if hide.growing && end == buffer.len() {
                secrets.extend(hide.known.begun(&text));
            }
        }
        (self.with_long_words(&text, crate::secrets::joined(secrets)), next)
    }

    /// The secrets as holes, and what is shortened between them.
    fn with_long_words(&self, line: &str, secrets: Vec<Range<usize>>) -> Vec<Hole> {
        let mut holes: Vec<Hole> = secrets.iter().map(|r| Hole { start: r.start, end: r.end, stand: Stand::Stars }).collect();
        if let Some(from) = self.shorten {
            let free = |r: &Range<usize>| secrets.iter().all(|s| r.end <= s.start || s.end <= r.start);
            holes.extend(long_words(line, from).into_iter().filter(free).map(|r| Hole { start: r.start, end: r.end, stand: Stand::Dots }));
            holes.sort_by_key(|h| h.start);
        }
        holes
    }

    /// Lines of another `text` of the same kind, such as an older one, as they may be shown.
    pub fn lines(&self, text: &str, lines: Range<usize>) -> Vec<String> {
        // Enough of what comes before to know what is open.
        let from = lines.start.saturating_sub(500);
        let first = text.split('\n').next().unwrap_or_default();
        let mut state = self.hide.as_ref().filter(|_| from > 0).map(|h| h.judge().start(first)).unwrap_or_default();
        let all = text.split('\n').map(|line| line.trim_end_matches('\r')).enumerate().take(lines.end).skip(from);
        let shown = all.map(|(i, line)| {
            let (mut secrets, next) = self.hide.as_ref().map(|h| h.judge().read(line, state)).unwrap_or_default();
            state = next;
            (i >= lines.start).then(|| Veiled::new(line, 0, &self.with_long_words(line, std::mem::take(&mut secrets))).text)
        });
        shown.flatten().collect()
    }

    /// A line that stands alone as it may be shown.
    pub fn shown(&self, line: &str) -> Veiled {
        let secrets = self.hide.as_ref().map(|h| h.judge().read(line, State::default()).0).unwrap_or_default();
        Veiled::new(line, 0, &self.with_long_words(line, secrets))
    }
}

/// How much of the text before a place is read to know what is secret there: less in a large text and
/// in a very long line, where it is read again after every key.
const AROUND: usize = 64 * 1024;
const AROUND_LARGE: usize = 16 * 1024;
/// Longer lines of a large text are read in parts too.
const LONG_LARGE: usize = 64 * 1024;

/// Finds the secrets at any places of a text. It reads some of what comes before, and goes on from
/// place to place when they follow each other.
pub(crate) struct Reader<'a> {
    look: Look,
    buffer: &'a Buffer,
    /// What was found already, for a view of the same text.
    map: Option<&'a DisplayMap>,
    /// The next line to read, and what the ones before left open.
    line: usize,
    state: State,
}

impl<'a> Reader<'a> {
    pub fn new(look: Look, buffer: &'a Buffer, map: Option<&'a DisplayMap>) -> Self {
        let map = map.filter(|m| m.knows(buffer, &look));
        Reader { look, buffer, map, line: 0, state: State::default() }
    }

    /// The secrets that `range` touches, whole, from the left.
    pub fn secrets(&mut self, range: Range<usize>) -> Vec<Range<usize>> {
        let Some(hide) = &self.look.hide else { return Vec::new() };
        let buffer = self.buffer;
        if let Some(map) = self.map {
            return map.secrets_at(buffer, &range);
        }
        let around = if self.look.large { AROUND_LARGE } else { AROUND };
        let mut out = Vec::new();
        for line in buffer.line_of(range.start)..=buffer.line_of(range.end) {
            let (start, end) = (buffer.line_start(line), buffer.line_end(line));
            if buffer.is_long(line) || self.look.large && end - start > LONG_LARGE {
                // What stands a long way off is not known here.
                let from = buffer.snap(range.start.saturating_sub(AROUND_LARGE).max(start));
                let to = buffer.snap((range.end + AROUND_LARGE).min(end));
                out.extend(hide.judge().read(&buffer.slice_cow(from..to), State::default()).0.into_iter().map(|r| from + r.start..from + r.end));
                continue;
            }
            if self.line > line || start - buffer.line_start(self.line) > around {
                let from = start.saturating_sub(around);
                let first = buffer.line_of(from);
                self.line = if buffer.line_start(first) < from { first + 1 } else { first };
                self.state = if self.line > 0 { self.look.start(buffer) } else { State::default() };
            }
            while self.line <= line {
                let (holes, next) = self.look.read(buffer, self.line, self.state);
                if self.line == line {
                    out.extend(holes.iter().filter(|h| h.stand == Stand::Stars).map(|h| start + h.start..start + h.end));
                }
                (self.line, self.state) = (self.line + 1, next);
            }
        }
        out.retain(|r| r.start < range.end && range.start < r.end);
        out
    }

    /// The text of `range`, which is in one line, as it may be shown.
    pub fn shown(&mut self, range: Range<usize>) -> Veiled {
        let secrets = self.secrets(range.clone());
        Veiled::of_part(&self.buffer.slice_cow(range.clone()), range.start, &secrets)
    }
}

/// A text as it may be shown, with signs in place of some parts.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Veiled {
    pub text: String,
    /// Where the text starts in the one it is from.
    start: usize,
    /// Where each sign stands, and what it stands for.
    signs: Vec<(Range<usize>, Range<usize>)>,
}

impl Veiled {
    /// A part of a text that starts at `start`, and the secrets of all of it.
    pub(crate) fn of_part(part: &str, start: usize, secrets: &[Range<usize>]) -> Veiled {
        let inside = |r: &Range<usize>| r.start.max(start) - start..r.end.min(start + part.len()).max(start) - start;
        let holes = secrets.iter().map(inside).filter(|r| r.start < r.end).map(|r| Hole { start: r.start, end: r.end, stand: Stand::Stars });
        Self::new(part, start, &holes.collect::<Vec<_>>())
    }

    fn new(line: &str, start: usize, holes: &[Hole]) -> Veiled {
        let mut out = Veiled { text: String::with_capacity(line.len()), start, signs: Vec::new() };
        let mut at = 0;
        for hole in holes {
            out.text.push_str(line.get(at..hole.start).unwrap_or_default());
            let sign = out.text.len();
            out.text.push_str(if hole.stand == Stand::Stars { STARS } else { "\u{2026}" });
            out.signs.push((sign..out.text.len(), start + hole.start..start + hole.end));
            at = hole.end;
        }
        out.text.push_str(line.get(at..).unwrap_or_default());
        out
    }

    /// As a list shows it: without the space around it, and not longer than `most` characters.
    pub(crate) fn excerpt(mut self, most: usize) -> Veiled {
        let lead = self.text.len() - self.text.trim_start().len();
        self.text = self.text.trim().chars().take(most).collect();
        self.start += lead;
        self.signs.iter_mut().for_each(|(sign, _)| *sign = sign.start - lead..sign.end - lead);
        self
    }

    /// Where byte `at` of the original is now, if it shows.
    pub fn place(&self, at: usize) -> Option<usize> {
        let next = self.signs.partition_point(|(_, hidden)| hidden.end <= at);
        let is_hidden = self.signs.get(next).is_some_and(|(_, hidden)| hidden.start <= at);
        let before = next.checked_sub(1).and_then(|i| self.signs.get(i));
        let place = before.map_or_else(|| at.checked_sub(self.start), |(sign, hidden)| Some(at - hidden.end + sign.end))?;
        (!is_hidden && place < self.text.len() && self.text.is_char_boundary(place)).then_some(place)
    }
}

/// Characters of a long word that stay in front of the dots and behind them.
const HEAD: usize = 10;
const TAIL: usize = 8;

/// The middle parts of the words of `line` that have at least `from` characters: numbers such as
/// `0x…`, keys, hashes and packed data. Paths are no words, and neither are the sentences of
/// languages that write without spaces.
fn long_words(line: &str, from: usize) -> Vec<Range<usize>> {
    let from = from.max(HEAD + TAIL + 1);
    let bytes = line.as_bytes();
    let joins = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'/' | b'-') || b >= 0x80;
    let mut found = Vec::new();
    let mut start = 0;
    while let Some(part) = bytes.get(start..start + from) {
        // Going back from where the word would be long enough finds most short ones in a few steps.
        if let Some(gap) = part.iter().rposition(|b| !joins(*b)) {
            start += gap + 1;
            continue;
        }
        let mut end = start + from;
        while bytes.get(end).is_some_and(|b| joins(*b)) {
            end += 1;
        }
        // Packed data may end with one or two of these.
        end += bytes.iter().skip(end).take(2).take_while(|b| **b == b'=').count();
        if let Some(word) = line.get(start..end)
            && is_word(word, from)
        {
            let head = word.char_indices().nth(HEAD).map_or(0, |(i, _)| i);
            let tail = word.char_indices().rev().nth(TAIL - 1).map_or(0, |(i, _)| i);
            found.push(start + head..start + tail);
        }
        start = end;
    }
    found
}

fn is_word(word: &str, from: usize) -> bool {
    let (mut all, mut marks, mut signs) = (0, 0, 0);
    for c in word.chars() {
        all += 1;
        match c {
            '+' | '/' | '-' => marks += 1,
            '_' => signs += 1,
            // Letters of scripts that put spaces between words.
            c if !c.is_ascii() && !(c.is_alphabetic() && c < '\u{590}') => return false,
            _ => {}
        }
    }
    // Packed data has one of these marks in every thirty characters or so, a path in every ten.
    all >= from && marks * 14 <= all && (marks + signs) * 2 <= all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(line: &str, from: usize) -> String {
        Look { shorten: Some(from), ..Look::default() }.shown(line).text
    }

    #[test]
    fn long_numbers_keep_both_ends() {
        let number = format!("0x{}", "0123456789abcdef".repeat(10));
        assert_eq!(shown(&format!("call({number});"), 127), "call(0x01234567\u{2026}89abcdef);");
        assert_eq!(shown(&format!("CODE={number} # {number}"), 127), "CODE=0x01234567\u{2026}89abcdef # 0x01234567\u{2026}89abcdef");
        assert_eq!(shown(&number, number.len()), "0x01234567\u{2026}89abcdef");
        assert_eq!(shown(&number, number.len() + 1), number, "one character too short");
    }

    #[test]
    fn words_and_packed_data_are_shortened_and_sentences_are_not() {
        let packed = "iVBORw0KGgoAAAANSUhEUgAAAAUA+AAFCAYAAACNbyblAAAAHElEQVQI12P4//8/w38GIAXDIBKE0DHxgljNBAAO9TXL0Y4OHwAAAABJRU5ErkJggg".repeat(2);
        assert_eq!(shown(&format!("\"{packed}==\""), 127), "\"iVBORw0KGg\u{2026}rkJggg==\"");
        let russian = "\u{44f}".repeat(140);
        assert!(shown(&russian, 127).contains('\u{2026}'));
        for line in [
            "-".repeat(200),
            "=".repeat(200),
            "_".repeat(200),
            "a/short/path/".repeat(20),
            "one-word-after-another-".repeat(10),
            "{\"a\":1,\"b\":[2,3]},".repeat(40),
            "\u{6587}".repeat(300),
            "word ".repeat(60),
            String::new(),
        ] {
            assert_eq!(shown(&line, 127), line);
        }
    }

    #[test]
    fn letters_are_never_cut() {
        let word = format!("x{}", "\u{fc}".repeat(60));
        let out = shown(&word, 30);
        assert_eq!(out, format!("x{}\u{2026}{}", "\u{fc}".repeat(9), "\u{fc}".repeat(8)));
    }
}
