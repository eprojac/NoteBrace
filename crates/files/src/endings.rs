//! Line endings: text in memory uses `\n`; the file's own ending is kept beside it.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// How the lines of a file end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    /// `\n`: macOS, Linux and most source code.
    Unix,
    /// `\r\n`.
    Windows,
    /// `\r`: Mac OS 9 and earlier.
    OldMac,
}

impl LineEnding {
    /// Every line ending, in the order menus list them.
    pub const ALL: &'static [LineEnding] = &[LineEnding::Windows, LineEnding::Unix, LineEnding::OldMac];

    /// The name shown in menus and the status bar.
    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Unix => "Unix (LF)",
            LineEnding::Windows => "Windows (CRLF)",
            LineEnding::OldMac => "Classic Mac (CR)",
        }
    }

    /// The characters that end a line.
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Unix => "\n",
            LineEnding::Windows => "\r\n",
            LineEnding::OldMac => "\r",
        }
    }

    /// The ending new files get on this system.
    pub fn native() -> LineEnding {
        if cfg!(windows) { LineEnding::Windows } else { LineEnding::Unix }
    }

    /// The ending a setting names: `unix` or `lf`, `windows` or `crlf`, `mac` or `cr`, and `system`
    /// for [`LineEnding::native`]. A [`label`](Self::label) works too; letter case does not matter.
    pub fn by_name(name: &str) -> Option<LineEnding> {
        let name = name.trim();
        let is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(name));
        if is(&["system", "native"]) {
            return Some(LineEnding::native());
        }
        LineEnding::ALL.iter().copied().find(|ending| {
            is(&[ending.label()])
                || match ending {
                    LineEnding::Unix => is(&["unix", "lf"]),
                    LineEnding::Windows => is(&["windows", "crlf"]),
                    LineEnding::OldMac => is(&["mac", "old_mac", "cr"]),
                }
        })
    }
}

impl Default for LineEnding {
    fn default() -> Self {
        LineEnding::native()
    }
}

/// `text` with every line ending turned into `\n`, the ending most lines had, and whether there
/// was more than one kind. Text without any line ending counts as [`LineEnding::native`], and
/// between endings used equally often the one that comes first wins.
pub(crate) fn normalise(text: String) -> (String, LineEnding, bool) {
    if !text.as_bytes().contains(&b'\r') {
        let ending = if text.as_bytes().contains(&b'\n') { LineEnding::Unix } else { LineEnding::native() };
        return (text, ending, false);
    }
    let (mut unix, mut windows, mut mac) = (0usize, 0usize, 0usize);
    let mut first = None;
    let mut bytes = text.bytes().peekable();
    while let Some(b) = bytes.next() {
        let found = match b {
            b'\n' => LineEnding::Unix,
            b'\r' if bytes.next_if_eq(&b'\n').is_some() => LineEnding::Windows,
            b'\r' => LineEnding::OldMac,
            _ => continue,
        };
        match found {
            LineEnding::Unix => unix += 1,
            LineEnding::Windows => windows += 1,
            LineEnding::OldMac => mac += 1,
        }
        first.get_or_insert(found);
    }
    let count = |ending| match ending {
        LineEnding::Unix => unix,
        LineEnding::Windows => windows,
        LineEnding::OldMac => mac,
    };
    let first = first.unwrap_or_default();
    let most = LineEnding::ALL.iter().copied().fold(first, |best, e| if count(e) > count(best) { e } else { best });
    let kinds = LineEnding::ALL.iter().filter(|e| count(**e) > 0).count();
    (to_newlines(&text).into_owned(), most, kinds > 1)
}

/// `text` with `\r\n` and lone `\r` turned into `\n`.
pub(crate) fn to_newlines(text: &str) -> Cow<'_, str> {
    if !text.as_bytes().contains(&b'\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for (index, part) in text.split('\r').enumerate() {
        if index == 0 {
            out.push_str(part);
        } else {
            out.push('\n');
            out.push_str(part.strip_prefix('\n').unwrap_or(part));
        }
    }
    Cow::Owned(out)
}

/// `text`, which uses `\n`, with every line ended by `ending`.
pub(crate) fn with_ending(text: &str, ending: LineEnding) -> Cow<'_, str> {
    let text = to_newlines(text);
    if ending == LineEnding::Unix || !text.as_bytes().contains(&b'\n') { text } else { Cow::Owned(text.replace('\n', ending.as_str())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (String, LineEnding, bool) {
        normalise(text.to_owned())
    }

    #[test]
    fn each_ending_is_recognised_and_removed() {
        assert_eq!(read("a\nb\n"), ("a\nb\n".into(), LineEnding::Unix, false));
        assert_eq!(read("a\r\nb\r\n"), ("a\nb\n".into(), LineEnding::Windows, false));
        assert_eq!(read("a\rb\r"), ("a\nb\n".into(), LineEnding::OldMac, false));
        assert_eq!(read("日本\r\n語"), ("日本\n語".into(), LineEnding::Windows, false));
    }

    #[test]
    fn text_without_a_line_ending_gets_the_systems() {
        assert_eq!(read(""), (String::new(), LineEnding::native(), false));
        assert_eq!(read("one line"), ("one line".into(), LineEnding::native(), false));
    }

    #[test]
    fn mixed_endings_are_reported_and_the_majority_is_kept() {
        assert_eq!(read("a\r\nb\nc\r\n"), ("a\nb\nc\n".into(), LineEnding::Windows, true));
        assert_eq!(read("a\nb\nc\r"), ("a\nb\nc\n".into(), LineEnding::Unix, true));
        // A tie goes to the first one.
        assert_eq!(read("a\nb\r\n").1, LineEnding::Unix);
        assert_eq!(read("a\r\nb\n").1, LineEnding::Windows);
        // `\r\r\n` is a lone `\r` and a Windows ending.
        assert_eq!(read("a\r\r\nb"), ("a\n\nb".into(), LineEnding::OldMac, true));
    }

    #[test]
    fn writing_puts_the_ending_back() {
        for ending in LineEnding::ALL {
            let written = with_ending("a\n\nb\n", *ending).into_owned();
            assert_eq!(written, format!("a{0}{0}b{0}", ending.as_str()));
            assert_eq!(read(&written), ("a\n\nb\n".into(), *ending, false));
        }
        // A `\r` that slipped into the text does not double up.
        assert_eq!(with_ending("a\r\nb", LineEnding::Windows), "a\r\nb");
        assert_eq!(with_ending("a\rb", LineEnding::Unix), "a\nb");
    }

    #[test]
    fn settings_name_an_ending_in_several_ways() {
        for ending in LineEnding::ALL {
            assert_eq!(LineEnding::by_name(ending.label()), Some(*ending));
        }
        assert_eq!(LineEnding::by_name("CRLF"), Some(LineEnding::Windows));
        assert_eq!(LineEnding::by_name(" unix "), Some(LineEnding::Unix));
        assert_eq!(LineEnding::by_name("system"), Some(LineEnding::native()));
        assert_eq!(LineEnding::by_name("vax"), None);
    }
}
