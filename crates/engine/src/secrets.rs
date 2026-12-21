//! Passwords, keys and tokens in a text, so that they can be hidden while others look on.
//!
//! A value is secret when its name says so (`DB_PASSWORD=…`, `"apiKey": "…"`), when it looks like
//! nothing else (a private key, a token with a well-known beginning, the password in an address),
//! or when it is a known one: the secrets in the `.env` files of the project are hidden wherever they
//! turn up. In such a file itself every value is. [`Judge`] decides all of this, line by line.
//!
//! This is a help for people who share their screen. It cannot find every secret there is.

mod judge;
mod names;

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use notebrace_config::Settings;
use notebrace_syntax::{LangId, Language, registry};
use notebrace_text::{Sel, Selections};
use regex::{Regex, RegexBuilder};
use serde_json::Value;

pub(crate) use judge::{HEAD, joined};
pub use judge::{Judge, State};

use crate::display::FAR;
use crate::document::{DocId, DocKind, Document, first_words};
use crate::holes::{Hide, Look, Reader, Veiled};
use crate::jobs::Done;
use crate::session::Session;
use crate::view::ViewId;

/// What kind of text a line stands in: it decides how a value is written there.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Place {
    /// `.env` and other files made to hold secrets.
    Env,
    /// Settings: names with values that need no quotes.
    Config,
    /// Lists of packages, where a name such as `jwt` or `password-hash` comes with a version.
    Packages,
    /// Scripts, where a value without quotes ends at a space.
    Shell,
    /// Output of programs, results and prose.
    #[default]
    Text,
    /// Programs: a value is in quotes.
    Code,
    /// `<name>value</name>`
    Markup,
    /// Nothing but a key, or lines of logins.
    Key,
    /// Where names tell nothing: in lines that were found in files, which tell it themselves, and in what
    /// programs say in other languages.
    Nameless,
}

impl Place {
    /// By the name of a file, and its language.
    pub fn of(path: Option<&Path>, language: &Language) -> Place {
        if let Some(name) = path.and_then(Path::file_name) {
            let name = name.to_string_lossy().to_lowercase();
            let is = |list: &[&str]| list.contains(&name.as_str());
            let keys = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
            if is(LOGINS) || is(&keys) || [".pem", ".key", ".p8", ".ppk"].iter().any(|end| name.ends_with(end)) {
                return Place::Key;
            }
            if is_env(&name) {
                return Place::Env;
            }
            if is_kept_secret(&name) {
                return Place::Key;
            }
            if PACKAGES.contains(&name.strip_suffix(".orig").unwrap_or(&name)) {
                return Place::Packages;
            }
            // Gradle builds, which are written in Groovy.
            if name.ends_with(".gradle") {
                return Place::Code;
            }
            // Commands typed before, and scripts of fish.
            if is(&[".bash_history", ".zsh_history", ".sh_history", ".history"]) || name.ends_with(".fish") {
                return Place::Shell;
            }
            let folders = path.and_then(Path::parent).into_iter().flat_map(Path::iter).rev().take(3);
            if folders.into_iter().any(|f| LANGUAGES.iter().any(|l| f.eq_ignore_ascii_case(l))) {
                return Place::Nameless;
            }
        }
        match language.key.as_str() {
            "ini" | "toml" | "yaml" | "json" | "jsonc" | "hcl" | "graphql" => Place::Config,
            "shell" | "powershell" | "makefile" | "make-shell" | "dockerfile" | "cmake" => Place::Shell,
            "plain" | "markdown" | "latex" | "git-commit" | "diff" | "found-in-files" => Place::Text,
            "xml" | "html" | "vue" | "svelte" => Place::Markup,
            _ => Place::Code,
        }
    }

    /// Whether the file is there to hold secrets.
    pub(crate) fn is_secret(self) -> bool {
        matches!(self, Place::Env | Place::Key)
    }
}

impl Document {
    pub(crate) fn place(&self) -> Place {
        match self.kind {
            // A large file has no language, and its secrets are written as in others.
            DocKind::File if self.is_large() => Place::of(self.path.as_deref(), registry().get(registry().detect(self.path.as_deref(), ""))),
            DocKind::File => Place::of(self.path.as_deref(), self.language()),
            DocKind::FindResults => Place::Nameless,
            DocKind::Output => Place::Text,
        }
    }
}

