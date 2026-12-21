//! Paths as `file:` addresses, and back.

use std::path::{Path, PathBuf};

/// `path` as an address. Nothing for one that is not absolute.
#[cfg(unix)]
pub(crate) fn of_path(path: &Path) -> Option<String> {
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
    path.is_absolute().then(|| format!("file://{}", encode(bytes)))
}

/// `path` as an address. Nothing for one that is not absolute.
#[cfg(windows)]
pub(crate) fn of_path(path: &Path) -> Option<String> {
    of_windows(path.to_str()?)
}

/// `path` as an address, in a browser page, whose files have paths of a page's own.
#[cfg(not(any(unix, windows)))]
pub(crate) fn of_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    path.has_root().then(|| format!("file://{}", encode(text.as_bytes())))
}

/// The path an address stands for, in a browser page.
#[cfg(not(any(unix, windows)))]
pub(crate) fn to_path(address: &str) -> Option<PathBuf> {
    let (host, path) = split(address)?;
    let path = String::from_utf8(path).ok()?;
    (host.is_empty() && path.starts_with('/') && !path.contains('\0')).then(|| PathBuf::from(path))
}

/// The path an address stands for. Nothing for anything that is not a file of this computer.
#[cfg(unix)]
pub(crate) fn to_path(address: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let (host, path) = split(address)?;
    let here = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    (here && path.starts_with(b"/") && !path.contains(&0)).then(|| std::ffi::OsString::from_vec(path).into())
}

/// The path an address stands for. Nothing for anything that is not a file of this computer or of a
/// Windows network.
#[cfg(windows)]
pub(crate) fn to_path(address: &str) -> Option<PathBuf> {
    let (host, path) = split(address)?;
    to_windows(&host, &path).map(PathBuf::from)
}

/// Host and path of `file://host/path`, both decoded.
fn split(address: &str) -> Option<(String, Vec<u8>)> {
    let (scheme, rest) = address.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.split(['?', '#']).next()?;
    let (host, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/')?),
        None => ("", rest),
    };
    let host = String::from_utf8(decode(host)).ok().filter(|h| !h.contains(['/', '\\', '\0']))?;
    Some((host, decode(path)))
}

fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(b) {
            out.push(char::from(*b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A `%` that no two hexadecimal digits follow stands for itself.
fn decode(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let digit = |i: usize| after.get(i).and_then(|b| char::from(*b).to_digit(16));
        match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                rest = after.get(2..).unwrap_or_default();
            }
            _ => {
                out.push(*first);
                rest = after;
            }
        }
    }
    out
}

/// `C:\a b` is `file:///C:/a%20b` and `\\server\share` is `file://server/share`. The `\\?\` that full
/// paths may begin with means nothing to other programs.
#[cfg(any(windows, test))]
fn of_windows(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let path = match (path.strip_prefix("//?/UNC/"), path.strip_prefix("//?/")) {
        (Some(rest), _) => format!("//{rest}"),
        (None, Some(rest)) => rest.to_owned(),
        (None, None) => path,
    };
    if let Some(rest) = path.strip_prefix("//") {
        return Some(format!("file://{}", encode(rest.as_bytes())));
    }
    let (drive, rest) = path.split_once(':')?;
    let is_drive = drive.len() == 1 && drive.bytes().all(|b| b.is_ascii_alphabetic()) && rest.starts_with('/');
    is_drive.then(|| format!("file:///{drive}:{}", encode(rest.as_bytes())))
}

