//! The languages the program knows, and which one a file is written in.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

use crate::bundled::FILES;
use crate::definition::{GrammarDef, HeaderDef, split};
use crate::grammar::{Grammar, Target};
use crate::state::{Frame, LineState};

/// A language by its place in [`Registry::languages`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct LangId(pub u16);

impl LangId {
    /// Plain text: no highlighting.
    pub const PLAIN: LangId = LangId(0);
}

/// What the editor knows about a language besides its grammar.
#[derive(Clone, Debug)]
pub struct Language {
    pub id: LangId,
    /// Stable identifier, as used in settings: "rust".
    pub key: String,
    /// Name shown to the user: "Rust".
    pub name: String,
    /// Without the dot, lower case.
    pub extensions: Vec<String>,
    /// Names of files that are in this language whatever their extension; `*` stands for anything.
    pub file_names: Vec<String>,
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub brackets: Vec<(char, char)>,
    pub indent: IndentRules,
    /// (use tabs, width) when the language has a strong convention.
    pub default_indent: Option<(bool, usize)>,
    pub fold: FoldStyle,
}

/// How the next line is indented. Both patterns see the line without its strings and comments.
#[derive(Clone, Debug, Default)]
pub struct IndentRules {
    /// The line after a match is one level deeper.
    pub increase: Option<Regex>,
    /// A matching line goes one level back while it is typed.
    pub decrease: Option<Regex>,
    /// An open bracket at the end of a line indents, a closing one at the start of a line goes back.
    pub brackets: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldStyle {
    Indent,
    Heading,
}

struct Entry {
    source: &'static str,
    /// The language to name for text in this grammar: its own, but for a hidden grammar another.
    shown: LangId,
    interpreters: Vec<String>,
    first_line: Option<(String, OnceLock<Option<Regex>>)>,
    grammar: OnceLock<Grammar>,
    initial: OnceLock<LineState>,
}

/// Every language of a list of files. Grammars are read and compiled the first time they are used.
pub struct Registry {
    files: &'static [File],
    languages: Vec<Language>,
    /// One per language, and after them the hidden grammars that languages embed.
    entries: Vec<Entry>,
    hidden: HashMap<String, LangId>,
    /// Keys, then names, aliases and extensions, all lower case.
    names: HashMap<String, LangId>,
    keys: HashMap<String, LangId>,
    extensions: HashMap<String, LangId>,
    file_names: HashMap<String, LangId>,
    /// `Dockerfile.*` and the like: what stands before and after the star.
    globs: Vec<(String, String, LangId)>,
}

/// The key of a language and its definition.
pub(crate) type File = (&'static str, &'static str);

/// The registry, built once from the bundled definitions.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| Registry::load(FILES))
}

/// Endings of templates and copies, ignored when nothing else fits: `settings.toml.example`.
const COPY_SUFFIXES: [&str; 10] = ["bak", "orig", "example", "sample", "dist", "in", "tmpl", "template", "default", "old"];

