//! Reading a file into text.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::detect::{Guess, SAMPLE, detect};
use crate::endings::normalise;
use crate::stamp::{read_settled, regular_file};
use crate::{Encoding, FileError, LineEnding, Stamp};

/// The largest file that can be opened: 512 MB.
pub const MAX_FILE_SIZE: u64 = 512 * 1024 * 1024;

/// A file read by [`load`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// The text, with `\n` after every line whatever the file uses, and without a byte order mark.
    pub text: String,
    /// The encoding to write the text back in, with or without a byte order mark as the file has it.
    pub encoding: Encoding,
    /// The ending most lines have; [`LineEnding::native`] when the file has no line ending.
    pub line_ending: LineEnding,
    /// The file uses more than one line ending. Saving gives every line the same one.
    pub mixed_endings: bool,
    /// Something in the file could not be read in this encoding and became `U+FFFD`. Saving would
    /// lose it.
    pub lossy: bool,
    /// The file looks like something other than text. `text` is then of little use and must not be
    /// saved. Never set when the caller chose the encoding, which is how the user asks to see a file as
    /// text anyway.
    pub binary: bool,
    /// The version of the file that was read.
    pub stamp: Stamp,
}

/// Bytes turned into text by [`decode`]. The fields mean what they mean in [`Loaded`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Decoded {
    pub text: String,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    pub mixed_endings: bool,
    pub lossy: bool,
    pub binary: bool,
}

/// Reads the file at `path`. The encoding is worked out from the bytes unless `reopen_as` gives it.
pub fn load(path: &Path, reopen_as: Option<&Encoding>) -> Result<Loaded, FileError> {
    let (bytes, stamp) = read_bytes(path)?;
    let Decoded { text, encoding, line_ending, mixed_endings, lossy, binary } = decode(bytes, reopen_as);
    Ok(Loaded { text, encoding, line_ending, mixed_endings, lossy, binary, stamp })
}

/// Whether the file at `path` looks like something other than text. [`load`] says the same of it, but
/// reads all of it first.
pub fn looks_binary(path: &Path) -> Result<bool, FileError> {
    #[cfg(target_family = "wasm")]
    let (size, start) = {
        let (mut start, _) = crate::memory::read_file(&crate::memory::shared(), path, MAX_FILE_SIZE)?;
        let size = start.len() as u64;
        start.truncate(SAMPLE);
        (size, start)
    };
    #[cfg(not(target_family = "wasm"))]
    let (size, start) = {
        let size = regular_file(path)?.len();
        let mut start = Vec::new();
        File::open(path)?.take(SAMPLE as u64).read_to_end(&mut start)?;
        (size, start)
    };
    let guess = detect(&start);
    // Every character of UTF-16 has two bytes, or four.
    let odd = !size.is_multiple_of(2) && (guess.encoding == Encoding::UTF16_LE_NO_BOM || guess.encoding == Encoding::UTF16_BE_NO_BOM);
    Ok(guess.binary || odd)
}

/// The text in `bytes`, read in `encoding` or, without one, in the encoding the bytes look like.
/// For text that does not come from a file, such as the committed version of one.
pub fn decode(bytes: Vec<u8>, encoding: Option<&Encoding>) -> Decoded {
    let guess = encoding.map_or_else(|| detect(&bytes), |encoding| Guess { encoding: encoding.clone(), binary: false });
    let (text, lossy, encoding) = guess.encoding.decode(bytes);
    let (text, line_ending, mixed_endings) = normalise(text);
    Decoded { text, encoding, line_ending, mixed_endings, lossy, binary: guess.binary }
}

/// The bytes of the file at `path`, up to [`MAX_FILE_SIZE`], and the version they are.
pub fn read_bytes(path: &Path) -> Result<(Vec<u8>, Stamp), FileError> {
    read_within(path, MAX_FILE_SIZE)
}

fn read_within(path: &Path, limit: u64) -> Result<(Vec<u8>, Stamp), FileError> {
    #[cfg(target_family = "wasm")]
    return crate::memory::read_file(&crate::memory::shared(), path, limit);
    #[cfg(not(target_family = "wasm"))]
    read_from_disk(path, limit)
}

#[cfg(not(target_family = "wasm"))]
fn read_from_disk(path: &Path, limit: u64) -> Result<(Vec<u8>, Stamp), FileError> {
    let (bytes, meta) = read_settled(path, |file| {
        let size = file.metadata()?.len();
        if size > limit {
            return Err(FileError::TooLarge { size, limit });
        }
        let mut bytes = room_for(size)?;
        // One byte more than the limit tells a file that grew, or one whose size the system does
        // not report, from one that fits.
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        let read = bytes.len() as u64;
        if read > limit {
            return Err(FileError::TooLarge { size: read.max(file.metadata()?.len()), limit });
        }
        Ok(bytes)
    })?;
    let stamp = Stamp::of(&bytes, &meta);
    Ok((bytes, stamp))
}

