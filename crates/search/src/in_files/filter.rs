//! The "where" field: which files a search looks into.

use std::path::{MAIN_SEPARATOR, Path, PathBuf, is_separator};

use crate::glob::{Globs, has_wildcard};
use crate::index::{FileEntry, relative};

/// A taken-apart [`Request::filter`](super::Request::filter).
#[derive(Default)]
pub(super) struct Filter {
    /// Folders by name, and places anywhere on the disk. With any of these a file has to be in one.
    folders: Globs,
    places: Vec<PathBuf>,
    /// With any of these a file has to look like one.
    files: Globs,
    /// Names like `main.rs` or `my.app`, which can be a file or a folder.
    names: Globs,
    not: Globs,
    /// Places left out, and the files there that are meant; all of them without patterns.
    not_places: Vec<(PathBuf, Globs)>,
}

impl Filter {
    pub(super) fn parse(text: &str) -> Filter {
        let (mut folders, mut files, mut names, mut not) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut filter = Filter::default();
        for entry in split(text) {
            let (negated, entry) = match entry.strip_prefix(['-', '!']) {
                Some(rest) => (true, rest.trim()),
                None => (false, entry),
            };
            if entry.is_empty() {
                continue;
            }
            if let Some(path) = absolute(entry) {
                // `/a/b/*.rs` is the place `/a/b` and the pattern `*.rs`.
                let fixed = path.components().take_while(|part| !has_wildcard(&part.as_os_str().to_string_lossy())).collect::<PathBuf>();
                let pattern = path.strip_prefix(&fixed).unwrap_or(Path::new("")).to_string_lossy().replace(MAIN_SEPARATOR, "/");
                match (negated, pattern.is_empty()) {
                    (true, _) => filter.not_places.push((fixed, Globs::new([pattern]))),
                    (false, true) => filter.places.push(fixed),
                    (false, false) => {
                        filter.places.push(fixed);
                        files.push(pattern);
                    }
                }
                continue;
            }
            let name = entry.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
            let is_folder = entry.ends_with(['/', '\\']) || !has_wildcard(entry) && !name.contains('.');
            if negated {
                not.push(entry.to_string());
            } else if is_folder {
                folders.push(entry.to_string());
            } else if has_wildcard(entry) {
                files.push(entry.to_string());
            } else {
                names.push(entry.to_string());
            }
        }
        Filter { folders: Globs::new(folders), files: Globs::new(files), names: Globs::new(names), not: Globs::new(not), ..filter }
    }

    /// The folders to walk: the roots, and the places named in the filter that are not in any of them.
    /// The roots are left out when only such places are asked for.
    pub(super) fn roots(&self, roots: &[PathBuf]) -> Vec<PathBuf> {
        let (inside, outside): (Vec<_>, Vec<_>) = self.places.iter().partition(|place| roots.iter().any(|root| place.starts_with(root)));
        let mut all = if self.places.is_empty() || !self.folders.is_empty() || !inside.is_empty() { roots.to_vec() } else { Vec::new() };
        all.extend(outside.into_iter().cloned());
        all
    }

    pub(super) fn accepts(&self, file: &FileEntry, root: Option<&Path>) -> bool {
        let rel = file.rel.as_str();
        let left_out =
            |(place, files): &(PathBuf, Globs)| file.path.starts_with(place) && (files.is_empty() || files.matches(&relative(place, &file.path)));
        if self.not.matches(rel) || self.not.matches_folder_of(rel) || self.not_places.iter().any(left_out) {
            return false;
        }
        // The name of the project folder can be part of what was typed: `engine/src`.
        let named = root.and_then(Path::file_name).map(|name| format!("{}/{rel}", name.to_string_lossy()));
        let named = named.as_deref().unwrap_or(rel);
        let in_place = self.folders.is_empty() && self.places.is_empty()
            || self.places.iter().any(|place| file.path.starts_with(place))
            || [rel, named].iter().any(|rel| self.folders.matches_folder_of(rel) || self.folders.matches(rel));
        let looks_right = |rel: &str| self.files.matches(rel) || self.names.matches(rel) || self.names.matches_folder_of(rel);
        in_place && (self.files.is_empty() && self.names.is_empty() || looks_right(rel) || looks_right(named))
    }
}

/// Split at commas that are not inside braces.
fn split(text: &str) -> Vec<&str> {
    let mut depth = 0usize;
    let parts = text.split(move |c: char| {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        c == '\n' || c == ',' && depth == 0
    });
    parts.map(str::trim).filter(|part| !part.is_empty()).collect()
}