impl Registry {
    /// The first file is the one for plain text.
    pub(crate) fn load(files: &'static [File]) -> Registry {
        let mut out = Registry {
            files,
            languages: Vec::new(),
            entries: Vec::new(),
            hidden: HashMap::new(),
            names: HashMap::new(),
            keys: HashMap::new(),
            extensions: HashMap::new(),
            file_names: HashMap::new(),
            globs: Vec::new(),
        };
        let mut aliases = Vec::new();
        let mut hidden = Vec::new();
        // Many languages indent alike; a clone of a regex is cheap, a second build is not.
        let mut regexes: HashMap<String, Option<Regex>> = HashMap::new();
        let mut regex = |text: &Option<String>| -> Option<Regex> {
            let text = text.as_ref()?;
            let build = || Regex::new(text).map_err(|e| log::error!("syntax: indent rule {text:?}: {e}")).ok();
            regexes.entry(text.clone()).or_insert_with(build).clone()
        };
        for (key, source) in files {
            let header = load_header(key, source);
            if header.hidden {
                hidden.push((*key, *source, header.counts_as));
                continue;
            }
            let id = LangId(out.languages.len() as u16);
            out.keys.insert(key.to_string(), id);
            out.extensions.extend(header.extensions.iter().map(|e| (e.clone(), id)));
            for name in &header.file_names {
                let name = name.to_lowercase();
                match name.split_once('*') {
                    Some((start, end)) => out.globs.push((start.into(), end.into(), id)),
                    None => _ = out.file_names.insert(name, id),
                }
            }
            aliases.push((header.name.to_lowercase(), id));
            aliases.extend(header.aliases.iter().map(|a| (a.to_lowercase(), id)));
            let pair = |text: &String| {
                let mut chars = text.chars();
                Some((chars.next()?, chars.next()?))
            };
            out.languages.push(Language {
                id,
                key: key.to_string(),
                name: header.name,
                extensions: header.extensions,
                file_names: header.file_names,
                line_comment: header.line_comment,
                block_comment: header.block_comment,
                brackets: header.brackets.iter().filter_map(pair).collect(),
                indent: IndentRules {
                    increase: regex(&header.indent.increase),
                    decrease: regex(&header.indent.decrease),
                    brackets: header.indent.brackets,
                },
                default_indent: header.default_indent.map(|d| (d.tabs, d.width)),
                fold: if header.fold_headings { FoldStyle::Heading } else { FoldStyle::Indent },
            });
            out.entries.push(Entry {
                source,
                shown: id,
                interpreters: header.interpreters,
                first_line: header.first_line.map(|text| (text, OnceLock::new())),
                grammar: OnceLock::new(),
                initial: OnceLock::new(),
            });
        }
        for (key, source, counts_as) in hidden {
            let shown = counts_as.and_then(|key| out.by_key(&key)).unwrap_or(LangId::PLAIN);
            out.hidden.insert(key.to_string(), LangId(out.entries.len() as u16));
            out.entries.push(Entry { source, shown, interpreters: Vec::new(), first_line: None, grammar: OnceLock::new(), initial: OnceLock::new() });
        }
        // A key beats a name or an alias, and those beat an extension.
        out.names = out.extensions.clone();
        out.names.extend(aliases);
        out.names.extend(out.keys.iter().map(|(key, id)| (key.clone(), *id)));
        out
    }

    /// Every language; the index is `LangId.0` and 0 is plain text.
    pub fn languages(&self) -> &[Language] {
        &self.languages
    }

    /// The language, or plain text when there is no such id.
    pub fn get(&self, id: LangId) -> &Language {
        self.languages.get(id.0 as usize).unwrap_or(&self.languages[0])
    }

    /// Whether `word` is one the language itself has, or a name everybody knows in it.
    pub fn knows(&self, id: LangId, word: &str) -> bool {
        self.grammar(id).lists_of(word.as_bytes()) != 0
    }

    pub fn by_key(&self, key: &str) -> Option<LangId> {
        self.keys.get(key).copied()
    }

    /// The grammar a definition names, which may be a hidden one.
    pub(crate) fn grammar_by_key(&self, key: &str) -> Option<LangId> {
        self.by_key(key).or_else(|| self.hidden.get(key).copied())
    }

    /// The language whose name and settings count for text in a grammar.
    pub(crate) fn shown(&self, id: LangId) -> LangId {
        self.entries.get(id.0 as usize).map_or(LangId::PLAIN, |entry| entry.shown)
    }

    /// By key, name, common alias ("js", "golang") or extension, in any case.
    pub fn by_name(&self, name: &str) -> Option<LangId> {
        self.names.get(&name.trim().to_lowercase()).copied()
    }

