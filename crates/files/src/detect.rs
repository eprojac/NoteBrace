//! Guessing the encoding of a file, and whether it is text at all.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};

use crate::Encoding;

/// How much of the start of a file decides whether it is binary.
pub(crate) const SAMPLE: usize = 8 * 1024;
/// How much of a file, from its first byte that is not ASCII, the language statistics look at.
const STATISTICS: usize = 1024 * 1024;

pub(crate) struct Guess {
    pub encoding: Encoding,
    pub binary: bool,
}

/// The encoding of `bytes`: by its byte order mark, else UTF-8 when it is valid, else UTF-16 by
/// its pattern of zero bytes, else by the statistics of its letters.
pub(crate) fn detect(bytes: &[u8]) -> Guess {
    let sample = bytes.get(..SAMPLE).unwrap_or(bytes);
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return Guess { encoding: Encoding::UTF8_BOM, binary: looks_binary(sample) };
    }
    for (mark, encoding, little) in [(b"\xFF\xFE", Encoding::UTF16_LE, true), (b"\xFE\xFF", Encoding::UTF16_BE, false)] {
        if let Some(body) = sample.strip_prefix(mark) {
            return Guess { encoding, binary: Oddities::of(body, little).look_binary(body) };
        }
    }
    if !sample.contains(&0) {
        let binary = looks_binary(sample);
        if is_utf8(bytes) {
            return Guess { encoding: Encoding::UTF8, binary };
        }
        return Guess { encoding: if binary { Encoding::WINDOWS_1252 } else { by_statistics(bytes) }, binary };
    }
    if let Some(encoding) = utf16_without_mark(bytes, sample) {
        return Guess { encoding, binary: false };
    }
    Guess { encoding: if is_utf8(bytes) { Encoding::UTF8 } else { Encoding::WINDOWS_1252 }, binary: true }
}

fn is_utf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok()
}

/// Control codes text does not use: all but tab, the line breaks, form feed and escape (terminal
/// colours in logs).
fn is_odd_control(code: u32) -> bool {
    matches!(code, 0..=8 | 0x0E..=0x1A | 0x1C..=0x1F | 0x7F)
}

/// A zero byte, or more than one byte in twenty a control code. Up to two control codes pass, so a
/// short text with a stray one is still text.
fn looks_binary(sample: &[u8]) -> bool {
    let odd = sample.iter().filter(|b| is_odd_control(u32::from(**b))).count();
    sample.contains(&0) || (odd > 2 && odd * 20 > sample.len())
}

/// UTF-16 without a byte order mark: text with spaces, digits or Latin letters has a zero in the
/// high byte of many characters. In the low byte a zero is rarer, though a few common characters
/// have one (`一`, `Ā`, some emoji).
fn utf16_without_mark(bytes: &[u8], sample: &[u8]) -> Option<Encoding> {
    if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = sample.as_chunks::<2>();
    let first = pairs.iter().filter(|[a, _]| *a == 0).count();
    let second = pairs.iter().filter(|[_, b]| *b == 0).count();
    let matches = |high: usize, low: usize| high > low && high * 10 >= pairs.len();
    let (encoding, little) = if matches(second, first) {
        (Encoding::UTF16_LE_NO_BOM, true)
    } else if matches(first, second) {
        (Encoding::UTF16_BE_NO_BOM, false)
    } else {
        return None;
    };
    let odd = Oddities::of(sample, little);
    (odd.broken == 0 && !odd.look_binary(sample)).then_some(encoding)
}

/// What a sample read as UTF-16 holds besides letters.
#[derive(Default)]
struct Oddities {
    /// Zero characters and the two code points no text uses, `U+FFFE` and `U+FFFF`.
    impossible: usize,
    /// Halves of surrogate pairs.
    broken: usize,
    controls: usize,
}

impl Oddities {
    fn of(sample: &[u8], little: bool) -> Oddities {
        let (pairs, _) = sample.as_chunks::<2>();
        let units = pairs.iter().map(|pair| if little { u16::from_le_bytes(*pair) } else { u16::from_be_bytes(*pair) });
        let mut odd = Oddities::default();
        let mut read = 0usize;
        for unit in char::decode_utf16(units) {
            match unit {
                Ok(c) => {
                    read += c.len_utf16();
                    odd.impossible += usize::from(matches!(c, '\0' | '\u{FFFE}' | '\u{FFFF}'));
                    odd.controls += usize::from(is_odd_control(u32::from(c)));
                }
                Err(_) => {
                    read += 1;
                    // The sample may end in the middle of a pair.
                    odd.broken += usize::from(read < pairs.len());
                }
            }
        }
        odd
    }