/// Files with a login on each line.
const LOGINS: &[&str] = &[".pgpass", ".htpasswd", ".git-credentials"];

/// Folders with the words of a program in other languages.
const LANGUAGES: &[&str] = &["locale", "locales", "i18n", "l10n", "lang", "langs", "translations"];

const PACKAGES: &[&str] = &[
    "cargo.toml",
    "cargo.lock",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "deno.json",
    "deno.lock",
    "composer.json",
    "composer.lock",
    "pyproject.toml",
    "poetry.lock",
    "pdm.lock",
    "uv.lock",
    "pipfile",
    "pipfile.lock",
    "pubspec.yaml",
    "pubspec.lock",
    "podfile.lock",
];

/// A file made to hold secrets. `name` is in small letters.
fn is_env(name: &str) -> bool {
    const NAMES: &[&str] = &[
        ".env",
        ".envrc",
        ".npmrc",
        ".yarnrc",
        ".pypirc",
        ".netrc",
        "_netrc",
        ".my.cnf",
        ".s3cfg",
        ".boto",
        ".dockercfg",
        "credentials",
        "secrets",
        ".secrets",
        ".dev.vars",
        ".flaskenv",
        "rootkey.csv",
    ];
    /// `secrets.yaml` holds secrets, and `secrets.rs` is a program about them.
    const DATA: &[&str] = &["json", "yaml", "yml", "toml", "ini", "xml", "txt", "env", "properties", "cfg", "conf", "csv"];
    // Copies that editors and people leave behind hold the same.
    let name = ["~", ".bak", ".old", ".orig", ".save", ".backup"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name);
    let is_data = || DATA.iter().any(|end| without_example(name).strip_suffix(end).is_some_and(|n| n.ends_with('.')));
    NAMES.contains(&name)
        || [".env.", ".env-", ".env_"].iter().any(|start| name.starts_with(start))
        || [".env", ".tfvars", ".secrets", "_accesskeys.csv"].iter().any(|end| without_example(name).ends_with(end))
        || ["credentials.", "secrets.", ".secrets."].iter().any(|start| name.starts_with(start)) && is_data()
}

/// A file named after the one secret it keeps, such as `db_password.txt` or `.vault_pass`, but not
/// `secret-santa.txt`.
fn is_kept_secret(name: &str) -> bool {
    const ENDS: &[&str] = &["pass", "password", "passwd", "passphrase", "pw", "pwd", "secret", "key", "token"];
    let stem = name.strip_suffix(".txt").unwrap_or(name).trim_start_matches('.');
    let last = names::words(stem).pop().unwrap_or_default();
    let ends = [last.as_str(), last.strip_suffix('s').unwrap_or_default()].iter().any(|w| ENDS.iter().any(|end| w.ends_with(end)));
    // `passwd` lists the users of a computer.
    ends && stem != "passwd" && !stem.contains('.') && names::of(stem, Place::Config).is_some_and(|n| n.says == names::Says::Secret)
}

/// The name of the file that `name` is an example of.
fn without_example(name: &str) -> &str {
    [".example", ".sample", ".template", ".dist"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name)
}

/// The secrets of the project's `.env` files, to be hidden wherever they turn up.
#[derive(Debug, Default)]
pub struct Known {
    /// All ways in which they are written, in order.
    texts: BTreeSet<String>,
    /// The beginnings of those that are coded with letters and digits: how they end depends on what
    /// follows them.
    coded: BTreeSet<String>,
    all: Option<Regex>,
    /// The ones that cannot be an everyday word.
    odd: Option<Regex>,
}

/// More would make every line slow.
const MOST: usize = 2_000;
/// From this length on a value is looked for in other ways of writing, and within words.
const LONG: usize = 8;

