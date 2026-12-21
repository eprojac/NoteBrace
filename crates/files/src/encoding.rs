//! The encodings a file can be read and written in.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::FileError;

/// A character encoding, with or without a byte order mark. Stored in JSON by its name.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Encoding(/* the index in `TABLE` */ u8);

/// How an encoding's bytes become text.
enum Codec {
    Utf8 {
        bom: bool,
    },
    Utf16 {
        little: bool,
        bom: bool,
    },
    /// An encoding of the WHATWG Encoding Standard.
    Web(&'static encoding_rs::Encoding),
    /// Every byte is the character with that number, so any file survives a round trip.
    Latin1,
    /// A DOS code page: ASCII and a table of 128 characters.
    Dos(u16),
}

const COUNT: usize = 44;

/// Every encoding by its name, Unicode first, then by region. The first six are the constants of [`Encoding`].
static TABLE: [(&str, Codec); COUNT] = [
    ("UTF-8", Codec::Utf8 { bom: false }),
    ("UTF-8 with BOM", Codec::Utf8 { bom: true }),
    ("UTF-16 LE", Codec::Utf16 { little: true, bom: true }),
    ("UTF-16 BE", Codec::Utf16 { little: false, bom: true }),
    ("UTF-16 LE without BOM", Codec::Utf16 { little: true, bom: false }),
    ("UTF-16 BE without BOM", Codec::Utf16 { little: false, bom: false }),
    ("Western (Windows 1252)", Codec::Web(&encoding_rs::WINDOWS_1252_INIT)),
    ("Western (ISO 8859-1)", Codec::Latin1),
    ("Western (ISO 8859-15)", Codec::Web(&encoding_rs::ISO_8859_15_INIT)),
    ("Western (Mac Roman)", Codec::Web(&encoding_rs::MACINTOSH_INIT)),
    ("Western (DOS 437)", Codec::Dos(437)),
    ("Western (DOS 850)", Codec::Dos(850)),
    ("Central European (Windows 1250)", Codec::Web(&encoding_rs::WINDOWS_1250_INIT)),
    ("Central European (ISO 8859-2)", Codec::Web(&encoding_rs::ISO_8859_2_INIT)),
    ("Central European (DOS 852)", Codec::Dos(852)),
    ("South European (ISO 8859-3)", Codec::Web(&encoding_rs::ISO_8859_3_INIT)),
    ("Baltic (Windows 1257)", Codec::Web(&encoding_rs::WINDOWS_1257_INIT)),
    ("Baltic (ISO 8859-4)", Codec::Web(&encoding_rs::ISO_8859_4_INIT)),
    ("Baltic (ISO 8859-13)", Codec::Web(&encoding_rs::ISO_8859_13_INIT)),
    ("Nordic (ISO 8859-10)", Codec::Web(&encoding_rs::ISO_8859_10_INIT)),
    ("Celtic (ISO 8859-14)", Codec::Web(&encoding_rs::ISO_8859_14_INIT)),
    ("Romanian (ISO 8859-16)", Codec::Web(&encoding_rs::ISO_8859_16_INIT)),
    ("Cyrillic (Windows 1251)", Codec::Web(&encoding_rs::WINDOWS_1251_INIT)),
    ("Cyrillic (ISO 8859-5)", Codec::Web(&encoding_rs::ISO_8859_5_INIT)),
    ("Cyrillic (KOI8-R)", Codec::Web(&encoding_rs::KOI8_R_INIT)),
    ("Cyrillic (KOI8-U)", Codec::Web(&encoding_rs::KOI8_U_INIT)),
    ("Cyrillic (DOS 866)", Codec::Web(&encoding_rs::IBM866_INIT)),
    ("Cyrillic (Mac)", Codec::Web(&encoding_rs::X_MAC_CYRILLIC_INIT)),
    ("Greek (Windows 1253)", Codec::Web(&encoding_rs::WINDOWS_1253_INIT)),
    ("Greek (ISO 8859-7)", Codec::Web(&encoding_rs::ISO_8859_7_INIT)),
    ("Turkish (Windows 1254)", Codec::Web(&encoding_rs::WINDOWS_1254_INIT)),
    ("Hebrew (Windows 1255)", Codec::Web(&encoding_rs::WINDOWS_1255_INIT)),
    ("Hebrew (ISO 8859-8)", Codec::Web(&encoding_rs::ISO_8859_8_INIT)),
    ("Arabic (Windows 1256)", Codec::Web(&encoding_rs::WINDOWS_1256_INIT)),
    ("Arabic (ISO 8859-6)", Codec::Web(&encoding_rs::ISO_8859_6_INIT)),
    ("Vietnamese (Windows 1258)", Codec::Web(&encoding_rs::WINDOWS_1258_INIT)),
    ("Thai (Windows 874)", Codec::Web(&encoding_rs::WINDOWS_874_INIT)),
    ("Simplified Chinese (GBK)", Codec::Web(&encoding_rs::GBK_INIT)),
    ("Simplified Chinese (GB 18030)", Codec::Web(&encoding_rs::GB18030_INIT)),
    ("Traditional Chinese (Big5)", Codec::Web(&encoding_rs::BIG5_INIT)),
    ("Japanese (Shift JIS)", Codec::Web(&encoding_rs::SHIFT_JIS_INIT)),
    ("Japanese (EUC-JP)", Codec::Web(&encoding_rs::EUC_JP_INIT)),
    ("Japanese (ISO-2022-JP)", Codec::Web(&encoding_rs::ISO_2022_JP_INIT)),
    ("Korean (EUC-KR)", Codec::Web(&encoding_rs::EUC_KR_INIT)),
];

#[allow(clippy::indexing_slicing, reason = "worked out by the compiler, which would refuse an index out of range")]
static ALL: [Encoding; COUNT] = {
    let mut all = [const { Encoding(0) }; COUNT];
    let mut i = 0;
    while i < COUNT {
        all[i] = Encoding(i as u8);
        i += 1;
    }
    all
};

/// Labels the Encoding Standard does not know, or gives to another encoding.
const ALIASES: &[(&str, &str)] = &[
    ("utf8 bom", "UTF-8 with BOM"),
    ("utf-8-sig", "UTF-8 with BOM"),
    ("utf-16le with bom", "UTF-16 LE"),
    ("utf-16be with bom", "UTF-16 BE"),
    ("latin1", "Western (ISO 8859-1)"),
    ("latin-1", "Western (ISO 8859-1)"),
    ("iso-8859-1", "Western (ISO 8859-1)"),
    ("iso8859-1", "Western (ISO 8859-1)"),
    ("cp437", "Western (DOS 437)"),
    ("ibm437", "Western (DOS 437)"),
    ("cp850", "Western (DOS 850)"),
    ("ibm850", "Western (DOS 850)"),
    ("cp852", "Central European (DOS 852)"),
    ("ibm852", "Central European (DOS 852)"),
    ("cp932", "Japanese (Shift JIS)"),
    ("cp936", "Simplified Chinese (GBK)"),
    ("cp949", "Korean (EUC-KR)"),
    ("cp950", "Traditional Chinese (Big5)"),
];

impl Encoding {
    /// UTF-8 without a byte order mark.
    pub const UTF8: Encoding = Encoding(0);
    /// UTF-8 with a byte order mark.
    pub const UTF8_BOM: Encoding = Encoding(1);
    /// Little-endian UTF-16 with a byte order mark.
    pub const UTF16_LE: Encoding = Encoding(2);
    /// Big-endian UTF-16 with a byte order mark.
    pub const UTF16_BE: Encoding = Encoding(3);
    /// Little-endian UTF-16 without a byte order mark.
    pub const UTF16_LE_NO_BOM: Encoding = Encoding(4);
    /// Big-endian UTF-16 without a byte order mark.
    pub const UTF16_BE_NO_BOM: Encoding = Encoding(5);
    /// Windows code page 1252, which gives every byte a character: the last resort for a file in
    /// an unknown encoding.
    pub const WINDOWS_1252: Encoding = Encoding(6);

