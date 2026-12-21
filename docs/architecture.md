# NoteBrace architecture

NoteBrace is a native code editor, forked from WordCraft. Everything the user can do is a command
with a stable id; menus, keys, the list of commands, the `notebrace` command line and the control channel
all run the same commands.

| Layer | Crate | Job |
|---|---|---|
| 0 | `text` | Rope buffer (UTF-8 byte offsets), selections, transactions, undo |
| 0 | `syntax` | Line lexer, language definitions, live highlighter, symbols |
| 0 | `search` | Fuzzy matching, find and replace, project file index, find in files |
| 0 | `tools` | Snippets, build recipes, git, line diff, whole-text transforms |
| 0 | `memory` | The files of a web page: a tree in memory that `files` and `search` use there in place of the disk |
| 0 | `files` | Reading and encodings, crash-safe writing (from WordCraft), a store for unsaved text, file watching |
| 0 | `bytes` | Files of any size as bytes: reading, searching, readable parts, what is where, what bytes mean |
| 0 | `config` | Settings, key bindings, colour schemes, interface theme |
| 0 | `meaning` | The search by meaning in the settings window, with its word model |
| 0 | `kinds` | The kinds of files it opens, for the packages and the settings window; who a double click gives them to |
| 0 | `servers` | Language servers: which are installed, and talking to them |
| 1 | `vim` | The keys of Vim: modes, motions, operators, registers and the line for commands, for any text it is given |
| 2 | `engine` | `Session`: documents, views, groups, projects, and the command registry |
| 3 | `ui` | The egui front end |
| app | `notebrace`, `notebrace-cli` | The desktop app and the `notebrace` command line |
| app | `notebrace-web` | The editor in a web page, compiled to WebAssembly ([web.md](web.md)) |

Layer 0 crates do not depend on each other, except on `memory`, which depends on nothing. Nothing below `ui`
depends on egui or a window.

## Rules

- A path that is shown, kept or given to another program is made whole with `notebrace_files::canonical`.
  The standard library's `canonicalize` gives it as `\\?\C:\...` on Windows, which people and many
  programs do not read.
- Positions are **UTF-8 byte offsets**. Column positions inside a line are byte offsets in that line.
- Text in memory always uses `\n`. The file's line ending and encoding are kept beside it.
- No `unsafe`. Code outside tests does not panic on user input: no `unwrap` on anything a file, a
  setting or a keystroke can influence.
- Own work: code, texts, icons, colour schemes and file formats are written for this project or come
  under the licences in [NOTICE](../NOTICE). Nothing is copied from other products.
- Background work runs on a thread, reports through a channel, calls the `wake` callback it was
  given, and stops when its handle is dropped. In a web page, which has one thread, it runs at once and
  reports the same way ([web.md](web.md)).
- Code that touches the disk, the clock, threads or programs has a branch for `target_family = "wasm"`
  where the browser does not have them. Times come from `web_time`, which is the standard library's on a
  desktop.

## Contracts

What the crates offer to each other, shortened: a crate may export more, and the source says it in
full. Whoever changes one of these changes it here too. `crates/config/tests/docs.rs` fails when a name
below is not in the code of its crate.

### `notebrace_syntax`

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Scope { Text, Comment, DocComment, Keyword, KeywordControl, KeywordOperator, Storage, StorageModifier,
    String, StringEscape, StringRegex, StringInterpolation, Number, Constant, Variable, VariableParameter,
    VariableLanguage, Function, FunctionDef, Type, TypeDef, Namespace, Macro, Attribute, Property, Tag,
    TagAttribute, Punctuation, Bracket, Operator, Heading, Bold, Italic, Strike, Link, Code, Quote, ListMarker,
    Inserted, Deleted, Changed, Invalid, Label }
impl Scope {
    pub const ALL: &'static [Scope];
    /// Dotted name, general to specific: "comment", "comment.doc", "keyword.control", "string.escape",
    /// "entity.function", "entity.type", "function.call", "markup.heading", "diff.inserted"...
    pub fn name(self) -> &'static str;
    pub fn is_comment(self) -> bool;
    pub fn is_string(self) -> bool; // any String* scope except StringInterpolation
}
/// Byte range in one line. Sorted, not overlapping; a gap is `Scope::Text`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Token { pub start: u32, pub end: u32, pub scope: Scope }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct LangId(pub u16);
impl LangId { pub const PLAIN: LangId = LangId(0); }

pub struct Language {
    pub id: LangId,
    pub key: String,   // "rust"
    pub name: String,  // "Rust"
    pub extensions: Vec<String>,  // without the dot, lower case
    pub file_names: Vec<String>,  // "Makefile", "Cargo.lock"
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub brackets: Vec<(char, char)>,
    pub indent: IndentRules,
    /// (use tabs, width) when the language has a strong convention (Go, Makefile, Python).
    pub default_indent: Option<(bool, usize)>,
    pub fold: FoldStyle,
}
/// `increase`: the next line is one level deeper after a line matching it. `decrease`: a line
/// matching it goes one level back while it is typed. Both see the line without strings/comments.
pub struct IndentRules { pub increase: Option<regex::Regex>, pub decrease: Option<regex::Regex>, pub brackets: bool }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldStyle { Indent, Heading }

pub fn registry() -> &'static Registry;          // built once from the bundled definitions
impl Registry {
    pub fn languages(&self) -> &[Language];       // index == LangId.0; 0 is Plain Text
    pub fn get(&self, id: LangId) -> &Language;   // out of range gives Plain Text
    pub fn by_key(&self, key: &str) -> Option<LangId>;
    pub fn by_name(&self, name: &str) -> Option<LangId>;  // case-insensitive, key or name or extension
    pub fn detect(&self, path: Option<&std::path::Path>, first_line: &str) -> LangId;
}