impl Known {
    pub fn new<'a>(values: impl Iterator<Item = &'a String>) -> Self {
        let (mut texts, mut coded) = (BTreeSet::new(), BTreeSet::new());
        for value in values.take(MOST) {
            texts.extend([value.clone(), in_address(value)]);
            if value.len() >= LONG {
                texts.insert(value.to_uppercase());
                coded.insert(in_base64(value));
            }
        }
        texts.extend(coded.iter().cloned());
        // Where one secret begins like another, the longer one counts.
        let mut sorted: Vec<&String> = texts.iter().collect();
        sorted.sort_by_key(|t| std::cmp::Reverse(t.len()));
        let any = |texts: &mut dyn Iterator<Item = &&String>| {
            let all: Vec<String> = texts.map(|t| regex::escape(t)).collect();
            (!all.is_empty()).then(|| RegexBuilder::new(&all.join("|")).size_limit(64 << 20).build().ok()).flatten()
        };
        let is_odd = |t: &&&String| t.len() >= 2 * LONG || t.len() >= LONG && t.bytes().any(|b| !b.is_ascii_alphabetic());
        let (all, odd) = (any(&mut sorted.iter()), any(&mut sorted.iter().filter(is_odd)));
        Self { texts, coded, all, odd }
    }

    fn in_line(&self, line: &str, place: Place) -> Vec<Range<usize>> {
        let finder = if matches!(place, Place::Text | Place::Nameless | Place::Env) { &self.all } else { &self.odd };
        let joins = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        // A short one counts as a word of its own only.
        let alone = |m: &regex::Match<'_>| {
            let (before, after) = (line.get(..m.start()).unwrap_or_default(), line.get(m.end()..).unwrap_or_default());
            m.len() >= LONG || !joins(before.chars().next_back()) && !joins(after.chars().next())
        };
        let whole = |m: regex::Match<'_>| {
            let is_code = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=');
            let more = if self.coded.contains(m.as_str()) { line.bytes().skip(m.end()).take_while(is_code).count() } else { 0 };
            m.start()..m.end() + more
        };
        finder.iter().flat_map(|f| f.find_iter(line)).filter(alone).map(whole).collect()
    }

    /// The end of `line` where a secret may begin: the rest of it is still to come.
    pub(crate) fn begun(&self, line: &str) -> Option<Range<usize>> {
        let longest = self.texts.iter().map(String::len).max()?;
        let is_start = |at: &usize| {
            let (before, end) = line.split_at(*at);
            let own = end.len() >= 4 || end.len() >= 2 && !before.ends_with(char::is_alphanumeric);
            own && self.texts.range(end.to_owned()..).next().is_some_and(|t| t.starts_with(end))
        };
        let starts = line.char_indices().map(|(i, _)| i).filter(|i| line.len() - i < longest);
        starts.into_iter().find(is_start).map(|at| at..line.len())
    }
}

