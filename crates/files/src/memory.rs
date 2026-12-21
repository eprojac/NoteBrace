//! Loading, saving and stamping files in [`Memory`], the disk of a web page: what [`crate::load`],
//! [`crate::save`] and [`crate::stamp`] do there.

use std::io;
use std::path::Path;

pub use notebrace_memory::{Change, Memory, Meta, shared};

use crate::{FileError, Stamp};

/// [`crate::read_bytes`] in memory.
pub(crate) fn read_file(memory: &Memory, path: &Path, limit: u64) -> Result<(Vec<u8>, Stamp), FileError> {
    let (bytes, meta) = memory.read(path).map_err(|e| file_error(&e))?;
    if meta.len > limit {
        return Err(FileError::TooLarge { size: meta.len, limit });
    }
    Ok((bytes.to_vec(), Stamp::of_bytes(&bytes, Some(meta.modified))))
}

/// [`crate::write_bytes`] in memory: it refuses when the file holds other bytes than `expect` says.
pub(crate) fn write_file(memory: &mut Memory, path: &Path, bytes: &[u8], expect: Option<&Stamp>) -> Result<Stamp, FileError> {
    if let (Some(expect), Ok((now, meta))) = (expect, memory.read(path))
        && !Stamp::of_bytes(&now, Some(meta.modified)).same_content(expect)
    {
        return Err(FileError::ChangedOnDisk);
    }
    let meta = memory.write(path, bytes).map_err(|e| file_error(&e))?;
    Ok(Stamp::of_bytes(bytes, Some(meta.modified)))
}

/// [`crate::stamp`] in memory.
pub(crate) fn stamp_file(memory: &Memory, path: &Path) -> Result<Stamp, FileError> {
    read_file(memory, path, u64::MAX).map(|(_, stamp)| stamp)
}

fn file_error(e: &io::Error) -> FileError {
    match e.kind() {
        io::ErrorKind::IsADirectory | io::ErrorKind::NotADirectory => FileError::NotAFile,
        io::ErrorKind::NotFound => FileError::NotFound,
        _ => FileError::Io(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(path: &str) -> &Path {
        Path::new(path)
    }

    fn with(files: &[(&str, &str)]) -> Memory {
        let mut m = Memory::new();
        for (path, text) in files {
            m.put(p(path), text.as_bytes(), 1_700_000_000_250.0).unwrap();
        }
        m
    }

    #[test]
    fn loading_and_saving_keep_their_promises_in_memory() {
        let mut m = with(&[("/p/a.txt", "one\n")]);
        let (bytes, stamp) = read_file(&m, p("/p/a.txt"), 100).unwrap();
        assert_eq!(bytes, b"one\n");
        assert_eq!(stamp_file(&m, p("/p/a.txt")).unwrap(), stamp);
        assert!(matches!(read_file(&m, p("/p/a.txt"), 2), Err(FileError::TooLarge { size: 4, limit: 2 })));
        assert!(matches!(read_file(&m, p("/p"), 100), Err(FileError::NotAFile)));
        assert!(matches!(read_file(&m, p("/p/none"), 100), Err(FileError::NotFound)));
        assert!(matches!(read_file(&m, p("p/a.txt"), 100), Err(FileError::NotFound)));
        let new = write_file(&mut m, p("/p/a.txt"), b"two\n", Some(&stamp)).unwrap();
        assert!(!new.same_content(&stamp));
        // Someone else wrote meanwhile.
        m.put(p("/p/a.txt"), b"three\n", 0.0).unwrap();
        assert!(matches!(write_file(&mut m, p("/p/a.txt"), b"four\n", Some(&new)), Err(FileError::ChangedOnDisk)));
        // Without a version to keep, or once the file is gone, it is written.
        write_file(&mut m, p("/p/a.txt"), b"four\n", None).unwrap();
        m.remove(p("/p/a.txt")).unwrap();
        write_file(&mut m, p("/p/a.txt"), b"five\n", Some(&new)).unwrap();
        assert!(matches!(write_file(&mut m, p("/q/a.txt"), b"x", None), Err(FileError::NotFound)));
        assert_eq!(file_error(&io::Error::other("odd")), FileError::Io("odd".into()));
    }
}