/// What the lexer carries from one line to the next. Cheap to clone and compare.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct LineState { /* private */ }
impl LineState { pub fn language(&self) -> LangId; } // innermost embedded language (JS inside HTML)
pub fn initial_state(lang: LangId) -> LineState;
/// `line` has no line ending. Clears and fills `out`; returns the state for the next line.
pub fn lex_line(state: &LineState, line: &str, out: &mut Vec<Token>) -> LineState;

pub trait Lines { fn line_count(&self) -> usize; fn line(&self, i: usize) -> std::borrow::Cow<'_, str>; }

/// Per-document token cache.
pub struct Highlighter { /* private */ }
impl Highlighter {
    pub fn new(lang: LangId) -> Self;
    pub fn lang(&self) -> LangId;
    pub fn set_lang(&mut self, lang: LangId);
    /// Lines `first .. first + old` were replaced by `new` lines. Cached tokens after them shift and
    /// stay (stale but usable) until `advance` proves them right or re-lexes them.
    pub fn invalidate(&mut self, first: usize, old: usize, new: usize);
    /// Lex until every line below `upto` is valid or `budget` is spent. True when valid to `upto`.
    /// Stops early when a re-lexed line ends in the state cached before the edit.
    pub fn advance(&mut self, lines: &dyn Lines, upto: usize, budget: std::time::Duration) -> bool;
    pub fn valid_to(&self) -> usize;
    pub fn tokens(&self, line: usize) -> &[Token];           // empty when never lexed
    pub fn state_before(&self, line: usize) -> LineState;    // best known
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SymbolKind { Function, Method, Type, Module, Constant, Variable, Macro, Heading, Selector, Key, Tag, Other }
impl SymbolKind { pub fn label(self) -> &'static str; pub fn letter(self) -> char; }
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Symbol { pub name: String, pub kind: SymbolKind, pub line: usize, pub start: usize, pub end: usize, pub depth: usize }
pub fn symbols(lang: LangId, lines: &dyn Lines) -> Vec<Symbol>;
```

### `notebrace_search`

```rust
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;
pub mod fuzzy {
    pub struct Match { pub score: i32, pub positions: Vec<usize> } // byte offsets into the candidate, ascending
    pub fn score(query: &str, candidate: &str) -> Option<Match>;   // empty query: score 0
    pub fn score_path(query: &str, path: &str) -> Option<Match>;   // file name counts most; `/` in the query matches folders
    pub fn rank<T>(query: &str, items: &[T], key: impl Fn(&T) -> &str, limit: usize) -> Vec<(usize, Match)>; // best first, stable
}
pub mod by_name {
    pub enum Target { None, Line { line: usize, column: Option<usize> }, Symbol(String), Text(String) } // 1-based
    pub struct Query { pub file: String, pub target: Target }
    pub fn parse(input: &str) -> Query; // "src/ma:120:5", "main@render", "#todo", "@", "C:\x.rs" stays a path
}
pub mod find {
    #[derive(Clone, PartialEq, Eq, Debug, Default)]
    pub struct Options { pub regex: bool, pub case_sensitive: bool, pub whole_word: bool, pub preserve_case: bool }
    #[derive(Clone)] pub struct Finder { /* private */ }
    impl Finder {
        pub fn new(pattern: &str, options: &Options) -> Result<Finder, String>; // message for the user
        pub fn find_all(&self, text: &str) -> Vec<Range<usize>>;
        pub fn find_in(&self, text: &str, range: Range<usize>) -> Vec<Range<usize>>; // anchors and \b see the whole text
        pub fn next(&self, text: &str, from: usize, wrap: bool) -> Option<Range<usize>>;
        pub fn prev(&self, text: &str, before: usize, wrap: bool) -> Option<Range<usize>>;
        pub fn expand(&self, text: &str, found: &Range<usize>, replacement: &str) -> String; // $1 ${name} \1 \n \t \U \L \E \u \l, preserve_case
        pub fn count(&self, text: &str, limit: usize) -> usize;
    }
    pub fn escape(literal: &str) -> String;
}
pub mod index {
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct FileEntry { pub path: PathBuf, pub root: usize, pub rel: String } // rel uses '/'
    #[derive(Clone, Debug, Default, PartialEq)] pub struct ScanOptions { pub file_exclude: Vec<String>, pub folder_exclude: Vec<String>, pub use_gitignore: bool, pub max_files: usize }
    pub struct FileIndex { /* private */ }
    impl FileIndex {
        pub fn scan(roots: Vec<PathBuf>, options: ScanOptions, wake: Wake) -> FileIndex; // returns at once
        pub fn files(&self) -> Arc<Vec<FileEntry>>;  // what is known so far, sorted by rel when done
        pub fn is_done(&self) -> bool;
        pub fn truncated(&self) -> bool;
    }
}
pub mod in_files {
    #[derive(Clone, Debug)] pub struct Request { pub pattern: String, pub options: super::find::Options, pub roots: Vec<PathBuf>,
        pub open_texts: Vec<(PathBuf, Arc<str>)>, // unsaved buffers searched instead of the file on disk
        pub filter: String, // "src/, *.rs, -*/target/*": folders and globs to include, `-` excludes
        pub scan: super::index::ScanOptions, pub max_file_size: u64, pub max_matches: usize,
        pub older: Option<Older>, // reads what is text but not Unicode
        pub marks: Option<Marks> } // what to point out in the files with hits, such as secrets: ranges for a path and its text
    #[derive(Clone, Debug, PartialEq)] pub struct LineHit { pub line: usize, pub text: String, pub spans: Vec<Range<usize>>, // 0-based line, byte spans in text
        pub offset: usize, pub cut: bool } // of a very long line only a part is kept
    #[derive(Clone, Debug, PartialEq)] pub struct FileHits { pub path: PathBuf, pub hits: Vec<LineHit>, pub before: BTreeMap<usize, String>, pub after: BTreeMap<usize, String>, // lines around the hits, by number
        pub marks: Vec<(usize, Range<usize>)> } // what `marks` found in those lines: the line and the part of it
    #[derive(Clone, Debug, PartialEq, Default)] pub struct Summary { pub files_searched: usize, pub files_matched: usize, pub matches: usize, pub cancelled: bool, pub truncated: bool,
        pub problem: Option<String>, pub left_out: LeftOut }
    #[derive(Clone, Debug, PartialEq, Default)] pub struct LeftOut { pub large: usize, pub not_text: usize, pub unreadable: usize, pub excluded: usize } // files that were not searched
    impl LeftOut { pub fn text(&self, limit: u64) -> Option<String>; } // in words for the user
    pub enum Event { File(FileHits), Done(Summary) }
    pub struct Job { /* private; dropping it cancels */ }
    pub fn start(request: Request, wake: Wake) -> Result<Job, String>;
    impl Job { pub fn poll(&self) -> Vec<Event>; pub fn cancel(&self); pub fn searched(&self) -> usize; }
    /// Where a line of the results buffer leads.
    #[derive(Clone, Debug, PartialEq)] pub struct Jump { pub path: PathBuf, pub line: usize, pub column: usize }
    pub struct Formatted { pub text: String, pub jumps: Vec<Option<Jump>> /* one per line */, pub match_spans: Vec<Range<usize>> /* bytes in text */, pub marks: Vec<Range<usize>> /* what `Request::marks` found, the same way */ }
    pub fn format(request: &Request, files: &[FileHits], summary: Option<&Summary>, context: usize) -> Formatted;
    /// Reads, replaces in memory and returns the new text per file; the caller writes.
    pub fn replace_in_text(text: &str, request: &Request, replacement: &str) -> Result<(String, usize), String>;
}
```

### `notebrace_tools`

```rust
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;
pub mod snippet {
    /// `$1`, `${1:default}`, nested defaults, `${1|a,b|}`, mirrors, `$0`, `$NAME`, `${NAME:fallback}`, `${1/re/fmt/flags}`, `\$`.
    #[derive(Clone, Debug)] pub struct Snippet { /* private */ }
    pub fn parse(body: &str) -> Result<Snippet, String>;
    pub struct Context { pub vars: BTreeMap<String, String>, pub indent: String /* put before every line but the first */, pub tab: String /* what "\t" becomes */ }
    #[derive(Clone, Debug, PartialEq)] pub struct Expansion { pub text: String, pub stops: Vec<Stop> } // in visiting order, $0 last (added at the end when absent)
    #[derive(Clone, Debug, PartialEq)] pub struct Stop { pub number: u32, pub ranges: Vec<Range<usize>> /* first is the editable one, the rest mirror it */, pub choices: Vec<String> }
    impl Snippet { pub fn expand(&self, cx: &Context) -> Expansion; }
    #[derive(Clone, Debug, PartialEq)] pub struct SnippetDef { pub trigger: String, pub label: String, pub body: String, pub languages: Vec<String> /* keys, empty = all */ }
    pub fn builtin() -> &'static [SnippetDef];
    pub fn load_dir(dir: &Path) -> (Vec<SnippetDef>, Vec<String> /* problems */); // *.json: {"language": "rust", "snippets": [{trigger,label,body}]}
}
pub mod build {
    #[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)] #[serde(default)]
    pub struct Recipe { pub name: String, pub languages: Vec<String>, pub files: Vec<String> /* globs that select it, "Cargo.toml" */,
        pub run: Vec<String>, pub shell: String /* for /bin/sh, or cmd.exe on Windows */, pub start_in: String, pub env: BTreeMap<String,String>, pub problem_pattern: String, pub detail_pattern: String,
        pub tasks: Vec<Task> }
    pub struct Task { pub name: String, pub run: Vec<String>, pub shell: String } // same derives; without a command it runs the recipe's
    pub fn builtin() -> &'static [Recipe];
    pub fn load_dir(dir: &Path) -> (Vec<Recipe>, Vec<String>);
    /// file, file_path, file_name, file_base_name, file_extension, folder, project_path, project_name, packages... `${folder:${file_path}}` fallbacks
    pub fn variables(file: Option<&Path>, folder: Option<&Path>, project: Option<&Path>) -> BTreeMap<String, String>;
    pub fn expand(text: &str, vars: &BTreeMap<String, String>) -> String;
    pub fn choose<'a>(all: &'a [Recipe], language: &str, file: Option<&Path>, folder: Option<&Path>) -> Vec<&'a Recipe>; // best first
    pub enum Event { Output(String), Finished { code: Option<i32>, seconds: f64, killed: bool }, Failed(String) }
    pub struct Job { /* dropping it kills the process group */ }
    pub fn start(system: &Recipe, task: Option<usize>, vars: &BTreeMap<String, String>, wake: Wake) -> Result<Job, String>;
    impl Job { pub fn poll(&mut self) -> Vec<Event>; pub fn kill(&mut self); pub fn command_line(&self) -> &str; pub fn start_in(&self) -> &Path; }
    pub fn search_path() -> OsString; // the PATH of the user's login shell; the first call may take three seconds
    #[derive(Clone, Debug, PartialEq)] pub struct Problem { pub path: PathBuf, pub line: usize, pub column: usize, pub message: String, pub output_line: usize } // 1-based line/column
    pub fn problems(system: &Recipe, output: &str, start_in: &Path) -> Vec<Problem>;
}
pub mod git {
    pub fn repo_root(path: &Path) -> Option<PathBuf>;                 // reads the file system, no process
    pub fn branch(root: &Path) -> Option<String>;                     // reads .git/HEAD (worktrees too)
    pub fn head_text(root: &Path, file: &Path) -> Result<Option<Vec<u8>>, String>; // `git show`, None = not tracked
    #[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum FileStatus { Modified, Added, Untracked, Deleted, Renamed, Conflicted, Ignored }
    pub fn status(root: &Path) -> Result<BTreeMap<PathBuf, FileStatus>, String>; // porcelain v2 -z
}
pub mod diff {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum HunkKind { Added, Modified, Deleted }
    #[derive(Clone, PartialEq, Eq, Debug)] pub struct Hunk { pub kind: HunkKind, pub new: Range<usize>, pub old: Range<usize> } // 0-based lines; Deleted has an empty `new` at the line it sits above
    pub fn hunks(old: &str, new: &str) -> Vec<Hunk>;
    pub fn unified(old: &str, new: &str, old_name: &str, new_name: &str) -> String;
}
pub mod transform {
    pub struct SortOptions { pub case_sensitive: bool, pub reverse: bool, pub unique: bool, pub numeric: bool }
    pub fn sort_lines(text: &str, o: &SortOptions) -> String; // keeps whether the text ends in '\n'
    pub fn reverse_lines(&str) -> String; pub fn unique_lines(&str) -> String; pub fn shuffle_lines(text: &str, seed: u64) -> String;
    pub fn upper(&str) -> String; pub fn lower(&str) -> String; pub fn title(&str) -> String; pub fn swap(&str) -> String;
    pub fn snake(&str) -> String; pub fn camel(&str) -> String; pub fn kebab(&str) -> String; pub fn pascal(&str) -> String;
    pub fn wrap_paragraph(text: &str, width: usize, tab: usize) -> String; // keeps indentation and comment or list prefixes
    pub fn tabs_to_spaces(text: &str, tab: usize) -> String; pub fn spaces_to_tabs(text: &str, tab: usize) -> String; // indentation only for the second
    pub fn trim_trailing(text: &str) -> String;
    pub fn detect_indent(text: &str) -> Option<(bool /* tabs */, usize)>;
    pub fn encode_base64 / decode_base64 / url_encode / url_decode / html_encode / html_decode: fn(&str) -> Result<String, String>;
    pub mod data { // JSON, JSON Lines, and what JavaScript and Python print; only white space changes
        pub fn lay_out(text: &str, unit: &str, base: &str) -> Result<(String, Dialect), Refused>; pub fn squeeze(text: &str) -> Result<(String, Dialect), Refused>;
        pub fn squeezed(head: &str, more: bool) -> Option<Dialect>;    // data on one line
        pub fn unit_of(text: &str) -> String;
    }
    pub mod code { // source code; see "Laying out code" below
        pub enum Code { Html, Css, Scss, Less, JavaScript, Jsx, TypeScript, Tsx, Xml, Python, C, Cpp, CSharp, Java, QSharp, Rust } // name(), may_start_a_program(), NAMES
        pub struct Style { pub tabs: bool, pub width: usize, pub line: usize /* the longest */, pub path: Option<PathBuf>, pub projects: Vec<PathBuf> /* no program is taken from there */ }
        pub struct Laid { pub text: String, pub by: Option<&'static str> /* the program that did it */ } pub struct Trouble { pub at: Option<usize>, pub why: Cow<'static, str> } // message(text)
        pub fn format(text: &str, code: Code, style: &Style) -> Result<Laid, Trouble>;
        pub fn format_lines(text: &str, code: Code, style: &Style, ranges: &[Range<usize>]) -> Result<Laid, Trouble>; // whole statements around them
        pub struct Places; impl Places { pub fn new(old: &str, new: &str) -> Places; pub fn of(&self, at: usize) -> usize; } // where a caret goes
    }
}
pub mod tag { // HTML/XML
    pub fn close_tag(before: &str) -> Option<String>;                  // "</div>" for the innermost open element
    pub fn matching_tag(text: &str, offset: usize) -> Option<(Range<usize>, Range<usize>)>; // name ranges of the pair around/at offset
    pub fn enclosing(text: &str, sel: Range<usize>) -> Option<(Range<usize> /* inner */, Range<usize> /* outer */)>;
    pub fn wrap(text: &str, tag: &str) -> (String, Vec<Range<usize>>);   // wrapped text, ranges of the two names
}
pub mod abbreviation { pub fn expand(abbr: &str, language: &str) -> Option<String /* a snippet body */>; } // `ul>li*3.item{$}` for HTML, `m10` for CSS; our own small grammar
```

**Laying out code.** Who does it: `malva` CSS, SCSS and Less; `markup_fmt` HTML, with styles and scripts in
it given to the others, and with every `<?php ?>`, `<% %>`, `{{ }}` and `{% %}` hidden from it as one word
(`templates.rs`); the formatter of `swc` JavaScript and TypeScript; that of `ruff` Python; our own
`code/xml.rs` XML. For C, C++, C#, Java and Rust first `clang-format` or `rustfmt` from the absolute folders of
the user's PATH, never from a project. Without them, and for Q#, `code/tidy` works on tokens: it changes
white space inside of lines, indentation and empty lines, and keeps a line as it is where it is not sure.

Nobody is trusted with people's code. After every layout the text is read again and compared with the one
before: for our own layout nothing but white space outside of texts and comments may differ, for a library
or a program the tokens, the comments and (in Python, JavaScript and TypeScript) the syntax tree have to be
the same, but for a short list in `same.rs`, `script.rs`, `css.rs`, `html.rs` and `python.rs`. Then it is laid out
again until nothing changes. If any of this fails, the text stays as it is. The libraries run in a thread
with a large stack, and what is nested too deeply for them is refused before.

`tests/layout.rs` has a file for every language, and random texts that have to say the same afterwards.
`LAYOUT_LIST=<file with paths> cargo test -p notebrace-tools --release --test layout real_files -- --ignored --nocapture`
tries real code. `crates/unicode-names` stands in for a large table that only the reader of Python asks for.

### `notebrace_files`

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)] pub struct Encoding(/* private */);
impl Encoding { pub const UTF8; pub const UTF8_BOM; pub const UTF16_LE; pub const UTF16_BE; // with BOM
    pub fn name(&self) -> &str; pub fn by_name(&str) -> Option<Encoding>; pub fn all() -> &'static [Encoding]; }
#[derive(Clone, Copy, ...)] pub enum LineEnding { Unix, Windows, OldMac } // label(), as_str(), native()
pub struct Loaded { pub text: String /* '\n' only */, pub encoding: Encoding, pub line_ending: LineEnding, pub mixed_endings: bool, pub lossy: bool, pub binary: bool, pub stamp: Stamp }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)] pub struct Stamp { .. } // modified time, length, content hash
#[derive(thiserror::Error, Debug)] pub enum FileError { NotFound, TooLarge { size: u64, limit: u64 }, NotAFile, Denied, ChangedOnDisk, CannotEncode { character: char, encoding: String }, Io(String) } // friendly Display
pub fn load(path: &Path, reopen_as: Option<&Encoding>) -> Result<Loaded, FileError>;
pub struct SaveOptions { pub encoding: Encoding, pub line_ending: LineEnding, pub expect: Option<Stamp> /* refuse if the file is different from this */ }
pub fn save(path: &Path, text: &str, options: &SaveOptions) -> Result<Stamp, FileError>; // atomic; keeps mode, owner-ish metadata, symlink target, hard-link behaviour of WordCraft's writer
pub fn stamp(path: &Path) -> Result<Stamp, FileError>;
pub fn looks_binary(path: &Path) -> Result<bool, FileError>; // from the start of the file; what `load` says in `binary`
pub fn canonical(path: &Path) -> io::Result<PathBuf>; // links resolved, as the disk spells it, without `\\?\` where Windows can do without
pub mod dirs { pub fn settings() -> PathBuf; pub fn user() -> PathBuf; pub fn session() -> PathBuf; pub fn set_root(PathBuf) } // ~/Library/Application Support/NoteBrace; NOTEBRACE_HOME overrides
pub mod store { // JSON values written atomically; a damaged file is set aside, never fatal
    pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T>; pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), FileError>; }
pub mod watch { pub struct Watcher; pub enum Change { Changed(PathBuf), Removed(PathBuf), Folder(PathBuf) }
    impl Watcher { pub fn new(wake: Wake) -> Watcher; pub fn set_files(&mut self, Vec<PathBuf>); pub fn set_folders(&mut self, Vec<PathBuf>); pub fn poll(&mut self) -> Vec<Change>; } }
pub mod ops { pub fn create_file, create_folder, rename, duplicate, trash: fn(..) -> Result<PathBuf, FileError>; pub fn reveal(path: &Path) -> Result<(), FileError>; }
pub mod control_key { .. } // from WordCraft's control-key crate, renamed
pub mod fs { pub fn read_to_string, create_dir_all, exists, is_dir, is_file, len, list } // the standard library's on a desktop, notebrace_memory in a web page
```