/// The secret as it stands in an address.
fn in_address(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The beginning of the secret in Base64, as `echo plum | base64` prints it: four letters for every
/// three bytes there are for sure.
fn in_base64(value: &str) -> String {
    let letter = |i: u32| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".get(i as usize & 63).map_or('=', |b| char::from(*b));
    let three = |b: &[u8; 3]| b.iter().fold(0, |n, b| n << 8 | u32::from(*b));
    value.as_bytes().as_chunks::<3>().0.iter().map(three).flat_map(|n| [18, 12, 6, 0].map(|by| letter(n >> by))).collect()
}

/// The secrets that the file `name` holds, in small letters, and that can be looked for elsewhere.
/// Very short ones and everyday words would hide half of any output.
pub fn values_of(name: &str, text: &str) -> BTreeSet<String> {
    const EVERYDAY: &[&str] = &[
        "admin",
        "administrator",
        "changeit",
        "changeme",
        "change-me",
        "change_me",
        "data",
        "database",
        "default",
        "demo",
        "development",
        "docker",
        "dummy",
        "example",
        "guest",
        "hello",
        "here",
        "http",
        "https",
        "info",
        "local",
        "localhost",
        "main",
        "mariadb",
        "mongo",
        "mongodb",
        "mysql",
        "name",
        "pass",
        "passwd",
        "password",
        "placeholder",
        "postgres",
        "postgresql",
        "prod",
        "production",
        "public",
        "rabbitmq",
        "redis",
        "replace",
        "root",
        "sample",
        "secret",
        "staging",
        "string",
        "supersecret",
        "test",
        "testing",
        "todo",
        "token",
        "user",
        "username",
        "value",
        "xxxx",
    ];
    let mut found: Vec<&str> = Vec::new();
    let known = Known::default();
    let judge = Judge { place: Place::Env, known: &known, every: false };
    let mut state = State::default();
    // One secret, and not a list of passwords that everybody uses, which would hide words everywhere.
    let single = text.trim().lines().count() == 1;
    for line in text.lines() {
        match name {
            // Computer, port, database, name, password.
            ".pgpass" => found.extend(line.rsplit_once(':').map(|(_, password)| password)),
            ".htpasswd" => found.extend(line.split_once(':').map(|(_, password)| password)),
            _ if is_kept_secret(name) => found.extend(single.then_some(line)),
            _ => {
                let (ranges, next) = judge.read(line, state);
                state = next;
                found.extend(ranges.into_iter().filter_map(|r| line.get(r)));
            }
        }
    }
    let telling = |v: &&str| v.chars().count() >= 4 && !EVERYDAY.contains(&v.to_lowercase().as_str());
    // The key of `base64:a2V5…` is used without its kind as well.
    let found = found.into_iter().map(str::trim).flat_map(|v| [Some(v), v.strip_prefix("base64:")]).flatten();
    found.filter(telling).map(str::to_owned).collect()
}

/// Whether the secrets of a file count elsewhere. Those of an example are none: they would hide every
/// `postgres` there is.
fn holds_secrets(name: &str) -> bool {
    (is_env(name) || LOGINS.contains(&name) || is_kept_secret(name)) && without_example(name) == name
}

/// The secrets in the text of a file.
pub(crate) fn secrets_of(path: &Path, lang: LangId, text: &str, known: &Known) -> Vec<Range<usize>> {
    let judge = Judge { place: Place::of(Some(path), registry().get(lang)), known, every: true };
    let (mut out, mut state, mut at) = (Vec::new(), State::default(), 0);
    for line in text.split('\n') {
        let (found, next) = judge.read(line, state);
        out.extend(found.into_iter().map(|r| at + r.start..at + r.end));
        (state, at) = (next, at + line.len() + 1);
    }
    out
}

/// The secrets in changes to a text of `place`, as `diff -u` writes them: the lines of the old text are
/// read after each other, and so are those of the new one.
fn secrets_in_changes(place: Place, text: &str, known: &Known) -> Vec<Range<usize>> {
    let judge = Judge { place, known, every: true };
    let (mut out, mut old, mut new, mut at) = (Vec::new(), State::default(), State::default(), 0);
    for line in text.split('\n') {
        let (mark, body) = line.split_at(line.len().min(1));
        let mut read = |state: State, keep: bool| {
            let (found, next) = judge.read(body, state);
            if keep {
                out.extend(found.into_iter().map(|r| at + 1 + r.start..at + 1 + r.end));
            }
            next
        };
        match mark {
            " " => (old, new) = (read(old, true), read(new, false)),
            "-" if !line.starts_with("---") => old = read(old, true),
            "+" if !line.starts_with("+++") => new = read(new, true),
            _ => (old, new) = (State::default(), State::default()),
        }
        at += line.len() + 1;
    }
    out
}

/// Folders that hold what others wrote, or what was built.
const OTHERS: &[&str] = &[".git", "node_modules", "target", "dist", "build", "out", "vendor", "venv", ".venv", "__pycache__", ".next", ".cache"];
/// How deep below a project's folder, in how many folders, and up to which size `.env` files are read.
const DEEP: usize = 4;
const FOLDERS: usize = 4_000;
const LARGEST: u64 = 256 * 1024;

/// Reads the `.env` files below `roots` and those right in `beside`. Returns their secrets, and the
/// files.
pub fn collect(roots: &[PathBuf], beside: &[PathBuf]) -> (BTreeSet<String>, Vec<PathBuf>) {
    let mut next: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), DEEP)).chain(beside.iter().map(|b| (b.clone(), 0))).collect();
    let (mut values, mut files) = (BTreeSet::new(), Vec::new());
    for _ in 0..FOLDERS {
        let Some((folder, deep)) = next.pop() else { break };
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if deep > 0 && !OTHERS.contains(&name.as_str()) {
                    // The folders near the top come first.
                    next.insert(0, (entry.path(), deep - 1));
                }
            } else if holds_secrets(&name)
                && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_file() && m.len() <= LARGEST)
                && let Ok(text) = std::fs::read_to_string(entry.path())
            {
                values.extend(values_of(&name, &text));
                files.push(entry.path());
            }
        }
    }
    (values, files)
}

