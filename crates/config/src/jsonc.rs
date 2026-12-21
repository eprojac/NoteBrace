//! Reading JSON with comments and trailing commas: one value of any kind per file, with positions
//! for messages. The parsing itself is craft-jsonc's; this adds lists at the top level, line numbers
//! and plain wording.

use craft_jsonc::{Node, NodeKind};

/// The largest configuration file that is read. Real ones are a few kilobytes.
pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;

// craft-jsonc wants an object at the top, so the text becomes the only member of one.
const BEFORE: &str = "{\"\":";
const AFTER: &str = "\n}";

/// A file that was read: its value, and where things are in it.
pub(crate) struct Source {
    /// `None` for a file that holds nothing but space and comments.
    pub root: Option<Node>,
    lines: LineStarts,
}

impl Source {
    /// The line `node` starts on, counted from 1.
    pub fn line(&self, node: &Node) -> usize {
        self.lines.position(node.start.saturating_sub(BEFORE.len())).0
    }
}

/// Reads `text`. An error names the line and column.
pub(crate) fn read(text: &str) -> Result<Source, String> {
    check_size(text)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = LineStarts::new(text);
    let wrapped = [BEFORE, text, AFTER].concat();
    let problem = match craft_jsonc::parse(&wrapped, false) {
        Ok(doc) => match doc.root.map(|root| root.kind) {
            Some(NodeKind::Object { mut members, trailing_comma: false }) if members.len() == 1 => {
                return Ok(Source { root: members.pop().map(|m| m.value), lines });
            }
            _ => "extra content after the top-level value".to_owned(),
        },
        Err(problem) => problem,
    };
    if matches!(craft_jsonc::parse(text, false), Ok(doc) if doc.root.is_none()) {
        return Ok(Source { root: None, lines });
    }
    Err(explain(&problem, text, &lines, BEFORE.len()))
}

/// Refuses a file too large to be a configuration file.
pub(crate) fn check_size(text: &str) -> Result<(), String> {
    if text.len() > MAX_BYTES {
        return Err(format!("the file is too large to be a settings file (over {} MB)", MAX_BYTES / (1024 * 1024)));
    }
    Ok(())
}

/// craft-jsonc's message in plain words, with a line and column in place of a byte number.
fn explain(problem: &str, text: &str, lines: &LineStarts, shift: usize) -> String {
    let byte = problem.split("byte ").nth(1).and_then(|rest| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<usize>().ok()
    });
    let at = byte.map(|b| b.saturating_sub(shift));
    let says = |start: &str| problem.starts_with(start);
    let plain = if says("unterminated string") || says("line break inside string") {
        "text in quotes is not closed before the end of the line".to_owned()
    } else if says("unterminated comment") {
        "a comment that starts with /* is never closed with */".to_owned()
    } else if at.is_some_and(|at| at >= text.len()) || says("unterminated") || says("unexpected end of file") {
        return "the file ends too early: a closing } or ] is missing".to_owned();
    } else if says("nested too deeply") {
        return "the file has too many lists or groups inside each other".to_owned();
    } else if says("extra content") || at.is_some_and(|at| ends_before(text, at)) {
        "there is something after the end of the data; the file must hold one { } group or one [ ] list".to_owned()
    } else if says("unexpected character") {
        let found = at.and_then(|at| text.get(at..)).and_then(|rest| rest.chars().next()).unwrap_or('?');
        format!("the character {found} does not belong here")
    } else if says("expected , or }") {
        "a comma or a closing } is missing before this".to_owned()
    } else if says("expected , or ]") {
        "a comma or a closing ] is missing before this".to_owned()
    } else if says("expected a key") || says("bad key") {
        "a name in double quotes is expected here".to_owned()
    } else if says("expected :") {
        "a colon is missing after the name".to_owned()
    } else if says("unexpected token") {
        "a value is missing here".to_owned()
    } else {
        // "bad value" is the one that is left.
        "this is not a value: use text in double quotes, a number, true, false, a list or a group".to_owned()
    };
    match at {
        Some(at) => {
            let (line, column) = lines.position(at);
            format!("line {line}, column {column}: {plain}")
        }
        None => plain,
    }
}

/// Whether the group or list the file starts with is closed before byte `at`.
fn ends_before(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let (mut i, mut depth) = (0, 0usize);
    while i < at {
        let rest = bytes.get(i..).unwrap_or_default();
        i += match rest {
            [b'"', string @ ..] => {
                let mut escaped = false;
                let end = string.iter().position(|b| {
                    let closes = *b == b'"' && !escaped;
                    escaped = *b == b'\\' && !escaped;
                    closes
                });
                end.map_or(rest.len(), |end| end + 2)
            }
            [b'/', b'/', ..] => rest.iter().position(|b| matches!(b, b'\r' | b'\n')).unwrap_or(rest.len()),
            [b'/', b'*', inside @ ..] => inside.windows(2).position(|two| two == b"*/").map_or(rest.len(), |end| end + 4),
            [b'{' | b'[', ..] => {
                depth += 1;
                1
            }
            [b'}' | b']', ..] if depth <= 1 => return true,
            [b'}' | b']', ..] => {
                depth -= 1;
                1
            }
            _ => 1,
        };
    }
    false
}

