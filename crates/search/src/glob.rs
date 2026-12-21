//! File and folder patterns as they are written in the settings and in the "where" field of find in
//! files: `*.pyc`, `node_modules`, `build/out`, `//build`.

use regex::{RegexSet, RegexSetBuilder};

/// A list of patterns. A path is given relative to its project folder, with `/`.
///
/// * A pattern without a slash is compared with the name at the end of the path.
/// * With a slash it is compared with the last parts of the path: `build/out` matches `a/build/out`.
/// * A `//` (or `/` or `./`) in front ties it to the project folder: `//build` matches only `build`.
/// * `*` and `?` stand for characters other than `/`, `**` for any number of folders, `[a-z]` and
///   `[!a-z]` for one character, `{js,ts}` for a choice. A `*/` in front means "in any folder or none",
///   a `/*` at the end means everything below.
///
/// Case does not count. Nothing is an error: what makes no sense as a pattern means itself.
#[derive(Clone, Debug, Default)]
pub struct Globs {
    set: RegexSet,
}

impl Globs {
    /// Read the patterns. Empty ones are left out.
    pub fn new<S: AsRef<str>>(patterns: impl IntoIterator<Item = S>) -> Globs {
        let sources: Vec<String> = patterns.into_iter().filter_map(|pattern| translate(pattern.as_ref())).collect();
        let build = |sources: &[String]| RegexSetBuilder::new(sources).case_insensitive(true).build();
        let set = build(&sources).unwrap_or_else(|_| {
            // One of them is no pattern after all, or too large. Keep the others.
            let good: Vec<String> = sources.into_iter().filter(|source| build(std::slice::from_ref(source)).is_ok()).collect();
            build(&good).unwrap_or_default()
        });
        Globs { set }
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    /// Does a pattern match this path?
    pub fn matches(&self, path: &str) -> bool {
        self.set.is_match(path)
    }

    /// Does a pattern match one of the folders this path is in?
    pub fn matches_folder_of(&self, path: &str) -> bool {
        !self.is_empty() && path.match_indices('/').any(|(at, _)| path.get(..at).is_some_and(|folder| self.matches(folder)))
    }
}

/// True when the text contains signs that mean something in a pattern.
pub(crate) fn has_wildcard(pattern: &str) -> bool {
    pattern.contains(['*', '?', '[', '{'])
}

/// The regular expression for a pattern.
fn translate(pattern: &str) -> Option<String> {
    let pattern = pattern.trim().replace('\\', "/");
    let anchored = pattern.starts_with('/') || pattern.starts_with("./");
    let mut rest = pattern.trim_start_matches("./").trim_matches('/');
    if rest.is_empty() {
        return None;
    }
    let mut out = String::from(if anchored { "^" } else { "(?:^|/)" });
    while !anchored && let Some(inner) = rest.strip_prefix("*/").or_else(|| rest.strip_prefix("**/")) {
        rest = inner;
    }
    let (body, everything_below) = match rest.strip_suffix("/**").or_else(|| rest.strip_suffix("/*")) {
        Some(folder) if !folder.is_empty() => (folder, true),
        _ => (rest, false),
    };
    body_to_regex(body, &mut out);
    out.push_str(if everything_below { "/" } else { "$" });
    Some(out)
}

fn body_to_regex(body: &str, out: &mut String) {
    let mut rest = body;
    let mut open = 0usize;
    while let Some(c) = rest.chars().next() {
        let mut len = c.len_utf8();
        match c {
            '*' if rest.starts_with("**/") => {
                out.push_str("(?:.*/)?");
                len = 3;
            }
            '*' if rest.starts_with("**") => {
                out.push_str(".*");
                len = 2;
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '[' => match class(rest) {
                Some((source, read)) => {
                    out.push_str(&source);
                    len = read;
                }
                None => out.push_str(r"\["),
            },
            // A brace that is never closed is an ordinary character.
            '{' if rest.contains('}') => {
                out.push_str("(?:");
                open += 1;
            }
            '}' if open > 0 => {
                out.push(')');
                open -= 1;
            }
            ',' if open > 0 => out.push('|'),
            c => out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
        }
        rest = rest.get(len..).unwrap_or_default();
    }
    out.push_str(&")".repeat(open));
}

/// `[a-z]` or `[!a-z]` at the start of the text: the class and how much was read.
fn class(text: &str) -> Option<(String, usize)> {
    let inside = text.strip_prefix('[')?;
    let (negated, members) = match inside.strip_prefix(['!', '^']) {
        Some(members) => (true, members),
        None => (false, inside),
    };
    // A bracket right at the start is a member.
    let end = members.char_indices().skip(1).find(|(_, c)| *c == ']')?.0;
    let members = members.get(..end)?;
    let mut source = String::from(if negated { "[^/" } else { "[" });
    for c in members.chars() {
        if c != '-' && c.is_ascii_punctuation() {
            source.push('\\');
        }
        source.push(c);
    }
    source.push(']');
    let read = text.len() - inside.len() + usize::from(negated) + end + 1;
    regex::Regex::new(&source).is_ok().then_some((source, read))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, path: &str) -> bool {
        Globs::new([pattern]).matches(path)
    }

    #[test]
    fn a_name_matches_at_any_depth() {
        assert!(matches("*.pyc", "a/b/c.pyc"));
        assert!(matches("*.pyc", "c.pyc"));
        assert!(!matches("*.pyc", "c.pyc.txt"));
        assert!(matches("node_modules", "a/node_modules"));
        assert!(!matches("node_modules", "a/node_modules_old"));
        assert!(!matches("node_modules", "node_modules/x.js"), "the folder is meant, not what is in it");
    }

    #[test]
    fn several_parts_match_the_end_of_the_path() {
        assert!(matches("build/out", "build/out"));
        assert!(matches("build/out", "a/build/out"));
        assert!(!matches("build/out", "a/rebuild/out"));
        assert!(!matches("build/out", "build/x/out"));
        assert!(matches("build/*.o", "a/build/x.o"));
        assert!(!matches("build/*.o", "build/a/x.o"));
    }

    #[test]
    fn two_slashes_tie_a_pattern_to_the_project_folder() {
        for pattern in ["//build", "/build", "./build", "//build/"] {
            assert!(matches(pattern, "build"), "{pattern}");
            assert!(!matches(pattern, "a/build"), "{pattern}");
        }
        assert!(matches("//src/*.rs", "src/a.rs"));
        assert!(!matches("//src/*.rs", "a/src/a.rs"));
    }

    #[test]
    fn stars_reach_over_folders_where_that_is_meant() {
        assert!(matches("*/target/*", "target/debug/a.o"));
        assert!(matches("*/target/*", "a/b/target/debug/a.o"));
        assert!(!matches("*/target/*", "a/targets/b"));
        assert!(matches("src/**/mod.rs", "src/mod.rs"));
        assert!(matches("src/**/mod.rs", "src/a/b/mod.rs"));
        assert!(matches("**/a.rs", "x/a.rs"));
        assert!(matches("docs/**", "docs/a/b"));
        assert!(matches("//src/**.rs", "src/a/b.rs"), "two stars beside a name reach over folders as well");
        assert!(!matches("//src/**.rs", "x/src/a.rs"));
    }

    #[test]
    fn choices_classes_and_question_marks_work() {
        assert!(matches("*.{js,ts}", "a.ts"));
        assert!(!matches("*.{js,ts}", "a.css"));
        assert!(matches("a?.rs", "aé.rs"));
        assert!(matches("[a-c]x", "bx"));
        assert!(!matches("[!a-c]x", "bx"));
        assert!(matches("[]]x", "]x"));
    }

    #[test]
    fn what_is_no_pattern_means_itself() {
        assert!(matches("a[b", "a[b"));
        assert!(matches("a{b", "a{b"));
        assert!(matches("a}b,c", "a}b,c"));
        assert!(matches("a+(b).$x", "a+(b).$x"));
        assert!(matches("[z-a]", "[z-a]"));
        assert!(matches(r"build\out", "build/out"));
        assert!(Globs::new(["", "  ", "/", "//"]).is_empty());
        assert!(!Globs::new(["", "x"]).is_empty());
    }

    #[test]
    fn a_pattern_beyond_all_limits_does_not_spoil_the_others() {
        let globs = Globs::new(["{".repeat(1_000) + "x" + &"}".repeat(1_000), "*.rs".to_string()]);
        assert!(globs.matches("a.rs") && !globs.matches("x"));
    }

    #[test]
    fn case_does_not_count() {
        assert!(matches("*.JPG", "a.jpg"));
        assert!(matches("δομ*", "ΔΟΜ.txt"));
    }

    #[test]
    fn the_folders_of_a_path_can_be_asked_about() {
        let globs = Globs::new(["node_modules", "//out"]);
        assert!(globs.matches_folder_of("a/node_modules/b/c.js"));
        assert!(globs.matches_folder_of("out/c.js"));
        assert!(!globs.matches_folder_of("a/out/c.js"));
        assert!(!globs.matches_folder_of("a/node_modules"));
        assert!(!Globs::default().matches_folder_of("a/b"));
    }
}
