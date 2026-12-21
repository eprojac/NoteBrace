//! One pass over markup: which tags there are and which belong together.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use crate::util::slice;

/// HTML elements that never have content.
const VOID: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// HTML elements whose content is text up to their end tag.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];
/// Types of TypeScript that could be taken for an element in `f<string>()`.
const TYPES: [&str; 10] = ["any", "bigint", "boolean", "never", "null", "number", "string", "undefined", "unknown", "void"];
/// How many bytes may be read a second time after tags that turn out to be unfinished.
const REREAD: usize = 8 << 20;

/// A tag from `<` to `>`, and the name in it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tag {
    pub range: Range<usize>,
    pub name: Range<usize>,
}

#[derive(Debug)]
pub(super) struct Element {
    pub open: Tag,
    pub close: Tag,
}

pub(super) struct Scan<'a> {
    text: &'a str,
    /// Letter case counts and no element is empty by its name.
    xml: bool,
    /// Elements without an end tag, outermost first.
    pub open: Vec<Tag>,
    pub elements: Vec<Element>,
    /// Every tag, in order.
    tags: Vec<Range<usize>>,
    /// Where in `open` the elements of every name are.
    by_name: HashMap<Cow<'a, str>, Vec<usize>>,
}

/// How reading one tag ended.
enum Read {
    Open(Tag, bool),
    /// No `>`; another tag starts at this position, or it is the end of the text.
    Unfinished(usize),
    /// A quote or brace in it is never closed.
    Broken,
}

impl<'a> Scan<'a> {
    pub fn new(text: &'a str) -> Scan<'a> {
        let xml = text.trim_start_matches(['\u{feff}', ' ', '\n', '\r', '\t']).starts_with("<?xml");
        let mut scan = Scan { text, xml, open: Vec::new(), elements: Vec::new(), tags: Vec::new(), by_name: HashMap::new() };
        scan.run();
        scan
    }

    pub fn is_void(&self, tag: &Tag) -> bool {
        !self.xml && VOID.contains(&&*self.key(&tag.name))
    }

    /// The `<string>` in `useState<string>()`: a type or a component right behind a name.
    pub fn is_type(&self, tag: &Tag) -> bool {
        let before = tag.range.start.checked_sub(1).and_then(|at| self.byte(at));
        if self.xml || !before.is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')) {
            return false;
        }
        let name = slice(self.text, tag.name.clone());
        let capital = name.starts_with(|c: char| c.is_ascii_uppercase());
        // `<B>` is an old way to write `<b>`, `<T>` and `<Props>` are types.
        let is_html = matches!(name, "A" | "B" | "I" | "P" | "Q" | "S" | "U");
        TYPES.contains(&name) || capital && !is_html && (name.len() == 1 || name.bytes().any(|b| b.is_ascii_lowercase()))
    }

    /// The tag an offset is in. Right before a tag counts, right behind it does not.
    pub fn tag_at(&self, offset: usize) -> Option<Range<usize>> {
        let next = self.tags.partition_point(|tag| tag.start <= offset);
        self.tags.get(next.checked_sub(1)?).filter(|tag| offset < tag.end).cloned()
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    /// The position behind the next `end`, or the end of the text.
    fn after(&self, from: usize, end: &str) -> usize {
        slice(self.text, from..self.text.len()).find(end).map_or(self.text.len(), |at| from + at + end.len())
    }

    /// A name to compare by. HTML names in capitals are the same as in small letters; a mixed name
    /// such as `Link` is a component and something else than `link`.
    fn key(&self, name: &Range<usize>) -> Cow<'a, str> {
        let name = slice(self.text, name.clone());
        if !self.xml && name.bytes().any(|b| b.is_ascii_uppercase()) && !name.bytes().any(|b| b.is_ascii_lowercase()) {
            Cow::Owned(name.to_ascii_lowercase())
        } else {
            Cow::Borrowed(name)
        }
    }

    fn run(&mut self) {
        let find = |from: usize, what: &str| slice(self.text, from..self.text.len()).find(what).map(|found| from + found);
        let mut reread = REREAD;
        let mut at = 0;
        // The next tag and the next comment of JSX, `{/* ... */}`. Both are searched for only once.
        let mut tag = find(0, "<");
        let mut comment = find(0, "{/*").filter(|_| !self.xml);
        loop {
            if tag.is_some_and(|tag| tag < at) {
                tag = find(at, "<");
            }
            if comment.is_some_and(|comment| comment < at) {
                comment = find(at, "{/*");
            }
            let Some(start) = tag else { return };
            if let Some(begin) = comment.filter(|comment| *comment < start) {
                match find(begin + 3, "*/}") {
                    Some(end) => at = end + 3,
                    None => comment = None,
                }
                continue;
            }
            let rest = slice(self.text, start..self.text.len());
            at = match self.byte(start + 1) {
                Some(b'!') if rest.starts_with("<!--") => self.after(start + 4, "-->"),
                Some(b'!') if rest.starts_with("<![CDATA[") => self.after(start + 9, "]]>"),
                Some(b'!') => self.after(start, ">"),
                Some(b'?') => self.after(start, "?>"),
                Some(b'%') => self.after(start, "%>"),
                Some(b'/') => self.end_tag(start),
                Some(b) if is_name_start(b) || b == b'>' => match self.read_open(start) {
                    Read::Open(tag, closed) => self.start_tag(tag, closed),
                    Read::Unfinished(next) => next,
                    Read::Broken => match reread.checked_sub(self.text.len() - start) {
                        Some(left) => {
                            reread = left;
                            start + 1
                        }
                        None => return,
                    },
                },
                _ => start + 1,
            };
        }
    }