#[cfg(any(windows, test))]
fn to_windows(host: &str, path: &[u8]) -> Option<String> {
    let path = std::str::from_utf8(path).ok().filter(|p| !p.contains('\0'))?;
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return Some(format!(r"\\{host}{}", path.replace('/', r"\")));
    }
    let path = path.trim_start_matches('/');
    let mut start = path.chars();
    let is_drive = start.next().is_some_and(|c| c.is_ascii_alphabetic()) && start.next() == Some(':') && start.next() == Some('/');
    is_drive.then(|| path.replace('/', r"\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn paths_come_back_as_they_were() {
        for path in ["/a/b.rs", "/with space/100%/a#b?c.rs", "/\u{4e16}\u{754c}/\u{e9}.c", "/a+b@c/[x].ts", "/%41.txt"] {
            let address = of_path(Path::new(path)).unwrap();
            assert!(address.starts_with("file:///") && address.is_ascii() && !address.contains(' '), "{address}");
            assert_eq!(to_path(&address).unwrap(), Path::new(path), "{address}");
        }
        assert_eq!(of_path(Path::new("/a b/\u{e9}")).unwrap(), "file:///a%20b/%C3%A9");
        assert_eq!(of_path(Path::new("a/b.rs")), None);
        // A name that is no text at all.
        let odd: &std::ffi::OsStr = std::os::unix::ffi::OsStrExt::from_bytes(b"/\xffx");
        assert_eq!(to_path(&of_path(Path::new(odd)).unwrap()).unwrap(), Path::new(odd));
    }

    #[cfg(unix)]
    #[test]
    fn only_files_of_this_computer_are_places_to_go() {
        for (address, path) in [
            ("file:///a/b.rs", Some("/a/b.rs")),
            ("FILE://localhost/a", Some("/a")),
            ("file:/a", Some("/a")),
            ("file:///a%2fb%zz%2", Some("/a/b%zz%2")),
            ("file:///a#L3", Some("/a")),
            ("file://elsewhere/a", None),
            ("file://", None),
            ("file:a", None),
            ("file:///a%00b", None),
            ("jdt://contents/rt.jar", None),
            ("https://a.example/b", None),
            ("untitled", None),
        ] {
            assert_eq!(to_path(address).as_deref(), path.map(Path::new), "{address}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn paths_come_back_as_they_were() {
        for path in [r"C:\a\b.rs", "D:\\with space\\100%\\\u{4e16}.c", r"\\server\share\a#b.rs"] {
            let address = of_path(Path::new(path)).unwrap();
            assert!(address.starts_with("file://") && address.is_ascii() && !address.contains(' '), "{address}");
            assert_eq!(to_path(&address).unwrap(), Path::new(path), "{address}");
        }
        assert_eq!((of_path(Path::new(r"a\b.rs")), to_path("https://a.example/b")), (None, None));
    }

    #[test]
    fn windows_has_drives_and_networks() {
        let back = |address: &str| split(address).and_then(|(host, path)| to_windows(&host, &path));
        for (path, address, plain) in [
            (r"C:\a b\x.rs", "file:///C:/a%20b/x.rs", r"C:\a b\x.rs"),
            (r"\\server\share\x.rs", "file://server/share/x.rs", r"\\server\share\x.rs"),
            (r"\\?\UNC\server\share\x.rs", "file://server/share/x.rs", r"\\server\share\x.rs"),
            (r"\\?\UNC\wsl$\Ubuntu\x.rs", "file://wsl%24/Ubuntu/x.rs", r"\\wsl$\Ubuntu\x.rs"),
        ] {
            assert_eq!(of_windows(path).as_deref(), Some(address), "{path}");
            assert_eq!(back(address).as_deref(), Some(plain), "{address}");
        }
        assert_eq!(of_windows("\\\\?\\D:\\\u{e9}.c").as_deref(), Some("file:///D:/%C3%A9.c"));
        // Many servers write the colon like this.
        assert_eq!(back("file:///c%3A/Work/x.ts").as_deref(), Some(r"c:\Work\x.ts"));
        assert_eq!((of_windows(r"x.rs"), of_windows(r"C:x.rs"), back("file:///etc/passwd")), (None, None, None));
        assert_eq!((back("file://a%5Cb/x"), back("file://a%2fb/x")), (None, None));
    }
}
