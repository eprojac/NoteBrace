//! Places in a line, in the units a server counts in.

/// What the characters of a position count.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) enum Units {
    Utf8,
    /// What every server understands.
    #[default]
    Utf16,
}

impl Units {
    /// How long `text` is.
    pub fn count(self, text: &str) -> usize {
        match self {
            Units::Utf8 => text.len(),
            Units::Utf16 => text.encode_utf16().count(),
        }
    }

    /// Bytes into `line` at `units`: never inside a character, nor past the end.
    pub fn bytes(self, line: &str, units: usize) -> usize {
        let mut passed = 0;
        for (at, c) in line.char_indices() {
            passed += match self {
                Units::Utf8 => c.len_utf8(),
                Units::Utf16 => c.len_utf16(),
            };
            if passed > units {
                return at;
            }
        }
        line.len()
    }
}

/// The lines of a file as the protocol counts them.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let Some(end) = text.find(['\n', '\r']) else { return rest.take() };
        let (line, after) = text.split_at(end);
        rest = after.strip_prefix("\r\n").or_else(|| after.get(1..));
        Some(line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_units_go_there_and_back() {
        let line = "a\u{e9}\u{4e16}\u{1f600}b";
        for units in [Units::Utf8, Units::Utf16] {
            for at in line.char_indices().map(|(i, _)| i).chain([line.len()]) {
                assert_eq!(units.bytes(line, units.count(&line[..at])), at, "{units:?} at {at}");
            }
            assert_eq!(units.bytes(line, 1000), line.len());
        }
        assert_eq!((Units::Utf8.count(line), Units::Utf16.count(line)), (11, 6));
        assert_eq!(Units::Utf16.bytes(line, 4), 6, "half of a pair is the start of the character");
        assert_eq!(Units::Utf8.bytes(line, 2), 1, "inside a character is its start");
        assert_eq!(Units::Utf8.bytes("", 3), 0);
    }

    #[test]
    fn lines_end_in_three_ways() {
        assert_eq!(lines("a\r\nb\nc\rd").collect::<Vec<_>>(), ["a", "b", "c", "d"]);
        assert_eq!(lines("a\r\n\r\n").collect::<Vec<_>>(), ["a", "", ""]);
        assert_eq!(lines("").collect::<Vec<_>>(), [""]);
    }
}
