//! Which version of a file this is.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::FileError;

/// One version of a file: its modified time, its length and a hash of its bytes.
///
/// Two stamps are equal when all three are. Use [`Stamp::same_content`] to ask whether the bytes
/// differ: a file that was only touched, or written again with the same bytes, has not changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// Seconds (before 1970: negative) and nanoseconds; `None` where the file system keeps no time.
    modified: Option<(i64, u32)>,
    len: u64,
    hash: u64,
}

impl Stamp {
    /// The stamp of a file that holds `bytes` and has the metadata `meta`.
    pub(crate) fn of(bytes: &[u8], meta: &Metadata) -> Stamp {
        let mut hash = ContentHash::default();
        hash.add(bytes);
        hash.stamp(meta)
    }

    /// The stamp of a file that holds `bytes` and was modified at `modified`: in memory, where there
    /// is no metadata.
    #[cfg(any(target_family = "wasm", test))]
    pub(crate) fn of_bytes(bytes: &[u8], modified: Option<(i64, u32)>) -> Stamp {
        let mut hash = ContentHash::default();
        hash.add(bytes);
        Stamp { modified, len: hash.len, hash: mix(hash.state, hash.len) }
    }

    /// The file's length in bytes.
    pub fn size(&self) -> u64 {
        self.len
    }

    /// Whether both versions hold the same bytes, whatever their modified times.
    pub fn same_content(&self, other: &Stamp) -> bool {
        self.len == other.len && self.hash == other.hash
    }
}

/// The version of the file at `path` now. It reads the whole file, a block at a time.
pub fn stamp(path: &Path) -> Result<Stamp, FileError> {
    #[cfg(target_family = "wasm")]
    return crate::memory::stamp_file(&crate::memory::shared(), path);
    #[cfg(not(target_family = "wasm"))]
    {
        let (hash, meta) = read_settled(path, |mut file| {
            let mut hash = ContentHash::default();
            let mut block = vec![0u8; 64 * 1024];
            loop {
                let read = read_block(&mut file, &mut block)?;
                hash.add(block.get(..read).unwrap_or_default());
                if read < block.len() {
                    return Ok(hash);
                }
            }
        })?;
        Ok(hash.stamp(&meta))
    }
}

/// What `read` makes of the file at `path`, and the metadata of that version. A file that is written
/// meanwhile is read again, since what was read may be half one version and half another; one that
/// never stops changing is taken as the third reading found it.
pub(crate) fn read_settled<T>(path: &Path, mut read: impl FnMut(&File) -> Result<T, FileError>) -> Result<(T, Metadata), FileError> {
    regular_file(path)?;
    let mut attempts = 3;
    loop {
        let file = File::open(path)?;
        let before = file.metadata()?;
        let found = read(&file)?;
        let after = file.metadata()?;
        attempts -= 1;
        if attempts == 0 || same_version(&before, &after) {
            return Ok((found, after));
        }
    }
}

/// The metadata of the regular file at `path`, links followed. Asked before opening it: opening a
/// pipe would wait for a writer.
pub(crate) fn regular_file(path: &Path) -> Result<Metadata, FileError> {
    let meta = std::fs::metadata(path)?;
    if meta.is_file() { Ok(meta) } else { Err(FileError::NotAFile) }
}

/// Whether a file was left alone between two looks at it.
fn same_version(a: &Metadata, b: &Metadata) -> bool {
    a.len() == b.len() && modified(a) == modified(b)
}

pub(crate) fn modified(meta: &Metadata) -> Option<(i64, u32)> {
    let time = meta.modified().ok()?;
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => Some((i64::try_from(after.as_secs()).ok()?, after.subsec_nanos())),
        Err(before) => {
            // -1.25 s is second -2 and 0.75 s.
            let before = before.duration();
            let seconds = i64::try_from(before.as_secs()).ok()?.checked_neg()?;
            match before.subsec_nanos() {
                0 => Some((seconds, 0)),
                nanos => Some((seconds.checked_sub(1)?, 1_000_000_000 - nanos)),
            }
        }
    }
}

