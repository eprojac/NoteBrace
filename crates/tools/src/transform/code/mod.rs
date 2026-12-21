//! Lays out source code: HTML, CSS, JavaScript, TypeScript, XML, Python, C, C++, C#, Java, Q# and Rust.
//!
//! Most of it is done by libraries, or by clang-format and rustfmt if the user has them; what is left we
//! do ourselves, see [`tidy`] and [`xml`]. This changes people's code, so nobody is trusted here: after
//! every layout the text is taken apart again and compared with the one before. If it does not say the
//! same, or if it cannot be read at all, the text stays as it is, and the user is told the place.

mod css;
mod ends;
mod html;
mod markup;
mod places;
mod program;
mod python;
mod same;
mod scan;
mod script;
mod templates;
#[cfg(test)]
mod tests;
mod tidy;
mod xml;

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::PathBuf;

pub use places::Places;

/// A longer text is not laid out.
const LONGEST: usize = 10_000_000;
/// The libraries go into what is nested by calling themselves, so they get a thread with this much stack.
/// [`too_deep`] knows what is enough for them.
#[cfg(not(target_family = "wasm"))]
const STACK: usize = 512 << 20;
/// A text that is still not at rest after this many rounds never will be.
const ROUNDS: usize = 6;

/// In a web page: runs the work it is given so that running out of stack, which the browser decides,
/// ends only that work. False when it did. The page sets it before anything is laid out.
#[cfg(target_family = "wasm")]
pub static STACK_GUARD: std::sync::OnceLock<fn(&mut dyn FnMut()) -> bool> = std::sync::OnceLock::new();

const CHANGED: &str = "laying it out would change what the code says here";
const TOO_DEEP: &str = "this is nested too deeply";

/// A language that can be laid out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    Html,
    Css,
    Scss,
    Less,
    JavaScript,
    Jsx,
    TypeScript,
    Tsx,
    Xml,
    Python,
    C,
    Cpp,
    CSharp,
    Java,
    QSharp,
    Rust,
}

impl Code {
    /// All of them, for a message.
    pub const NAMES: &str = "HTML, CSS, SCSS, Less, JavaScript, TypeScript, XML, Python, C, C++, C#, Java, Q#, Rust and JSON";

    /// What a message calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Scss => "SCSS",
            Self::Less => "Less",
            Self::JavaScript | Self::Jsx => "JavaScript",
            Self::TypeScript | Self::Tsx => "TypeScript",
            Self::Xml => "XML",
            Self::Python => "Python",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::CSharp => "C#",
            Self::Java => "Java",
            Self::QSharp => "Q#",
            Self::Rust => "Rust",
        }
    }

    /// Whether a program that the user may have installed could lay it out, which takes a moment.
    pub fn may_start_a_program(self) -> bool {
        program::name(self).is_some()
    }
}

/// How the file is written, which stays as it is.
#[derive(Clone, Debug)]
pub struct Style {
    /// Indentation with tabs.
    pub tabs: bool,
    /// Columns of one step of the indentation.
    pub width: usize,
    /// The longest line.
    pub line: usize,
    /// The file the text is from, for the settings beside it and for the kind of file.
    pub path: Option<PathBuf>,
    /// The folders of the project. No program is taken from there.
    pub projects: Vec<PathBuf>,
}

impl Style {
    /// White space at the start of a line.
    fn margin(&self, columns: usize) -> String {
        match columns.checked_div(self.width) {
            Some(tabs) if self.tabs => "\t".repeat(tabs) + &" ".repeat(columns % self.width),
            _ => " ".repeat(columns),
        }
    }

    fn columns(&self, margin: &str) -> usize {
        let tab = self.width.max(1);
        margin.chars().fold(0, |column, c| if c == '\t' { (column / tab + 1) * tab } else { column + 1 })
    }
}

/// How often a file does something and how often it does not, for what can be done one way or the other.
#[derive(Default)]
struct Votes {
    no: usize,
    yes: usize,
}

impl Votes {
    fn add(&mut self, yes: bool) {
        self.yes += usize::from(yes);
        self.no += usize::from(!yes);
    }

    fn result(&self, otherwise: bool) -> bool {
        if self.yes == self.no { otherwise } else { self.yes > self.no }
    }
}

/// Why a text stays as it is, and the place of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Trouble {
    pub at: Option<usize>,
    pub why: Cow<'static, str>,
}

impl Trouble {
    fn at(at: usize, why: impl Into<Cow<'static, str>>) -> Self {
        Self { at: Some(at), why: why.into() }
    }

    fn nowhere(why: impl Into<Cow<'static, str>>) -> Self {
        Self { at: None, why: why.into() }
    }

    /// For the user, with the line and the column in characters.
    pub fn message(&self, text: &str) -> String {
        self.at.map_or_else(|| self.why.to_string(), |at| format!("{}: {}", super::line_and_column(text, at), self.why))
    }
}

/// A text that was laid out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Laid {
    pub text: String,
    /// The installed program that did it.
    pub by: Option<&'static str>,
}