In a web page `load`, `save`, `stamp` and `fs` read and write `notebrace_memory::shared()`, and
`Watcher::poll` reports what the page put there or took away since it last looked.

### `notebrace_bytes`

A file that is no text opens as bytes, whatever its size. `Source` reads pages of 64 KiB when they are
asked for and keeps some of them. It opens the file for each page, so that the file can be replaced and
its disk taken out. `has_changed` says when a page came from another version than the one that was opened,
or from none; the engine then opens the file anew. Everything that looks through the whole file is a `Job`.

```rust
pub struct Source; impl Source { pub fn open(path: &Path) -> io::Result<Source>; pub fn len(&self) -> u64;
    pub fn bytes(&self, range: Range<u64>) -> Vec<u8>; // fewer when the file ends before
    pub fn is_current(&self) -> bool; pub fn has_changed(&self) -> bool; .. }
pub struct Job<T>; impl<T> Job<T> { pub fn take(&mut self) -> Option<T>; pub fn is_done(&self) -> bool; pub fn bytes_read(&self) -> u64; .. }
pub enum Sort { Zero, Readable, Control, High, Full } // impl: of(byte), ALL
pub mod search { pub struct Needle; // bytes(&[u8]), text(&str, exact_case): as UTF-8 and as UTF-16
    pub fn seek(Arc<Source>, Needle, from: Range<u64>, forward: bool, wrap: bool, Wake) -> Job<Sought>; pub fn all(..) -> Job<Vec<Range<u64>>>; }
pub mod strings { pub fn list(Arc<Source>, from: u64, most: usize, Wake) -> Job<Piece>; } // the readable parts
pub mod overview { pub fn sum_up(Arc<Source>, Wake) -> Job<Vec<Part>>; } // sorts of bytes and how random, in up to 4096 parts
pub mod meaning { pub fn meanings(bytes: &[u8]) -> Vec<Meaning>; } // numbers, characters, dates, in both byte orders
pub mod known { pub fn known(head: &[u8]) -> Option<Known>; } // the type of file, by its first bytes
pub mod form { pub enum Form { Hex, Text, C, Rust, Python, Base64 } } // what a copy is written as
```

