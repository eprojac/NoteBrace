//! Building the regexes. They run on bytes: a non-ASCII character is a run of bytes `\x80-\xff`, which
//! keeps the automata small, and the lexer widens every match to whole characters.

use std::collections::BTreeMap;

use regex_automata::nfa::thompson::{self, NFA, WhichCaptures};
use regex_automata::util::syntax;
use regex_automata::{Anchored, Input, MatchKind, meta};

use crate::bytes::{First, first_bytes};

fn syntax_config(ignore_case: bool) -> syntax::Config {
    syntax::Config::new().unicode(false).utf8(false).case_insensitive(ignore_case)
}

/// The NFA of several patterns, only used to learn their first bytes.
pub(crate) fn nfa(patterns: &[String], ignore_case: bool) -> Result<NFA, String> {
    thompson::Compiler::new()
        .syntax(syntax_config(ignore_case))
        .configure(thompson::Config::new().utf8(false).which_captures(WhichCaptures::None).nfa_size_limit(Some(4 << 20)))
        .build_many(patterns)
        .map_err(|e| describe(&e))
}

/// One regex for several patterns: the earliest start wins, then the first pattern.
pub(crate) fn combined(patterns: &[String], ignore_case: bool, captures: bool) -> Result<meta::Regex, String> {
    let which = if captures { WhichCaptures::All } else { WhichCaptures::Implicit };
    let config = meta::Config::new()
        .match_kind(MatchKind::LeftmostFirst)
        .utf8_empty(false)
        .which_captures(which)
        .nfa_size_limit(Some(8 << 20))
        .onepass(captures)
        .backtrack(captures);
    meta::Builder::new().syntax(syntax_config(ignore_case)).configure(config).build_many(patterns).map_err(|e| describe(&e))
}

fn describe(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        text = format!("{text}: {inner}");
        source = inner.source();
    }
    text
}

/// A check on the text at a position: does the pattern match right there?
pub(crate) struct Probe {
    regex: meta::Regex,
    first: First,
}

impl Probe {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Probe, String> {
        let patterns = [pattern.to_string()];
        let nfa = nfa(&patterns, ignore_case)?;
        let first = first_bytes(&nfa, nfa.start_anchored());
        let regex = combined(&patterns, ignore_case, false)?;
        Ok(Probe { regex, first })
    }

    /// `None`: ruled out by the next byte alone, so the check cost nothing.
    #[inline]
    pub fn test(&self, hay: &[u8], at: usize, window: usize) -> Option<bool> {
        match hay.get(at) {
            Some(byte) if !self.first.bytes.contains(*byte) => return None,
            None if !self.first.at_end => return None,
            _ => {}
        }
        let end = hay.len().min(at.saturating_add(window));
        Some(self.regex.search_half(&Input::new(hay).range(at..end).anchored(Anchored::Yes).earliest(true)).is_some())
    }
}

/// Replaces every `@{name}` in a pattern by `(?:the pattern called name)`.
pub(crate) fn expand(pattern: &str, vars: &BTreeMap<String, String>) -> Result<String, String> {
    expand_at(pattern, vars, 0)
}

fn expand_at(pattern: &str, vars: &BTreeMap<String, String>, depth: usize) -> Result<String, String> {
    if !pattern.contains("@{") {
        return Ok(pattern.to_string());
    }
    if depth > 8 {
        return Err(format!("variables nest too deeply in {pattern:?}"));
    }
    let mut out = String::with_capacity(pattern.len() * 2);
    let mut rest = pattern;
    while let Some((before, tail)) = rest.split_once("@{") {
        let (name, after) = tail.split_once('}').ok_or_else(|| format!("unclosed @{{ in {pattern:?}"))?;
        let value = vars.get(name).ok_or_else(|| format!("no variable called {name:?}"))?;
        out.push_str(before);
        out.push_str("(?:");
        out.push_str(&expand_at(value, vars, depth + 1)?);
        out.push(')');
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_expand_inside_each_other() {
        let vars = BTreeMap::from([("d".to_string(), "[0-9]".to_string()), ("n".to_string(), "@{d}+".to_string())]);
        assert_eq!(expand(r"x@{n}\{@{d}", &vars).unwrap(), r"x(?:(?:[0-9])+)\{(?:[0-9])");
        assert!(expand("@{nope}", &vars).is_err());
        assert!(expand("@{n", &vars).is_err());
    }

    #[test]
    fn a_variable_that_contains_itself_is_an_error_and_not_a_hang() {
        let vars = BTreeMap::from([("a".to_string(), "@{a}".to_string())]);
        assert!(expand("@{a}", &vars).is_err());
    }

    #[test]
    fn a_pattern_that_is_no_regex_is_an_error_that_says_why() {
        let patterns = ["a".to_string(), "(b".to_string()];
        for error in [nfa(&patterns, false).err(), combined(&patterns, false, true).err(), Probe::new("(b", false).err()] {
            let error = error.unwrap();
            assert!(error.contains("(b") && error.contains("unclosed group"), "{error}");
        }
    }

    #[test]
    fn a_probe_sees_the_end_of_the_line() {
        let probe = Probe::new(r"\s*(?:\(|$)", false).unwrap();
        assert_eq!(probe.test(b"f (", 1, 100), Some(true));
        assert_eq!(probe.test(b"f", 1, 100), Some(true));
        assert_eq!(probe.test(b"f x", 1, 100), Some(false));
        assert_eq!(probe.test(b"fx", 1, 100), None);
    }
}
