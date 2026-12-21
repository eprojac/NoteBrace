//! From the bytes of a file to its text.
//!
//! The encoding is guessed by the same rules as when the editor opens the file (the `files` crate, which
//! this one may not depend on): otherwise a word that is on the screen is not found, and the columns of
//! a hit point somewhere else.

use std::fs::File;
use std::io::{Error, Read};
use std::path::Path;

use super::{LeftOut, Older};
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

/// How much of the start of a file decides whether it is text.
const SAMPLE: usize = 8 * 1024;
/// How much of it the statistics of the letters look at, from the first byte that is not ASCII.
const STATISTICS: usize = 1024 * 1024;

/// Why there is no text.
#[derive(Debug, PartialEq)]
pub(super) enum No {
    /// The file has this many bytes.
    Large(u64),
    Binary,
    Unreadable,
}

impl No {
    pub(super) fn count(&self, files: &mut LeftOut) {
        match self {
            No::Large(_) => files.large += 1,
            No::Binary => files.not_text += 1,
            No::Unreadable => files.unreadable += 1,
        }
    }
}

impl From<Error> for No {
    fn from(_: Error) -> No {
        No::Unreadable
    }
}

/// The text of a file with at most `limit` bytes.
pub(super) fn read(path: &Path, limit: u64, older: Option<&Older>) -> Result<String, No> {
    #[cfg(target_family = "wasm")]
    {
        let (bytes, meta) = notebrace_memory::shared().read(path)?;
        if meta.len > limit {
            return Err(No::Large(meta.len));
        }
        decode(bytes.to_vec(), older).ok_or(No::Binary)
    }
    #[cfg(not(target_family = "wasm"))]
    read_disk(path, limit, older)
}

#[cfg(not(target_family = "wasm"))]
fn read_disk(path: &Path, limit: u64, older: Option<&Older>) -> Result<String, No> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if size > limit {
        return Err(No::Large(size));
    }
    let mut bytes = Vec::new();
    if size > STATISTICS as u64 {
        // A film or a disk image is known by its beginning, so the rest is not read.
        file.by_ref().take(SAMPLE as u64).read_to_end(&mut bytes)?;
        decode(bytes.clone(), None).ok_or(No::Binary)?;
    }
    // With room for all of it: growing would take twice the memory.
    bytes.try_reserve_exact(size as usize + 1).map_err(Error::from)?;
    file.take(limit.saturating_add(1) - bytes.len() as u64).read_to_end(&mut bytes)?;
    let size = bytes.len() as u64;
    // It may have grown since.
    if size > limit { Err(No::Large(size)) } else { decode(bytes, older).ok_or(No::Binary) }
}