    /// Too many control codes for text, as in [`looks_binary`], or a character text never has.
    fn look_binary(&self, sample: &[u8]) -> bool {
        self.impossible > 0 || (self.controls > 2 && self.controls * 40 > sample.len())
    }
}

/// What the statistics of the letters say. Windows 1252, which can read anything, when the guess
/// turns out to be wrong.
fn by_statistics(bytes: &[u8]) -> Encoding {
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    // A few characters before the first letter that is not ASCII are context for it.
    let start = bytes.iter().position(|b| !b.is_ascii()).unwrap_or(0).saturating_sub(16);
    let rest = bytes.get(start..).unwrap_or_default();
    let part = rest.get(..STATISTICS).unwrap_or(rest);
    detector.feed(part, part.len() == rest.len());
    let guess = detector.guess(None, Utf8Detection::Deny);
    if guess.decode_without_bom_handling_and_without_replacement(bytes).is_none() {
        return Encoding::WINDOWS_1252;
    }
    // The decoder is the same, but only the larger one can write every code it reads.
    let guess = if guess == encoding_rs::GBK && has_four_byte_codes(bytes) { encoding_rs::GB18030 } else { guess };
    Encoding::from_web(guess).unwrap_or(Encoding::WINDOWS_1252)
}

/// Whether text in a Chinese encoding has codes of four bytes, which GB 18030 added to GBK: the
/// second byte is a digit.
fn has_four_byte_codes(bytes: &[u8]) -> bool {
    let mut bytes = bytes.iter();
    while let Some(byte) = bytes.next() {
        if *byte > 0x80 && bytes.next().is_some_and(u8::is_ascii_digit) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(bytes: &[u8]) -> (&'static str, bool) {
        let Guess { encoding, binary } = detect(bytes);
        (encoding.name(), binary)
    }

    fn written(name: &str, text: &str) -> Vec<u8> {
        Encoding::by_name(name).unwrap().encode(text).unwrap().into_owned()
    }

    #[test]
    fn plain_and_empty_files_are_utf8() {
        assert_eq!(guess(b""), ("UTF-8", false));
        assert_eq!(guess(b"fn main() {}\n"), ("UTF-8", false));
        assert_eq!(guess("日本語 👩‍💻 e\u{301}".as_bytes()), ("UTF-8", false));
    }

    #[test]
    fn a_byte_order_mark_decides() {
        assert_eq!(guess(b"\xEF\xBB\xBFabc"), ("UTF-8 with BOM", false));
        assert_eq!(guess(b"\xFF\xFEa\0b\0"), ("UTF-16 LE", false));
        assert_eq!(guess(b"\xFE\xFF\0a\0b"), ("UTF-16 BE", false));
        assert_eq!(guess(b"\xFF\xFE"), ("UTF-16 LE", false));
        // Chinese text has no zero bytes; the mark is enough.
        assert_eq!(guess(&written("UTF-16 LE", "漢字漢字")), ("UTF-16 LE", false));
    }

    #[test]
    fn utf16_without_a_mark_is_told_by_its_zero_bytes() {
        for text in [
            "hello world\r\n",
            "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{43c}\u{438}\u{440}! \u{41a}\u{430}\u{43a} \u{434}\u{435}\u{43b}\u{430}?",
            "x = 1;",
            "日本語と ASCII text 123 の",
            "一二三 x 一",
        ] {
            assert_eq!(guess(&written("UTF-16 LE without BOM", text)), ("UTF-16 LE without BOM", false), "{text}");
            assert_eq!(guess(&written("UTF-16 BE without BOM", text)), ("UTF-16 BE without BOM", false), "{text}");
        }
        // Half a pair is an error, but not when the end of the sample cut it.
        let whole = written("UTF-16 LE without BOM", "a b 😀 c d");
        assert_eq!(guess(&whole).0, "UTF-16 LE without BOM");
        assert!(detect(&[&whole[..10], &whole[12..]].concat()).binary);
        for start in ["a", "aa", "aaa", "aaaa"] {
            let long = format!("{start}{}", "😀 a".repeat(4000));
            assert_eq!(guess(&written("UTF-16 LE without BOM", &long)), ("UTF-16 LE without BOM", false), "{start}");
        }
    }

    #[test]
    fn old_encodings_are_told_by_their_letters() {
        let russian = "\u{421}\u{44a}\u{435}\u{448}\u{44c} \u{435}\u{449}\u{451} \u{44d}\u{442}\u{438}\u{445} \u{43c}\u{44f}\u{433}\u{43a}\u{438}\u{445} \u{444}\u{440}\u{430}\u{43d}\u{446}\u{443}\u{437}\u{441}\u{43a}\u{438}\u{445} \u{431}\u{443}\u{43b}\u{43e}\u{43a}, \u{434}\u{430} \u{432}\u{44b}\u{43f}\u{435}\u{439} \u{447}\u{430}\u{44e}.";
        assert_eq!(guess(&written("windows-1251", russian)), ("Cyrillic (Windows 1251)", false));
        assert_eq!(guess(&written("koi8-u", russian)), ("Cyrillic (KOI8-U)", false));
        assert_eq!(guess(&written("shift_jis", "これは日本語の文章です。カタカナも。")), ("Japanese (Shift JIS)", false));
        assert_eq!(guess(&written("euc-kr", "안녕하세요, 반갑습니다.")), ("Korean (EUC-KR)", false));
        let chinese = "人人生而自由，在尊严和权利上一律平等。";
        assert_eq!(guess(&written("gbk", chinese)), ("Simplified Chinese (GBK)", false));
        assert_eq!(guess(&written("gb18030", &format!("{chinese}😀"))), ("Simplified Chinese (GB 18030)", false));
        assert_eq!(guess(&written("windows-1252", "Grüße aus München – schöne Straße")), ("Western (Windows 1252)", false));
    }

    #[test]
    fn letters_far_into_a_long_file_still_count() {
        let mut text = "plain ascii line\n".repeat(200_000);
        text.push_str("\u{421}\u{44a}\u{435}\u{448}\u{44c} \u{435}\u{449}\u{451} \u{44d}\u{442}\u{438}\u{445} \u{43c}\u{44f}\u{433}\u{43a}\u{438}\u{445} \u{444}\u{440}\u{430}\u{43d}\u{446}\u{443}\u{437}\u{441}\u{43a}\u{438}\u{445} \u{431}\u{443}\u{43b}\u{43e}\u{43a}, \u{434}\u{430} \u{432}\u{44b}\u{43f}\u{435}\u{439} \u{447}\u{430}\u{44e}.");
        assert_eq!(guess(&written("windows-1251", &text)), ("Cyrillic (Windows 1251)", false));
    }

    #[test]
    fn a_wrong_guess_falls_back_to_windows_1252() {
        // Looks like Russian for longer than the statistics look, then has a byte no guess can read.
        let mut bytes = written("shift_jis", &"これは日本語の文章です。".repeat(60_000));
        assert!(bytes.len() > STATISTICS);
        bytes.extend_from_slice(b"\xFF\xFF");
        assert_eq!(guess(&bytes), ("Western (Windows 1252)", false));
    }

    #[test]
    fn zero_bytes_and_many_control_codes_are_binary() {
        assert!(detect(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x03\0\x3e\0").binary);
        assert!(detect(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\0").binary);
        assert!(detect(b"a\0b").binary);
        assert!(detect(&(1..=255).cycle().take(5000).map(|b: u8| b ^ 0x55).collect::<Vec<u8>>()).binary);
        assert!(detect(b"\x01\x02\x03\x04text").binary);
        // 16-bit numbers are not UTF-16 text.
        let numbers: Vec<u8> = (0..600u16).flat_map(u16::to_le_bytes).collect();
        assert!(detect(&numbers).binary);
        // Nor is a file that happens to start with the mark.
        assert!(detect(b"\xFF\xFE\0\0\x01\0\0\0").binary);
    }

    #[test]
    fn logs_with_colours_and_a_stray_control_code_are_text() {
        assert_eq!(guess(b"\x1b[31merror\x1b[0m: no\n"), ("UTF-8", false));
        assert_eq!(guess(b"a\x01b"), ("UTF-8", false));
        assert_eq!(guess(b"page\x0cbreak"), ("UTF-8", false));
        // A zero byte after the sample does not make a text file binary.
        let mut late = b"text ".repeat(2000);
        late.push(0);
        assert_eq!(guess(&late), ("UTF-8", false));
    }
}