In the engine such a file is a `Document` with `binary` set, an empty buffer and `bytes`; a text can have
`bytes` too, once a tab shows it so. The tab's side of it is `View::bytes`: the form it is shown in, the
caret and the selection. `Session::run` hands the commands that mean something else among bytes to
`engine/src/bytes/act.rs`, and refuses the others about text. Nothing ever writes to the file. The window
calls `Session::sync_bytes` before it draws them, which starts and picks up the background work, and shows
nothing while `Session::hides_bytes`.

### `notebrace_config`

```rust
pub struct Settings { .. } // every setting as a typed pub field with a default; `Settings::from_layers(&[&serde_json::Value])` later layers win; unknown keys reported
pub mod settings { pub const DEFAULT_TEXT: &str; /* commented JSON shown to the user */ pub fn parse(text: &str) -> Result<Value, String>; pub fn set(text: &str, key: &str, value: &Value) -> Result<String, String>; /* keeps comments */ }
pub mod keys {
    pub struct Binding { pub keys: Vec<Chord>, pub command: String, pub args: Value, pub when: Vec<Condition> } // everything in `when` has to hold
    pub struct Condition { pub ask: String /* one of QUESTIONS or "setting.<name>" */, pub test: Test, pub value: Value, pub every_caret: bool /* or at one of them */ }
    pub enum Test { Is, IsNot, Matches, DoesNotMatch, Contains, Lacks }
    pub fn defaults(scheme: KeyScheme, platform: Platform) -> &'static [Binding]; pub fn default_text(scheme: KeyScheme, platform: Platform) -> String;
    pub fn parse(text: &str, platform: Platform) -> (Vec<Binding>, Vec<String> /* problems */);
    pub struct Keymap; impl Keymap { pub fn new(layers: Vec<Vec<Binding>>) -> Keymap; pub fn bindings(&self) -> &[Binding];
        /// Feed one chord. `query` says whether a condition holds.
        pub fn press(&mut self, chord: Chord, query: &dyn Fn(&Condition) -> bool) -> Pressed; // Run(Binding index), Waiting(Vec<Chord>), Nothing { pending: Vec<Chord> }
        pub fn cancel(&mut self); pub fn pending(&self) -> &[Chord];
        pub fn in_force(&self) -> impl Iterator<Item = &Binding>; pub fn shortcut(&self, command: &str, args: &Value) -> Option<&Binding>; pub fn label(binding: &Binding, platform: Platform) -> String; }
}
pub mod scheme {
    #[derive(Clone, Copy, PartialEq, Debug)] pub struct Rgba(pub u8, pub u8, pub u8, pub u8); // Rgba::parse("#rrggbb[aa]"), over, mix, luminance, contrast
    #[derive(Clone, Copy, PartialEq, Debug)] pub struct Style { pub color: Rgba, pub background: Option<Rgba>, pub bold: bool, pub italic: bool, pub underline: bool, pub strike: bool }
    pub struct Scheme { pub id: String, pub name: String, pub dark: bool, /* editor colours as pub fields */ .. }
    impl Scheme { pub fn style(&self, scope_name: &str) -> Style; } // longest dotted prefix wins
    pub fn builtin() -> &'static [Scheme]; pub fn load_dir(dir: &Path) -> (Vec<Scheme>, Vec<String>); pub fn parse(text: &str) -> Result<Scheme, String>;
    pub struct Chrome { .. } // interface colours derived from a scheme: title bar, side bar, tabs, panels, popups, status bar, buttons, borders, text levels
    impl Scheme { pub fn chrome(&self) -> Chrome; }
}
```