/// Lays out the whole text. The kind of its line ends, a mark of the byte order and a last line without
/// an end stay.
pub fn format(text: &str, code: Code, style: &Style) -> Result<Laid, Trouble> {
    let path = program_path(code);
    with_plain_lines(text, &[], |text, _| settle(text, |text| once(text, code, style, &path)))
}

/// Lays out the lines that the `ranges` touch, the way they would be if all were. A statement that goes
/// on before or behind them is done as a whole.
pub fn format_lines(text: &str, code: Code, style: &Style, ranges: &[Range<usize>]) -> Result<Laid, Trouble> {
    let path = program_path(code);
    with_plain_lines(text, ranges, |text, ranges| {
        let laid = settle(text, |text| once(text, code, style, &path))?;
        let new = places::only_lines(text, &laid.text, &ranges);
        let same = same_code(text, &new, code, style, laid.by);
        same.map_err(|_| Trouble::nowhere("these lines cannot be laid out without the ones around them"))?;
        Ok(Laid { text: new, ..laid })
    })
}

/// Gives the text to `lay` with plain line ends, in a thread with enough stack. Puts back what it took away.
fn with_plain_lines(
    text: &str,
    ranges: &[Range<usize>],
    lay: impl FnOnce(&str, Vec<Range<usize>>) -> Result<Laid, Trouble> + Send,
) -> Result<Laid, Trouble> {
    const MARK: &str = "\u{feff}";
    if text.len() > LONGEST {
        return Err(Trouble::nowhere(format!("the text is longer than {} MB, which is the most that is beautified", LONGEST / 1_000_000)));
    }
    let (mark, body) = text.strip_prefix(MARK).map_or(("", text), |body| (MARK, body));
    if body.trim().is_empty() {
        return Ok(Laid { text: text.into(), by: None });
    }
    let windows = body.contains("\r\n");
    let plain = if windows { Cow::Owned(body.replace("\r\n", "\n")) } else { Cow::Borrowed(body) };
    let odd = body.char_indices().find(|(i, c)| match c {
        '\r' => body.as_bytes().get(i + 1) != Some(&b'\n'),
        '\n' => windows && !body.get(..*i).is_some_and(|b| b.ends_with('\r')),
        _ => false,
    });
    if let Some((at, _)) = odd {
        return Err(Trouble::at(mark.len() + at, "the lines from here on end in another way than those before"));
    }
    let shorter = |at: usize| at - text.get(..at).map_or(0, |t| t.matches('\r').count() + mark.len().min(t.len()));
    let ranges = ranges.iter().map(|r| shorter(r.start)..shorter(r.end)).collect();
    // A web page has one thread, whose stack is set where the editor is built for it.
    #[cfg(target_family = "wasm")]
    let laid = {
        let (mut job, mut laid) = (Some((lay, ranges)), None);
        let mut work = || laid = job.take().map(|(lay, ranges)| lay(&plain, ranges));
        match STACK_GUARD.get() {
            Some(guard) => _ = guard(&mut work),
            None => work(),
        }
        laid.unwrap_or_else(|| Err(Trouble::nowhere(TOO_DEEP)))
    };
    #[cfg(not(target_family = "wasm"))]
    let laid = std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().name("layout".into()).stack_size(STACK);
        thread.spawn_scoped(scope, || lay(&plain, ranges)).ok()?.join().ok()
    });
    #[cfg(not(target_family = "wasm"))]
    let laid = laid.unwrap_or_else(|| Err(Trouble::nowhere("the formatter has a mistake of its own and cannot read this text")));
    let laid = laid.map_err(|trouble| {
        let longer = |at: usize| mark.len() + at + if windows { plain.get(..at).map_or(0, |t| t.matches('\n').count()) } else { 0 };
        Trouble { at: trouble.at.map(longer), why: trouble.why }
    })?;
    let new = if windows { laid.text.replace('\n', "\r\n") } else { laid.text };
    Ok(Laid { text: if mark.is_empty() { new } else { format!("{mark}{new}") }, by: laid.by })
}

/// Calls `lay` again and again until nothing changes, so that doing it twice is the same as once.
fn settle(text: &str, lay: impl Fn(&str) -> Result<Laid, Trouble>) -> Result<Laid, Trouble> {
    let mut now = lay(text)?;
    for _ in 1..ROUNDS {
        // What can be read before has to be so afterwards.
        let next = lay(&now.text).map_err(|_| Trouble::nowhere("the formatter cannot read its own work on this text"))?;
        if next.text == now.text {
            return Ok(now);
        }
        now = next;
    }
    Err(Trouble::nowhere("the formatter changes its mind about this text again and again"))
}

/// The folders in which a program for the language is looked for. The first time this asks the shell of the
/// user, which takes a moment.
fn program_path(code: Code) -> OsString {
    // A web page starts no programs.
    if code.may_start_a_program() && !cfg!(target_family = "wasm") { crate::build::search_path() } else { OsString::new() }
}

