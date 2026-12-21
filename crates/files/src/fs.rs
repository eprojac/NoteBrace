//! The plain reads and checks the editor makes outside of [`load`](crate::load) and
//! [`save`](crate::save): of its own settings, and of the folders the side bar shows. They have the names
//! of `std::fs`. On a disk they are those; in a web page they read and write [`memory`](crate::memory).

use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_family = "wasm")]
use crate::memory::shared;

/// The text of the file at `path`.
pub fn read_to_string(path: &Path) -> io::Result<String> {
    #[cfg(target_family = "wasm")]
    return String::from_utf8(shared().read(path)?.0.to_vec()).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
    #[cfg(not(target_family = "wasm"))]
    std::fs::read_to_string(path)
}

/// Makes the folder `path` and those above it.
pub fn create_dir_all(path: &Path) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    return shared().create_folders(path);
    #[cfg(not(target_family = "wasm"))]
    std::fs::create_dir_all(path)
}

/// Whether there is a file or a folder at `path`, links followed.
pub fn exists(path: &Path) -> bool {
    #[cfg(target_family = "wasm")]
    return shared().exists(path);
    #[cfg(not(target_family = "wasm"))]
    path.exists()
}

/// Whether there is a folder at `path`, links followed.
pub fn is_dir(path: &Path) -> bool {
    #[cfg(target_family = "wasm")]
    return shared().is_folder(path);
    #[cfg(not(target_family = "wasm"))]
    path.is_dir()
}

/// Whether there is a file at `path`, links followed.
pub fn is_file(path: &Path) -> bool {
    #[cfg(target_family = "wasm")]
    return shared().is_file(path);
    #[cfg(not(target_family = "wasm"))]
    path.is_file()
}

/// The length of what is at `path`, links followed.
pub fn len(path: &Path) -> io::Result<u64> {
    #[cfg(target_family = "wasm")]
    return Ok(shared().meta(path)?.len);
    #[cfg(not(target_family = "wasm"))]
    Ok(std::fs::metadata(path)?.len())
}

/// What is in the folder `path`: each path, and whether it is a folder, links followed. In no order.
pub fn list(path: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    #[cfg(target_family = "wasm")]
    return Ok(shared().list(path)?.into_iter().map(|(name, folder)| (path.join(name), folder)).collect());
    #[cfg(not(target_family = "wasm"))]
    Ok(std::fs::read_dir(path)?.flatten().map(|e| e.path()).map(|p| (p.clone(), p.is_dir())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_a_disk_they_are_those_of_the_standard_library() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a/b");
        create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("f.txt"), "text").unwrap();
        assert_eq!(read_to_string(&folder.join("f.txt")).unwrap(), "text");
        assert!(exists(&folder) && is_dir(&folder) && !is_file(&folder));
        assert!(is_file(&folder.join("f.txt")) && !exists(&folder.join("g")));
        assert_eq!(len(&folder.join("f.txt")).unwrap(), 4);
        assert!(len(&folder.join("g")).is_err());
        let mut listed = list(&dir.path().join("a")).unwrap();
        listed.extend(list(&folder).unwrap());
        assert_eq!(listed, [(folder.clone(), true), (folder.join("f.txt"), false)]);
        assert!(list(&folder.join("g")).is_err());
    }
}
