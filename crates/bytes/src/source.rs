//! Reading the parts of a file that are asked for.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

/// Bytes read from the disk at once.
const PAGE: u64 = 64 * 1024;
/// Pages that are kept: 4 MB, many more than a window can show.
const KEPT: usize = 64;

/// A file of any size, read piece by piece.
///
/// The file is opened for each piece and not held open: other programs can replace it, and its disk
/// can be ejected. Bytes that are no longer there are missing from what is returned.
pub struct Source {
    path: PathBuf,
    look: Look,
    /// Goes down when the file turns out to be shorter than it was.
    len: AtomicU64,
    changed: AtomicBool,
    pages: Mutex<Pages>,
}

/// What tells one version of a file from another without reading it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Look {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Default)]
struct Pages {
    /// The bytes of each page, and when it was last used.
    kept: HashMap<u64, (u64, Arc<Vec<u8>>)>,
    uses: u64,
}

impl Source {
    /// Looks at the file at `path`. Fails when it is not there, not a plain file, or may not be read.
    pub fn open(path: &Path) -> io::Result<Source> {
        let look = look(&std::fs::metadata(path)?)?;
        File::open(path)?;
        Ok(Source { path: path.to_owned(), look, len: AtomicU64::new(look.len), changed: AtomicBool::new(false), pages: Mutex::default() })
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The bytes in the file.
    pub fn len(&self) -> u64 {
        self.len.load(Ordering::Relaxed)
    }

    /// Whether the file has no bytes at all.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether a read came upon another version of the file, or none.
    pub fn has_changed(&self) -> bool {
        self.changed.load(Ordering::Relaxed)
    }

    /// Whether the file on the disk is still the version this was opened with.
    pub fn is_current(&self) -> bool {
        !self.has_changed() && std::fs::metadata(&self.path).and_then(|m| look(&m)).is_ok_and(|now| now == self.look)
    }

    /// The bytes of `range` that exist, from pages that are kept for the next time.
    pub fn bytes(&self, range: Range<u64>) -> Vec<u8> {
        let end = range.end.min(self.len());
        let mut out = Vec::with_capacity(usize::try_from(end.saturating_sub(range.start)).unwrap_or(0));
        let mut at = range.start;
        while at < end {
            let page = self.page(at / PAGE);
            let from = (at % PAGE) as usize;
            let to = page.len().min(from + (end - at) as usize);
            let Some(part) = page.get(from..to).filter(|p| !p.is_empty()) else { break };
            out.extend_from_slice(part);
            at += part.len() as u64;
        }
        out
    }

    /// The byte at `at`.
    pub fn byte(&self, at: u64) -> Option<u8> {
        self.page(at / PAGE).get((at % PAGE) as usize).copied().filter(|_| at < self.len())
    }

    fn page(&self, number: u64) -> Arc<Vec<u8>> {
        let mut pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        pages.uses += 1;
        let now = pages.uses;
        if let Some((used, page)) = pages.kept.get_mut(&number) {
            *used = now;
            return page.clone();
        }
        let mut page = Vec::new();
        self.read(number * PAGE, PAGE as usize, &mut page);
        let page = Arc::new(page);
        if page.is_empty() {
            return page;
        }
        if pages.kept.len() >= KEPT
            && let Some(oldest) = pages.kept.iter().min_by_key(|(_, (used, _))| *used).map(|(n, _)| *n)
        {
            pages.kept.remove(&oldest);
        }
        pages.kept.insert(number, (now, page.clone()));
        page
    }

    /// Puts up to `count` bytes from `at` into `out`, straight from the disk. Background work reads
    /// with this, so that it does not push out the pages a window shows.
    pub fn read(&self, at: u64, count: usize, out: &mut Vec<u8>) {
        out.clear();
        let count = (self.len().saturating_sub(at)).min(count as u64);
        if count == 0 {
            return;
        }
        let read = File::open(&self.path).and_then(|mut file| {
            let now = look(&file.metadata()?)?;
            if now != self.look {
                self.changed.store(true, Ordering::Relaxed);
                self.len.fetch_min(now.len, Ordering::Relaxed);
            }
            file.seek(SeekFrom::Start(at))?;
            file.take(count).read_to_end(out)
        });
        if read.is_err() {
            self.changed.store(true, Ordering::Relaxed);
        }
    }
}

fn look(meta: &std::fs::Metadata) -> io::Result<Look> {
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::IsADirectory, "not a plain file"));
    }
    Ok(Look { len: meta.len(), modified: meta.modified().ok() })
}