    /// The language of a file from an editor mode line, its name, its extension, or its first line.
    pub fn detect(&self, path: Option<&Path>, first_line: &str) -> LangId {
        let first_line = head(first_line, 400).trim_start_matches('\u{feff}');
        if let Some(id) = mode_line(first_line).and_then(|mode| self.by_name(mode)) {
            return id;
        }
        let name = path.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_lowercase());
        if let Some(id) = name.and_then(|name| self.by_file_name(&name)) {
            return id;
        }
        self.by_first_line(first_line).unwrap_or(LangId::PLAIN)
    }

    fn by_file_name(&self, name: &str) -> Option<LangId> {
        let glob = |name: &str, exact: bool| {
            let fits = |(start, end, _): &&(String, String, LangId)| {
                name.len() >= start.len() + end.len() && name.starts_with(start.as_str()) && name.ends_with(end.as_str())
            };
            self.globs.iter().filter(|(_, end, _)| end.is_empty() != exact).find(fits).map(|(_, _, id)| *id)
        };
        let mut name = name;
        loop {
            // `tsconfig.*.json` says more than `.json`, and that more than `Dockerfile.*`.
            if let Some(id) = self.file_names.get(name).copied().or_else(|| glob(name, true)) {
                return Some(id);
            }
            // The longest extension first: "d.ts" before "ts". A leading dot is part of the name.
            for (at, _) in name.char_indices().filter(|(at, c)| *at > 0 && *c == '.') {
                if let Some(id) = self.extensions.get(&name[at + 1..]) {
                    return Some(*id);
                }
            }
            if let Some(id) = glob(name, false) {
                return Some(id);
            }
            if let Some(stem) = name.strip_suffix('~') {
                name = stem;
                continue;
            }
            match name.rsplit_once('.') {
                Some((stem, suffix)) if !stem.is_empty() && COPY_SUFFIXES.contains(&suffix) => name = stem,
                _ => return None,
            }
        }
    }

    fn by_first_line(&self, line: &str) -> Option<LangId> {
        if let Some(command) = line.strip_prefix("#!") {
            let program = interpreter(command)?;
            let found = self.entries.iter().position(|e| e.interpreters.iter().any(|i| i == program));
            return found.map(|i| LangId(i as u16));
        }
        let matches = |entry: &Entry| {
            entry.first_line.as_ref().is_some_and(|(text, cell)| {
                let build = || Regex::new(text).map_err(|e| log::error!("syntax: first line {text:?}: {e}")).ok();
                cell.get_or_init(build).as_ref().is_some_and(|regex| regex.is_match(line))
            })
        };
        self.entries.iter().position(matches).map(|i| LangId(i as u16))
    }

    /// The compiled grammar; plain text for an unknown id.
    #[inline]
    pub(crate) fn grammar(&self, id: LangId) -> &Grammar {
        let (id, entry) = match self.entries.get(id.0 as usize) {
            Some(entry) => (id, entry),
            None => (LangId::PLAIN, &self.entries[0]),
        };
        entry.grammar.get_or_init(|| {
            let (grammar, problems) = self.compile(id, entry);
            for problem in problems {
                log::error!("syntax: {}: {problem}", self.get(self.shown(id)).key);
            }
            grammar
        })
    }

    fn compile(&self, id: LangId, entry: &Entry) -> (Grammar, Vec<String>) {
        let mut problems = Vec::new();
        let mut layers = Vec::new();
        self.load_layers(entry.source, &mut layers, &mut problems, 0);
        let mut def = GrammarDef::default();
        layers.into_iter().for_each(|layer| def.extend(layer));
        let (grammar, more) = Grammar::compile(id, &def, self);
        problems.extend(more);
        (grammar, problems)
    }

    /// A definition on top of everything it extends.
    fn load_layers(&self, source: &str, layers: &mut Vec<GrammarDef>, problems: &mut Vec<String>, depth: usize) {
        let own: GrammarDef = toml::from_str(split(source).1).unwrap_or_else(|e| {
            problems.push(e.to_string());
            GrammarDef::default()
        });
        for key in &own.extends {
            match self.files.iter().find(|(k, _)| k == key) {
                Some((_, source)) if depth < 8 => self.load_layers(source, layers, problems, depth + 1),
                _ => problems.push(format!("cannot extend {key:?}")),
            }
        }
        layers.push(own);
    }

    /// Problems in the definition of a language. For tests.
    #[cfg(test)]
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Building blocks for `extends` are checked as a part of what they build.
        let alone = |entry: &&Entry| entry.shown != LangId::PLAIN || std::ptr::eq(*entry, &self.entries[0]);
        for (index, entry) in self.entries.iter().enumerate().filter(|(_, entry)| alone(entry)) {
            let (grammar, problems) = self.compile(LangId(index as u16), entry);
            let name = self.hidden.iter().find(|(_, id)| id.0 as usize == index).map_or(&self.get(entry.shown).key, |(key, _)| key);
            out.extend(problems.into_iter().chain(grammar.problems()).map(|problem| format!("{name}: {problem}")));
        }
        out
    }

    pub(crate) fn initial_state(&self, lang: LangId) -> LineState {
        let lang = if (lang.0 as usize) < self.languages.len() { lang } else { LangId::PLAIN };
        let Some(entry) = self.entries.get(lang.0 as usize) else { return LineState::new(vec![Frame::new(lang, 0)], Vec::new(), false) };
        let build = || {
            let mut frames = Vec::new();
            self.enter(lang, None, &mut frames, 0);
            LineState::new(frames, Vec::new(), false)
        };
        entry.initial.get_or_init(build).clone()
    }

    /// Adds the frames a language starts in: its named context, or its initial ones.
    pub(crate) fn enter(&self, lang: LangId, context: Option<&str>, out: &mut Vec<Frame>, depth: usize) {
        let grammar = self.grammar(lang);
        if let Some(name) = context {
            out.push(Frame::new(lang, grammar.context_named(name).unwrap_or(0)));
            return;
        }
        let targets = if depth == 0 { &grammar.initial } else { &grammar.embedded };
        for target in targets {
            match target {
                Target::Local(index) => out.push(Frame::new(lang, *index)),
                Target::Foreign(other, name) if depth < 4 => self.enter(*other, name.as_deref(), out, depth + 1),
                _ => {}
            }
        }
        if out.is_empty() {
            out.push(Frame::new(lang, 0));
        }
    }
}