### `notebrace_kinds`

```rust
pub struct Kind { pub id: String, pub title: String, pub detail: String /* one sentence */, pub endings: Vec<String> /* no dot */,
    pub names: Vec<String> /* "Makefile", ".env.*" */, pub mimes: Vec<String>, pub recommended: bool, .. }
pub fn kinds() -> &'static [Kind];
pub fn other_meaning(ending: &str) -> Option<&'static str>; // "ts": "video recordings", to say beside it
pub fn valid_ending(text: &str) -> Option<String>;          // ".Env" is "env", "*.rs" is "rs", None for nonsense
pub enum Ability { Direct, ThroughSystemSettings(String), No(String) } pub fn ability() -> Ability;
pub enum Opener { Ours, Other(String), Nobody, Unknown }
// The next four ask the system and can take long: call them on a thread.
pub fn opener(ending: &str) -> Opener;
pub fn types_to_change(endings: &[String]) -> usize; // how often macOS can ask the user
pub fn make_default(endings: &[String]) -> Result<Outcome, String>; pub fn give_back(endings: &[String]) -> Result<Outcome, String>;
pub struct Outcome { pub done: Vec<String>, pub also: Vec<String> /* changed with them */, pub refused: Vec<(String, String)>, pub next_step: Option<String> }
pub fn remember_in(file: PathBuf); // where `make_default` writes down who had them; the app calls it at the start
pub fn register() -> Result<String, String>; pub fn unregister() -> Result<String, String>; // Windows, for the installer
pub mod package { pub fn info_plist() -> String; pub fn desktop_entry() -> String; pub fn mime_package() -> String; }
```

