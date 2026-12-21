//! The tree to a snippet body.

use super::{Flavour, Node, listed, words_of_filler};
use crate::snippet::escape;

/// Limits on what one abbreviation may grow to.
const MAX_ELEMENTS: usize = 2000;
const MAX_LENGTH: usize = 1 << 20;

const VOID: &str = " area base br col embed hr img input link meta param source track wbr ";
/// Elements that stay on the line of the text around them.
const INLINE: &str = " a abbr b bdi bdo br button cite code data del dfn em i img input ins kbd label mark meter output progress \
q rp rt ruby s samp select small span strong sub sup time u var wbr tspan ";
/// Attributes that say something by being there.
const BARE: &str =
    " hidden checked disabled selected required readonly multiple autofocus controls loop muted autoplay defer async open novalidate inert ";

/// What an element usually needs. An empty value becomes a stop.
const DEFAULTS: &[(&str, &[(&str, &str)])] = &[
    ("a", &[("href", "")]),
    ("area", &[("href", ""), ("alt", "")]),
    ("audio", &[("src", "")]),
    ("embed", &[("src", "")]),
    ("form", &[("action", "")]),
    ("iframe", &[("src", "")]),
    ("img", &[("src", ""), ("alt", "")]),
    ("input", &[("type", "text"), ("name", "")]),
    ("label", &[("for", "")]),
    ("link", &[("rel", "stylesheet"), ("href", "")]),
    ("meta", &[("name", ""), ("content", "")]),
    ("object", &[("data", "")]),
    ("option", &[("value", "")]),
    ("select", &[("name", "")]),
    ("source", &[("src", "")]),
    ("textarea", &[("name", "")]),
    ("track", &[("src", "")]),
    ("use", &[("href", "")]),
    ("video", &[("src", "")]),
];

const JSX_NAMES: &[(&str, &str)] = &[
    ("class", "className"),
    ("for", "htmlFor"),
    ("tabindex", "tabIndex"),
    ("readonly", "readOnly"),
    ("maxlength", "maxLength"),
    ("colspan", "colSpan"),
    ("rowspan", "rowSpan"),
    ("autofocus", "autoFocus"),
    ("autoplay", "autoPlay"),
    ("novalidate", "noValidate"),
    ("srcset", "srcSet"),
];

const FILLER: &str = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore \
magna aliqua enim ad minim veniam quis nostrud exercitation ullamco laboris nisi aliquip ex ea commodo consequat duis aute \
irure in reprehenderit voluptate velit esse cillum fugiat nulla pariatur excepteur sint occaecat cupidatat non proident sunt \
culpa qui officia deserunt mollit anim id est laborum";

pub(super) fn render(nodes: &[Node], flavour: Flavour) -> Option<String> {
    let mut writer = Writer { out: String::new(), flavour, stop: 0, elements: 0, filler: 0 };
    let separate = writer.any_block(nodes, "");
    writer.list(nodes, "", Count { index: 1, total: 1 }, 0, separate, &mut true)?;
    Some(writer.out)
}

/// Which repetition an element is in, for `$`.
#[derive(Clone, Copy)]
struct Count {
    index: usize,
    total: usize,
}

struct Writer {
    out: String,
    flavour: Flavour,
    stop: usize,
    elements: usize,
    filler: usize,
}

impl Writer {
    fn new_line(&mut self, depth: usize) {
        self.out.push('\n');
        self.out.extend(std::iter::repeat_n('\t', depth));
    }

    fn new_stop(&mut self) {
        self.stop += 1;
        self.out.push_str(&format!("${{{}}}", self.stop));
    }

