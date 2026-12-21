//! Snippet body text to nodes.

use std::ops::Range;
use std::sync::Arc;

use super::Snippet;
use super::transform::Transform;
use crate::util::slice;

/// Deepest nesting of defaults.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug)]
pub(super) enum Node {
    Text(String),
    Stop(StopNode),
    /// `${1/re/format/flags}`
    Transformed {
        number: u32,
        transform: Arc<Transform>,
    },
    Variable {
        name: String,
        fallback: Vec<Node>,
        transform: Option<Arc<Transform>>,
        /// The whitespace that starts the body line this variable is on.
        lead: Range<usize>,
    },
}

#[derive(Clone, Debug)]
pub(super) struct StopNode {
    /// Position among all stops of the body, to tell equal numbers apart.
    pub id: usize,
    pub number: u32,
    /// `None` for a bare `$1`.
    pub default: Option<Vec<Node>>,
    pub choices: Vec<String>,
}

impl StopNode {
    /// True when this occurrence says what the stop starts with.
    pub fn defines(&self) -> bool {
        self.default.is_some() || !self.choices.is_empty()
    }
}

/// Parses a snippet body. The error is a message for the person who wrote it.
pub fn parse(body: &str) -> Result<Snippet, String> {
    let source = if body.contains('\r') { body.replace("\r\n", "\n").replace('\r', "\n") } else { body.to_string() };
    let mut parser = Parser { src: &source, pos: 0, depth: 0, next_id: 0, lead: 0..0, in_lead: true };
    let nodes = parser.nodes(false)?;
    Ok(Snippet { nodes, source })
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
    next_id: usize,
    /// The whitespace the current body line starts with, as far as it was read.
    lead: Range<usize>,
    in_lead: bool,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        slice(self.src, self.pos..self.src.len())
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        match c {
            '\n' => {
                self.lead = self.pos..self.pos;
                self.in_lead = true;
            }
            ' ' | '\t' if self.in_lead => self.lead.end = self.pos,
            _ => self.in_lead = false,
        }
        Some(c)
    }

    fn eat(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        if found {
            self.next();
        }
        found
    }

    fn error<T>(&self, at: usize, message: &str) -> Result<T, String> {
        let before = slice(self.src, 0..at);
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Err(format!("Line {line}, column {column}: {message}"))
    }

    /// Nodes up to the end of the body, or up to the `}` that closes a default.
    fn nodes(&mut self, nested: bool) -> Result<Vec<Node>, String> {
        let opened_at = self.pos;
        let mut out = Vec::new();
        let mut text = String::new();
        loop {
            let at = self.pos;
            let Some(c) = self.next() else {
                if nested {
                    return self.error(opened_at, "this \"${\" is never closed with \"}\"");
                }
                break;
            };
            match c {
                '\\' => match self.peek() {
                    Some(next @ ('$' | '}' | '\\')) => {
                        self.next();
                        text.push(next);
                    }
                    _ => text.push('\\'),
                },
                '}' if nested => break,
                '$' => match self.dollar(at)? {
                    Some(node) => {
                        if !text.is_empty() {
                            out.push(Node::Text(std::mem::take(&mut text)));
                        }
                        out.push(node);
                    }
                    None => text.push('$'),
                },
                _ => text.push(c),
            }
        }
        if !text.is_empty() {
            out.push(Node::Text(text));
        }
        Ok(out)
    }

    /// What follows a `$`. `None` when it is a plain dollar sign.
    fn dollar(&mut self, at: usize) -> Result<Option<Node>, String> {
        match self.peek() {
            Some(c) if c.is_ascii_digit() => {
                let number = self.number()?;
                Ok(Some(self.stop(number, None, Vec::new())))
            }
            Some(c) if is_name_start(c) => {
                let lead = self.lead.clone();
                let name = self.name();
                Ok(Some(Node::Variable { name, fallback: Vec::new(), transform: None, lead }))
            }
            Some('{') => {
                self.next();
                self.braced(at).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn braced(&mut self, at: usize) -> Result<Node, String> {
        match self.peek() {
            Some(c) if c.is_ascii_digit() => {
                let number = self.number()?;
                match self.next() {
                    Some('}') => Ok(self.stop(number, None, Vec::new())),
                    Some(':') => {
                        let id = self.next_id;
                        self.next_id += 1;
                        let default = self.default_nodes()?;
                        Ok(Node::Stop(StopNode { id, number, default: Some(default), choices: Vec::new() }))
                    }
                    Some('|') => {
                        let choices = self.choices(at)?;
                        Ok(self.stop(number, None, choices))
                    }
                    Some('/') => {
                        let transform = self.transform(at)?;
                        Ok(Node::Transformed { number, transform })
                    }
                    _ => self.error(at, &format!("\"${{{number}\" must be followed by \"}}\", \":\", \"|\" or \"/\"")),
                }
            }
            Some(c) if is_name_start(c) => {
                let lead = self.lead.clone();
                let name = self.name();
                match self.next() {
                    Some('}') => Ok(Node::Variable { name, fallback: Vec::new(), transform: None, lead }),
                    Some(':') => {
                        let fallback = self.default_nodes()?;
                        Ok(Node::Variable { name, fallback, transform: None, lead })
                    }
                    Some('/') => {
                        let transform = self.transform(at)?;
                        Ok(Node::Variable { name, fallback: Vec::new(), transform: Some(transform), lead })
                    }
                    _ => self.error(at, &format!("\"${{{name}\" must be followed by \"}}\", \":\" or \"/\"")),
                }
            }
            _ => self.error(at, "\"${\" needs a number or a variable name; write \"\\${\" for the plain characters"),
        }
    }

    fn default_nodes(&mut self) -> Result<Vec<Node>, String> {
        if self.depth >= MAX_DEPTH {
            return self.error(self.pos, "the defaults are nested too deeply");
        }
        self.depth += 1;
        let nodes = self.nodes(true);
        self.depth -= 1;
        nodes
    }

    fn stop(&mut self, number: u32, default: Option<Vec<Node>>, choices: Vec<String>) -> Node {
        let id = self.next_id;
        self.next_id += 1;
        Node::Stop(StopNode { id, number, default, choices })
    }

    fn number(&mut self) -> Result<u32, String> {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.next();
        }
        match slice(self.src, start..self.pos).parse() {
            Ok(number) => Ok(number),
            Err(_) => self.error(start, "this stop number is too large"),
        }
    }

    fn name(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            self.next();
        }
        slice(self.src, start..self.pos).to_string()
    }

    fn choices(&mut self, at: usize) -> Result<Vec<String>, String> {
        let mut choices = Vec::new();
        let mut choice = String::new();
        loop {
            match self.next() {
                None => return self.error(at, "the choices are never closed with \"|}\""),
                Some('\\') => choice.push(match self.peek() {
                    Some(next @ (',' | '|' | '\\' | '$' | '}')) => {
                        self.next();
                        next
                    }
                    _ => '\\',
                }),
                Some(',') => choices.push(std::mem::take(&mut choice)),
                Some('|') => {
                    if self.eat('}') {
                        choices.push(choice);
                        return Ok(choices);
                    }
                    return self.error(at, "\"|\" inside a choice must be written \"\\|\"");
                }
                Some(c) => choice.push(c),
            }
        }
    }

    /// `re/format/flags}`, with the first slash already taken.
    fn transform(&mut self, at: usize) -> Result<Arc<Transform>, String> {
        let pattern = self.until_slash(at, false)?;
        let format = self.until_slash(at, true)?;
        let start = self.pos;
        loop {
            match self.next() {
                None => return self.error(at, "the transform is never closed with \"}\""),
                Some('}') => break,
                Some(_) => {}
            }
        }
        let flags = slice(self.src, start..self.pos.saturating_sub(1));
        match Transform::new(&pattern, &format, flags) {
            Ok(transform) => Ok(Arc::new(transform)),
            Err(message) => self.error(at, &message),
        }
    }

    /// Text up to the next plain slash. `\/` becomes `/`; every other escape stays for the reader of
    /// the part. In a format, slashes inside `${...}` do not end it.
    fn until_slash(&mut self, at: usize, format: bool) -> Result<String, String> {
        let mut out = String::new();
        let mut braces = 0usize;
        loop {
            match self.next() {
                None => return self.error(at, "a transform has the form ${1/pattern/format/flags}"),
                Some('\\') => match self.next() {
                    Some('/') => out.push('/'),
                    Some(c) => {
                        out.push('\\');
                        out.push(c);
                    }
                    None => out.push('\\'),
                },
                Some('/') if braces == 0 => return Ok(out),
                Some('$') if format && self.peek() == Some('{') => {
                    self.next();
                    braces += 1;
                    out.push_str("${");
                }
                Some('}') if braces > 0 => {
                    braces -= 1;
                    out.push('}');
                }
                Some(c) => out.push(c),
            }
        }
    }
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