/// How a file or folder looks from outside: what tells that it was written to without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    len: u64,
    modified: Option<(i64, u32)>,
    /// Unix: device and inode, since another file moved to the name can have the same length and
    /// time, and the time of the last change of any kind, which no program can set. Windows has only
    /// the length and the times: a file of the same length written in the same tick looks the same.
    identity: [i64; 4],
}

impl Look {
    pub(crate) fn of(meta: &Metadata) -> Look {
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            [meta.dev().cast_signed(), meta.ino().cast_signed(), meta.ctime(), meta.ctime_nsec()]
        };
        #[cfg(not(unix))]
        let identity = [0; 4];
        Look { len: meta.len(), modified: modified(meta), identity }
    }

    /// Whether the last change is so long ago that another one would show. Linux dates changes with a
    /// clock that ticks every few milliseconds, so two in one tick look the same.
    pub(crate) fn tells_changes(&self) -> bool {
        const TICK: Duration = Duration::from_millis(50);
        let [_, _, seconds, nanos] = self.identity;
        let changed = if cfg!(unix) { Some((seconds, u32::try_from(nanos).unwrap_or_default())) } else { self.modified };
        let since = |(seconds, nanos): (i64, u32)| {
            let changed = UNIX_EPOCH.checked_add(Duration::new(u64::try_from(seconds).ok()?, nanos))?;
            SystemTime::now().duration_since(changed).ok()
        };
        changed.and_then(since).is_some_and(|age| age > TICK)
    }

    /// Whether the modified time is at most `age` away from now, or not known.
    pub(crate) fn modified_within(&self, age: Duration) -> bool {
        let Some((seconds, _)) = self.modified else { return true };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        i64::try_from(now).unwrap_or(i64::MAX).abs_diff(seconds) <= age.as_secs()
    }
}

/// Fills `block` from `file`, or less at the end of the file.
pub(crate) fn read_block(file: &mut impl Read, block: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while let Some(rest) = block.get_mut(filled..).filter(|rest| !rest.is_empty()) {
        match file.read(rest) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// A 64-bit hash of a file's bytes, eight at a time. It tells versions of a file apart and is
/// stored with the session, so it must give the same value in every release. It is not meant to
/// withstand someone who builds two files with one hash.
#[derive(Default)]
struct ContentHash {
    state: u64,
    len: u64,
}

impl ContentHash {
    /// Every call but the last must pass a multiple of eight bytes.
    fn add(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.state = mix(self.state, u64::from_le_bytes(*word));
        }
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            for (to, from) in word.iter_mut().zip(rest) {
                *to = *from;
            }
            self.state = mix(self.state, u64::from_le_bytes(word));
        }
        self.len = self.len.wrapping_add(bytes.len() as u64);
    }

    fn stamp(&self, meta: &Metadata) -> Stamp {
        Stamp { modified: modified(meta), len: self.len, hash: mix(self.state, self.len) }
    }
}

