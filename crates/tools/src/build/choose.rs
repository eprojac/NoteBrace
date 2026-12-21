//! Which build recipes fit a file.

use std::path::{Path, PathBuf};

use super::Recipe;

/// How many folders above a file are searched, and how many entries of one folder are looked at.
const MAX_LEVELS: usize = 32;
const MAX_ENTRIES: usize = 20_000;

/// The build recipes that can be used, best first:
///
/// 1. made for the language, and one of the `files` was found at or above the file,
/// 2. made for the language alone, or for the `files` alone,
/// 3. the `files` were found, but it is made for another language,
/// 4. for everything.
///
/// Inside a group the order of `all` stays. A system that names `files` is left out when none exists.
pub fn choose<'a>(all: &'a [Recipe], language: &str, file: Option<&Path>, folder: Option<&Path>) -> Vec<&'a Recipe> {
    let folders = folders(file, folder);
    let mut fitting: Vec<(u8, &Recipe)> = Vec::new();
    for system in all {
        let speaks = system.languages.iter().any(|l| l.eq_ignore_ascii_case(language));
        let found = !system.files.is_empty() && folders.iter().any(|folder| holds(folder, &system.files));
        let rank = match (speaks, found) {
            (true, true) => 1,
            (true, false) if system.files.is_empty() => 2,
            (false, true) if system.languages.is_empty() => 2,
            (false, true) => 3,
            (false, false) if system.files.is_empty() && system.languages.is_empty() => 4,
            _ => continue,
        };
        fitting.push((rank, system));
    }
    fitting.sort_by_key(|(rank, _)| *rank);
    fitting.into_iter().map(|(_, system)| system).collect()
}

/// The nearest and the outermost folder that holds one of the files.
pub(super) fn locate(patterns: &[String], file: Option<&Path>, folder: Option<&Path>) -> Option<(PathBuf, PathBuf)> {
    let mut found = folders(file, folder).into_iter().filter(|folder| holds(folder, patterns));
    let nearest = found.next()?;
    let outermost = found.next_back().unwrap_or_else(|| nearest.clone());
    Some((nearest, outermost))
}

/// From the folder of the file up to the open folder. A file outside of it is followed up to its
/// repository, but not into the home folder, where a stray Makefile would claim everything.
fn folders(file: Option<&Path>, folder: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let home = std::env::home_dir();
    for above in file.and_then(Path::parent).into_iter().flat_map(Path::ancestors).take(MAX_LEVELS) {
        if Some(above) != folder && (above.parent().is_none() || home.as_deref() == Some(above)) {
            break;
        }
        out.push(above.to_path_buf());
        if Some(above) == folder || (above.join(".git").exists() && folder.is_none_or(|folder| !above.starts_with(folder))) {
            break;
        }
    }
    if let Some(folder) = folder
        && !out.iter().any(|known| known == folder)
    {
        out.push(folder.to_path_buf());
    }
    out
}

fn holds(folder: &Path, patterns: &[String]) -> bool {
    let (wild, plain): (Vec<_>, Vec<_>) = patterns.iter().filter(|p| !p.is_empty()).partition(|p| p.contains(['*', '?']));
    if plain.iter().any(|name| folder.join(name).exists()) {
        return true;
    }
    if wild.is_empty() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(folder) else { return false };
    entries.take(MAX_ENTRIES).flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        wild.iter().any(|pattern| matches(pattern, &name))
    })
}

/// `*` is any run of characters, `?` one character.
fn matches(pattern: &str, name: &str) -> bool {
    let (mut p, mut n) = (pattern.chars(), name.chars());
    // Where to go on when the text after the last `*` does not fit: one character further.
    let mut retry: Option<(std::str::Chars, std::str::Chars)> = None;
    loop {
        let fits = match p.next() {
            Some('*') => {
                retry = Some((p.clone(), n.clone()));
                continue;
            }
            Some(c) => n.next().is_some_and(|found| c == '?' || c == found),
            None if n.as_str().is_empty() => return true,
            None => false,
        };
        if fits {
            continue;
        }
        let Some((after, at)) = &mut retry else { return false };
        if at.next().is_none() {
            return false;
        }
        (p, n) = (after.clone(), at.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::super::builtin;
    use super::*;

    fn names(systems: Vec<&Recipe>) -> Vec<&str> {
        systems.into_iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn patterns_match_whole_names() {
        for (pattern, name, fits) in [
            ("Cargo.toml", "Cargo.toml", true),
            ("*.csproj", "App.csproj", true),
            ("*.csproj", "App.csproj.user", false),
            ("a*b*c", "aXbYbc", true),
            ("a*b", "ab", true),
            ("?", "é", true),
            ("?", "", false),
            ("*", "", true),
            ("a", "ab", false),
        ] {
            assert_eq!(matches(pattern, name), fits, "{pattern} {name}");
        }
        assert!(!matches(&"*a".repeat(500), &"a".repeat(499)));
    }

    #[test]
    fn a_rust_project_uses_cargo_and_a_lone_file_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("main.rs"), "").unwrap();
        let file = src.join("main.rs");
        assert_eq!(names(choose(builtin(), "rust", Some(&file), Some(dir.path())))[0], "Rust, single file");
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(names(choose(builtin(), "rust", Some(&file), Some(dir.path())))[..2], ["Cargo", "Rust, single file"]);
        assert_eq!(names(choose(builtin(), "rust", Some(&file), None))[0], "Cargo", "found above the file without an open folder");
        let python = names(choose(builtin(), "python", Some(&src.join("a.py")), Some(dir.path())));
        assert_eq!(python, ["Python", "Cargo"], "the language comes before the project");
    }

    #[test]
    fn files_above_the_open_folder_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(dir.path().join("Makefile"), "").unwrap();
        assert!(!names(choose(builtin(), "c", Some(&inner.join("a.c")), Some(&inner))).contains(&"Make"));
        assert_eq!(names(choose(builtin(), "c", Some(&inner.join("a.c")), Some(dir.path())))[0], "Make");
    }

    #[test]
    fn the_nearest_and_the_outermost_folder_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("a/b");
        std::fs::create_dir_all(&inner).unwrap();
        for folder in [dir.path(), &dir.path().join("a")] {
            std::fs::write(folder.join("CMakeLists.txt"), "").unwrap();
        }
        let found = locate(&["CMakeLists.txt".into()], Some(&inner.join("x.c")), Some(dir.path())).unwrap();
        assert_eq!(found, (dir.path().join("a"), dir.path().to_path_buf()));
        assert_eq!(locate(&["none".into()], Some(&inner.join("x.c")), Some(dir.path())), None);
    }

    #[test]
    fn a_system_for_everything_comes_last_and_the_order_of_equals_stays() {
        let system = |name: &str, languages: &[&str]| Recipe {
            name: name.into(),
            languages: languages.iter().map(|l| l.to_string()).collect(),
            ..Default::default()
        };
        let all = [system("any", &[]), system("b", &["Python"]), system("a", &["python"]), system("c", &["c"])];
        assert_eq!(names(choose(&all, "python", None, None)), ["b", "a", "any"]);
    }
}
