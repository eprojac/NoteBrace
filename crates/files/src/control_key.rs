// Adapted from WordCraft (crates/control-key/src/lib.rs), Copyright (c) 2026 ArtCraft Team and the
// WordCraft contributors, MIT OR Apache-2.0.

//! The token of the control channel: a running app writes it, and the `notebrace` command line reads it
//! to prove that it runs as the same user. One rule for where it is: `control-key.<instance>` in
//! the settings folder ([`crate::dirs::settings`]).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::FileError;

/// The `instance-id=` value of a `/.flatpak-info` file, only when it is `[A-Za-z0-9_-]+` (it
/// becomes part of a file name).
pub fn parse_instance_id(info: &str) -> Option<String> {
    let id = info.lines().find_map(|line| line.strip_prefix("instance-id="))?.trim();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then(|| id.to_owned())
}

/// The Flatpak instance id, or `None` outside Flatpak.
pub fn instance_id() -> Option<String> {
    parse_instance_id(&fs::read_to_string("/.flatpak-info").ok()?)
}

/// The token file in the folder `settings`: `control-key.<instance>`, with `<instance>` the Flatpak
/// instance id or `local-<port>`.
pub fn key_path(settings: &Path, port: u16) -> PathBuf {
    key_path_for(settings, instance_id().as_deref(), port)
}

fn key_path_for(settings: &Path, instance: Option<&str>, port: u16) -> PathBuf {
    match instance {
        Some(id) => settings.join(format!("control-key.{id}")),
        None => settings.join(format!("control-key.local-{port}")),
    }
}

/// A new token: 64 hexadecimal digits nobody can guess.
pub fn new_token() -> String {
    let mut secret = [0u8; 32];
    if !fill_from_system(&mut secret) {
        // The standard library takes the keys of its hash maps from the system's random source.
        use std::hash::{BuildHasher, Hasher, RandomState};
        for (index, word) in secret.chunks_mut(8).enumerate() {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_usize(index);
            word.copy_from_slice(&hasher.finish().to_le_bytes());
        }
    }
    secret.iter().flat_map(|b| [b >> 4, b & 0x0F]).filter_map(|digit| char::from_digit(u32::from(digit), 16)).collect()
}

fn fill_from_system(secret: &mut [u8]) -> bool {
    cfg!(unix) && File::open("/dev/urandom").and_then(|mut source| source.read_exact(secret)).is_ok()
}

