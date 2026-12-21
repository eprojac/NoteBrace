//! The command `notebrace` in the terminals of Windows: its folder in the user's PATH. The installer asks
//! for it, because its own language cuts long texts, and a PATH is often long.

#[cfg(windows)]
pub use here::for_the_installer;

#[cfg(windows)]
mod here {
    use windows_registry::{CURRENT_USER, Key, Type};

    use super::{Change, asked};

    const NAME: &str = "Path";

    /// Does what `option` asks for, and says what is so now. `None` when it is about something else.
    pub fn for_the_installer(option: &str) -> Option<Result<String, String>> {
        let (how, now) = asked(option)?;
        Some(for_the_user(how).map(|()| now.to_owned()))
    }

    fn for_the_user(how: Change) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let key = CURRENT_USER.create("Environment").map_err(|e| e.to_string())?;
        change(&key, &exe.parent().unwrap_or(&exe).to_string_lossy(), how)
    }

    fn change(key: &Key, folder: &str, how: Change) -> Result<(), String> {
        let old = match key.get_type(NAME) {
            // Never write over one that could not be read.
            Ok(_) => key.get_string(NAME).map_err(|e| format!("the PATH cannot be read: {e}"))?,
            Err(_) => String::new(),
        };
        how(&old, folder).map_or(Ok(()), |new| write(key, &new))
    }

    /// Writes `new` the way it was: with names such as `%USERPROFILE%` in it, or without.
    fn write(key: &Key, new: &str) -> Result<(), String> {
        let plain = matches!(key.get_type(NAME), Ok(Type::String));
        let done = if plain { key.set_string(NAME, new) } else { key.set_expand_string(NAME, new) };
        done.map_err(|e| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::path::{with, without};

        /// A key of the test, which is gone when it ends.
        struct Corner(String, Key);

        impl Corner {
            fn new() -> Corner {
                let name = format!(r"Software\NoteBraceTest-path-{}", std::process::id());
                let key = CURRENT_USER.create(&name).unwrap();
                Corner(name, key)
            }
        }

        impl Drop for Corner {
            fn drop(&mut self) {
                _ = CURRENT_USER.remove_tree(&self.0);
            }
        }

        #[test]
        fn the_path_in_the_registry_keeps_its_kind() {
            let corner = Corner::new();
            let key = &corner.1;
            let now = || (key.get_string(NAME).unwrap(), key.get_type(NAME).unwrap());
            change(key, r"C:\Apps", without).unwrap();
            assert!(key.get_type(NAME).is_err(), "there is nothing to take it out of");
            change(key, r"C:\Apps", with).unwrap();
            assert_eq!(now(), (r"C:\Apps".into(), Type::ExpandString));

            key.set_string(NAME, r"C:\Tools").unwrap();
            change(key, r"C:\Apps", with).unwrap();
            assert_eq!(now(), (r"C:\Tools;C:\Apps".into(), Type::String));
            change(key, r"C:\Apps", without).unwrap();
            assert_eq!(now(), (r"C:\Tools".into(), Type::String));

            key.set_u32(NAME, 5).unwrap();
            let error = change(key, r"C:\Apps", with).unwrap_err();
            assert!(error.starts_with("the PATH cannot be read"), "{error}");
            assert_eq!(key.get_u32(NAME).unwrap(), 5, "nobody writes over what could not be read");
        }
    }
}

/// Makes the new PATH from the old one and a folder. `None` when it stays as it is.
type Change = fn(&str, &str) -> Option<String>;

/// What an option of the installer does to the PATH, and what is so then.
fn asked(option: &str) -> Option<(Change, &'static str)> {
    match option {
        "--add-to-path" => Some((with, "The command notebrace works in new terminals")),
        "--remove-from-path" => Some((without, "The command notebrace is gone")),
        _ => None,
    }
}

fn same(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

/// The PATH with the folder at its end. `None` when it is there already.
fn with(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|p| same(p, folder)) {
        return None;
    }
    let path = path.trim_end_matches(';');
    Some(if path.is_empty() { folder.to_owned() } else { format!("{path};{folder}") })
}

/// The PATH without the folder, and otherwise as it was. `None` when it is not there.
fn without(path: &str, folder: &str) -> Option<String> {
    let rest: Vec<&str> = path.split(';').filter(|p| !same(p, folder)).collect();
    Some(rest.join(";")).filter(|new| new != path)
}

#[cfg(test)]
mod tests {
    use super::{asked, with, without};

    const FOLDER: &str = r"C:\Users\somebody\AppData\Local\Programs\NoteBrace";

    #[test]
    fn the_folder_goes_in_once_and_out_again() {
        assert_eq!(with("", FOLDER).as_deref(), Some(FOLDER));
        let old = r"%USERPROFILE%\bin;C:\Tools\";
        let new = with(old, FOLDER).unwrap();
        assert_eq!(new, format!("{old};{FOLDER}"));
        assert_eq!(with(&format!("{old};"), FOLDER).as_deref(), Some(new.as_str()));
        assert_eq!(with(&new.to_uppercase(), FOLDER), None);
        assert_eq!(with(&format!("\"{FOLDER}\\\";x"), FOLDER), None);
        assert_eq!(without(&new, FOLDER).as_deref(), Some(old));
        assert_eq!(without(old, FOLDER), None);
        assert_eq!(without("", FOLDER), None);
    }

    #[test]
    fn the_installer_asks_for_one_or_the_other() {
        let of = |option: &str, path: &str| asked(option).map(|(how, now)| (how(path, FOLDER), now));
        assert_eq!(of("--add-to-path", ""), Some((Some(FOLDER.into()), "The command notebrace works in new terminals")));
        assert_eq!(of("--remove-from-path", FOLDER), Some((Some(String::new()), "The command notebrace is gone")));
        assert_eq!(of("notes.txt", ""), None);
    }
}