    fn name(&self, start: usize) -> Range<usize> {
        let rest = self.text.as_bytes().get(start..).unwrap_or_default();
        let length = rest.iter().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.') || !b.is_ascii()).count();
        start..start + length
    }

    fn end_tag(&mut self, start: usize) -> usize {
        let name = self.name(start + 2);
        let rest = self.text.as_bytes().get(name.end..).unwrap_or_default();
        let Some(length) = rest.iter().position(|b| matches!(b, b'<' | b'>')) else { return self.text.len() };
        let end = name.end + length;
        let is_fragment = length == 0;
        if self.byte(end) != Some(b'>') || (name.is_empty() && !is_fragment) {
            return end.max(start + 1);
        }
        let range = start..end + 1;
        self.tags.push(range.clone());
        let exact = self.by_name.get(&self.key(&name)).and_then(|open| open.last()).copied();
        // `<Div></div>`: with other letters only the innermost element counts.
        let innermost = || {
            let last = self.open.len().checked_sub(1).filter(|_| !self.xml)?;
            let open = slice(self.text, self.open.get(last)?.name.clone());
            open.eq_ignore_ascii_case(slice(self.text, name.clone())).then_some(last)
        };
        if let Some(index) = exact.or_else(innermost) {
            // Whatever is still open inside of it has no end tag.
            for tag in self.open.split_off(index).into_iter().enumerate().rev() {
                let key = self.key(&tag.1.name);
                self.by_name.entry(key).or_default().pop();
                if tag.0 == 0 {
                    self.elements.push(Element { open: tag.1, close: Tag { range: range.clone(), name: name.clone() } });
                }
            }
        }
        end + 1
    }

    /// Takes in an opening tag; returns where to go on.
    fn start_tag(&mut self, tag: Tag, closed: bool) -> usize {
        let end = tag.range.end;
        self.tags.push(tag.range.clone());
        if closed {
            return end;
        }
        let key = self.key(&tag.name);
        let raw = !self.xml && RAW.contains(&&*key);
        let next = if raw { self.end_of_raw(end, &key) } else { end };
        self.by_name.entry(key).or_default().push(self.open.len());
        self.open.push(tag);
        next
    }

    /// Where the end tag of a script or another element with plain text starts.
    fn end_of_raw(&self, from: usize, name: &str) -> usize {
        let mut at = from;
        while let Some(found) = slice(self.text, at..self.text.len()).find("</") {
            let start = at + found;
            let found = self.name(start + 2);
            if slice(self.text, found.clone()).eq_ignore_ascii_case(name) {
                return start;
            }
            at = found.end;
        }
        self.text.len()
    }

    fn read_open(&self, start: usize) -> Read {
        let name = self.name(start + 1);
        let mut at = name.end;
        // Behind a `=`, where a value without quotes may hold slashes.
        let mut value = false;
        while let Some(b) = self.byte(at) {
            let was_value = std::mem::take(&mut value);
            at += 1;
            match b {
                b'>' => return Read::Open(Tag { range: start..at, name }, false),
                b'/' if !was_value && self.byte(at) == Some(b'>') => return Read::Open(Tag { range: start..at + 1, name }, true),
                b'"' | b'\'' => match slice(self.text, at..self.text.len()).find(char::from(b)) {
                    Some(length) => at += length + 1,
                    None => return Read::Broken,
                },
                b'{' => match self.braces(at) {
                    Some(end) => at = end,
                    None => return Read::Broken,
                },
                b'=' => value = true,
                b' ' | b'\t' | b'\r' | b'\n' => value = was_value,
                b'<' => match self.byte(at) {
                    Some(b'?') => at = self.after(at, "?>"),
                    Some(b'%') => at = self.after(at, "%>"),
                    _ => return Read::Unfinished(at - 1),
                },
                _ if was_value => {
                    let rest = self.text.as_bytes().get(at..).unwrap_or_default();
                    at += rest.iter().take_while(|b| !b.is_ascii_whitespace() && **b != b'>').count();
                }
                _ => {}
            }
        }
        Read::Unfinished(self.text.len())
    }

    /// The position behind the `}` that belongs to a `{` right before `at`. Braces in strings and
    /// comments do not count.
    fn braces(&self, mut at: usize) -> Option<usize> {
        let mut depth = 1usize;
        while let Some(b) = self.byte(at) {
            at += 1;
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                b'"' | b'\'' | b'`' => {
                    while let Some(c) = self.byte(at) {
                        // Only a template runs over lines; an apostrophe in text ends with its line.
                        if c == b'\n' && b != b'`' {
                            break;
                        }
                        at += if c == b'\\' { 2 } else { 1 };
                        if c == b {
                            break;
                        }
                    }
                }
                b'/' if self.byte(at) == Some(b'*') => at = self.after(at + 1, "*/"),
                _ => {}
            }
        }
        None
    }
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || !b.is_ascii()
}