    /// The name shown in menus and stored in settings.
    pub fn name(&self) -> &'static str {
        self.entry().map_or("UTF-8", |(name, _)| name)
    }

    /// The encoding with this name, in any letter case. The usual labels work too: `utf8`,
    /// `windows-1251`, `cp1251`, `latin1`, `shift_jis`, `koi8-r`, `cp437`.
    pub fn by_name(name: &str) -> Option<Encoding> {
        let name = name.trim();
        let named = |name: &str| ALL.iter().find(|e| e.name().eq_ignore_ascii_case(name)).cloned();
        named(name)
            .or_else(|| ALIASES.iter().find(|(alias, _)| alias.eq_ignore_ascii_case(name)).and_then(|(_, target)| named(target)))
            .or_else(|| encoding_rs::Encoding::for_label(name.as_bytes()).and_then(Encoding::from_web))
    }

    /// Every encoding, in menu order: Unicode first, then by region.
    pub fn all() -> &'static [Encoding] {
        &ALL
    }

    /// Whether a byte order mark starts a file in this encoding.
    pub fn has_bom(&self) -> bool {
        !self.bom().is_empty()
    }

    /// The encoding the Encoding Standard calls `web`.
    pub(crate) fn from_web(web: &'static encoding_rs::Encoding) -> Option<Encoding> {
        if web == encoding_rs::UTF_8 {
            return Some(Encoding::UTF8);
        } else if web == encoding_rs::UTF_16LE {
            return Some(Encoding::UTF16_LE);
        } else if web == encoding_rs::UTF_16BE {
            return Some(Encoding::UTF16_BE);
        }
        // The two Hebrew encodings have the same bytes and differ only in the order lines are shown in.
        let web = if web == encoding_rs::ISO_8859_8_I { encoding_rs::ISO_8859_8 } else { web };
        ALL.iter().find(|e| matches!(e.codec(), Codec::Web(own) if *own == web)).cloned()
    }

    fn entry(&self) -> Option<&'static (&'static str, Codec)> {
        TABLE.get(usize::from(self.0))
    }

    fn codec(&self) -> &'static Codec {
        self.entry().map_or(&Codec::Utf8 { bom: false }, |(_, codec)| codec)
    }

    /// The byte order mark this encoding writes; empty without one.
    fn bom(&self) -> &'static [u8] {
        match self.codec() {
            Codec::Utf8 { bom: true } => b"\xEF\xBB\xBF",
            Codec::Utf16 { little: true, bom: true } => b"\xFF\xFE",
            Codec::Utf16 { little: false, bom: true } => b"\xFE\xFF",
            _ => b"",
        }
    }

    /// `bytes` as text without a byte order mark, whether something could not be read and became
    /// `U+FFFD`, and this encoding with the byte order mark as the file has it, so that writing the
    /// text back neither adds nor drops one.
    pub(crate) fn decode(&self, bytes: Vec<u8>) -> (String, bool, Encoding) {
        let with_bom = match self.codec() {
            Codec::Utf8 { .. } => Encoding::UTF8_BOM,
            Codec::Utf16 { little: true, .. } => Encoding::UTF16_LE,
            Codec::Utf16 { little: false, .. } => Encoding::UTF16_BE,
            _ => self.clone(),
        };
        let marked = with_bom.has_bom() && bytes.starts_with(with_bom.bom());
        let body = bytes.get(if marked { with_bom.bom().len() } else { 0 }..).unwrap_or_default();
        let as_found = |without: Encoding| if marked { with_bom.clone() } else { without };
        let web = |web: &'static encoding_rs::Encoding| {
            let (text, lossy) = web.decode_without_bom_handling(body);
            (text.into_owned(), lossy)
        };
        match self.codec() {
            Codec::Utf8 { .. } => {
                let found = as_found(Encoding::UTF8);
                let (text, lossy) = if marked { utf8(body.to_vec()) } else { utf8(bytes) };
                (text, lossy, found)
            }
            Codec::Utf16 { little, .. } => {
                let (text, lossy) = web(if *little { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE });
                (text, lossy, as_found(if *little { Encoding::UTF16_LE_NO_BOM } else { Encoding::UTF16_BE_NO_BOM }))
            }
            Codec::Web(encoding) => {
                let (text, lossy) = web(encoding);
                (text, lossy, self.clone())
            }
            Codec::Latin1 => (body.iter().map(|&b| char::from(b)).collect(), false, self.clone()),
            Codec::Dos(page) => {
                let text: String = body.iter().map(|&b| dos_char(*page, b)).collect();
                let lossy = text.contains(char::REPLACEMENT_CHARACTER);
                (text, lossy, self.clone())
            }
        }
    }

    /// `text` in this encoding, with its byte order mark. A character without a code is an error,
    /// and so is one the encoding would silently turn into another.
    pub(crate) fn encode<'a>(&self, text: &'a str) -> Result<Cow<'a, [u8]>, FileError> {
        let refuse = |character: char| FileError::CannotEncode { character, encoding: self.name().to_owned() };
        match self.codec() {
            Codec::Utf8 { bom: false } => Ok(Cow::Borrowed(text.as_bytes())),
            Codec::Utf8 { bom: true } => Ok(Cow::Owned([self.bom(), text.as_bytes()].concat())),
            Codec::Utf16 { little, .. } => {
                let mut out = Vec::with_capacity(text.len().saturating_mul(2).saturating_add(2));
                out.extend_from_slice(self.bom());
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&if *little { unit.to_le_bytes() } else { unit.to_be_bytes() });
                }
                Ok(Cow::Owned(out))
            }
            Codec::Web(web) => encode_web(web, text).map_err(refuse),
            _ if text.is_ascii() => Ok(Cow::Borrowed(text.as_bytes())),
            Codec::Latin1 => text.chars().map(|c| u8::try_from(c).map_err(|_| refuse(c))).collect::<Result<_, _>>().map(Cow::Owned),
            Codec::Dos(page) => encode_dos(*page, text).map(Cow::Owned).map_err(refuse),
        }
    }
}

