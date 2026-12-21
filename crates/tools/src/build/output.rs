//! Bytes from a process to text for a panel: UTF-8 across reads, terminal codes taken out, and a
//! limit on how much is kept.

use crate::util::slice;

/// Longest terminal title or link that is skipped; more than that is text after a stray code.
const MAX_SEQUENCE: usize = 4096;

/// Turns chunks of bytes into clean text. A chunk may end anywhere, also inside a character or a
/// terminal code.
#[derive(Default)]
pub(super) struct Cleaner {
    /// The start of a character whose rest has not arrived.
    partial: Vec<u8>,
    code: Code,
    /// The last character was a carriage return that has not been written yet.
    carriage: bool,
}

/// Where in a terminal code the text is.
#[derive(Default, Clone, Copy, PartialEq)]
enum Code {
    #[default]
    None,
    Escape,
    /// `ESC ( B` and the like: one more character after the intermediate ones.
    Charset,
    /// `ESC [ 1 ; 31 m`
    Control,
    /// `ESC ] 8 ; ; link BEL`, ended by BEL or `ESC \`; with the characters seen so far.
    Text(usize),
    TextEscape(usize),
}

impl Cleaner {
    pub fn push(&mut self, bytes: &[u8], out: &mut String) {
        let mut joined = std::mem::take(&mut self.partial);
        let mut rest = if joined.is_empty() {
            bytes
        } else {
            joined.extend_from_slice(bytes);
            joined.as_slice()
        };
        loop {
            match std::str::from_utf8(rest) {
                Ok(text) => return self.text(text, out),
                Err(error) => {
                    let (good, bad) = rest.split_at_checked(error.valid_up_to()).unwrap_or((rest, &[]));
                    self.text(std::str::from_utf8(good).unwrap_or(""), out);
                    match error.error_len() {
                        Some(length) => {
                            self.text("\u{fffd}", out);
                            rest = bad.get(length..).unwrap_or(&[]);
                        }
                        None => {
                            self.partial = bad.to_vec();
                            return;
                        }
                    }
                }
            }
        }
    }

    /// The output has ended: what was held back comes out.
    pub fn finish(&mut self, out: &mut String) {
        if !std::mem::take(&mut self.partial).is_empty() {
            self.text("\u{fffd}", out);
        }
        if std::mem::take(&mut self.carriage) {
            out.push('\n');
        }
    }

    fn text(&mut self, text: &str, out: &mut String) {
        for c in text.chars() {
            self.code = match (self.code, c) {
                (Code::None, '\u{1b}') => Code::Escape,
                (Code::None, c) => {
                    self.plain(c, out);
                    Code::None
                }
                (Code::Escape, '[') => Code::Control,
                (Code::Escape, ']' | 'P' | 'X' | '^' | '_') => Code::Text(0),
                (Code::Escape | Code::Charset, ' '..='/') => Code::Charset,
                (Code::Escape, '\u{1b}') => Code::Escape,
                (Code::Control, ' '..='?') => Code::Control,
                // A line break inside a code: the code was broken off.
                (Code::Escape | Code::Charset | Code::Control, '\n' | '\r') => {
                    self.plain(c, out);
                    Code::None
                }
                (Code::Escape | Code::Charset | Code::Control, _) => Code::None,
                (Code::Text(_), '\u{7}') | (Code::TextEscape(_), '\\') => Code::None,
                (Code::Text(seen), '\u{1b}') => Code::TextEscape(seen),
                (Code::Text(seen) | Code::TextEscape(seen), _) if seen < MAX_SEQUENCE => Code::Text(seen + 1),
                (Code::Text(_) | Code::TextEscape(_), c) => {
                    self.plain(c, out);
                    Code::None
                }
            };
        }
    }

    fn plain(&mut self, c: char, out: &mut String) {
        if c == '\r' {
            self.carriage = true;
            return;
        }
        // "\r\n" is one line break; a lone "\r" (a progress bar) starts a new line.
        if std::mem::take(&mut self.carriage) && c != '\n' {
            out.push('\n');
        }
        if !c.is_control() || matches!(c, '\n' | '\t') {
            out.push(c);
        }
    }
}

/// Collects the output of one build until someone takes it. After `limit` bytes only the last part
/// is kept and delivered at the end, so that a runaway command does not fill the memory.
pub(super) struct Output {
    cleaner: Cleaner,
    pending: String,
    sent: usize,
    limit: usize,
    /// The newest text after the limit, and how much was dropped before it.
    tail: String,
    dropped: usize,
    closed: bool,
}

impl Output {
    pub fn new(limit: usize) -> Output {
        Output { cleaner: Cleaner::default(), pending: String::new(), sent: 0, limit, tail: String::new(), dropped: 0, closed: false }
    }