fn load_header(key: &str, source: &str) -> HeaderDef {
    toml::from_str(split(source).0).unwrap_or_else(|e| {
        log::error!("syntax: header of {key}: {e}");
        HeaderDef { name: key.to_string(), ..HeaderDef::default() }
    })
}

/// At most the first `len` bytes, cut at a character.
fn head(text: &str, len: usize) -> &str {
    let mut end = text.len().min(len);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `/usr/bin/env -S python3.12 -u` is "python".
fn interpreter(command: &str) -> Option<&str> {
    let base = |path: &'_ str| -> usize { path.rfind('/').map_or(0, |i| i + 1) };
    let mut words = command.split_whitespace();
    let first = words.next()?;
    let mut program = &first[base(first)..];
    if program == "env" {
        let word = words.find(|w| !w.starts_with('-') && !w.contains('='))?;
        program = &word[base(word)..];
    }
    let bare = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    Some(if bare.is_empty() { program } else { bare })
}

/// The language that a line such as `-*- mode: x -*-` or `name: set ft=x` asks for.
fn mode_line(line: &str) -> Option<&str> {
    if let Some((_, rest)) = line.split_once("-*-") {
        let (inside, _) = rest.split_once("-*-")?;
        if !inside.contains(':') {
            return Some(inside.trim()).filter(|m| !m.is_empty());
        }
        let value =
            |part: &'_ str| -> Option<usize> { part.trim_start().to_ascii_lowercase().starts_with("mode:").then(|| part.find(':').unwrap_or(0) + 1) };
        return inside.split(';').find_map(|part| value(part).map(|at| part[at..].trim()));
    }
    let (_, settings) = line.split_once(':')?;
    let is_end = |c: char| c.is_whitespace() || c == ':';
    settings.split(is_end).find_map(|word| word.strip_prefix("ft=").or_else(|| word.strip_prefix("filetype="))).filter(|m| !m.is_empty())
}
