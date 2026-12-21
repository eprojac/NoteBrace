//! Nodes to text and ranges.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::parse::{Node, StopNode};
use super::transform::Transform;
use super::{Context, Expansion, Snippet, Stop};
use crate::util::{common_prefix, leading_space, slice};

/// Mirrors and variables together add at most this much text. A body can ask for far more
/// (`${1:$2$2}${2:$3$3}...` doubles at every step); what does not fit is left out.
const MAX_INSERTED: usize = 64 << 20;
/// Transforms of one snippet together take about this long at most; the ones after that do nothing.
const MAX_TIME: Duration = Duration::from_millis(500);
/// How many stops may depend on each other in a chain.
const MAX_CHAIN: usize = 48;

/// A place that shows a stop changed by a regular expression.
#[derive(Clone, Debug)]
pub struct TransformMirror {
    /// The stop it follows.
    pub number: u32,
    /// Where it is in the expanded text.
    pub range: Range<usize>,
    transform: Arc<Transform>,
}

impl TransformMirror {
    /// What this place shows when the stop holds `value`.
    pub fn apply(&self, value: &str) -> String {
        self.transform.apply(value)
    }
}

pub(super) fn expand(snippet: &Snippet, cx: &Context) -> (Expansion, Vec<TransformMirror>) {
    let mut renderer = Renderer {
        cx,
        source: &snippet.source,
        defining: HashMap::new(),
        values: HashMap::new(),
        active: Vec::new(),
        left: MAX_INSERTED,
        time: Duration::ZERO,
    };
    renderer.collect(&snippet.nodes);
    let piece = renderer.render(&snippet.nodes);
    let mut stops: BTreeMap<u32, Stop> = BTreeMap::new();
    let mut transforms = Vec::new();
    for mark in piece.marks {
        let stop = match mark.kind {
            Kind::Transformed(transform) => {
                transforms.push(TransformMirror { number: mark.number, range: mark.range, transform });
                continue;
            }
            _ => stops.entry(mark.number).or_insert_with(|| Stop { number: mark.number, ranges: Vec::new(), choices: Vec::new() }),
        };
        if let Kind::Editable(choices) = mark.kind {
            stop.choices = choices;
            stop.ranges.insert(0, mark.range);
        } else {
            stop.ranges.push(mark.range);
        }
    }
    let end = piece.text.len();
    let last = stops.remove(&0).unwrap_or_else(|| Stop { number: 0, ranges: std::iter::once(end..end).collect(), choices: Vec::new() });
    let stops = stops.into_values().chain(std::iter::once(last)).collect();
    (Expansion { text: piece.text, stops }, transforms)
}

/// Rendered text with the stops in it.
#[derive(Default)]
struct Piece {
    text: String,
    marks: Vec<Mark>,
}

#[derive(Clone)]
struct Mark {
    number: u32,
    range: Range<usize>,
    kind: Kind,
}

#[derive(Clone)]
enum Kind {
    Editable(Vec<String>),
    Mirror,
    Transformed(Arc<Transform>),
}

struct Renderer<'a> {
    cx: &'a Context,
    source: &'a str,
    /// The occurrence of every stop number that says what it starts with.
    defining: HashMap<u32, &'a StopNode>,
    values: HashMap<u32, Rc<Piece>>,
    /// Stops being worked out right now; one that contains itself is empty there.
    active: Vec<u32>,
    left: usize,
    /// Spent on transforms so far.
    time: Duration,
}

