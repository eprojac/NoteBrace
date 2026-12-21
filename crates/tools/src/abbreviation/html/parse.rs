//! Abbreviation text to a tree.

use super::Node;

/// Deepest nesting of elements and groups.
const MAX_DEPTH: usize = 64;

pub(super) fn parse(text: &str) -> Option<Vec<Node>> {
    let mut parser = Parser { chars: text.chars().peekable() };
    let (nodes, _) = parser.siblings(0, true)?;
    parser.chars.peek().is_none().then_some(nodes)
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Parser<'_> {
    /// Elements of one level with everything inside them, and how many levels a `^` at their end
    /// still climbs. At the top of the text or of a group there is nothing to climb to.
    fn siblings(&mut self, depth: usize, top: bool) -> Option<(Vec<Node>, usize)> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let mut node = self.item(depth)?;
            let mut climb = 0;
            if self.eat('>') {
                let (children, up) = self.siblings(depth + 1, false)?;
                adopt(&mut node, children);
                if up == 0 {
                    out.push(node);
                    return Some((out, 0));
                }
                climb = up - 1;
            } else if !self.eat('+') {
                while self.eat('^') {
                    climb += 1;
                }
                if climb == 0 {
                    out.push(node);
                    return Some((out, 0));
                }
            }
            out.push(node);
            if climb > 0 && !top {
                return Some((out, climb));
            }
        }
    }

    fn item(&mut self, depth: usize) -> Option<Node> {
        let mut node = Node::default();
        if self.eat('(') {
            let (children, _) = self.siblings(depth + 1, true)?;
            if !self.eat(')') {
                return None;
            }
            node = Node { is_group: true, children, ..node };
            if self.eat('*') {
                node.repeat = Some(self.number()?);
            }
            return Some(node);
        }
        node.name = self.word(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
        if !node.name.is_empty() && !node.name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        let mut empty = node.name.is_empty();
        loop {
            match self.chars.peek() {
                Some('#') if node.id.is_empty() => {
                    self.chars.next();
                    node.id = self.part()?;
                }
                Some('.') => {
                    self.chars.next();
                    node.classes.push(self.part()?);
                }
                Some('[') => {
                    self.chars.next();
                    self.attributes(&mut node.attributes)?;
                }
                Some('{') if node.text.is_none() => {
                    self.chars.next();
                    node.text = Some(self.braces()?);
                }
                Some('*') if node.repeat.is_none() && !empty => {
                    self.chars.next();
                    node.repeat = Some(self.number()?);
                }
                _ => break,
            }
            empty = false;
        }
        (!empty).then_some(node)
    }

    fn eat(&mut self, wanted: char) -> bool {
        self.chars.next_if_eq(&wanted).is_some()
    }

    fn word(&mut self, fits: impl Fn(char) -> bool) -> String {
        let mut word = String::new();
        while let Some(c) = self.chars.next_if(|c| fits(*c)) {
            word.push(c);
        }
        word
    }

    /// An id or a class.
    fn part(&mut self) -> Option<String> {
        let word = self.word(|c| !c.is_whitespace() && !".#[]{}*>+^()\"'=<&\\".contains(c));
        (!word.is_empty()).then_some(word)
    }

    fn number(&mut self) -> Option<usize> {
        self.word(|c| c.is_ascii_digit()).parse().ok().filter(|count| (1..=1000).contains(count))
    }

    /// Text up to the matching `}`. `\` makes the next character plain; `\$` stays for the numbering.
    fn braces(&mut self) -> Option<String> {
        let mut text = String::new();
        let mut depth = 0usize;
        loop {
            match self.chars.next()? {
                '\\' => match self.chars.next()? {
                    '$' => text.push_str("\\$"),
                    c => text.push(c),
                },
                '}' if depth == 0 => return Some(text),
                c => {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    text.push(c);
                }
            }
        }
    }

    fn attributes(&mut self, out: &mut Vec<(String, Option<String>)>) -> Option<()> {
        loop {
            self.word(char::is_whitespace);
            if self.eat(']') {
                return Some(());
            }
            let name = self.word(|c| !c.is_whitespace() && !"]=\"'<>/".contains(c));
            if name.is_empty() {
                return None;
            }
            let mut value = None;
            if self.eat('=') {
                value = Some(match self.chars.peek().copied() {
                    Some(quote @ ('"' | '\'')) => {
                        self.chars.next();
                        let text = self.word(|c| c != quote);
                        if !self.eat(quote) {
                            return None;
                        }
                        text
                    }
                    Some('{') => {
                        self.chars.next();
                        format!("{{{}}}", self.braces()?)
                    }
                    _ => self.word(|c| !c.is_whitespace() && c != ']'),
                });
            }
            out.push((name, value));
        }
    }
}

/// Adds what follows a `>`. After a group it goes into the last element of the group.
fn adopt(node: &mut Node, children: Vec<Node>) {
    match node.children.last_mut() {
        Some(last) if node.is_group => adopt(last, children),
        _ => node.children.extend(children),
    }
}