/// What is known about the secrets of the project while they are to be hidden.
#[derive(Default)]
pub(crate) struct Secrets {
    known: Arc<Known>,
    /// All that was ever on disk since the start: output may still show an old one.
    on_disk: BTreeSet<String>,
    /// What stands in open `.env` files, and the revisions of them it was read from.
    open: BTreeSet<String>,
    read: Vec<(DocId, u64)>,
    /// The folders looked through last.
    folders: Option<(Vec<PathBuf>, Vec<PathBuf>)>,
    /// The `.env` files there are. They are watched.
    pub files: Vec<PathBuf>,
    due: bool,
    busy: bool,
    changed: bool,
}

impl Secrets {
    /// Since secrets are to be hidden.
    pub fn are_followed(&self) -> bool {
        self.folders.is_some()
    }

    /// Files may have changed.
    pub fn look_again(&mut self) {
        self.due = true;
    }

    /// What was read from disk. True when other files are to be watched now.
    pub fn found(&mut self, values: BTreeSet<String>, files: Vec<PathBuf>) -> bool {
        self.busy = false;
        let before = self.on_disk.len();
        self.on_disk.extend(values);
        self.changed |= self.on_disk.len() != before;
        std::mem::replace(&mut self.files, files) != self.files
    }
}

impl Session {
    /// What shows in a shorter form in `doc`, and what is hidden.
    pub fn look(&self, doc: &Document) -> Look {
        let (s, large) = (&doc.settings, doc.is_large());
        let hide = || Hide {
            place: doc.place(),
            known: self.secrets.known.clone(),
            found: doc.hidden.clone(),
            growing: doc.kind == DocKind::Output && self.bg.build.is_some(),
        };
        Look { shorten: (s.shorten_long_values && !large).then_some(s.shorten_from), hide: self.hides_secrets(s).then(hide), large }
    }

    /// For the secrets here and there in `doc`.
    pub(crate) fn reader<'a>(&'a self, doc: &'a Document) -> Reader<'a> {
        Reader::new(self.look(doc), &doc.buffer, self.views.values().find(|v| v.doc == doc.id).map(|v| &v.display))
    }

    /// The text of a file that is not open, and the secrets in it, when they are to be hidden.
    pub(crate) fn read_secrets(&self, path: &Path) -> (String, Vec<Range<usize>>) {
        let text = if self.hides_secrets(self.settings()) { std::fs::read_to_string(path).unwrap_or_default() } else { String::new() };
        let secrets = self.secrets_in_file(path, &text);
        (text, secrets)
    }

    /// The secrets in the text of a file, when they are to be hidden.
    pub(crate) fn secrets_in_file(&self, path: &Path, text: &str) -> Vec<Range<usize>> {
        let lang = || self.prefs.detect(Some(path), text.lines().next().unwrap_or_default());
        if self.hides_secrets(self.settings()) { secrets_of(path, lang(), text, &self.secrets.known) } else { Vec::new() }
    }

    /// The name of something in a file at `path`, such as a heading, as it may be shown.
    pub(crate) fn name_shown(&self, path: Option<&Path>, name: &str) -> Veiled {
        let place = Place::of(path, registry().get(self.prefs.detect(path, "")));
        // What has a name in a file of secrets is not one.
        let place = if place.is_secret() { Place::Text } else { place };
        let hide = self.hides_secrets(self.settings());
        if hide { Look::hiding(place, self.secrets.known.clone()) } else { Look::default() }.shown(name)
    }

    /// Hides in the changes that `view` shows what the text of `place` they were made of hides.
    pub(crate) fn hide_changes(&mut self, view: ViewId, place: Place) {
        let known = self.secrets.known.clone();
        let Some(doc) = self.doc_of_mut(view) else { return };
        doc.hidden = Arc::new(secrets_in_changes(place, &doc.buffer.text(), &known));
    }

