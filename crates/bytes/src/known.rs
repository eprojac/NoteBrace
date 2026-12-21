//! Which type of file starts with which bytes.

/// Bytes of the start of a file that [`known`] looks at.
pub const HEAD: usize = 512;

/// A type of file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Known {
    /// Its name, such as `PNG picture`.
    pub name: &'static str,
    /// A picture of a common type.
    pub picture: bool,
}

/// Bytes at a place, and perhaps more at another.
type Signs = &'static [(usize, &'static [u8])];

const PICTURES: &[(Signs, &str)] = &[
    (&[(0, b"\x89PNG\r\n\x1a\n")], "PNG picture"),
    (&[(0, b"\xff\xd8\xff")], "JPEG picture"),
    (&[(0, b"GIF87a")], "GIF picture"),
    (&[(0, b"GIF89a")], "GIF picture"),
    (&[(0, b"RIFF"), (8, b"WEBP")], "WebP picture"),
    (&[(0, b"BM"), (6, b"\0\0\0\0"), (15, b"\0\0\0")], "BMP picture"),
    (&[(0, b"\0\0\x01\0"), (5, b"\0"), (9, b"\0")], "Icon"),
];

/// The more exact ones of those that start alike come first.
const OTHERS: &[(Signs, &str)] = &[
    (&[(0, b"II*\0")], "TIFF picture"),
    (&[(0, b"MM\0*")], "TIFF picture"),
    (&[(0, b"8BPS")], "Photoshop document"),
    (&[(0, b"icns")], "macOS icon"),
    (&[(0, b"\0\0\x02\0"), (5, b"\0")], "Windows cursor"),
    (&[(4, b"ftypheic")], "HEIC picture"),
    (&[(4, b"ftypheix")], "HEIC picture"),
    (&[(4, b"ftypmif1")], "HEIF picture"),
    (&[(4, b"ftypavif")], "AVIF picture"),
    (&[(0, b"\0\0\0\x0cJXL ")], "JPEG XL picture"),
    (&[(0, b"DDS ")], "DirectDraw texture"),
    (&[(0, b"\xabKTX ")], "KTX texture"),
    (&[(0, b"glTF")], "glTF model"),
    (&[(0, b"PK\x03\x04"), (30, b"mimetypeapplication/epub+zip")], "EPUB book"),
    (&[(0, b"PK\x03\x04"), (30, b"mimetypeapplication/vnd.oasis.opendocument")], "OpenDocument file"),
    (&[(0, b"PK\x03\x04"), (30, b"[Content_Types].xml")], "Office document"),
    (&[(0, b"PK\x03\x04"), (30, b"META-INF/")], "Java archive"),
    (&[(0, b"PK\x03\x04")], "ZIP archive"),
    (&[(0, b"PK\x05\x06")], "ZIP archive, empty"),
    (&[(0, b"\x1f\x8b")], "gzip archive"),
    (&[(0, b"BZh")], "bzip2 archive"),
    (&[(0, b"\xfd7zXZ\0")], "XZ archive"),
    (&[(0, b"7z\xbc\xaf\x27\x1c")], "7-Zip archive"),
    (&[(0, b"Rar!\x1a\x07")], "RAR archive"),
    (&[(0, b"\x28\xb5\x2f\xfd")], "Zstandard archive"),
    (&[(0, b"\x04\x22\x4d\x18")], "LZ4 archive"),
    (&[(257, b"ustar")], "tar archive"),
    (&[(0, b"xar!")], "macOS installer package"),
    (&[(0, b"MSCF")], "Windows cabinet"),
    (&[(0, b"!<arch>\ndebian")], "Debian package"),
    (&[(0, b"!<arch>\n")], "Static library"),
    (&[(0, b"\xed\xab\xee\xdb")], "RPM package"),
    (&[(0, b"\x7fELF")], "Linux program or library"),
    (&[(0, b"\xcf\xfa\xed\xfe")], "macOS program or library"),
    (&[(0, b"\xce\xfa\xed\xfe")], "macOS program or library, 32 bits"),
    (&[(0, b"\xca\xfe\xba\xbe\0\0\0"), (8, b"\x01\0\0")], "macOS program or library, universal"),
    (&[(0, b"\xca\xfe\xba\xbe")], "Java class"),
    (&[(0, b"\0asm")], "WebAssembly module"),
    (&[(0, b"dex\n")], "Android program"),
    (&[(0, b"BC\xc0\xde")], "LLVM bitcode"),
    (&[(0, b"\0\x01\0\0\0")], "TrueType font"),
    (&[(0, b"true\0")], "TrueType font"),
    (&[(0, b"OTTO")], "OpenType font"),
    (&[(0, b"ttcf")], "Font collection"),
    (&[(0, b"wOFF")], "WOFF font"),
    (&[(0, b"wOF2")], "WOFF2 font"),
    (&[(0, b"RIFF"), (8, b"WAVE")], "WAV sound"),
    (&[(0, b"RIFF"), (8, b"AVI ")], "AVI film"),
    (&[(0, b"FORM"), (8, b"AIF")], "AIFF sound"),
    (&[(0, b"ID3")], "MP3 sound"),
    (&[(0, b"\xff\xfb")], "MP3 sound"),
    (&[(0, b"fLaC")], "FLAC sound"),
    (&[(0, b"OggS")], "Ogg sound or film"),
    (&[(0, b"MThd")], "MIDI music"),
    (&[(4, b"ftypM4A")], "MPEG-4 sound"),
    (&[(4, b"ftypqt")], "QuickTime film"),
    (&[(4, b"ftyp")], "MPEG-4 film"),
    (&[(4, b"moov")], "QuickTime film"),
    (&[(0, b"\x1a\x45\xdf\xa3")], "Matroska or WebM film"),
    (&[(0, b"FLV\x01")], "Flash film"),
    (&[(0, b"\0\0\x01\xba")], "MPEG film"),
    (&[(0, b"SQLite format 3\0")], "SQLite database"),
    (&[(4, b"Standard Jet DB")], "Access database"),
    (&[(4, b"Standard ACE DB")], "Access database"),
    (&[(0, b"PAR1")], "Parquet table"),
    (&[(0, b"ARROW1")], "Arrow table"),
    (&[(0, b"\x89HDF\r\n\x1a\n")], "HDF5 data"),
    (&[(0, b"\x93NUMPY")], "NumPy array"),
    (&[(0, b"GGUF")], "GGUF language model"),
    (&[(0, b"%PDF-")], "PDF document"),
    (&[(0, b"%!PS")], "PostScript document"),
    (&[(0, b"{\\rtf")], "RTF document"),
    (&[(0, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")], "Office document, before 2007"),
    (&[(0, b"bplist")], "macOS property list"),
    (&[(0, b"\0\0\0\x01Bud1")], "Finder folder view"),
    (&[(0, b"\xd4\xc3\xb2\xa1")], "Network recording"),
    (&[(0, b"\x0a\x0d\x0d\x0a")], "Network recording"),
    (&[(0, b"DIRC")], "Git index"),
    (&[(0, b"PACK\0\0\0")], "Git pack"),
    (&[(0, b"\xfftOc")], "Git pack index"),
];

/// The type of a file that starts with `head`, of which [`HEAD`] bytes are enough.
pub fn known(head: &[u8]) -> Option<Known> {
    let fits = |signs: Signs| signs.iter().all(|(at, bytes)| head.get(*at..).is_some_and(|rest| rest.starts_with(bytes)));
    let named = |list: &[(Signs, &'static str)], picture| list.iter().find(|(signs, _)| fits(signs)).map(|(_, name)| Known { name, picture });
    named(PICTURES, true).or_else(|| windows_program(head)).or_else(|| named(OTHERS, false))
}

/// Two letters are too few to go by: a program says where its second part starts.
fn windows_program(head: &[u8]) -> Option<Known> {
    let at = head.get(0x3C..0x40).filter(|_| head.starts_with(b"MZ"))?;
    let at = u32::from_le_bytes(at.try_into().ok()?) as usize;
    // Further on than what was read is possible, and usual for neither very small nor very large numbers.
    let name = match head.get(at..at + 4) {
        Some(b"PE\0\0") => "Windows program or library",
        Some(_) => "DOS program",
        None => "Windows or DOS program",
    };
    Some(Known { name, picture: false })
}