    /// Takes in a chunk. True when there was nothing to take before and now there is.
    pub fn push(&mut self, bytes: &[u8]) -> bool {
        if self.closed {
            return false;
        }
        let was_empty = self.pending.is_empty();
        let over = self.sent >= self.limit;
        let before = self.pending.len();
        self.cleaner.push(bytes, if over { &mut self.tail } else { &mut self.pending });
        if over {
            self.trim_tail();
            return false;
        }
        self.sent += self.pending.len() - before;
        if self.sent >= self.limit {
            self.pending.push_str(&format!(
                "\n[More than {} of output. The rest is left out; the end will be shown when the command is done.]\n",
                size(self.limit)
            ));
        }
        was_empty && !self.pending.is_empty()
    }

    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.pending)
    }

    /// Nothing comes after this; further chunks are ignored.
    pub fn close(&mut self) {
        self.closed = true;
        let over = self.sent >= self.limit;
        self.cleaner.finish(if over { &mut self.tail } else { &mut self.pending });
        if self.dropped > 0 {
            // Start the end at a whole line.
            let start = self.tail.find('\n').map_or(0, |at| at + 1);
            self.pending.push_str(&format!("[{} left out]\n", size(self.dropped + start)));
            self.pending.push_str(slice(&self.tail, start..self.tail.len()));
        } else {
            self.pending.push_str(&self.tail);
        }
        self.tail = String::new();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    fn trim_tail(&mut self) {
        let keep = (self.limit / 32).max(64);
        if self.tail.len() > keep * 4 {
            let cut = self.tail.ceil_char_boundary(self.tail.len() - keep);
            self.tail.drain(..cut);
            self.dropped += cut;
        }
    }
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{} MB", bytes / 1_000_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(chunks: &[&[u8]]) -> String {
        let mut cleaner = Cleaner::default();
        let mut out = String::new();
        for chunk in chunks {
            cleaner.push(chunk, &mut out);
        }
        cleaner.finish(&mut out);
        out
    }

    /// The same bytes in one piece and one by one must give the same text.
    fn both(bytes: &[u8]) -> String {
        let whole = clean(&[bytes]);
        assert_eq!(clean(&bytes.chunks(1).collect::<Vec<_>>()), whole);
        whole
    }

    #[test]
    fn characters_survive_being_cut_in_half() {
        assert_eq!(both("é日🙂 ok".as_bytes()), "é日🙂 ok");
        assert_eq!(both(b"a\xff\xc3b\xe6\x97"), "a\u{fffd}\u{fffd}b\u{fffd}");
    }

    #[test]
    fn colours_links_and_titles_are_taken_out() {
        assert_eq!(both(b"\x1b[1;31merror\x1b[0m: \x1b[38;2;1;2;3mx\x1b[K"), "error: x");
        assert_eq!(both(b"\x1b]8;;http://x\x1b\\link\x1b]8;;\x07 \x1b(Bplain\x1b7 \x1b]0;title\x07end"), "link plain end");
        assert_eq!(both(b"bell\x07 back\x08 nul\x00\ttab"), "bell back nul\ttab");
    }

    #[test]
    fn broken_codes_do_not_swallow_the_rest() {
        assert_eq!(both(b"a\x1b[12\nb"), "a\nb");
        assert_eq!(both(b"a\x1b\x1b[1mb"), "ab", "started a second time");
        let text = format!("\x1b]{}", "x".repeat(MAX_SEQUENCE + 10));
        assert!(both(text.as_bytes()).len() >= 9);
    }

    #[test]
    fn line_endings_become_plain_line_breaks() {
        assert_eq!(both(b"a\r\nb\r\r\n10%\r20%\rdone\r"), "a\nb\n10%\n20%\ndone\n");
    }

    #[test]
    fn output_over_the_limit_keeps_its_beginning_and_its_end() {
        let mut output = Output::new(10_000);
        let mut text = String::new();
        for i in 0..10_000 {
            output.push(format!("line {i}\n").as_bytes());
            if i % 100 == 0 {
                text.push_str(&output.take());
            }
        }
        output.close();
        text.push_str(&output.take());
        assert!(text.starts_with("line 0\n") && text.ends_with("\nline 9999\n"));
        assert_eq!(text.matches("More than 10 KB").count(), 1);
        assert_eq!(text.matches("left out]").count(), 1);
        assert!(text.len() < 13_000, "{}", text.len());
        assert!(!output.push(b"late"));
        assert_eq!(output.take(), "");
    }

    #[test]
    fn a_little_over_the_limit_loses_nothing() {
        let mut output = Output::new(100);
        output.push(&[b'a'; 99]);
        output.push(b"b\n");
        output.push("é end".as_bytes());
        output.close();
        assert!(output.take().ends_with("é end"));
    }

    #[test]
    fn only_the_first_chunk_after_a_take_asks_for_attention() {
        let mut output = Output::new(1000);
        assert!(output.push(b"a"));
        assert!(!output.push(b"b"));
        assert_eq!(output.take(), "ab");
        assert!(!output.push(b"\x1b[0m"));
        assert!(output.push(b"c"));
    }
}
