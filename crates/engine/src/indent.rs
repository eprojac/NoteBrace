//! Indentation that follows the code.

use notebrace_syntax::{IndentRules, Token};
use notebrace_text::{Buffer, indent_columns, indent_text};

use crate::brackets::scope_in;

/// How a document is indented.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct IndentStyle {
    pub tabs: bool,
    pub width: usize,
}

impl Default for IndentStyle {
    fn default() -> Self {
        Self { tabs: false, width: 4 }
    }
}

impl IndentStyle {
    pub fn text(&self, columns: usize) -> String {
        indent_text(columns, self.width, self.tabs)
    }
    /// One level.
    pub fn unit(&self) -> String {
        self.text(self.width)
    }
    pub fn label(&self) -> String {
        if self.tabs { format!("Tabs, {} wide", self.width) } else { format!("{} {}", self.width, if self.width == 1 { "space" } else { "spaces" }) }
    }
}

/// `line` with strings and comments blanked out, so rules only see code.
pub fn code_only(line: &str, tokens: &[Token]) -> String {
    line.char_indices()
        .map(|(i, c)| {
            let s = scope_in(tokens, i);
            if s.is_comment() || s.is_string() { if c.is_whitespace() { c } else { '\u{1}' } } else { c }
        })
        .collect()
}

/// Brackets opened and not closed on a line, less the ones it closes first.
fn net_open(code: &str) -> i32 {
    let mut depth = 0i32;
    for c in code.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            _ => {}
        }
    }
    depth
}

fn opens_level(code: &str, rules: &IndentRules) -> bool {
    (rules.brackets && net_open(code) > 0) || rules.increase.as_ref().is_some_and(|r| r.is_match(code))
}

/// Whether `code` starts by closing a level: a bracket, or a word like `end`.
pub fn closes_level(code: &str, rules: &IndentRules) -> bool {
    (rules.brackets && code.trim_start().starts_with([')', ']', '}'])) || rules.decrease.as_ref().is_some_and(|r| r.is_match(code))
}

/// Columns for a line opened after `column` bytes of line `line`.
pub fn after_line(buffer: &Buffer, line: usize, column: usize, tokens: &[Token], rules: &IndentRules, style: IndentStyle, smart: bool) -> usize {
    let text = if buffer.is_long(line) { buffer.line_head(line) } else { buffer.line(line) };
    let smart = smart && column <= text.len();
    let before = text.get(..column).unwrap_or(&text);
    let base = indent_columns(before, style.width);
    if !smart || before.trim().is_empty() {
        return base;
    }
    if opens_level(&code_only(before, tokens), rules) { base + style.width } else { base }
}

/// Columns `line` should have going by the last line above it that is not blank.
pub fn expected<'a>(buffer: &Buffer, line: usize, tokens: impl Fn(usize) -> &'a [Token], rules: &IndentRules, style: IndentStyle) -> usize {
    let Some(above) = (0..line).rev().find(|i| !buffer.line(*i).trim().is_empty()) else { return 0 };
    let above_len = buffer.line_len(above);
    let mut columns = after_line(buffer, above, above_len, tokens(above), rules, style, true);
    if closes_level(&code_only(&buffer.line(line), tokens(line)), rules) {
        columns = columns.saturating_sub(style.width);
    }
    columns
}
