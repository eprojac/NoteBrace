//! Writing bytes down, for the clipboard.

use std::fmt::Write as _;

/// How bytes are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Form {
    /// `de ad be ef`.
    #[default]
    Hex,
    /// The text they are.
    Text,
    /// An array for C.
    C,
    /// An array for Rust.
    Rust,
    /// A value for Python.
    Python,
    /// Base64.
    Base64,
}

impl Form {
    /// The form called `name` in commands.
    pub fn by_name(name: &str) -> Option<Form> {
        Some(match name {
            "hex" => Form::Hex,
            "text" => Form::Text,
            "c" => Form::C,
            "rust" => Form::Rust,
            "python" => Form::Python,
            "base64" => Form::Base64,
            _ => return None,
        })
    }

    /// Writes `rows` down: one for a run of bytes, several for a rectangle, which stays in rows.
    pub fn write(self, rows: &[&[u8]]) -> String {
        match self {
            Form::Hex => lines(rows, |r| joined(r, " ", |out, b| write!(out, "{b:02x}"))),
            Form::Text => lines(rows, text),
            Form::C => format!("unsigned char bytes[{}] = {{\n{}\n}};", count(rows), array(rows)),
            Form::Rust => format!("let bytes: [u8; {}] = [\n{}\n];", count(rows), array(rows)),
            Form::Python => match rows {
                [one] => python(one),
                _ => format!("(\n{}\n)", lines(rows, |r| format!("    {}", python(r)))),
            },
            Form::Base64 => lines(rows, base64),
        }
    }
}

fn lines(rows: &[&[u8]], write: impl Fn(&[u8]) -> String) -> String {
    rows.iter().map(|r| write(r)).collect::<Vec<_>>().join("\n")
}

fn count(rows: &[&[u8]]) -> usize {
    rows.iter().map(|r| r.len()).sum()
}

fn joined(bytes: &[u8], between: &str, put: impl Fn(&mut String, u8) -> std::fmt::Result) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        out.push_str(if i > 0 { between } else { "" });
        let _ = put(&mut out, *b);
    }
    out
}

/// The inside of an array: twelve numbers in a line, or one line for each row of a rectangle.
fn array(rows: &[&[u8]]) -> String {
    let line = |r: &[u8]| format!("    {},", joined(r, ", ", |out, b| write!(out, "0x{b:02x}")));
    match rows {
        [one] => one.chunks(12).map(line).collect::<Vec<_>>().join("\n"),
        _ => lines(rows, line),
    }
}

fn python(bytes: &[u8]) -> String {
    let inside = joined(bytes, "", |out, b| match b {
        b'"' | b'\\' => write!(out, "\\{}", char::from(b)),
        b'\n' => out.write_str("\\n"),
        b'\r' => out.write_str("\\r"),
        b'\t' => out.write_str("\\t"),
        0x20..=0x7E => out.write_char(char::from(b)),
        _ => write!(out, "\\x{b:02x}"),
    });
    format!("b\"{inside}\"")
}

/// The bytes as text: UTF-16 when every second byte is zero, else UTF-8. Codes that are no text
/// become dots, as in the view, because many programs end a pasted text at the first zero.
fn text(bytes: &[u8]) -> String {
    let wide = bytes.len() >= 4 && bytes.len().is_multiple_of(2) && bytes.chunks(2).all(|p| matches!(p, [c, 0] if *c != 0));
    let text = if wide { bytes.iter().step_by(2).map(|b| char::from(*b)).collect() } else { String::from_utf8_lossy(bytes).into_owned() };
    text.chars().map(|c| if c.is_control() && !matches!(c, '\t' | '\n' | '\r') { '.' } else { c }).collect()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |i: usize| three.get(i).map_or(0, |b| u32::from(*b));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS.get((all >> (18 - 6 * i) & 63) as usize).map_or('=', |c| char::from(*c));
            out.push(if i > three.len() { '=' } else { letter });
        }
    }
    out
}