`crates/kinds/data/kinds.toml` is the only list of endings. A new language in `crates/syntax` needs its
endings there; a test says so. What each system is told about the list:

| System | Offers NoteBrace | Makes it the default |
|---|---|---|
| macOS | `package.sh` puts `kinds plist` into the `Info.plist`. Files without an ending are `public.data`; an ending that no app declares has no Open With menu, so one type for each kind declares them. The rank is "Alternate" | `NSWorkspace`, from macOS 12 and in the Applications folder. macOS 26 asks the user about each type |
| Linux | `kinds desktop` is the desktop entry `com.eprojac.notebrace.desktop`, which names `text/plain` and hardly more: nearly all the others are kinds of it, and what it names it can take from the user's text editor. `kinds mime` is the file for `share/mime/packages`. Both go into the packages | `xdg-mime`. An ending without a type gets one in `~/.local/share/mime` |
| Windows | `notebrace-app --register-file-kinds` writes the user's registry, `--unregister-file-kinds` cleans it | Only the user, on the page of the settings that opens |

`kinds` is `cargo run -p notebrace-kinds -- plist | desktop | mime`.

### `notebrace_meaning`

```rust
pub struct Entry { pub title: String, pub detail: String, pub place: String, pub words: Vec<String> }
pub struct Index { .. } // Index::new(&entries), then search(typed) -> Vec<Hit>, best first
```