/// Where each line starts, for turning byte positions into lines and columns.
struct LineStarts(Vec<usize>);

impl LineStarts {
    fn new(text: &str) -> LineStarts {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' || (*b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                starts.push(i + 1);
            }
        }
        LineStarts(starts)
    }

    /// Line and column of byte `at`, both from 1. Columns count bytes.
    fn position(&self, at: usize) -> (usize, usize) {
        let line = self.0.partition_point(|start| *start <= at).max(1);
        let start = self.0.get(line - 1).copied().unwrap_or(0);
        (line, at.saturating_sub(start) + 1)
    }
}

/// The mistakes found in one file. A file full of them gets the first few and a count.
#[derive(Default)]
pub(crate) struct Problems {
    said: Vec<String>,
    more: usize,
}

impl Problems {
    const MOST: usize = 50;

    /// `problem` is only worked out when it will be shown.
    pub fn add(&mut self, problem: impl FnOnce() -> String) {
        if self.said.len() < Problems::MOST { self.said.push(problem()) } else { self.more += 1 }
    }

    pub fn finish(mut self) -> Vec<String> {
        if self.more > 0 {
            self.said.push(format!("and {} more mistakes", self.more));
        }
        self.said
    }
}

/// The start of a text, on one line, for quoting it in a message.
pub(crate) fn shortened(text: &str) -> String {
    const MOST: usize = 60;
    let mut short: String = text.chars().take(MOST).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.chars().nth(MOST).is_some() {
        short.push('…');
    }
    short
}

/// A JSON value in words, for "… but it is …".
pub(crate) fn describe(value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => format!("the number {n}"),
        Value::String(s) => format!("the text \"{}\"", shortened(s)),
        Value::Array(_) => "a list".to_owned(),
        Value::Object(_) => "a group in { }".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> String {
        read(text).err().unwrap_or_else(|| panic!("{text:?} was read"))
    }

    #[test]
    fn a_list_a_group_and_a_lone_value_are_all_read() {
        for text in ["[1, 2,]", "{\"a\": 1, // note\n}", "3 // end", "\u{feff}[]"] {
            assert!(read(text).unwrap().root.is_some(), "{text}");
        }
    }

    #[test]
    fn a_file_with_only_comments_holds_nothing() {
        for text in ["", "  \n", "// hello", "/* a */ // b", "\u{feff}\n"] {
            assert!(read(text).unwrap().root.is_none(), "{text:?}");
        }
    }

    #[test]
    fn errors_name_the_line_and_column() {
        assert_eq!(
            error("{\n  \"a\": tru\n}"),
            "line 2, column 8: this is not a value: use text in double quotes, a number, true, false, a list or a group"
        );
        assert_eq!(error("{\n  \"a\": 1\n  \"b\": 2\n}"), "line 3, column 3: a comma or a closing } is missing before this");
        assert_eq!(error("{\"a\" 1}"), "line 1, column 6: a colon is missing after the name");
        assert_eq!(error("[1,\n,2]"), "line 2, column 1: a value is missing here");
        assert_eq!(error("[1,\r\n\r\n\"abc\n]"), "line 3, column 5: text in quotes is not closed before the end of the line");
        assert_eq!(error("{é: 1}"), "line 1, column 2: the character é does not belong here");
        assert_eq!(error("{a: 1}"), "line 1, column 2: a name in double quotes is expected here");
    }

    #[test]
    fn a_file_that_stops_early_says_so() {
        for text in ["{", "[", "{\"a\":", "{\"a\"", "{\"a\": {\"b\": 1}", "[1, 2"] {
            assert!(error(text).contains("ends too early"), "{text}: {}", error(text));
        }
        assert!(error("/* x").contains("never closed"));
    }

    #[test]
    fn a_second_value_cannot_hide_behind_the_first() {
        for text in ["[], \"x\": 1", "[]}", "[],", "[] []", "{} , {", "1, \"\": 2", "[{\"a\": \"]\\\"\"}, /* ] */ 1 // ]\n] 5"] {
            let said = error(text);
            assert!(said.contains("after the end"), "{text}: {said}");
        }
    }

    #[test]
    fn deep_nesting_is_refused_not_followed() {
        assert!(error(&"[".repeat(200_000)).contains("inside each other"));
        assert!(read(&format!("{}{}", "[".repeat(100), "]".repeat(100))).is_ok());
    }

    #[test]
    fn a_huge_file_is_refused_before_it_is_parsed() {
        assert!(error(&" ".repeat(MAX_BYTES + 1)).contains("too large"));
    }
}