/// Reversible in `state` for a given `word` and the other way round, so two inputs that differ in
/// one word never meet.
fn mix(state: u64, word: u64) -> u64 {
    let x = (state ^ word).wrapping_add(0x9E37_79B9_7F4A_7C15).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    x ^ (x >> 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn hash(bytes: &[u8]) -> u64 {
        let mut h = ContentHash::default();
        h.add(bytes);
        mix(h.state, h.len)
    }

    #[test]
    fn the_stamp_tells_a_touched_file_from_a_changed_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "one").unwrap();
        let first = stamp(&path).unwrap();
        assert_eq!(stamp(&path).unwrap(), first);
        assert_eq!(first.size(), 3);

        File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000)).unwrap();
        let touched = stamp(&path).unwrap();
        assert_ne!(touched, first);
        assert!(touched.same_content(&first));
        assert_eq!(touched.modified, Some((1_000_000, 0)));

        // Same length, same time, other bytes.
        std::fs::write(&path, "two").unwrap();
        File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000)).unwrap();
        assert!(!stamp(&path).unwrap().same_content(&first));
    }

    #[test]
    fn a_stamp_read_in_blocks_is_the_stamp_of_the_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big");
        for len in [0usize, 1, 7, 8, 64 * 1024 - 1, 64 * 1024, 64 * 1024 + 1, 300_001] {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(stamp(&path).unwrap(), Stamp::of(&bytes, &std::fs::metadata(&path).unwrap()), "{len} bytes");
        }
    }

    #[test]
    fn small_differences_change_the_hash() {
        let mut seen = HashSet::new();
        for len in 0..40 {
            let zeros = vec![0u8; len];
            assert!(seen.insert(hash(&zeros)), "{len} zero bytes");
            for i in 0..len {
                for bit in 0..8 {
                    let mut changed = zeros.clone();
                    changed[i] ^= 1 << bit;
                    assert!(seen.insert(hash(&changed)), "{len} {i} {bit}");
                }
            }
        }
        // Stored with the session: another value would make every file look changed after an update.
        assert_eq!(hash(b"NoteBrace keeps this hash"), 14_395_598_988_875_514_751);
    }

    #[test]
    fn times_before_1970_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old");
        std::fs::write(&path, "x").unwrap();
        for (milliseconds, kept) in [(1250, (-2, 750_000_000)), (3000, (-3, 0))] {
            let old = UNIX_EPOCH - Duration::from_millis(milliseconds);
            File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
            let stamp = stamp(&path).unwrap();
            assert_eq!(stamp.modified, Some(kept));
            let json = serde_json::to_string(&stamp).unwrap();
            assert_eq!(serde_json::from_str::<Stamp>(&json).unwrap(), stamp);
        }
    }

    #[test]
    fn a_file_written_while_it_is_read_is_read_again_but_not_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        for (writes, readings) in [(0, 1), (1, 2), (2, 3), (100, 3)] {
            std::fs::write(&path, "").unwrap();
            let mut count = 0;
            let (found, meta) = read_settled(&path, |mut file| {
                let mut text = String::new();
                file.read_to_string(&mut text)?;
                count += 1;
                if count <= writes {
                    std::fs::write(&path, "x".repeat(count))?;
                }
                Ok(text.len())
            })
            .unwrap();
            assert_eq!((count, found), (readings, readings - 1), "{writes} writes");
            assert_eq!(meta.len(), count.min(writes) as u64, "{writes} writes");
        }
    }

    /// Gives its bytes one at a time, and says in between that it was interrupted. Breaks at a `!`.
    struct Slow<'a>(&'a [u8], bool);

    impl Read for Slow<'_> {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            self.1 = !self.1;
            match self.0 {
                _ if self.1 => Err(io::ErrorKind::Interrupted.into()),
                [b'!', ..] => Err(io::Error::other("the disk is gone")),
                [] => Ok(0),
                [first, rest @ ..] => {
                    (to[0], self.0) = (*first, rest);
                    Ok(1)
                }
            }
        }
    }

    #[test]
    fn a_block_is_filled_however_slowly_its_bytes_come() {
        let mut block = [0; 4];
        let mut file = Slow(b"one two", false);
        assert_eq!((read_block(&mut file, &mut block).unwrap(), &block), (4, b"one "));
        assert_eq!((read_block(&mut file, &mut block).unwrap(), &block[..3]), (3, &b"two"[..]));
        assert_eq!(read_block(&mut file, &mut block).unwrap(), 0);
        assert_eq!(read_block(&mut Slow(b"on!", false), &mut block).unwrap_err().to_string(), "the disk is gone");
    }

    #[test]
    fn only_regular_files_have_a_stamp() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(stamp(dir.path()), Err(FileError::NotAFile));
        assert_eq!(stamp(&dir.path().join("missing")), Err(FileError::NotFound));
        assert_eq!(stamp(Path::new("")), Err(FileError::NotFound));
    }
}