/// An empty list that takes `size` bytes without asking for memory again.
fn room_for(size: u64) -> Result<Vec<u8>, FileError> {
    let mut bytes = Vec::new();
    let room = usize::try_from(size).ok().and_then(|size| bytes.try_reserve_exact(size).ok());
    room.map(|()| bytes).ok_or_else(|| FileError::Io("There is not enough memory to open this file.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    #[test]
    fn a_file_is_read_with_its_encoding_line_ending_and_stamp() {
        let (_dir, path) = file(b"\xEF\xBB\xBFone\r\ntw\xC3\xB6\r\n");
        let loaded = load(&path, None).unwrap();
        assert_eq!(loaded.text, "one\ntwö\n");
        assert_eq!(loaded.encoding, Encoding::UTF8_BOM);
        assert_eq!(loaded.line_ending, LineEnding::Windows);
        assert!(!loaded.mixed_endings && !loaded.lossy && !loaded.binary);
        assert_eq!(loaded.stamp, crate::stamp(&path).unwrap());
    }

    #[test]
    fn an_empty_file_is_empty_text() {
        let (_dir, path) = file(b"");
        let loaded = load(&path, None).unwrap();
        assert_eq!((loaded.text.as_str(), loaded.encoding, loaded.line_ending), ("", Encoding::UTF8, LineEnding::native()));
        assert!(!loaded.binary && !loaded.lossy);
    }

    #[test]
    fn the_start_of_a_file_tells_whether_it_is_text() {
        let wide: Vec<u8> = "some text. ".repeat(1000).encode_utf16().flat_map(u16::to_le_bytes).collect();
        let odd = wide[1..].to_vec();
        let long = [b"text\n".repeat(5000), vec![0; 10]].concat();
        for bytes in [&b""[..], b"text\n", b"\0\x01\x02", b"a\0", &wide, &odd, &long, &[0xAB; 20_000], &"\u{e9}".repeat(9000).into_bytes()] {
            let (_dir, path) = file(bytes);
            assert_eq!(looks_binary(&path).unwrap(), load(&path, None).unwrap().binary, "{:?}", &bytes[..bytes.len().min(8)]);
        }
        let (dir, _) = file(b"");
        assert!(looks_binary(dir.path()).is_err() && looks_binary(&dir.path().join("none")).is_err());
    }

    #[test]
    fn reopening_uses_the_encoding_that_was_asked_for() {
        let (_dir, path) = file(b"\xCF\xF0\xE8\xE2\xE5\xF2");
        let russian = Encoding::by_name("windows-1251").unwrap();
        let loaded = load(&path, Some(&russian)).unwrap();
        assert_eq!((loaded.text.as_str(), &loaded.encoding, loaded.lossy), ("\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}", &russian, false));
        let loaded = load(&path, Some(&Encoding::UTF8)).unwrap();
        assert!(loaded.lossy && loaded.text.contains('\u{FFFD}'));
    }

    #[test]
    fn a_binary_file_is_marked_unless_text_was_asked_for() {
        let (_dir, path) = file(b"\x00\x01\x02\xFFabc");
        assert!(load(&path, None).unwrap().binary);
        let as_text = load(&path, Some(&Encoding::WINDOWS_1252)).unwrap();
        assert!(!as_text.binary && !as_text.lossy);
        assert_eq!(as_text.text, "\0\u{1}\u{2}ÿabc");
    }

    #[test]
    fn folders_and_missing_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path(), None), Err(FileError::NotAFile));
        assert_eq!(load(&dir.path().join("nothing"), None), Err(FileError::NotFound));
    }

    #[cfg(unix)]
    #[test]
    fn a_device_is_refused_instead_of_being_read_for_ever() {
        assert_eq!(load(Path::new("/dev/zero"), None), Err(FileError::NotAFile));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_may_not_be_read_is_denied() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, path) = file(b"secret");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root may read it anyway.
        if File::open(&path).is_err() {
            assert_eq!(load(&path, None), Err(FileError::Denied));
        }
    }

    #[test]
    fn a_file_over_the_limit_is_refused_without_reading_it() {
        let (_dir, path) = file(b"12345");
        assert_eq!(read_within(&path, 4), Err(FileError::TooLarge { size: 5, limit: 4 }));
        assert_eq!(read_within(&path, 5).unwrap().0, b"12345");
        // Only a length: no space is used on disk and nothing is read.
        File::create(&path).unwrap().set_len(MAX_FILE_SIZE + 1).unwrap();
        assert_eq!(load(&path, None), Err(FileError::TooLarge { size: MAX_FILE_SIZE + 1, limit: MAX_FILE_SIZE }));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_whose_length_is_not_known_is_refused_once_it_is_too_long() {
        let path = Path::new("/proc/self/status");
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        assert_eq!(read_within(path, 10), Err(FileError::TooLarge { size: 11, limit: 10 }));
        assert!(load(path, None).unwrap().text.starts_with("Name:"));
    }

    #[test]
    fn a_file_that_does_not_fit_into_memory_is_an_error_and_not_the_end_of_the_app() {
        assert!(room_for(100).unwrap().capacity() >= 100);
        assert_eq!(room_for(u64::MAX), Err(FileError::Io("There is not enough memory to open this file.".into())));
    }

    #[test]
    fn a_long_single_line_and_a_large_file_load_whole() {
        let line = "x漢".repeat(1 << 18);
        let (_dir, path) = file(line.as_bytes());
        assert_eq!(load(&path, None).unwrap().text, line);
        let lines = "let value = 1;\r\n".repeat(1 << 18);
        std::fs::write(&path, &lines).unwrap();
        let loaded = load(&path, None).unwrap();
        assert_eq!(loaded.text.lines().count(), 1 << 18);
        assert_eq!(loaded.line_ending, LineEnding::Windows);
    }

    #[test]
    fn bytes_from_elsewhere_are_read_like_a_file() {
        let decoded = decode(b"a\r\nb".to_vec(), Some(&Encoding::UTF8));
        assert_eq!((decoded.text.as_str(), decoded.line_ending), ("a\nb", LineEnding::Windows));
    }
}