The search of the settings window. `data/words.bin` holds a small vector for each of about 28,000 pieces of English
words, from the model that [THIRD-PARTY.md](../THIRD-PARTY.md) names; `data/make.py` makes the file. The vector of a
text is the weighted middle of those of its words, and what is near by the angle between two vectors has a like
meaning. Names that begin with what is typed, and words with a wrong letter, count as well, so that a search finds the
setting whose name one knows. Nothing is sent anywhere: a search takes less than a millisecond.

`crates/config/data/pages.jsonc` has the pages of the window with a row for each setting and the words people may use
for it. A test makes sure that no setting is missing. `crates/ui/src/settings` draws them.

### Secrets and long values

What the window shows can differ from the text: `engine::holes::Look` finds the parts of a line that show as stars (a
secret) or with dots in the middle (a long value). `engine::display` counts columns with them, so the caret, clicks,
wrapping and selections fit what is seen. The text itself is never changed.

`engine::secrets::Judge` decides what is a secret, line by line: by the kind of file (`Place`), by the name a value
belongs to, by how a token begins, and by the values found in the `.env` files of the project, which are hidden wherever
they turn up. What a line leaves open for the next one, such as a name whose value is still to come, is its `State`. The
display keeps the states of a text like the highlighter keeps its own, and after a change reads on until one is as it was.
In a file above `large_file_limit`, and in a line of more than 1 MB, only the parts that show are judged, each with 16 KB
of what stands before it.

**Everything that shows text from a file has to get it through one of these**, all in `engine::secrets`:

- `Session::reader(doc).shown(range)` for a part of an open text, and `Veiled::of_part` with `Session::secrets_in_file`
  for one of another file. The `Veiled` text knows where each place of the original is in it;
- `Session::veiled(text)` for a message, `Session::title_of(doc)` for a title, `Session::name_shown` for a heading or the
  name of a function;
- `Session::is_hidden(view, range)` before a command puts a piece of text anywhere, and `DisplayMap::may_count` before
  something tells how long it is.

Stars are one thing for carets: after each command and click `Session::leave_stars` puts those that came into them on
one side, and makes selections take in all of them.

`crates/engine/tests/hiding.txt` has files as people have them, with marks around what must not show: add a line there
first when something is hidden that should not be, or shows. `crates/ui/tests/hiding.rs` compares the pictures of two
windows that differ only in their secrets: not one point may be different.

### `notebrace_servers`

```rust
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;
pub fn usual(language: &str) -> Vec<&'static str>;   // names of the usual servers, from data/servers.toml
pub type Own = BTreeMap<String, String>;             // language key -> the user's own command
pub struct Installed;                                // what was found
impl Installed { pub fn look(folders: &[PathBuf], projects: &[PathBuf], own: &Own) -> Installed; // reads the disk: on a thread
    pub fn of(&self, language: &str) -> Option<&Arc<Program>>; pub fn has(&self, program: &Program) -> bool;
    pub fn missing(&self) -> &Own; }                 // own commands whose programs were not found
impl Program { pub fn language(&self, key: &str) -> Option<&str>; pub fn languages(&self) -> impl Iterator<Item = &str>;
    pub fn root(&self, file: &Path, project: Option<&Path>) -> Option<PathBuf>; // nothing for a lone file in the home folder
    pub fn lies_in(&self, root: &Path) -> bool; }
pub enum What { Definition, Implementation }
pub enum Change { Created, Changed, Deleted }        // of a file on the disk
pub enum State { Starting, Reading, Ready, Ended(String /* why, for the user */) }
pub struct Server;                                   // dropping it ends the process
impl Server { pub fn start(program: &Arc<Program>, root: Option<&Path>, wake: Wake) -> Server; // nothing here waits for the process
    pub fn state(&self) -> State; pub fn can(&self, what: What) -> Option<bool>; pub fn is_young(&self) -> bool; pub fn is_working(&self) -> bool;
    pub fn show(&self, path: &Path, language: &str, rev: u64, size: usize, text: impl FnOnce() -> String + Send + 'static); // `text` runs on a thread
    pub fn knows(&self, path: &Path) -> bool; pub fn keep_only(&self, open: impl Fn(&Path) -> bool);
    pub fn saved(&self, path: &Path); pub fn files_changed<'a>(&self, files: impl Iterator<Item = (&'a Path, Change)>); // each if it wants to know
    pub fn ask(&self, what: What, path: &Path, line: usize, before: &str) -> Option<u64>; pub fn cancel(&self, id: u64); pub fn answers(&self) -> Vec<Answer>;
    pub fn give_up(&self); }                         // ends one that does not answer any more
pub struct Answer { pub id: u64, pub spots: Result<Vec<Spot>, String>, pub again: bool /* it asks to be asked again */ }
pub struct Spot { pub path: PathBuf, pub line: usize, pub text: String /* the line on the disk */, .. } // column(line) counts bytes
pub fn end_all(patience: Duration);                  // for the end of the app
```

A language server may run code of the project it looks at, such as build scripts. So:

- By default one starts the first time somebody asks for a definition or an implementation in a
  project, and stays until the window or the project closes. Only the user's own settings can make it
  start earlier or name another program; a project can only switch servers off.