/// A path that does not depend on the project folders. `//x` is not one: it means `x` in the project.
fn absolute(entry: &str) -> Option<PathBuf> {
    if entry.starts_with("//") {
        return None;
    }
    if let Some(rest) = entry.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(is_separator)) {
        return Some(std::env::home_dir()?.join(rest.trim_start_matches(is_separator)));
    }
    let path = Path::new(entry);
    path.is_absolute().then(|| path.components().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where `/work` and `/other` are: Windows takes a path without a drive as a part of one.
    const DRIVE: &str = if cfg!(windows) { "C:" } else { "" };

    fn at(path: &str) -> PathBuf {
        format!("{DRIVE}{path}").into()
    }

    /// Reads a filter with the places `/work` and `/other`.
    fn parse(filter: &str) -> Filter {
        let on_drive = |text: String, place: &str| text.replace(place, &format!("{DRIVE}{place}"));
        Filter::parse(&on_drive(on_drive(filter.into(), "/work/"), "/other"))
    }

    fn accepts(filter: &str, rel: &str) -> bool {
        let root = at("/work/engine");
        parse(filter).accepts(&FileEntry { path: root.join(rel), root: 0, rel: rel.into() }, Some(&root))
    }

    #[test]
    fn without_a_filter_everything_is_searched() {
        for filter in ["", "  ", " , ,", "-", "-,"] {
            assert!(accepts(filter, "a/b.rs"), "{filter:?}");
        }
    }

    #[test]
    fn folders_match_at_any_depth_unless_tied_to_the_project() {
        for filter in ["src/", "src", "b/src/", "engine/a/b/src"] {
            assert!(accepts(filter, "a/b/src/c/x.rs"), "{filter}");
            assert!(!accepts(filter, "a/b/srcs/x.rs"), "{filter}");
        }
        assert!(accepts("//src/", "src/x.rs") && !accepts("//src/", "a/src/x.rs"));
        assert!(accepts("src, docs", "docs/x"));
        assert!(accepts("Makefile", "a/Makefile"), "a bare name can be a file too");
    }

    #[test]
    fn patterns_choose_files_and_combine_with_folders() {
        assert!(accepts("*.rs, *.toml", "a/x.toml") && !accepts("*.rs, *.toml", "a/x.md"));
        assert!(accepts("src/, *.rs", "src/x.rs") && !accepts("src/, *.rs", "src/x.md") && !accepts("src/, *.rs", "x.rs"));
        assert!(accepts("src/*.rs", "a/src/x.rs") && !accepts("src/*.rs", "a/src/b/x.rs"));
        assert!(accepts("*.{rs,md}, x", "x/a.md"));
        assert!(accepts("main.rs", "src/main.rs") && !accepts("main.rs", "src/domain.rs"));
        assert!(accepts("my.app", "a/my.app/b/c") && accepts("a/my.app", "a/my.app/c") && !accepts("my.app", "a/my.apps/c"));
        assert!(!accepts("*.app", "my.app/c"), "a pattern with a star is about files");
    }

    #[test]
    fn a_minus_leaves_out() {
        let filter = "src/, *.rs, -*/target/*, -*_test.rs";
        assert!(accepts(filter, "src/a.rs"));
        assert!(!accepts(filter, "src/target/a.rs") && !accepts(filter, "target/src/a.rs") && !accepts(filter, "src/a_test.rs"));
        assert!(!accepts("-target/", "a/target/b/c") && !accepts("-target", "target/c") && accepts("-target", "a/targets/c"));
        assert!(accepts("-engine", "a"), "the project folder itself is not left out");
    }

    #[test]
    fn places_on_the_disk_can_be_named() {
        assert!(accepts("/work/engine/src", "src/a.rs") && !accepts("/work/engine/src/", "srcs/a.rs"));
        assert!(accepts("/work/engine/src/*.rs", "src/a.rs") && !accepts("/work/engine/src/*.rs", "src/a.md"));
        assert!(!accepts("-/work/engine/src", "src/a.rs") && accepts("-/work/engine/src", "b/a.rs"));
        assert!(
            !accepts("-/work/engine/src/*.rs", "src/a.rs")
                && accepts("-/work/engine/src/*.rs", "src/a.md")
                && accepts("-/work/engine/src/*.rs", "b/a.rs")
        );
        // Patterns look at the path below the place, whichever sign is between folders.
        assert!(!accepts("-/work/engine/src/test_*.rs", "src/deep/test_1.rs") && accepts("-/work/engine/src/test_*.rs", "src/deep/a.rs"));
        assert!(!accepts("-/work/engine/gen*/x.rs", "gen1/x.rs") && accepts("-/work/engine/gen*/x.rs", "gen1/y.rs"));
        assert!(!accepts("-/work/engine/*/gen/*.rs", "src/gen/a.rs") && accepts("-/work/engine/*/gen/*.rs", "src/a.rs"));
        assert!(!accepts("-/work/eng*/src/*.rs", "src/a.rs") && accepts("-/work/eng*/src/*.rs", "lib/a.rs"), "below the place, not the project");
        let roots = [at("/work/engine")];
        let walked = |filter: &str| parse(filter).roots(&roots);
        assert_eq!(walked(""), roots);
        assert_eq!(walked("/work/engine/src"), roots);
        assert_eq!(walked("/other, *.rs"), [at("/other")]);
        assert_eq!(walked("/other, src/"), [roots[0].clone(), at("/other")]);
        if let Some(home) = std::env::home_dir() {
            assert_eq!(walked("~/notes/"), [home.join("notes")]);
        }
    }
}
