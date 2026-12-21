//! What can go wrong with a file, worded for the user.

use std::io;

/// Why a file could not be read, written or changed. Its text is shown to the user as it is. Only
/// [`FileError::Io`] may name the file; for the others the caller says which one it was.
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// Nothing is at the path, or the folder that would hold the file is missing.
    #[error("The file or its folder does not exist.")]
    NotFound,
    /// The file is larger than can be opened.
    #[error("The file is too large to open: {}, and the limit is {}.", size_text(*size), size_text(*limit))]
    TooLarge {
        /// The file's size in bytes.
        size: u64,
        /// The largest size that can be opened, in bytes.
        limit: u64,
    },
    /// The path names a folder, a device or a pipe.
    #[error("This is not a regular file.")]
    NotAFile,
    /// The system refused: the file, its folder or the volume is read-only, or access is not allowed.
    #[error("Permission denied. The file or its folder is read-only, or the system does not let NoteBrace use it.")]
    Denied,
    /// The file is not the version that was read.
    #[error("The file was changed by another program since it was opened.")]
    ChangedOnDisk,
    /// The text holds a character the chosen encoding has no code for.
    #[error("The character “{character}” (U+{:04X}) cannot be written in {encoding}. Choose another encoding, such as UTF-8.", u32::from(*character))]
    CannotEncode {
        /// The first such character.
        character: char,
        /// The encoding's name.
        encoding: String,
    },
    /// Anything else, already worded.
    #[error("{0}")]
    Io(String),
}

impl From<io::Error> for FileError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => FileError::NotFound,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => FileError::Denied,
            io::ErrorKind::IsADirectory => FileError::NotAFile,
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => FileError::Io("The disk is full.".into()),
            io::ErrorKind::InvalidFilename => FileError::Io("The name is too long, or has characters this disk does not take.".into()),
            _ => FileError::Io(sentence(&e.to_string())),
        }
    }
}

/// `text` starting with a capital letter.
pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn size_text(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    let tenths = |unit: u64| format!("{}.{}", bytes / unit, bytes % unit * 10 / unit);
    match bytes {
        GB.. => format!("{} GB", tenths(GB)),
        MB.. => format!("{} MB", bytes / MB),
        KB.. => format!("{} KB", bytes / KB),
        _ => format!("{bytes} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_whole_sentences_with_readable_sizes() {
        let e = FileError::TooLarge { size: 3 * 1024 * 1024 * 1024 + 600 * 1024 * 1024, limit: 512 * 1024 * 1024 };
        assert_eq!(e.to_string(), "The file is too large to open: 3.5 GB, and the limit is 512 MB.");
        assert_eq!(size_text(10), "10 bytes");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(u64::MAX), "17179869183.9 GB");
        let e = FileError::CannotEncode { character: '漢', encoding: "Western (Windows 1252)".into() };
        assert!(e.to_string().contains("“漢” (U+6F22)") && e.to_string().contains("Western (Windows 1252)"), "{e}");
    }

    #[test]
    fn system_errors_become_the_matching_kind() {
        let of = |kind: io::ErrorKind| FileError::from(io::Error::from(kind));
        assert_eq!(of(io::ErrorKind::NotFound), FileError::NotFound);
        assert_eq!(of(io::ErrorKind::ReadOnlyFilesystem), FileError::Denied);
        assert_eq!(of(io::ErrorKind::IsADirectory), FileError::NotAFile);
        assert_eq!(of(io::ErrorKind::StorageFull), FileError::Io("The disk is full.".into()));
        assert!(of(io::ErrorKind::InvalidFilename).to_string().contains("too long"));
        assert_eq!(FileError::from(io::Error::other("émile broke")), FileError::Io("Émile broke".into()));
        assert_eq!(FileError::from(io::Error::other("")), FileError::Io(String::new()));
    }
}