impl std::fmt::Debug for Encoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Encoding({})", self.name())
    }
}

impl std::fmt::Display for Encoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.name())
    }
}

impl Default for Encoding {
    fn default() -> Self {
        Encoding::UTF8
    }
}

impl Serialize for Encoding {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Encoding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Encoding::by_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown encoding `{name}`")))
    }
}

fn utf8(bytes: Vec<u8>) -> (String, bool) {
    match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    }
}

/// One byte of a DOS code page. Control codes stay control codes: this is text, not a screen.
fn dos_char(page: u16, byte: u8) -> char {
    if byte < 0x80 {
        return char::from(byte);
    }
    craft_codepage::dos_upper(page).and_then(|upper| upper.get(usize::from(byte - 0x80))).copied().unwrap_or(char::REPLACEMENT_CHARACTER)
}

fn encode_dos(page: u16, text: &str) -> Result<Vec<u8>, char> {
    let mut codes: Vec<(char, u8)> = (0x80..=0xFF).map(|b| (dos_char(page, b), b)).filter(|(c, _)| *c != char::REPLACEMENT_CHARACTER).collect();
    codes.sort_unstable();
    text.chars()
        .map(|c| match u8::try_from(c) {
            Ok(b) if b.is_ascii() => Ok(b),
            _ => codes.binary_search_by_key(&c, |(own, _)| *own).ok().and_then(|i| codes.get(i)).map(|(_, b)| *b).ok_or(c),
        })
        .collect()
}