    /// The name, or the one that fits inside `parent` when it was left out.
    fn name_of<'n>(&self, node: &'n Node, parent: &str) -> &'n str {
        if !node.name.is_empty() {
            return &node.name;
        }
        match parent {
            "ul" | "ol" | "menu" => "li",
            "table" | "tbody" | "thead" | "tfoot" => "tr",
            "tr" => "td",
            "select" | "datalist" | "optgroup" => "option",
            "dl" => "dt",
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "span",
            parent if listed(INLINE, parent) => "span",
            _ => "div",
        }
    }

    /// Whether something in the list needs a line of its own.
    fn any_block(&self, nodes: &[Node], parent: &str) -> bool {
        nodes.iter().any(|node| {
            if node.is_group || node.is_text() {
                return self.any_block(&node.children, parent);
            }
            let name = self.name_of(node, parent);
            words_of_filler(name).is_none() && !listed(INLINE, name)
        })
    }

    /// Writes the elements of one level. With `separate`, every one but the first of the whole level
    /// starts a new line.
    fn list(&mut self, nodes: &[Node], parent: &str, count: Count, depth: usize, separate: bool, first: &mut bool) -> Option<()> {
        for node in nodes {
            let total = node.repeat.unwrap_or(1);
            for index in 1..=total {
                let count = if node.repeat.is_some() { Count { index, total } } else { count };
                self.elements += 1;
                if self.elements > MAX_ELEMENTS || self.out.len() > MAX_LENGTH {
                    return None;
                }
                if node.is_group {
                    self.list(&node.children, parent, count, depth, separate, first)?;
                    continue;
                }
                if !std::mem::take(first) {
                    if separate {
                        self.new_line(depth);
                    } else if self.flavour != Flavour::Xml && words_of_filler(&node.name).is_some() {
                        self.out.push(' ');
                    }
                }
                if node.is_text() {
                    self.out.push_str(&escape(&numbered(node.text.as_deref().unwrap_or(""), count)));
                    self.list(&node.children, parent, count, depth, separate, &mut false)?;
                    continue;
                }
                self.element(node, parent, count, depth)?;
            }
        }
        Some(())
    }

    fn element(&mut self, node: &Node, parent: &str, count: Count, depth: usize) -> Option<()> {
        let full_name = self.name_of(node, parent);
        let xml = self.flavour == Flavour::Xml;
        if !xml && let Some(words) = words_of_filler(full_name) {
            self.lorem(words);
            return Some(());
        }
        // `input:email` is an input of that type; `svg:g` in XML is a name.
        let (name, kind) =
            if xml { (full_name, None) } else { full_name.split_once(':').map_or((full_name, None), |(name, kind)| (name, Some(kind))) };
        self.out.push('<');
        self.out.push_str(name);
        self.attributes(node, name, kind, count);
        if !xml && listed(VOID, name) {
            self.out.push_str(if self.flavour == Flavour::Jsx { " />" } else { ">" });
            return Some(());
        }
        self.out.push('>');
        let block = self.any_block(&node.children, name);
        if let Some(text) = &node.text {
            if block {
                self.new_line(depth + 1);
            }
            self.out.push_str(&escape(&numbered(text, count)));
        } else if node.children.is_empty() {
            self.new_stop();
        }
        if block {
            self.new_line(depth + 1);
        }
        self.list(&node.children, name, count, depth + 1, block, &mut true)?;
        if block {
            self.new_line(depth);
        }
        self.out.push_str(&format!("</{name}>"));
        Some(())
    }

    fn attributes(&mut self, node: &Node, name: &str, kind: Option<&str>, count: Count) {
        let mut all: Vec<(String, Option<String>)> = Vec::new();
        if !node.id.is_empty() {
            all.push(("id".to_string(), Some(numbered(&node.id, count))));
        }
        if !node.classes.is_empty() {
            all.push(("class".to_string(), Some(numbered(&node.classes.join(" "), count))));
        }
        if self.flavour != Flavour::Xml {
            let defaults = DEFAULTS.iter().find(|(element, _)| *element == name).map_or(&[][..], |(_, defaults)| *defaults);
            all.extend(defaults.iter().map(|(name, value)| (name.to_string(), Some(value.to_string()))));
        }
        let given = node.attributes.iter().map(|(name, value)| (numbered(name, count), value.as_ref().map(|value| numbered(value, count))));
        for (name, value) in kind.map(|kind| ("type".to_string(), Some(kind.to_string()))).into_iter().chain(given) {
            match all.iter_mut().find(|(known, _)| *known == name) {
                Some(known) => known.1 = value,
                None => all.push((name, value)),
            }
        }
        for (name, value) in all {
            let jsx = self.flavour == Flavour::Jsx;
            let written = JSX_NAMES.iter().find(|(html, _)| jsx && *html == name).map_or(name.as_str(), |(_, jsx)| *jsx);
            self.out.push(' ');
            self.out.push_str(&escape(written));
            match value {
                None if listed(BARE, &name) => {}
                None => {
                    self.out.push_str("=\"");
                    self.new_stop();
                    self.out.push('"');
                }
                Some(value) if value.is_empty() => {
                    self.out.push_str("=\"");
                    self.new_stop();
                    self.out.push('"');
                }
                Some(value) if jsx && value.starts_with('{') => {
                    self.out.push('=');
                    self.out.push_str(&escape(&value));
                }
                Some(value) if value.contains('"') && !value.contains('\'') => self.out.push_str(&format!("='{}'", escape(&value))),
                Some(value) => self.out.push_str(&format!("=\"{}\"", escape(&value.replace('"', "&quot;")))),
            }
        }
    }

    /// Sentences of eight words. Every call goes on where the last one stopped.
    fn lorem(&mut self, words: usize) {
        let list = FILLER.split_ascii_whitespace().cycle().skip(self.filler).take(words);
        for (index, word) in list.enumerate() {
            let starts = index % 8 == 0;
            if index > 0 {
                self.out.push_str(if starts { ". " } else { " " });
            }
            let mut chars = word.chars();
            if starts && let Some(first) = chars.next() {
                self.out.push(first.to_ascii_uppercase());
            }
            self.out.push_str(chars.as_str());
        }
        self.out.push('.');
        self.filler = (self.filler + words) % FILLER.split_ascii_whitespace().count();
    }
}

/// Puts the number of the repetition in place of `$`. `$$` is two digits wide, `$@5` counts from 5,
/// `$@-` counts down, `\$` is a dollar sign.
fn numbered(text: &str, count: Count) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'$') => out.extend(chars.next()),
            '$' => {
                let mut width = 1;
                while chars.next_if_eq(&'$').is_some() {
                    width += 1;
                }
                let (mut down, mut start) = (false, 1usize);
                if chars.next_if_eq(&'@').is_some() {
                    down = chars.next_if_eq(&'-').is_some();
                    let mut digits = String::new();
                    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                        digits.push(digit);
                    }
                    start = digits.parse().unwrap_or(1);
                }
                let step = if down { count.total.saturating_sub(count.index) } else { count.index.saturating_sub(1) };
                out.push_str(&format!("{:0width$}", start.saturating_add(step)));
            }
            c => out.push(c),
        }
    }
    out
}