    /// A project cannot show what the user wants hidden.
    pub(crate) fn hides_secrets(&self, s: &Settings) -> bool {
        s.hide_secrets || self.prefs.user.get("hide_secrets") == Some(&Value::Bool(true))
    }

    /// Whether some of `range` in the text of `view` shows as stars, or may do so.
    pub fn is_hidden(&self, view: ViewId, range: &Range<usize>) -> bool {
        let Some((_, doc)) = self.pair(view).filter(|(_, d)| self.hides_secrets(&d.settings)) else { return false };
        doc.is_large() && range.len() > FAR || !self.reader(doc).secrets(range.clone()).is_empty()
    }

    /// A message as it may be shown: the secrets in it as stars.
    pub fn veiled(&self, text: &str) -> String {
        if !self.hides_secrets(self.settings()) {
            return text.to_owned();
        }
        let look = Look::hiding(Place::Text, self.secrets.known.clone());
        text.split('\n').map(|line| look.shown(line).text).collect::<Vec<_>>().join("\n")
    }

    /// What the tab of `doc` is called: its file, or the first words of a text without one.
    pub fn title_of(&self, doc: &Document) -> String {
        let Some(line) = doc.named_by() else { return doc.title() };
        let head = doc.buffer.line_start(line)..doc.buffer.line_start(line) + doc.buffer.line_head(line).len();
        first_words(&self.reader(doc).shown(head).text)
    }

    /// The first line of a copy of `range` for lists, with its secrets hidden: they may be shown to others
    /// later.
    pub(crate) fn shown_when_copied(&self, doc: &Document, range: Range<usize>) -> String {
        let b = &doc.buffer;
        let lines = b.line_of(range.start)..=b.line_of(range.end);
        let part = |line: usize| {
            let start = b.line_start(line).max(range.start);
            start..b.line_end(line).min(range.end).min(b.snap(start + b.line_head(line).len()))
        };
        let Some(first) = lines.take(100).map(part).find(|r| !b.slice_cow(r.clone()).trim().is_empty()) else { return String::new() };
        let look = Look { large: doc.is_large(), ..Look::hiding(doc.place(), self.secrets.known.clone()) };
        let mut reader = if self.hides_secrets(&doc.settings) { self.reader(doc) } else { Reader::new(look, b, None) };
        reader.shown(first).excerpt(200).text
    }

    /// The same for `text` that was copied out of `doc` without a place in it, as Vim copies: its first line
    /// that is not blank, read as a line of that kind of file.
    pub(crate) fn shown_when_copied_from(&self, doc: &Document, text: &str) -> String {
        let first = text.split('\n').map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        let look = Look { large: doc.is_large(), ..Look::hiding(doc.place(), self.secrets.known.clone()) };
        look.shown(first).excerpt(200).text
    }

    /// Stars are one thing: a caret that went into them goes on to their other side, and a selection
    /// takes in all of what they stand for. `before` is where the carets were.
    pub(crate) fn leave_stars(&mut self, id: ViewId, before: &Selections) {
        if !self.pair(id).is_some_and(|(_, doc)| self.hides_secrets(&doc.settings)) {
            return;
        }
        self.sync_view(id);
        let Some((view, doc)) = self.pair_mut(id) else { return };
        let edge = |at: usize, forward: bool| {
            let secret = view.display.secrets_at(&doc.buffer, &(at..at)).pop();
            secret.map_or(at, |s| if forward { s.end } else { s.start })
        };
        let mut old = before.iter();
        let sels = view.sels.map(|sel| {
            let moved = old.next().filter(|old| sel.is_empty() || old.anchor == sel.anchor);
            let forward = moved.map_or(sel.head >= sel.anchor, |old| sel.head > old.head);
            let head = edge(sel.head, forward);
            let anchor = if sel.is_empty() { head } else { edge(sel.anchor, sel.is_reversed()) };
            if (anchor, head) == (sel.anchor, sel.head) { *sel } else { Sel::new(anchor, head) }
        });
        if sels != view.sels {
            view.sels = sels;
        }
    }

