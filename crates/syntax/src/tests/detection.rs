//! Finding the language of a file, and the registry.

use std::path::Path;
use std::time::Duration;

use super::checks::lang;
use crate::{FoldStyle, LangId, initial_state, registry, symbols};

#[track_caller]
fn detected(path: &str, first_line: &str) -> &'static str {
    let path = (!path.is_empty()).then(|| Path::new(path));
    &registry().get(registry().detect(path, first_line)).key
}

#[test]
fn files_are_known_by_extension_whatever_its_case() {
    for (path, key) in [
        ("/a/b/main.rs", "rust"),
        ("X.PY", "python"),
        ("a.h", "cpp"),
        ("a.c", "c"),
        ("a.m", "objective-c"),
        ("a.d.ts", "typescript"),
        ("a.tsx", "tsx"),
        ("a.mjs", "javascript"),
        ("a.yml", "yaml"),
        ("a.svg", "xml"),
        ("a.tf", "hcl"),
        ("a.unknown", "plain"),
        ("no_extension", "plain"),
        ("notes.txt", "plain"),
    ] {
        assert_eq!(detected(path, ""), key, "{path}");
    }
}

#[test]
fn files_are_known_by_name() {
    for (path, key) in [
        ("Makefile", "makefile"),
        ("makefile", "makefile"),
        ("/x/Dockerfile", "dockerfile"),
        ("Dockerfile.dev", "dockerfile"),
        ("CMakeLists.txt", "cmake"),
        ("Cargo.lock", "toml"),
        (".bashrc", "shell"),
        (".env", "ini"),
        (".env.local", "ini"),
        ("tsconfig.json", "jsonc"),
        ("tsconfig.build.json", "jsonc"),
        ("package.json", "json"),
        ("Gemfile", "ruby"),
        ("COMMIT_EDITMSG", "git-commit"),
    ] {
        assert_eq!(detected(path, ""), key, "{path}");
    }
}

#[test]
fn templates_and_backups_are_in_the_language_of_the_original() {
    for (path, key) in [
        ("app.toml.example", "toml"),
        ("a.rs.bak", "rust"),
        ("a.rs~", "rust"),
        (".env.sample", "ini"),
        ("x.sh.in", "shell"),
        ("a.bak", "plain"),
        (".bak", "plain"),
    ] {
        assert_eq!(detected(path, ""), key, "{path}");
    }
}

#[test]
fn scripts_are_known_by_their_first_line() {
    for (line, key) in [
        ("#!/bin/sh", "shell"),
        ("#!/usr/bin/env python3", "python"),
        ("#!/usr/bin/env -S node --flag", "javascript"),
        ("#! /usr/local/bin/ruby -w", "ruby"),
        ("#!/usr/bin/python3.12", "python"),
        ("#!", "plain"),
        ("#!/usr/bin/env", "plain"),
        ("<?php echo 1;", "php"),
        ("<?xml version=\"1.0\"?>", "xml"),
        ("\u{feff}<!DOCTYPE html>", "html"),
        ("diff --git a/x b/x", "diff"),
        ("é", "plain"),
        ("", "plain"),
    ] {
        assert_eq!(detected("", line), key, "{line:?}");
        assert_eq!(detected("script", line), key, "{line:?}");
    }
    assert_eq!(detected("a.rs", "#!/bin/sh"), "rust", "the extension says more");
}

#[test]
fn a_mode_line_beats_the_name() {
    assert_eq!(detected("a.txt", "# -*- mode: ruby -*-"), "ruby");
    assert_eq!(detected("a.txt", "# -*- coding: utf-8; mode: Python -*-"), "python");
    assert_eq!(detected("a.h", "/* -*- C -*- */"), "c");
    assert_eq!(detected("a.conf", "# x: set ft=yaml ts=2:"), "yaml");
    assert_eq!(detected("a.rs", "# x: ts=2"), "rust");
    assert_eq!(detected("a.rs", "# ft=yaml"), "rust", "only after a colon");
    assert_eq!(detected("a.rs", "// see https://example.org/?ft=yaml: more"), "rust");
    assert_eq!(detected("a.rs", "# -*- mode: nonsense -*-"), "rust");
}

#[test]
fn a_very_long_first_line_is_no_problem() {
    for before in ["", "x"] {
        assert_eq!(detected("", &format!("{before}{}", "é".repeat(1_000_000))), "plain", "cut at a whole character");
    }
    assert_eq!(detected("", &"<".repeat(1_000_000)), "plain");
}

#[test]
fn languages_go_by_key_name_alias_and_extension() {
    for (name, key) in [
        ("rust", "rust"),
        ("Rust", "rust"),
        (" RS ", "rust"),
        ("js", "javascript"),
        ("node", "javascript"),
        ("c++", "cpp"),
        ("C#", "csharp"),
        ("golang", "go"),
        ("py", "python"),
        ("bash", "shell"),
        ("zsh", "shell"),
        ("yml", "yaml"),
        ("jsonc", "jsonc"),
        ("JSON with Comments", "jsonc"),
        ("md", "markdown"),
        ("Plain Text", "plain"),
        ("objc", "objective-c"),
        ("terraform", "hcl"),
        ("dockerfile", "dockerfile"),
        ("tsx", "tsx"),
        ("vue", "vue"),
        ("tex", "latex"),
        ("kt", "kotlin"),
        ("ps1", "powershell"),
    ] {
        assert_eq!(registry().by_name(name), Some(lang(key)), "{name}");
    }
    for nothing in ["", "nonsense", "jsx-parts", "make-shell"] {
        assert_eq!(registry().by_name(nothing), None, "{nothing:?}");
        assert_eq!(registry().by_key(nothing), None, "{nothing:?}");
    }
    assert_eq!(registry().by_key("Rust"), None, "keys are exact");
}