/// Writes `token` to `path`, readable by this user only from the moment the file exists. A file
/// left there by a run that crashed is replaced. Where [`takes_seconds`] says so it does.
pub fn write(path: &Path, token: &str) -> Result<(), FileError> {
    remove(path)?;
    path.parent().map_or(Ok(()), fs::create_dir_all)?;
    #[cfg(windows)]
    if takes_seconds(path) {
        use craft_platform::owner_only::{create_private_file, current_user_sid};
        return Ok(create_private_file(path, &current_user_sid()?, token.as_bytes())?);
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    Ok(options.open(path)?.write_all(token.as_bytes())?)
}

/// Whether making `path` private takes so long that nobody should wait for it. In the folders of the
/// user's own profile Windows lets in nobody but the user, the system and administrators, and a file
/// there is like them. Anywhere else the file needs an access list of its own, which only PowerShell
/// can give it here.
pub fn takes_seconds(path: &Path) -> bool {
    #[cfg(windows)]
    {
        // Where the folder really is: a link in the profile may lead out of it, and the profile may be
        // written in another letter case or with a short name such as `SOMEBO~1`.
        let Some(real) = path.parent().and_then(|folder| crate::canonical(folder).ok()) else { return true };
        let own = ["USERPROFILE", "APPDATA"].into_iter().filter_map(std::env::var_os);
        !own.filter_map(|folder| crate::canonical(Path::new(&folder)).ok()).any(|folder| real.starts_with(folder))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// The token in the file at `path`. On Unix a file other users may use is refused: one of them
/// could have written it.
pub fn read(path: &Path) -> Result<String, FileError> {
    let meta = crate::stamp::regular_file(path)?;
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return Err(FileError::Denied);
    }
    #[cfg(not(unix))]
    let _ = meta;
    let mut token = String::new();
    File::open(path)?.take(4096).read_to_string(&mut token)?;
    Ok(token.trim().to_owned())
}

/// Removes the token file when the app closes. It is no error when it is gone already.
pub fn remove(path: &Path) -> Result<(), FileError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Whether the token a client `offered` is `expected`, in a time that does not tell how much of it
/// was right.
pub fn matches(expected: &str, offered: &str) -> bool {
    let differences = expected.bytes().zip(offered.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b));
    !expected.is_empty() && expected.len() == offered.len() && differences == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_id_is_only_taken_when_it_is_safe_in_a_file_name() {
        assert_eq!(parse_instance_id("[Instance]\ninstance-id=abc_123-X\n").as_deref(), Some("abc_123-X"));
        assert_eq!(parse_instance_id("instance-id= 42 \n").as_deref(), Some("42"));
        for unsafe_id in ["../etc", "a/b", "a b", "..", "", "κλύθ"] {
            assert_eq!(parse_instance_id(&format!("instance-id={unsafe_id}\n")), None, "{unsafe_id}");
        }
        assert_eq!(parse_instance_id("app=dev.notebrace\n"), None);
    }

    #[test]
    fn every_instance_has_its_own_file() {
        let dir = Path::new("/settings/notebrace");
        assert_eq!(key_path_for(dir, Some("1234"), 7981), dir.join("control-key.1234"));
        assert_eq!(key_path_for(dir, None, 7981), dir.join("control-key.local-7981"));
        assert_ne!(key_path_for(dir, None, 7981), key_path_for(dir, None, 7982));
        if instance_id().is_none() {
            assert_eq!(key_path(dir, 7981), dir.join("control-key.local-7981"));
        }
    }

    #[test]
    fn tokens_are_long_and_never_the_same() {
        let tokens: std::collections::HashSet<String> = (0..100).map(|_| new_token()).collect();
        assert_eq!(tokens.len(), 100);
        assert!(tokens.iter().all(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())));
    }

    #[test]
    fn a_token_is_written_read_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = key_path_for(&dir.path().join("new folder"), None, 1);
        write(&path, "first").unwrap();
        write(&path, "second").unwrap();
        assert_eq!(read(&path).unwrap(), "second");
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert_eq!(read(&path), Err(FileError::NotFound));
    }

    #[cfg(windows)]
    #[test]
    fn only_in_the_profile_a_key_is_written_at_once() {
        let home = std::env::home_dir().unwrap();
        let shouted = PathBuf::from(home.to_string_lossy().to_uppercase());
        for inside in [home.clone(), shouted, home.join(r"..\x\..").join(home.file_name().unwrap())] {
            assert!(!takes_seconds(&inside.join("key")), "{}", inside.display());
        }
        for outside in [home.parent().unwrap(), &home.join(".."), Path::new(r"C:\"), &home.join("missing"), Path::new("")] {
            assert!(takes_seconds(&outside.join("key")), "{}", outside.display());
        }
    }

    #[cfg(windows)]
    #[test]
    fn outside_the_profile_a_token_is_private_or_not_there_at_all() {
        let Some(dir) = crate::again::folder() else {
            let dir = tempfile::tempdir().unwrap();
            let profile = dir.path().join("profile");
            fs::create_dir(&profile).unwrap();
            let name = "control_key::tests::outside_the_profile_a_token_is_private_or_not_there_at_all";
            return crate::again::run(name, dir.path(), &[("USERPROFILE", profile.as_os_str()), ("APPDATA", profile.as_os_str())]);
        };
        let path = dir.join("settings/key");
        assert!(takes_seconds(&path) && !takes_seconds(&dir.join("profile/key")));
        // Only PowerShell can make it private, and Wine has none.
        let written = write(&path, "secret");
        assert!(written.is_ok() || crate::on_wine(), "{written:?}");
        assert_eq!(read(&path).ok(), written.ok().map(|()| "secret".to_owned()));
    }

    #[cfg(unix)]
    #[test]
    fn a_token_other_users_could_have_written_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control-key.local-1");
        write(&path, "token").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!takes_seconds(&path));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(read(&path), Err(FileError::Denied));
    }

    #[test]
    fn only_the_whole_token_matches() {
        assert!(matches("secret", "secret"));
        for offered in ["", "secre", "secrets", "Secret"] {
            assert!(!matches("secret", offered), "{offered}");
        }
        assert!(!matches("", ""), "an empty token opens nothing");
    }
}