    /// Keeps up with the `.env` files of the project and the open ones. True when others are hidden
    /// now.
    pub(crate) fn follow_secrets(&mut self) -> bool {
        if !self.hides_secrets(self.settings()) {
            if !self.secrets.read.is_empty() || self.secrets.are_followed() {
                self.secrets = Secrets::default();
            }
            return false;
        }
        let name = |d: &Document| d.path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let holds = |d: &&Document| d.place().is_secret() && holds_secrets(&name(d)) && d.buffer.len() as u64 <= LARGEST;
        let mut docs: Vec<&Document> = self.docs.values().filter(holds).collect();
        docs.sort_by_key(|d| d.id);
        let read: Vec<(DocId, u64)> = docs.iter().map(|d| (d.id, d.buffer.rev())).collect();
        let open = (read != self.secrets.read).then(|| docs.iter().flat_map(|d| values_of(&name(d), &d.buffer.text())).collect::<BTreeSet<_>>());
        let roots = self.project.roots();
        let mut beside: Vec<PathBuf> = self.docs.values().filter_map(|d| Some(d.path.as_ref()?.parent()?.to_owned())).collect();
        beside.retain(|b| !roots.iter().any(|r| b.starts_with(r)));
        beside.sort();
        beside.dedup();
        if let Some(open) = open {
            self.secrets.read = read;
            self.secrets.changed |= open != self.secrets.open;
            self.secrets.open = open;
        }
        let folders = (roots, beside);
        if !self.secrets.busy && (self.secrets.due || self.secrets.folders.as_ref() != Some(&folders)) {
            (self.secrets.busy, self.secrets.due) = (true, false);
            self.secrets.folders = Some(folders.clone());
            let (roots, beside) = folders;
            let (tx, wake) = (self.done.0.clone(), self.wake.clone());
            let _ = std::thread::Builder::new().name("secrets".into()).spawn(move || {
                let (values, files) = collect(&roots, &beside);
                let _ = tx.send(Done::Secrets { values, files });
                wake();
            });
        }
        let changed = std::mem::take(&mut self.secrets.changed);
        if changed {
            self.secrets.known = Arc::new(Known::new(self.secrets.on_disk.union(&self.secrets.open)));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with a point for each secret.
    fn shown(text: &str, place: Place, known: &Known) -> String {
        let (secrets, _) = Judge { place, known, every: true }.read(text, State::default());
        secrets.into_iter().rev().fold(text.to_owned(), |mut text, r| {
            text.replace_range(r, "\u{2022}");
            text
        })
    }

    #[test]
    fn known_values_are_hidden_in_other_texts_without_their_name() {
        let env = "DB_PASSWORD=hunter2\nAPI_KEY=p@ss/w0rd-long\nFLAG_SECRET=1\nOLD_TOKEN=true\nPIN=4821\nROOT_PASSWORD=Root\nPORT=3000\nPGPASSWORD=plumWord\nLOGIN=me:peach77\nX=Zk3vQ9tTn7LwBd2RyE8m\nHOST=db.example.com\nY=0123456789abcdef0123456789abcdef\nWALLET=0x0123456789abcdef0123456789abcdef01234567\n";
        let values = values_of(".env", env);
        assert_eq!(
            Vec::from_iter(&values),
            ["0123456789abcdef0123456789abcdef", "4821", "Zk3vQ9tTn7LwBd2RyE8m", "hunter2", "p@ss/w0rd-long", "peach77", "plumWord"]
        );
        let known = Known::new(values.iter());
        for (place, text, out) in [
            (Place::Text, "hello hunter2, hunter22 and 4821; 14821", "hello \u{2022}, hunter22 and \u{2022}; 14821"),
            (Place::Text, "GET /?q=p%40ss%2Fw0rd-long", "GET /?q=\u{2022}"),
            (Place::Text, "P@SS/W0RD-LONG", "\u{2022}"),
            (Place::Text, "echo p@ss/w0rd-long | base64: cEBzcy93MHJkLWxvbmcK", "echo \u{2022} | base64: \u{2022}"),
            (Place::Text, "a plumWord b", "a \u{2022} b"),
            (Place::Code, "let a = 4821; plumWord(); // p@ss/w0rd-long", "let a = 4821; plumWord(); // \u{2022}"),
        ] {
            assert_eq!(shown(text, place, &known), out, "{place:?}");
        }
    }

    #[test]
    fn files_of_logins_have_a_password_in_each_line() {
        let found = |name: &str, text: &str| Vec::from_iter(values_of(name, text));
        assert_eq!(found(".pgpass", "db.example.com:5432:shop:me:plum-9\n"), ["plum-9"]);
        assert_eq!(found(".htpasswd", "me:$apr1$abcd\nyou:$apr1$efgh\n"), ["$apr1$abcd", "$apr1$efgh"]);
        assert_eq!(found("db_password.txt", "plum-9\n"), ["plum-9"]);
        assert!(found("passwords.txt", "dragon\nmonkey\n").is_empty());
        assert_eq!(
            found(".env", "APP_KEY=base64:a2V5LWZvci10aGUtc2hvcC0yMDI2\n"),
            ["a2V5LWZvci10aGUtc2hvcC0yMDI2", "base64:a2V5LWZvci10aGUtc2hvcC0yMDI2"]
        );
    }

    #[test]
    fn what_is_still_being_written_may_begin_with_a_secret() {
        let known = Known::new(["plum-Orchard-42".to_owned()].iter());
        for (line, from) in [("login plum-Orch", Some(6)), ("login pl", Some(6)), ("apl", None), ("login p", None), ("login", None), ("", None)] {
            assert_eq!(known.begun(line).map(|r| r.start), from, "{line}");
        }
        assert_eq!(Known::default().begun("plum"), None);
    }

    #[test]
    fn env_files_are_found_below_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(".env", "A_TOKEN=alpha-one\n");
        write(".env.example", "A_TOKEN=alpha-none\n");
        write("app/.env.local", "A_TOKEN=alpha-two\n");
        write("app/main.rs", "const PASSWORD: &str = \"not-this\";\n");
        write("node_modules/x/.env", "A_TOKEN=alpha-three\n");
        let (found, files) = collect(&[dir.path().to_owned()], &[]);
        assert_eq!(files.len(), 2);
        assert_eq!(Vec::from_iter(&found), ["alpha-one", "alpha-two"]);
        assert_eq!(collect(&[], &[dir.path().join("app")]).1.len(), 1);
    }

    #[test]
    fn files_tell_by_their_name_what_they_hold() {
        let plain = registry().get(LangId::PLAIN);
        for (name, place) in [
            (".env", Place::Env),
            (".env.production", Place::Env),
            ("shop.env", Place::Env),
            (".npmrc", Place::Env),
            ("secrets.yaml", Place::Env),
            ("secrets.rs", Place::Text),
            ("server.pem", Place::Key),
            ("ID_RSA", Place::Key),
            (".pgpass", Place::Key),
            ("package.json", Place::Packages),
            ("src/locales/de.json", Place::Nameless),
            ("environment.txt", Place::Text),
            ("notes.txt", Place::Text),
            // Copies left behind, and the files of a single secret.
            (".env~", Place::Env),
            ("prod.env.bak", Place::Env),
            (".env-local", Place::Env),
            ("rootkey.csv", Place::Env),
            ("db_password.txt", Place::Key),
            (".vault_pass", Place::Key),
            ("passwd", Place::Text),
            ("secret-santa.txt", Place::Text),
            ("passwords.txt", Place::Key),
            ("app.gradle", Place::Code),
            (".bash_history", Place::Shell),
            ("config.fish", Place::Shell),
        ] {
            assert_eq!(Place::of(Some(Path::new(name)), plain), place, "{name}");
        }
        // Else the language says it, so a script hides a value that has no quotes and a program does not.
        for (key, line) in [("shell", "API_KEY=\u{2022} run"), ("rust", "API_KEY=x1 run"), ("yaml", "API_KEY=\u{2022}")] {
            let place = Place::of(Some(Path::new("deploy")), registry().by_name(key).map(|l| registry().get(l)).unwrap());
            assert_eq!(shown("API_KEY=x1 run", place, &Known::default()), line, "{key}");
        }
    }
}
