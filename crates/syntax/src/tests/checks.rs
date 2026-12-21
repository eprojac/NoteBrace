//! Helpers for the tests of this crate.

use crate::lexer::run;
use crate::registry::{File, LangId, Registry, registry};
use crate::scope::{Scope, Token};
use crate::symbols::{Symbol, symbols};

pub(crate) fn lang(key: &str) -> LangId {
    registry().by_key(key).unwrap_or_else(|| panic!("no language {key}"))
}

/// Languages made up for a test, by key and whole file. Plain text comes before them.
pub(crate) fn registry_of(files: &[(&'static str, &str)]) -> &'static Registry {
    let made_up = files.iter().map(|(key, source)| (*key, &*source.to_string().leak()));
    let files: Vec<File> = [("plain", "name = 'Plain Text'")].into_iter().chain(made_up).collect();
    Box::leak(Box::new(Registry::load(files.leak())))
}

/// The tokens of a text, with every rule about tokens checked.
pub(crate) fn lex(key: &str, text: &str) -> Vec<(String, Scope)> {
    lex_with(registry(), key, text)
}

pub(crate) fn lex_with(registry: &'static Registry, key: &str, text: &str) -> Vec<(String, Scope)> {
    let mut state = registry.initial_state(registry.by_key(key).unwrap());
    let mut tokens = Vec::new();
    let mut out = Vec::new();
    for line in text.split('\n') {
        state = run(registry, &state, line, &mut tokens, None);
        check(line, &tokens);
        out.extend(tokens.iter().map(|t| (line[t.start as usize..t.end as usize].to_string(), t.scope)));
    }
    out
}

/// Sorted, not empty, not overlapping, on character boundaries, inside the line, never `Text`.
pub(crate) fn check(line: &str, tokens: &[Token]) {
    let mut at = 0;
    for token in tokens {
        let (start, end) = (token.start as usize, token.end as usize);
        assert!(start >= at && end > start && end <= line.len(), "{tokens:?} in {line:?}");
        assert!(line.is_char_boundary(start) && line.is_char_boundary(end), "{token:?} cuts a character of {line:?}");
        assert_ne!(token.scope, Scope::Text);
        at = end;
    }
}

/// The expected tokens have to appear in this order; others may stand between them. An expected
/// `Scope::Text` means that the text has no token. White space around tokens does not matter.
#[track_caller]
pub(crate) fn expect(key: &str, text: &str, wanted: &[(&str, Scope)]) {
    let tokens = lex(key, text);
    let mut rest = tokens.iter();
    for (part, scope) in wanted {
        if *scope == Scope::Text {
            assert!(!tokens.iter().any(|(t, _)| t.trim() == *part), "{part:?} should be plain in {key} {text:?}: {tokens:#?}");
            continue;
        }
        if !rest.any(|(t, s)| t.trim() == *part && s == scope) {
            panic!("no {part:?} as {scope:?} (in order) in {key} {text:?}:\n{}", show(&tokens));
        }
    }
}

/// No token of this scope anywhere.
#[track_caller]
pub(crate) fn expect_none(key: &str, text: &str, scope: Scope) {
    let tokens = lex(key, text);
    assert!(!tokens.iter().any(|(_, s)| *s == scope), "{scope:?} in {key} {text:?}:\n{}", show(&tokens));
}

fn show(tokens: &[(String, Scope)]) -> String {
    tokens.iter().map(|(t, s)| format!("  {t:?} {s:?}\n")).collect()
}

/// `kind name depth`, one per symbol.
pub(crate) fn outline(key: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let list: Vec<Symbol> = symbols(lang(key), &lines);
    for symbol in &list {
        assert_eq!(lines[symbol.line][symbol.start..symbol.end], symbol.name);
    }
    list.iter().map(|s| format!("{} {} {}", s.kind.label(), s.name, s.depth)).collect()
}