/// Lays out the text once and compares. A program is looked for in the folders of `path`.
fn once(text: &str, code: Code, style: &Style, path: &OsStr) -> Result<Laid, Trouble> {
    let mut by = None;
    let new = match code {
        Code::Html => html::checked(text, style)?,
        Code::Css | Code::Scss | Code::Less => css::checked(text, code, style)?,
        Code::JavaScript | Code::Jsx | Code::TypeScript | Code::Tsx => script::checked(text, code, style)?,
        Code::Xml => xml::checked(text, style)?,
        Code::Python => python::checked(text, style)?,
        Code::C | Code::Cpp | Code::CSharp | Code::Java | Code::QSharp | Code::Rust => {
            // A program only gets what we can read ourselves.
            let own = tidy::tidy(text, code, style)?;
            match program::format(text, code, style, path) {
                Some(made) => {
                    let made = made?;
                    same::by_program(text, &made.text, code, made.by, made.own_settings)?;
                    by = Some(made.by);
                    made.text
                }
                None => {
                    same::only_space(text, &own, code)?;
                    own
                }
            }
        }
    };
    // The last line has an end if it had one.
    let body = new.trim_end_matches('\n');
    let text = if text.ends_with('\n') { format!("{body}\n") } else { body.to_string() };
    Ok(Laid { text, by })
}

/// Compares a text that was put together from both. Finds the place where they differ.
fn same_code(old: &str, new: &str, code: Code, style: &Style, by: Option<&str>) -> Result<(), Trouble> {
    match code {
        Code::Html => html::same(old, new, style),
        Code::Css | Code::Scss | Code::Less => css::same(old, new, code),
        Code::JavaScript | Code::Jsx | Code::TypeScript | Code::Tsx => script::same(old, new, code, style),
        Code::Xml => xml::same(old, new),
        Code::Python => python::same(old, new),
        _ => by.map_or_else(|| same::only_space(old, new, code), |by| same::by_program(old, new, code, by, false)),
    }
}

/// Finds a place that is nested deeper, or has more parts without a `;` or a `,`, than a library can take.
/// This is a count of brackets and not exact, which it does not have to be: nobody writes such code.
fn too_deep(text: &str, longest_chain: usize) -> Result<(), Trouble> {
    // The stack of a browser takes less.
    const DEEPEST: usize = if cfg!(target_family = "wasm") { 200 } else { 1_000 };
    let bytes = text.as_bytes();
    let mut parts = vec![0usize];
    let (mut at, mut in_word) = (0, false);
    while let Some(byte) = bytes.get(at) {
        let word = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..);
        let starts_word = word && !in_word;
        in_word = word;
        match byte {
            b'"' | b'\'' | b'`' => at = quoted_end(bytes, at, *byte),
            b'(' | b'[' | b'{' => parts.push(0),
            b')' | b']' | b'}' if parts.len() > 1 => _ = parts.pop(),
            b';' | b',' => parts.last_mut().into_iter().for_each(|n| *n = 0),
            b'+' | b'&' | b'|' => {}
            _ if starts_word || byte.is_ascii_punctuation() => parts.last_mut().into_iter().for_each(|n| *n += 1),
            _ => {}
        }
        if parts.len() > DEEPEST || parts.last().is_some_and(|n| *n > longest_chain) {
            return Err(Trouble::at(text.floor_char_boundary(at), TOO_DEEP));
        }
        at += 1;
    }
    Ok(())
}

/// The quote that ends this text, or the place itself when it is no text.
fn quoted_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut at = start + 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 1,
            b'\n' if quote != b'`' => return start,
            b if *b == quote => return at,
            _ => {}
        }
        at += 1;
    }
    start
}

/// The same comments, each with its place in the text.
fn same_comments(old: &[(String, usize)], new: &[(String, usize)]) -> Result<(), Trouble> {
    let differs = old.iter().zip(new).find(|(a, b)| a.0 != b.0).map(|(a, _)| a.1);
    match differs.or((old.len() != new.len()).then(|| old.last().map_or(0, |c| c.1))) {
        Some(at) => Err(Trouble::at(at, "laying it out would change a comment here")),
        None => Ok(()),
    }
}

/// A comment as it is compared: its lines may move to the side.
fn lines_without_margin(comment: &str) -> String {
    comment.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

/// A message of a parser as the end of a sentence. `CSS` keeps its large letters.
fn sentence(message: &str) -> String {
    let message = message.trim().trim_end_matches('.');
    let mut letters = message.chars();
    match (letters.next(), letters.as_str()) {
        (Some(first), rest) if !rest.starts_with(char::is_uppercase) => format!("{}{rest}", first.to_lowercase()),
        _ => message.into(),
    }
}

/// A `\"` in a string is the same as a `"`, once the quotes around it are of the other kind.
fn without_escaped_quotes(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut letters = body.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some(quote @ ('"' | '\'')) => out.push(quote),
            other => out.extend([letter].into_iter().chain(other)),
        }
    }
    out
}