/// The codes the Encoding Standard reads but does not write: the Hong Kong characters in Big5 and
/// the second character set of EUC-JP. Without them a file that has any could not be saved.
fn codes_only_read() -> &'static HashMap<(&'static str, char), Vec<u8>> {
    static CODES: OnceLock<HashMap<(&'static str, char), Vec<u8>>> = OnceLock::new();
    CODES.get_or_init(|| {
        let mut codes = HashMap::new();
        for (web, start) in [(encoding_rs::BIG5, &b""[..]), (encoding_rs::EUC_JP, b"\x8F")] {
            for code in (0x81..=0xFEu8).flat_map(|lead| (0x40..=0xFEu8).map(move |trail| [start, &[lead, trail]].concat())) {
                let (text, unreadable) = web.decode_without_bom_handling(&code);
                let mut chars = text.chars();
                let (Some(c), None, false) = (chars.next(), chars.next(), unreadable) else { continue };
                if web.encode(&text).2 {
                    codes.entry((web.name(), c)).or_insert(code);
                }
            }
        }
        codes
    })
}

/// `Err` is the first character that has no code in `web`.
fn encode_web<'a>(web: &'static encoding_rs::Encoding, text: &'a str) -> Result<Cow<'a, [u8]>, char> {
    if web.is_ascii_compatible() && text.is_ascii() {
        return Ok(Cow::Borrowed(text.as_bytes()));
    }
    let mut encoder = web.new_encoder();
    let mut out = Vec::with_capacity(text.len().saturating_add(16));
    let mut rest = text;
    loop {
        let (result, read) = encoder.encode_from_utf8_to_vec_without_replacement(rest, &mut out, true);
        let (done, left) = rest.split_at_checked(read).unwrap_or((rest, ""));
        rest = left;
        match result {
            encoding_rs::EncoderResult::InputEmpty => break,
            encoding_rs::EncoderResult::OutputFull => out.reserve(rest.len().saturating_add(64)),
            encoding_rs::EncoderResult::Unmappable(c) => {
                // For an escape character in ISO-2022-JP the encoder names U+FFFD; what it read
                // last is the character itself.
                let c = done.chars().next_back().unwrap_or(c);
                out.extend_from_slice(codes_only_read().get(&(web.name(), c)).ok_or(c)?);
            }
        }
    }
    // The Japanese encoders write the yen sign as a backslash, the overline as a tilde and a few
    // more look-alikes. That would change the text behind the user's back.
    if !web.is_single_byte() {
        let (back, _) = web.decode_without_bom_handling(&out);
        if let Some((changed, _)) = text.chars().zip(back.chars().map(Some).chain(std::iter::repeat(None))).find(|(a, b)| Some(*a) != *b) {
            return Err(changed);
        }
    }
    Ok(Cow::Owned(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Encoding {
        Encoding::by_name(name).unwrap_or_else(|| panic!("no encoding {name}"))
    }

    fn round_trip(name: &str, text: &str, bytes: &[u8]) {
        let encoding = named(name);
        assert_eq!(encoding.encode(text).unwrap(), bytes, "{name}");
        assert_eq!(encoding.decode(bytes.to_vec()), (text.to_owned(), false, encoding), "{name}");
    }

    #[test]
    fn the_constants_are_the_entries_they_name() {
        for (encoding, name) in [
            (Encoding::UTF8, "UTF-8"),
            (Encoding::UTF8_BOM, "UTF-8 with BOM"),
            (Encoding::UTF16_LE, "UTF-16 LE"),
            (Encoding::UTF16_BE, "UTF-16 BE"),
            (Encoding::UTF16_LE_NO_BOM, "UTF-16 LE without BOM"),
            (Encoding::UTF16_BE_NO_BOM, "UTF-16 BE without BOM"),
            (Encoding::WINDOWS_1252, "Western (Windows 1252)"),
        ] {
            assert_eq!(encoding.name(), name);
        }
    }

    #[test]
    fn every_encoding_is_listed_once_and_found_by_its_name() {
        let mut names: Vec<&str> = Encoding::all().iter().map(Encoding::name).collect();
        assert!(names.len() >= 35);
        for encoding in Encoding::all() {
            assert_eq!(Encoding::by_name(encoding.name()).as_ref(), Some(encoding));
            assert_eq!(Encoding::by_name(&encoding.name().to_uppercase()).as_ref(), Some(encoding));
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Encoding::all().len());
    }

    #[test]
    fn common_labels_name_an_encoding() {
        for (label, name) in [
            ("utf8", "UTF-8"),
            ("utf-16", "UTF-16 LE"),
            ("utf-16be", "UTF-16 BE"),
            ("windows-1251", "Cyrillic (Windows 1251)"),
            ("cp1251", "Cyrillic (Windows 1251)"),
            ("latin1", "Western (ISO 8859-1)"),
            ("ISO-8859-1", "Western (ISO 8859-1)"),
            ("shift_jis", "Japanese (Shift JIS)"),
            ("koi8-r", "Cyrillic (KOI8-R)"),
            ("CP437", "Western (DOS 437)"),
            (" gb18030 ", "Simplified Chinese (GB 18030)"),
            ("iso-8859-8-i", "Hebrew (ISO 8859-8)"),
        ] {
            assert_eq!(named(label).name(), name, "{label}");
        }
        assert_eq!(Encoding::by_name("klingon"), None);
        assert_eq!(Encoding::by_name(""), None);
        for (_, target) in ALIASES {
            assert!(ALL.iter().any(|e| e.name() == *target), "{target}");
        }
    }

    #[test]
    fn an_encoding_is_written_out_by_its_name() {
        let encoding = named("cp437");
        assert_eq!(format!("{encoding}"), "Western (DOS 437)");
        assert_eq!(format!("[{:<8}]", Encoding::UTF8), "[UTF-8   ]");
        assert_eq!(format!("{:?}", Some(encoding)), "Some(Encoding(Western (DOS 437)))");
    }

    #[test]
    fn text_survives_every_kind_of_encoding() {
        round_trip("UTF-8", "héllo 漢字 👩‍💻 e\u{301}", "héllo 漢字 👩‍💻 e\u{301}".as_bytes());
        round_trip("UTF-8 with BOM", "é", b"\xEF\xBB\xBF\xC3\xA9");
        round_trip("UTF-16 LE", "a€😀", b"\xFF\xFEa\0\xAC\x20\x3D\xD8\x00\xDE");
        round_trip("UTF-16 BE", "a€😀", b"\xFE\xFF\0a\x20\xAC\xD8\x3D\xDE\x00");
        round_trip("UTF-16 LE without BOM", "a€", b"a\0\xAC\x20");
        round_trip("Western (Windows 1252)", "“€”", b"\x93\x80\x94");
        round_trip("Cyrillic (Windows 1251)", "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}", b"\xCF\xF0\xE8\xE2\xE5\xF2");
        round_trip("Cyrillic (KOI8-R)", "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}", b"\xF0\xD2\xC9\xD7\xC5\xD4");
        round_trip("Cyrillic (DOS 866)", "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}", b"\x8F\xE0\xA8\xA2\xA5\xE2");
        round_trip("Western (DOS 437)", "é░█", b"\x82\xB0\xDB");
        round_trip("Western (DOS 850)", "Ø", b"\x9D");
        round_trip("Japanese (Shift JIS)", "日本語", b"\x93\xFA\x96\x7B\x8C\xEA");
        round_trip("Japanese (EUC-JP)", "日本語", b"\xC6\xFC\xCB\xDC\xB8\xEC");
        round_trip("Japanese (ISO-2022-JP)", "日a", b"\x1B$BF|\x1B(Ba");
        round_trip("Simplified Chinese (GBK)", "中文", b"\xD6\xD0\xCE\xC4");
        round_trip("Traditional Chinese (Big5)", "中文", b"\xA4\xA4\xA4\xE5");
        // A Hong Kong character and one of JIS X 0212, which the standard's encoders leave out.
        round_trip("Traditional Chinese (Big5)", "中啲", b"\xA4\xA4\x9D\xF8");
        round_trip("Japanese (EUC-JP)", "日丂", b"\xC6\xFC\x8F\xB0\xA1");
        round_trip("Korean (EUC-KR)", "한국", b"\xC7\xD1\xB1\xB9");
        round_trip("Simplified Chinese (GB 18030)", "中😀", b"\xD6\xD0\x94\x39\xFC\x36");
    }

    #[test]
    fn every_character_an_encoding_takes_comes_back_and_every_other_is_refused_by_name() {
        // After a letter, so that U+FEFF is no byte order mark.
        let mut one = String::new();
        for encoding in Encoding::all() {
            let mut all = String::from("a");
            for c in ('\0'..='\u{FFFF}').chain(['😀', '\u{20000}', '\u{10FFFF}']) {
                one.clear();
                one.extend(['a', c]);
                match encoding.encode(&one) {
                    Ok(_) => all.push(c),
                    Err(e) => assert_eq!(e, FileError::CannotEncode { character: c, encoding: encoding.name().into() }),
                }
            }
            assert!(all.len() > 200 && all.starts_with("a\0\u{1}\u{2}"), "{encoding}");
            let bytes = encoding.encode(&all).unwrap().into_owned();
            assert!(encoding.decode(bytes) == (all, false, encoding.clone()), "{encoding}");
        }
    }

    #[test]
    fn empty_text_is_just_the_byte_order_mark() {
        for encoding in Encoding::all() {
            assert_eq!(encoding.encode("").unwrap().len(), encoding.bom().len(), "{encoding}");
            let (text, lossy, _) = encoding.decode(encoding.bom().to_vec());
            assert_eq!((text.as_str(), lossy), ("", false), "{encoding}");
        }
    }

    #[test]
    fn every_byte_survives_the_last_resort_encodings() {
        let bytes: Vec<u8> = (0..=255).collect();
        for encoding in [Encoding::WINDOWS_1252, named("latin1"), named("cp437"), named("cp850"), named("koi8-r"), named("windows-1251")] {
            let (text, lossy, _) = encoding.decode(bytes.clone());
            assert!(!lossy, "{encoding}");
            assert_eq!(encoding.encode(&text).unwrap(), bytes.as_slice(), "{encoding}");
        }
    }

    #[test]
    fn a_character_without_a_code_is_refused_by_name() {
        for (name, text, character) in [
            ("Western (Windows 1252)", "naïve 漢字", '漢'),
            ("Western (ISO 8859-1)", "5 €", '€'),
            ("Western (DOS 437)", "ok \u{416}", '\u{416}'),
            ("Western (DOS 437)", "\u{FFFD}", '\u{FFFD}'),
            ("Japanese (Shift JIS)", "日😀", '😀'),
            // These have a look-alike code; writing it would change the text.
            ("Japanese (Shift JIS)", "日¥100", '¥'),
            ("Japanese (EUC-JP)", "日‾", '‾'),
            ("Japanese (ISO-2022-JP)", "日本ｱ", 'ｱ'),
            // This one has a meaning of its own there.
            ("Japanese (ISO-2022-JP)", "日\u{1B}[0m", '\u{1B}'),
        ] {
            let refused = named(name).encode(text).unwrap_err();
            assert_eq!(refused, FileError::CannotEncode { character, encoding: name.into() }, "{name}");
        }
    }

    #[test]
    fn the_byte_order_mark_follows_the_file_and_not_the_request() {
        let (text, _, found) = Encoding::UTF8.decode(b"\xEF\xBB\xBFa".to_vec());
        assert_eq!((text.as_str(), found), ("a", Encoding::UTF8_BOM));
        let (text, _, found) = Encoding::UTF8_BOM.decode(b"a".to_vec());
        assert_eq!((text.as_str(), found), ("a", Encoding::UTF8));
        let (text, _, found) = Encoding::UTF16_LE.decode(b"a\0".to_vec());
        assert_eq!((text.as_str(), found), ("a", Encoding::UTF16_LE_NO_BOM));
    }

    #[test]
    fn unreadable_bytes_are_reported_as_lossy() {
        for (encoding, bytes) in [
            (Encoding::UTF8, &b"a\xFFb"[..]),
            (Encoding::UTF8_BOM, b"\xEF\xBB\xBF\xC3"),
            // Half a surrogate pair, and half a code unit.
            (Encoding::UTF16_LE, b"\xFF\xFE\x3D\xD8a\0"),
            (Encoding::UTF16_BE, b"\xFE\xFF\0a\0"),
            (named("shift_jis"), b"\x93"),
            (named("windows-1253"), b"\xAA"),
        ] {
            let (text, lossy, _) = encoding.decode(bytes.to_vec());
            assert!(lossy && text.contains('\u{FFFD}'), "{encoding}: {text:?}");
        }
    }

    #[test]
    fn encodings_are_stored_by_name() {
        let json = serde_json::to_string(&named("cp1251")).unwrap();
        assert_eq!(json, "\"Cyrillic (Windows 1251)\"");
        assert_eq!(serde_json::from_str::<Encoding>(&json).unwrap(), named("cp1251"));
        assert!(serde_json::from_str::<Encoding>("\"nothing\"").unwrap_err().to_string().contains("unknown encoding"));
    }
}