/// The text in the bytes, `None` when they are no text. Line ends become `\n`, as in the editor.
pub(super) fn decode(bytes: Vec<u8>, older: Option<&Older>) -> Option<String> {
    let (encoding, mark) = match Encoding::for_bom(&bytes) {
        Some((encoding, mark)) => (with_mark(encoding, bytes.get(mark..SAMPLE).or(bytes.get(mark..))?)?, mark),
        None => (without_mark(&bytes)?, 0),
    };
    if mark == 0
        && ![UTF_8, UTF_16LE, UTF_16BE].contains(&encoding)
        && let Some(text) = older.and_then(|older| (older.0)(&bytes))
    {
        return Some(text);
    }
    let mut bytes =
        if encoding == UTF_8 && mark == 0 { bytes } else { encoding.decode_without_bom_handling(bytes.get(mark..)?).0.into_owned().into_bytes() };
    // In place: the file can be large.
    if bytes.contains(&b'\r') {
        let mut last = 0;
        bytes.retain_mut(|byte| {
            let is_second = last == b'\r' && *byte == b'\n';
            last = *byte;
            if *byte == b'\r' {
                *byte = b'\n';
            }
            !is_second
        });
    }
    Some(String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

fn with_mark(encoding: &'static Encoding, sample: &[u8]) -> Option<&'static Encoding> {
    let binary = if encoding == UTF_8 { is_binary(sample) } else { Utf16::read(sample, encoding == UTF_16LE).is_binary(sample) };
    (!binary).then_some(encoding)
}

fn without_mark(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = bytes.get(..SAMPLE).unwrap_or(bytes);
    if sample.contains(&0) {
        return utf16(bytes.len(), sample);
    }
    if is_binary(sample) {
        None
    } else if std::str::from_utf8(bytes).is_ok() {
        Some(UTF_8)
    } else {
        Some(by_letters(bytes))
    }
}

/// Control codes that text has no use for: not the tab, the line breaks, the form feed and the escape.
fn is_odd(code: u32) -> bool {
    matches!(code, 0..=8 | 0x0E..=0x1A | 0x1C..=0x1F | 0x7F)
}

/// Any zero byte, or more than two odd control codes that are more than one byte in twenty.
fn is_binary(sample: &[u8]) -> bool {
    let odd = sample.iter().filter(|b| is_odd(u32::from(**b))).count();
    sample.contains(&0) || odd > 2 && odd * 20 > sample.len()
}

/// UTF-16 without a mark gives itself away by zeros in the high byte of many characters, at least one
/// in ten, and fewer in the low byte.
fn utf16(length: usize, sample: &[u8]) -> Option<&'static Encoding> {
    if length < 4 || !length.is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = sample.as_chunks::<2>();
    let even = pairs.iter().filter(|[a, _]| *a == 0).count();
    let odd = pairs.iter().filter(|[_, b]| *b == 0).count();
    if odd.max(even) * 10 < pairs.len() || odd == even {
        return None;
    }
    let little = odd > even;
    let read = Utf16::read(sample, little);
    (!read.broken && !read.is_binary(sample)).then_some(if little { UTF_16LE } else { UTF_16BE })
}

/// What a sample holds when it is read as UTF-16.
#[derive(Default)]
struct Utf16 {
    /// Characters no text has.
    impossible: bool,
    /// Half a surrogate pair, not counting one cut by the end of the sample.
    broken: bool,
    odd: usize,
}

impl Utf16 {
    fn read(sample: &[u8], little: bool) -> Utf16 {
        let (pairs, _) = sample.as_chunks::<2>();
        let units = pairs.iter().map(|pair| if little { u16::from_le_bytes(*pair) } else { u16::from_be_bytes(*pair) });
        let mut out = Utf16::default();
        let mut units_read = 0;
        for c in char::decode_utf16(units) {
            units_read += c.as_ref().map_or(1, |c| c.len_utf16());
            match c {
                Ok(c) => {
                    out.impossible |= matches!(c, '\0' | '\u{FFFE}' | '\u{FFFF}');
                    out.odd += usize::from(is_odd(u32::from(c)));
                }
                Err(_) => out.broken |= units_read < pairs.len(),
            }
        }
        out
    }

    fn is_binary(&self, sample: &[u8]) -> bool {
        self.impossible || self.odd > 2 && self.odd * 40 > sample.len()
    }
}

/// An older encoding, by how often its letters follow each other. Windows-1252 reads every byte, so it
/// is the answer when the guess turns out to be wrong.
fn by_letters(bytes: &[u8]) -> &'static Encoding {
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    let start = bytes.iter().position(|b| !b.is_ascii()).unwrap_or(0).saturating_sub(16);
    let rest = bytes.get(start..).unwrap_or_default();
    let part = rest.get(..STATISTICS).unwrap_or(rest);
    detector.feed(part, part.len() == rest.len());
    let guess = detector.guess(None, Utf8Detection::Deny);
    if guess.decode_without_bom_handling_and_without_replacement(bytes).is_some() { guess } else { WINDOWS_1252 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: Vec<u8>) -> Option<String> {
        super::decode(bytes, None)
    }

    fn read(path: &Path, limit: u64) -> Result<String, No> {
        super::read(path, limit, None)
    }

    fn utf16(text: &str, big: bool) -> Vec<u8> {
        let bytes = |unit: u16| if big { unit.to_be_bytes() } else { unit.to_le_bytes() };
        std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(bytes).collect()
    }

    #[test]
    fn unicode_files_are_read_with_and_without_a_mark() {
        let text = "é漢😀\nx";
        assert_eq!(decode(text.into()).as_deref(), Some(text));
        assert_eq!(decode(format!("\u{FEFF}{text}").into()).as_deref(), Some(text));
        assert_eq!(decode(utf16(text, false)).as_deref(), Some(text));
        assert_eq!(decode(utf16(text, true)).as_deref(), Some(text));
        assert_eq!(decode(Vec::new()).as_deref(), Some(""));
    }

    #[test]
    fn older_encodings_are_told_by_their_letters() {
        let russian = "\u{421}\u{44a}\u{435}\u{448}\u{44c} \u{435}\u{449}\u{451} \u{44d}\u{442}\u{438}\u{445} \u{43c}\u{44f}\u{433}\u{43a}\u{438}\u{445} \u{444}\u{440}\u{430}\u{43d}\u{446}\u{443}\u{437}\u{441}\u{43a}\u{438}\u{445} \u{431}\u{443}\u{43b}\u{43e}\u{43a}, \u{434}\u{430} \u{432}\u{44b}\u{43f}\u{435}\u{439} \u{447}\u{430}\u{44e}.";
        let german = "Grüße aus München – schöne Straße";
        for (name, text) in [("windows-1251", russian), ("koi8-u", russian), ("shift_jis", "これは日本語の文章です。"), ("windows-1252", german)]
        {
            let encoding = Encoding::for_label(name.as_bytes()).unwrap();
            assert_eq!(decode(encoding.encode(text).0.into_owned()).as_deref(), Some(text), "{name}");
        }
        assert_eq!(decode(b"caf\xE9 \x80".to_vec()).as_deref(), Some("café €"));
    }

    #[test]
    fn the_encoding_of_the_settings_is_only_for_what_is_not_unicode() {
        let older = Older(std::sync::Arc::new(|bytes| (!bytes.contains(&0xFF)).then(|| format!("{} bytes", bytes.len()))));
        let read = |bytes: &[u8]| super::decode(bytes.to_vec(), Some(&older)).unwrap();
        assert_eq!(read(b"gr\x94\xe1e"), "5 bytes");
        assert_eq!(read("größe".as_bytes()), "größe");
        assert_eq!(read(b"caf\xE9 \xFF"), "café ÿ", "not when they do not fit");
    }

    #[test]
    fn utf16_without_a_mark_is_told_by_its_zeros() {
        for text in [
            "hello world\n",
            "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{43c}\u{438}\u{440}! \u{41a}\u{430}\u{43a} \u{434}\u{435}\u{43b}\u{430}?",
            "日本語と ASCII text 123 の",
            &format!("a{}", "😀 a".repeat(4_000)),
        ] {
            for big in [false, true] {
                assert_eq!(decode(utf16(text, big).split_off(2)).as_deref(), Some(text));
            }
        }
    }

    #[test]
    fn half_a_character_is_no_utf16_unless_the_sample_ends_there() {
        let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
        let bytes = |units: &[u16]| -> Vec<u8> { units.iter().flat_map(|unit| unit.to_le_bytes()).collect() };
        let half = [units("hello "), vec![0xD83D], units("world")].concat();
        assert_eq!(decode(bytes(&half)), None);
        let cut = "a".repeat(SAMPLE / 2 - 1) + "😀 b";
        assert_eq!(decode(bytes(&units(&cut))), Some(cut));
    }

    #[test]
    fn line_ends_become_single_characters() {
        assert_eq!(decode(b"a\r\nb\rc\n".to_vec()).as_deref(), Some("a\nb\nc\n"));
        assert_eq!(decode(b"\n\r\r\n\r\n\n\r".to_vec()).as_deref(), Some("\n\n\n\n\n\n"));
        assert_eq!(decode(utf16("\u{e9}\r\nb\r", true)).as_deref(), Some("\u{e9}\nb\n"));
    }

    #[test]
    fn what_is_no_text_is_binary() {
        let binary: [&[u8]; 8] = [
            b"abc\0def",
            b"\0",
            b"\0\0\0\0",
            &[0xFF, 0xD8, 0xFF, 0, 1],
            b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR",
            b"\x01\x02\x03 and text",
            b"\xFF\xFEa\0\0\0",
            b"\xEF\xBB\xBFa\0b",
        ];
        for bytes in binary {
            assert_eq!(decode(bytes.to_vec()), None, "{bytes:?}");
        }
        assert!(decode(b"\x1B[31mred\x1B[0m \x0C \x07".to_vec()).is_some(), "colours and a bell are still text");
        let mut late = b"text ".repeat(2_000);
        late.push(0);
        assert!(decode(late).is_some(), "only the start decides");
    }

    #[test]
    fn a_file_without_a_text_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, "12345").unwrap();
        assert_eq!(read(&path, 5).as_deref(), Ok("12345"));
        assert_eq!(read(&path, u64::MAX).as_deref(), Ok("12345"));
        let mut left_out = LeftOut::default();
        let mut no = |path: &Path, limit| {
            let why = read(path, limit).unwrap_err();
            why.count(&mut left_out);
            why
        };
        assert_eq!(no(&path, 4), No::Large(5));
        assert_eq!(no(&dir.path().join("missing"), 9), No::Unreadable);
        for more in [0, 2_000_000] {
            std::fs::write(&path, format!("1\0{}", "2".repeat(more))).unwrap();
            assert_eq!(no(&path, 9_000_000), No::Binary, "{more}");
        }
        assert_eq!(left_out, LeftOut { large: 1, not_text: 2, unreadable: 1, excluded: 0 });
    }
}
