//! Ctrl-A and Ctrl-X: numbers in the text get larger or smaller.

use notebrace_text::Edit;

use crate::block::{Cut, piece};
use crate::ed::{Ed, Fail, Res, Want};
use crate::operate::Span;
use crate::repeat::Redo;
use crate::text::Pos;

/// A number in a line: where it stands, and what takes its place.
struct Changed {
    start: usize,
    end: usize,
    new: String,
}

impl Ed<'_> {
    /// The number under the cursor, or the next one in the line.
    pub fn add(&mut self, by: usize, minus: bool) -> Res {
        self.new_redo(Redo { count: by, keys: vec![if minus { '\x18' } else { '\x01' }], ..Redo::default() });
        let text = self.text();
        let line = text.line(self.cur.line);
        let Some(start) = start_of(line.as_bytes(), self.cur.col) else { return Err(Fail::Beep) };
        let Some(changed) = change(&line, start, line.len(), by as u64, minus) else { return Err(Fail::Beep) };
        let line = self.cur.line;
        self.replace_in_line(line, changed.start..changed.end, changed.new.clone())?;
        let last = changed.start + changed.new.len().saturating_sub(1);
        self.cur.col = last;
        self.want = Want::Here;
        self.touched(Pos::new(line, 0));
        self.set_changed(Pos::new(line, changed.start), Pos::new(line, last));
        Ok(())
    }

    /// The first number in each line that is selected.
    pub fn op_add(&mut self, span: &Span, minus: bool, by: usize) -> Res {
        let text = self.text();
        let mut edits = Vec::new();
        let (mut first, mut last) = (None, None);
        for line_no in span.start.line..=span.end.line {
            let line = text.line(line_no);
            let (from, to) = if let Some(block) = &span.block {
                let cut = piece(&text, line_no, block, Cut::Yank);
                (cut.start, cut.end_byte())
            } else if span.lines {
                (0, line.len())
            } else {
                let end = if span.inclusive { text.after(span.end) } else { span.end.col };
                (if line_no == span.start.line { span.start.col } else { 0 }, if line_no == span.end.line { end } else { line.len() })
            };
            let digit = line.as_bytes().iter().take(to).skip(from).position(u8::is_ascii_digit).map(|i| from + i);
            let Some(start) = digit else { continue };
            let negative = start > from && line.as_bytes().get(start - 1) == Some(&b'-');
            // After `$` the number may go on behind what is selected.
            let to_end = span.block.map_or(span.visual && self.place.area.is_some_and(|area| area.to_end), |block| block.to_end);
            let limit = if span.lines || to_end { line.len() } else { to };
            let start = if negative { start - 1 } else { start };
            let Some(changed) = change(&line, start, limit, by as u64, minus) else { continue };
            let sign = negative && changed.new.starts_with('-');
            let at = Pos::new(line_no, changed.start + usize::from(sign));
            first.get_or_insert(at);
            last = Some(Pos::new(line_no, changed.start + changed.new.len().saturating_sub(1)));
            let offset = text.start(line_no);
            edits.push(Edit::replace(offset + changed.start..offset + changed.end, changed.new));
        }
        self.change(edits)?;
        if let (Some(first), Some(last)) = (first, last) {
            self.touched(Pos::new(span.start.line, 0));
            self.set_changed(first, last);
        }
        self.cur = if span.lines { Pos::new(span.start.line, 0) } else { span.start };
        Ok(())
    }
}

/// Where the number under or after `col` starts, with its sign.
fn start_of(line: &[u8], col: usize) -> Option<usize> {
    let at = |i: usize| line.get(i).copied().unwrap_or(0);
    let back = |of: fn(&u8) -> bool| {
        let mut i = col;
        while i > 0 && of(&at(i)) {
            i -= 1;
        }
        i
    };
    let binary = |b: &u8| matches!(b, b'0' | b'1');
    let prefixed = |i: usize, sign: u8, of: fn(&u8) -> bool| i > 0 && at(i).eq_ignore_ascii_case(&sign) && at(i - 1) == b'0' && of(&at(i + 1));
    if col >= line.len() {
        return None;
    }
    let mut i = back(binary);
    while i > 0 && at(i).is_ascii_hexdigit() {
        i -= 1;
    }
    if !prefixed(i, b'x', u8::is_ascii_hexdigit) {
        i = back(u8::is_ascii_digit);
    }
    if prefixed(i, b'x', u8::is_ascii_hexdigit) || prefixed(i, b'b', binary) {
        return Some(i - 1);
    }
    let mut start = (col..line.len()).find(|i| at(*i).is_ascii_digit())?;
    while start > 0 && at(start - 1).is_ascii_digit() {
        start -= 1;
    }
    Some(if start > 0 && at(start - 1) == b'-' { start - 1 } else { start })
}

/// The number at `start`, which ends before `limit`, with `by` added or taken away.
fn change(line: &str, start: usize, limit: usize, by: u64, minus: bool) -> Option<Changed> {
    let bytes = line.as_bytes().get(..limit)?;
    let negative = bytes.get(start) == Some(&b'-');
    let digits = start + usize::from(negative);
    let rest = bytes.get(digits..)?;
    let run = |from: usize, of: fn(&u8) -> bool| rest.iter().skip(from).take_while(|b| of(b)).count();
    let prefix = match rest {
        [b'0', b'x' | b'X', next, ..] if next.is_ascii_hexdigit() => 16,
        [b'0', b'b' | b'B', b'0' | b'1', ..] => 2,
        _ => 10,
    };
    if prefix == 10 {
        let len = run(0, u8::is_ascii_digit);
        let old = line.get(digits..digits + len)?;
        let (old_value, too_large) = old.parse::<u64>().map_or((u64::MAX, true), |value| (value, false));
        let (value, negative) = add_decimal(old_value, negative, by, minus == negative, too_large);
        let mut new = value.to_string();
        // Zeros in front keep the number as long as it was.
        if old.starts_with('0') {
            new = format!("{new:0>len$}");
        }
        let sign = if negative { "-" } else { "" };
        return Some(Changed { start, end: digits + len, new: format!("{sign}{new}") });
    }
    let len = run(2, if prefix == 16 { u8::is_ascii_hexdigit } else { |b| matches!(b, b'0' | b'1') });
    let old = line.get(digits + 2..digits + 2 + len)?;
    let value = u64::from_str_radix(old, prefix).unwrap_or(u64::MAX);
    let value = if minus { value.wrapping_sub(by) } else { value.wrapping_add(by) };
    let upper = line.get(digits + 1..digits + 2 + len)?.chars().rev().find(char::is_ascii_alphabetic).is_some_and(|c| c.is_ascii_uppercase());
    let new = match (prefix, upper) {
        (2, _) => format!("{value:b}"),
        (_, true) => format!("{value:X}"),
        _ => format!("{value:x}"),
    };
    Some(Changed { start: digits, end: digits + 2 + len, new: format!("{}{new:0>len$}", line.get(digits..digits + 2)?) })
}

/// A number and its sign with `by` added or taken away, as 64 bits without a sign hold it: past the
/// largest one it comes back from the other side with the other sign. A number that was too large stays.
fn add_decimal(old: u64, negative: bool, by: u64, add: bool, too_large: bool) -> (u64, bool) {
    if too_large {
        return (old, negative);
    }
    let (new, over) = if add { old.overflowing_add(by) } else { old.overflowing_sub(by) };
    let new = match (over, add) {
        (false, _) => new,
        (true, true) => !new,
        (true, false) => (!new).wrapping_add(1),
    };
    (new, (negative != over) && new != 0)
}