- A program is looked for in the absolute folders of the user's `PATH`, and never in the project. The
  programs for developers in `/usr/bin` of a Mac are stand-ins that offer to install the real ones in a
  window; one counts only when the tool is in the folder of the developer tools, which is looked up
  without starting anything. One that lies in the folder of a lone file is not started either.
- A file without a project, straight in the home folder, gives its server no folder to read.
- Files named like `.env`, keys, large files and texts without a file are never sent.

`engine/src/servers.rs` keeps the servers of a window and one question at a time. It sends nothing while
somebody types: the texts that changed go out, whole, right before a question, and so does the news of
files that changed on the disk. That news comes from what is saved here, from the files that are watched
and from `ProjectSymbols`, which compares the files of the project with what it read. For a moment after
such news a server may still answer from what it knew before. So when it names a place in a changed file
and the name is not there, it is asked again. `Session::tick` follows the question, so nothing waits on
the window's thread. Go to Definition falls back to the own table of symbols when there is no server,
when it fails, or when it takes more than a second and a half; while the server still reads the project,
the own table answers first. An answer is dropped when the user has gone on by then: another caret or
text, another place in view, the side bar, a list or a question in front. A server that says nothing for
a minute is ended, and the next question gets a new one.

A server has a process group of its own. It is asked to end (`shutdown`, `exit`) and is ended by force a
second later, with everything it started; `end_all` does that for the whole app before it quits. If the
app itself dies, the closed pipe tells the server.

### `notebrace_ui`: the window

`Ui` is one window: a `Session` and what egui needs to show it. The host (`apps/notebrace`) owns the
native window around it and does what needs the system:

```rust
impl Ui {
    pub session: Session; pub in_window_menu: bool; pub title_inset: f32; pub system_dark: Option<bool>;
    pub fn install(ctx: &egui::Context);   // fonts, once per context
    pub fn new(session: Session) -> Self;
    pub fn logic(&mut self, ctx: &egui::Context);  // once a pass, before show
    pub fn show(&mut self, ui: &mut egui::Ui);     // the whole window, dropped files included
    pub fn host_requests(&mut self) -> Vec<Request>;
    pub fn run(&mut self, command: &str, args: &Value) -> bool;
    pub fn press(&mut self, chord: Chord);         // a key that did not come through egui
    pub fn say(&mut self, text: impl Into<String>, bad: bool);
    pub fn ground(&self) -> Color32; pub fn is_dark(&self) -> bool;
    // For tests and scripts:
    pub fn message(&self) -> Option<&str>;         // what the status bar says
    pub fn place_of(&self, row: usize, column: f32) -> Option<Pos2>;  // in the text in front
    pub fn place_in(&self, id: ViewId, row: usize, column: f32) -> Option<Pos2>;
    pub fn place_of_byte(&self, at: u64, character: bool) -> Option<Pos2>;  // among the digits or the characters
}
```

Every question to the user (unsaved text, deleting, overwriting, one-line prompts) is drawn in the
window by `Ui`; file dialogs are the host's. `Session::system_clipboard` is a function the host sets
to read the system's clipboard; writing it is the request `SetClipboard`. `Session::arrived` is the text
that came along with a key press for pasting, and goes before that function. On Linux a click with the
middle button pastes what was selected last in any program, and `Ui` offers what is selected in a text to
the others.

The host also sets `Session::first_start` for the window of the very first start, when there are no settings yet.
That window asks in one line for the keys one knows from elsewhere, until a file is open, something is written or a
key scheme is chosen.

The app keeps what differs between systems in small modules: `look.rs` asks the Linux desktop for its
light or dark mode (`Ui::system_dark`), `dialogs.rs` shows the dialog for saving on Linux, `graphics.rs`
chooses the graphics chip and starts over with OpenGL when Vulkan fails there.

The host answers requests like this:

| Request | Host |
|---|---|
| `SetClipboard(text)` | put it on the clipboard |
| `OpenFiles` | file dialog, then `file.open {"path"}` for each |
| `OpenFolder { add }` | folder dialog, then `Session::open_folder(path, add)` |
| `SaveAs(view)` | save dialog starting at the file's folder and name, then `Session::save_to(view, path, true)` |
| `SaveProjectAs` | save dialog, then `project.save {"path"}` |
| `OpenProject` | file dialog, then `project.open {"path"}` |
| `FullScreen` | turn it on or off |
| `NewWindow` | one more window with a new `Session` |
| `TabToNewWindow(tab)` | one more window, filled with `Session::restore_saved` |
| `CloseWindow` | write the unsaved text that is kept, close this window |
| `Quit` | the same for all windows, then quit |
| `Reveal(path)` | show the file in Finder or the file manager |

Closing a window with its button runs `window.close`; quitting from the system runs `app.quit`.

`windows.rs` holds the windows, of which there is always one: the last one ends the app instead of being
closed. The first one is drawn in the native window that eframe made, and when it closes the next one moves
in there.

What the app needs from the system comes in as values (`app::Start`), and what a window is told to do goes out
as commands of egui. So `src/app/tests.rs` can be the system: it says what the windows look like and reads what
they are told, without a screen. `tests/app.rs` starts the real app on every system. `tests/linux.rs` starts it
among scripts that stand in for `zenity`, `gsettings`, `dbus-send` and `notify-send`.

On Windows the app is a program without a console. `on_windows.rs` shows in a message box what it would
have printed, leaves the folder that Explorer started it in, and draws with the DirectX of the system; when
that fails the app starts over with OpenGL, as on Linux. The build script `packaging/windows/build.rs` puts
`assets/app-icon/icon.ico` and `packaging/windows/notebrace.manifest` into both programs, and the manifest
into the test programs that need it.