impl<'a> Renderer<'a> {
    fn variable(&self, name: &str) -> Option<&'a str> {
        self.cx.vars.get(name).map(String::as_str).filter(|value| !value.is_empty())
    }

    /// Finds the defining occurrences: the first with a default or choices, else the first at all.
    fn collect(&mut self, nodes: &'a [Node]) {
        for node in nodes {
            match node {
                Node::Stop(stop) => {
                    let known = self.defining.get(&stop.number);
                    if known.is_none_or(|known| !known.defines() && stop.defines()) {
                        self.defining.insert(stop.number, stop);
                        if let Some(default) = &stop.default {
                            self.collect(default);
                        }
                    }
                }
                Node::Variable { name, fallback, .. } if self.variable(name).is_none() => self.collect(fallback),
                _ => {}
            }
        }
    }

    /// The text of a stop with everything inside it.
    fn value(&mut self, number: u32) -> Rc<Piece> {
        if let Some(value) = self.values.get(&number) {
            return value.clone();
        }
        if self.active.contains(&number) || self.active.len() >= MAX_CHAIN {
            return Rc::default();
        }
        self.active.push(number);
        let piece = match self.defining.get(&number) {
            Some(stop) => match (stop.choices.first(), &stop.default) {
                (Some(first), _) => Piece { text: self.choice(first), marks: Vec::new() },
                (None, Some(default)) => self.render(default),
                (None, None) => Piece::default(),
            },
            None => Piece::default(),
        };
        self.active.pop();
        let piece = Rc::new(piece);
        self.values.insert(number, piece.clone());
        piece
    }

    /// Takes `len` bytes from what may still be inserted. False when there is not enough left.
    fn spend(&mut self, len: usize) -> bool {
        match self.left.checked_sub(len) {
            Some(left) => {
                self.left = left;
                true
            }
            None => false,
        }
    }

    fn render(&mut self, nodes: &'a [Node]) -> Piece {
        let mut out = Piece::default();
        for node in nodes {
            let start = out.text.len();
            match node {
                Node::Text(text) => self.literal(text, &mut out.text),
                Node::Stop(stop) => {
                    let inside_itself = self.active.contains(&stop.number);
                    let value = self.value(stop.number);
                    if inside_itself || !self.spend(value.text.len()) {
                        continue;
                    }
                    out.text.push_str(&value.text);
                    let defining = self.defining.get(&stop.number).is_some_and(|d| d.id == stop.id);
                    let kind = if defining { Kind::Editable(stop.choices.iter().map(|c| self.choice(c)).collect()) } else { Kind::Mirror };
                    out.marks.push(Mark { number: stop.number, range: start..out.text.len(), kind });
                    if defining {
                        let inner = value.marks.iter().cloned();
                        out.marks.extend(inner.map(|m| Mark { range: m.range.start + start..m.range.end + start, ..m }));
                    }
                }
                // A stop cannot show its own changed text inside itself.
                Node::Transformed { number, .. } if self.active.contains(number) => {}
                Node::Transformed { number, transform } => {
                    let value = self.value(*number);
                    let text = self.transformed(transform, &value.text);
                    if self.spend(text.len()) {
                        out.text.push_str(&text);
                        out.marks.push(Mark { number: *number, range: start..out.text.len(), kind: Kind::Transformed(transform.clone()) });
                    }
                }
                Node::Variable { name, fallback, transform, lead } => match self.variable(name) {
                    Some(value) => {
                        let value = match transform {
                            Some(transform) => self.transformed(transform, value),
                            None => value.to_string(),
                        };
                        let value = self.indent_value(&value, slice(self.source, lead.clone()));
                        if self.spend(value.len()) {
                            out.text.push_str(&value);
                        }
                    }
                    None => {
                        let piece = self.render(fallback);
                        out.text.push_str(&piece.text);
                        out.marks.extend(piece.marks.into_iter().map(|m| Mark { range: m.range.start + start..m.range.end + start, ..m }));
                    }
                },
            }
        }
        out
    }

    fn transformed(&mut self, transform: &Transform, value: &str) -> String {
        if self.time > MAX_TIME {
            return value.to_string();
        }
        let started = Instant::now();
        let text = transform.apply(value);
        self.time += started.elapsed();
        text
    }

    /// A choice as it is inserted.
    fn choice(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        self.literal(text, &mut out);
        out
    }

    /// Text of the body itself: tabs become the indentation unit, new lines get the indentation.
    fn literal(&self, text: &str, out: &mut String) {
        for c in text.chars() {
            match c {
                '\t' if !self.cx.tab.is_empty() => out.push_str(&self.cx.tab),
                '\n' => {
                    out.push('\n');
                    out.push_str(&self.cx.indent);
                }
                c => out.push(c),
            }
        }
    }

    /// A variable with several lines moves to where it is inserted: the indentation it brings along
    /// goes, the one of its line in the body (`lead`) comes. Blank lines stay blank.
    fn indent_value(&self, value: &str, lead: &str) -> String {
        if !value.contains(['\n', '\r']) {
            return value.to_string();
        }
        let value = value.replace("\r\n", "\n");
        let mut lines = value.split('\n');
        let first = lines.next().unwrap_or("");
        let mut own = leading_space(first);
        // Selected from the middle of its first line: the rest is indented like the line it was on.
        let starts_inside = own.is_empty() && !first.is_empty();
        if starts_inside {
            own = &self.cx.indent;
        }
        let mut seen_text = starts_inside || own.len() < first.len();
        for line in lines.clone().filter(|line| !line.trim().is_empty()) {
            let space = leading_space(line);
            own = if seen_text { common_prefix(own, space) } else { space };
            seen_text = true;
        }
        let mut out = String::with_capacity(value.len());
        out.push_str(first.strip_prefix(own).unwrap_or(first));
        let mut before = String::from("\n");
        before.push_str(&self.cx.indent);
        self.literal(lead, &mut before);
        for line in lines {
            if line.trim().is_empty() {
                out.push('\n');
            } else {
                out.push_str(&before);
                out.push_str(line.strip_prefix(own).unwrap_or(line));
            }
            if out.len() > MAX_INSERTED {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Context, Expansion, Stop, parse};
    use super::MAX_INSERTED;

    fn cx(vars: &[(&str, &str)]) -> Context {
        Context { vars: vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), indent: String::new(), tab: "    ".into() }
    }

    fn expand(body: &str) -> Expansion {
        parse(body).unwrap().expand(&cx(&[]))
    }

    fn stop(number: u32, ranges: &[(usize, usize)]) -> Stop {
        Stop { number, ranges: ranges.iter().map(|(a, b)| *a..*b).collect(), choices: vec![] }
    }

    #[test]
    fn stops_come_in_visiting_order_with_zero_last() {
        let e = expand("$2 ${1:one} $0 end");
        assert_eq!(e.text, " one  end");
        assert_eq!(e.stops, vec![stop(1, &[(1, 4)]), stop(2, &[(0, 0)]), stop(0, &[(5, 5)])]);
    }

    #[test]
    fn a_body_without_a_final_stop_gets_one_at_its_end() {
        assert_eq!(expand("abc").stops, vec![stop(0, &[(3, 3)])]);
        assert_eq!(expand("").stops, vec![stop(0, &[(0, 0)])]);
        assert_eq!(expand("日本$1").stops, vec![stop(1, &[(6, 6)]), stop(0, &[(6, 6)])]);
    }

    #[test]
    fn the_occurrence_with_a_default_is_editable_even_when_a_mirror_comes_first() {
        let e = expand("$1 = ${1:value}; $1");
        assert_eq!(e.text, "value = value; value");
        assert_eq!(e.stops[0], stop(1, &[(8, 13), (0, 5), (15, 20)]));
    }

    #[test]
    fn defaults_nest_and_inner_stops_have_their_own_ranges() {
        let e = expand("f(${1:a, ${2:b: ${3:c}}})");
        assert_eq!(e.text, "f(a, b: c)");
        assert_eq!(e.stops[..3], [stop(1, &[(2, 9)]), stop(2, &[(5, 9)]), stop(3, &[(8, 9)])]);
    }

    #[test]
    fn a_mirror_of_a_nested_default_shows_the_text_without_more_stops() {
        let e = expand("${1:x${2:y}}-$1");
        assert_eq!(e.text, "xy-xy");
        assert_eq!(e.stops[..2], [stop(1, &[(0, 2), (3, 5)]), stop(2, &[(1, 2)])]);
    }

    #[test]
    fn choices_start_with_the_first_and_may_hold_escaped_signs() {
        let e = expand(r"${1|one,two\, three,a\|b|};$1");
        assert_eq!(e.text, "one;one");
        assert_eq!(e.stops[0].choices, ["one", "two, three", "a|b"]);
        assert_eq!(e.stops[0].ranges, [0..3, 4..7]);
        let e = parse("${1|a\tb,c\nd|}").unwrap().expand(&Context { indent: ">".into(), ..cx(&[]) });
        assert_eq!((e.text.as_str(), e.stops[0].choices.as_slice()), ("a    b", &["a    b".to_string(), "c\n>d".to_string()][..]));
    }

    #[test]
    fn variables_fall_back_when_missing_or_empty() {
        let s = parse("$NAME|${NAME:none}|${EMPTY:${1:x}}|${OTHER}").unwrap();
        assert_eq!(s.expand(&cx(&[("EMPTY", "")])).text, "|none|x|");
        let full = s.expand(&cx(&[("NAME", "n"), ("EMPTY", "e"), ("OTHER", "o")]));
        assert_eq!(full.text, "n|n|e|o");
        assert_eq!(full.stops.len(), 1, "the stop of an unused fallback is not there");
    }

    #[test]
    fn escapes_give_plain_characters_and_lone_dollars_stay() {
        assert_eq!(expand(r"\$1 \\ \} \n 5$ $-x $").text, r"$1 \ } \n 5$ $-x $");
        assert_eq!(expand(r"${1:a\}b}").text, "a}b");
        assert_eq!(expand("} {").text, "} {");
    }

    #[test]
    fn tabs_become_the_unit_and_lines_after_the_first_are_indented() {
        let s = parse("if {\n\t$1\n}").unwrap();
        let e = s.expand(&Context { vars: Default::default(), indent: "  ".into(), tab: "   ".into() });
        assert_eq!(e.text, "if {\n     \n  }");
        assert_eq!(e.stops[0], stop(1, &[(10, 10)]));
        assert_eq!(s.expand(&Context::default()).text, "if {\n\t\n}");
    }

    #[test]
    fn windows_line_ends_in_a_body_are_plain_line_ends() {
        assert_eq!(expand("a\r\n\tb").text, "a\n    b");
    }

    #[test]
    fn a_selection_moves_to_the_indentation_of_the_line_it_lands_on() {
        let s = parse("if x {\n\t${1:$TM_SELECTED_TEXT}\n}").unwrap();
        let cx = |selection: &str| Context {
            vars: [("TM_SELECTED_TEXT".to_string(), selection.to_string())].into(),
            indent: "    ".into(),
            tab: "    ".into(),
        };
        assert_eq!(s.expand(&cx("a\n        b\n\n    c")).text, "if x {\n        a\n            b\n\n        c\n    }");
        assert_eq!(s.expand(&cx("    a\n      b")).text, "if x {\n        a\n          b\n    }");
        assert_eq!(s.expand(&cx("a\r\n    b")).text, "if x {\n        a\n        b\n    }");
    }

    #[test]
    fn transforms_change_stops_and_variables() {
        let cx = cx(&[("FILE", "my_big_file.rs")]);
        let run = |body: &str| parse(body).unwrap().expand(&cx).text;
        assert_eq!(run(r"${FILE/(.+)\..*/$1/}"), "my_big_file");
        assert_eq!(run("${FILE/([a-z]+)_?/${1:/capitalize}/g}"), "MyBigFile.Rs");
        assert_eq!(run("${1:hello world} ${1/(\\w+)/${1:/upcase}/}"), "hello world HELLO world");
        assert_eq!(run(r"${1:hello} ${1/(h)(x)?/\u$1${2:-none}${1:+!}${2:?y:n}/}"), "hello Hnone!nello");
        assert_eq!(run(r"${1:a/b} ${1/\//\U.x\E.y/}"), "a/b a.X.yb");
        assert_eq!(run(r"${1:aXb} ${1/x/-/i}"), "aXb a-b");
        assert_eq!(run(r"${1:ab} ${1/(?P<first>.)/${first}${first}/}"), "ab aab");
        assert_eq!(run(r"${1:añb} ${1//-/g}"), "añb -a-ñ-b-");
        assert_eq!(run(r"${1:ab} ${1/(a)/${1:+{x\}\n}/}"), "ab {x}\nb", "escapes count inside of a group, too");
        assert_eq!(run(r"${1:ab} ${1/(a)(x)?/${1:?a\:b:no}${2:?yes:n:o}/}"), "ab a:bn:ob");
        assert_eq!(run(r"${1:ab} ${1/(x)?.*/${1:else \$1}/}"), "ab else $1");
        assert_eq!(run(r"${1:FOO bar} ${1/(\w+) (\w+)/\L\u$1\E-\l\U$2/}"), "FOO bar Foo-bAR");
        assert_eq!(run("${1:one\ntwo} ${1/^(.)/${1:/upcase}/gm}"), "one\ntwo One\nTwo");
    }

    #[test]
    fn transformed_mirrors_are_listed_and_can_be_applied_again() {
        let s = parse("class ${1:name} { } ${1/(.+)/${1:/pascalcase}/}").unwrap();
        let (e, mirrors) = s.expand_with_transforms(&Context::default());
        assert_eq!(e.text, "class name { } Name");
        assert_eq!(e.stops[0], stop(1, &[(6, 10)]), "the transformed place is no plain mirror");
        assert_eq!((mirrors[0].number, mirrors[0].range.clone()), (1, 15..19));
        assert_eq!(mirrors[0].apply("user_list"), "UserList");
        assert!(
            parse("${1:a} $1 ${NAME/a/b/}").unwrap().expand_with_transforms(&Context::default()).1.is_empty(),
            "nothing here changes with a stop"
        );
    }

    #[test]
    fn broken_bodies_say_what_is_wrong_and_where() {
        for (body, part) in [
            ("a\n  ${1:x", "Line 2, column 7"),
            ("${", "needs a number"),
            ("${1x}", "must be followed"),
            ("${A?}", "must be followed"),
            ("${1|a,b", "never closed"),
            ("${1|a|b|}", "\\|"),
            ("${1/(/x/}", "not valid"),
            ("${1/a/b/q}", "not a transform flag"),
            ("${1/\\w{9000}/x/}", "the pattern is too large"),
            ("${1/a/b/g", "never closed"),
            ("${1/a\\", "the form"),
            ("${1/a/${name}/}", "no group called"),
            ("${1/a/${1:/shout}/}", "not a case change"),
            ("${1/a", "the form"),
            ("$99999999999", "too large"),
        ] {
            let error = parse(body).unwrap_err();
            assert!(error.contains(part), "{body}: {error}");
        }
        assert!(parse(&"${1:".repeat(100_000)).unwrap_err().contains("too deeply"));
    }

    #[test]
    fn stops_that_contain_themselves_or_each_other_end() {
        assert_eq!(expand("${1:a$1}").text, "a");
        let (e, mirrors) = parse("${1:a${1/^/x/}}").unwrap().expand_with_transforms(&Context::default());
        assert_eq!((e.text.as_str(), mirrors.len()), ("a", 0));
        assert_eq!(expand("${1:a$2} ${2:b$1}").stops.len(), 3);
        let chain: String = (1..3000).map(|i| format!("${{{i}:${}${}}}", i + 1, i + 1)).collect();
        assert!(parse(&chain).unwrap().expand(&Context::default()).text.len() < 100 << 20);
    }

    #[test]
    fn what_would_make_the_text_huge_is_left_out() {
        let value = "a".repeat(MAX_INSERTED / 4 + 1);
        // It counts once inside of the stop and once for the stop, and then there is room for one more.
        let text = parse("${1:$NAME}${1/b/c/}${1/b/c/}.$NAME").unwrap().expand(&cx(&[("NAME", &value)])).text;
        assert_eq!(text.len(), 2 * value.len() + 1, "what does not fit is not there, and what is plain text stays");
        let deep = Context { indent: " ".repeat(1 << 20), ..cx(&[("NAME", &"a\n".repeat(100))]) };
        assert_eq!(parse("<$NAME>").unwrap().expand(&deep).text, "<>", "lines that are short until they are indented");
    }

    #[test]
    fn large_bodies_take_linear_time() {
        let started = std::time::Instant::now();
        let body = "    $A $1 ${2:x} \\$\n".repeat(100_000);
        assert!(expand(&body).text.len() >= 1_000_000);
        let one_line = format!("{}{}", " ".repeat(500_000), "$A".repeat(250_000));
        expand(&one_line);
        let value = "a".repeat(1_000_000);
        assert_eq!(parse("${NAME/a.*b/x/g}").unwrap().expand(&cx(&[("NAME", &value)])).text.len(), 1_000_000);
        // Every match looks at the whole rest of the value.
        let slow = "${NAME/(.*[^a])|a/x/g}".repeat(50);
        assert_eq!(parse(&slow).unwrap().expand(&cx(&[("NAME", &value[..90_000])])).text, value[..90_000].repeat(50));
        assert!(started.elapsed().as_secs() < 10);
    }
}