#[test]
fn the_list_of_languages_is_consistent() {
    let all = registry().languages();
    assert!(all.len() >= 52);
    assert_eq!((all[0].id, all[0].key.as_str(), all[0].name.as_str()), (LangId::PLAIN, "plain", "Plain Text"));
    for (index, language) in all.iter().enumerate() {
        assert_eq!(language.id, LangId(index as u16));
        assert_eq!(registry().by_key(&language.key), Some(language.id));
        assert_eq!(registry().by_name(&language.name), Some(language.id), "{}", language.name);
        assert!(language.extensions.iter().all(|e| !e.starts_with('.') && *e == e.to_lowercase()), "{}", language.key);
        assert!(language.block_comment.as_ref().is_none_or(|(a, b)| !a.is_empty() && !b.is_empty()));
    }
    let mut names: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), all.len(), "two languages with one name");
}

#[test]
fn no_extension_or_file_name_belongs_to_two_languages() {
    let mut seen = std::collections::HashMap::new();
    for language in registry().languages() {
        for name in language.extensions.iter().map(|e| format!(".{e}")).chain(language.file_names.iter().cloned()) {
            if let Some(other) = seen.insert(name.clone(), &language.key).filter(|other| **other != language.key) {
                panic!("{name} is claimed by {other} and {}", language.key);
            }
        }
    }
}

#[test]
fn an_unknown_id_is_plain_text() {
    let odd = LangId(u16::MAX);
    assert_eq!(registry().get(odd).key, "plain");
    assert_eq!(initial_state(odd), initial_state(LangId::PLAIN));
    assert_eq!(initial_state(LangId(registry().languages().len() as u16)), initial_state(LangId::PLAIN));
    assert_eq!(symbols(odd, &vec!["fn a() {}"]), []);
    assert!(!registry().knows(odd, "fn"));
}

#[test]
fn a_language_knows_its_keywords_and_its_famous_names() {
    for (key, word, known) in [
        ("rust", "fn", true),
        ("rust", "f", false),
        ("rust", "FN", false),
        ("python", "print", true),
        ("sql", "select", true),
        ("sql", "SELECT", true),
        ("sql", &"select".repeat(20), false),
        ("plain", "if", false),
    ] {
        assert_eq!(registry().knows(lang(key), word), known, "{key}: {word}");
    }
}

#[test]
fn conventions_of_the_languages() {
    let get = |key: &str| registry().get(lang(key));
    assert_eq!(get("go").default_indent, Some((true, 4)));
    assert_eq!(get("python").default_indent, Some((false, 4)));
    assert_eq!(get("makefile").default_indent.map(|(tabs, _)| tabs), Some(true));
    assert_eq!(get("markdown").fold, FoldStyle::Heading);
    assert_eq!(get("rust").fold, FoldStyle::Indent);
    assert_eq!(get("rust").line_comment.as_deref(), Some("//"));
    assert_eq!(get("html").block_comment, Some(("<!--".into(), "-->".into())));
    assert!(get("c").brackets.contains(&('{', '}')));
    assert_eq!(get("plain").line_comment, None);
}

#[test]
fn indentation_rules_see_what_opens_and_closes_a_block() {
    let up = |key: &str, line: &str| registry().get(lang(key)).indent.increase.as_ref().is_some_and(|r| r.is_match(line));
    let down = |key: &str, line: &str| registry().get(lang(key)).indent.decrease.as_ref().is_some_and(|r| r.is_match(line));
    for (key, line) in [
        ("python", "def f():"),
        ("python", "    else:  "),
        ("ruby", "def f(x)"),
        ("ruby", "items.each do |a, b|"),
        ("ruby", "if a && bend"),
        ("lua", "if x then"),
        ("lua", "local f = function(a)"),
        ("shell", "for a in b; do"),
        ("shell", "if x; then"),
        ("elixir", "def run do"),
        ("yaml", "key:"),
        ("yaml", "run: |"),
        ("html", "<div class=\"a\">"),
        ("makefile", "all: a b"),
        ("haskell", "main = do"),
    ] {
        assert!(up(key, line), "{key}: {line:?}");
    }
    for (key, line) in [
        ("python", "x = {a: 1}"),
        ("python", "f(a:b)"),
        ("ruby", "end"),
        ("ruby", "x = 1"),
        ("ruby", "def f; end"),
        ("lua", "end"),
        ("shell", "done"),
        ("yaml", "a: b"),
        ("html", "<br>"),
        ("makefile", "A := b"),
    ] {
        assert!(!up(key, line), "{key}: {line:?}");
    }
    for (key, line) in [
        ("python", "  else:"),
        ("python", "elif x:"),
        ("ruby", "  end"),
        ("ruby", "elsif x"),
        ("lua", "end"),
        ("lua", "until x"),
        ("shell", "fi"),
        ("shell", "  done"),
        ("elixir", "end"),
        ("html", "</div>"),
    ] {
        assert!(down(key, line), "{key}: {line:?}");
    }
    for (key, line) in [("python", "elsewhere = 1"), ("ruby", "ending = 1"), ("lua", "endless()"), ("shell", "fifo"), ("html", "<div>")] {
        assert!(!down(key, line), "{key}: {line:?}");
    }
}

#[test]
fn the_registry_is_there_at_once() {
    // Built by whichever test came first; afterwards it costs nothing.
    registry();
    let started = std::time::Instant::now();
    for _ in 0..1000 {
        registry().detect(Some(Path::new("/a/b.rs")), "");
    }
    assert!(started.elapsed() < Duration::from_secs(1));
}
