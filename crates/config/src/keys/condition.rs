//! The questions a binding can ask before it counts, and how an answer is held against one.

use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The questions the editor answers, besides `setting.<name>`.
pub const QUESTIONS: &[&str] = &[
    "nothing_selected",
    "carets",
    "before_caret",
    "after_caret",
    "selected_text",
    "scope",
    "scope_at_line_end",
    "language",
    "suggestions_open",
    "suggestion_is_meant",
    "snippet_has_next",
    "snippet_has_previous",
    "snippet_before_caret",
    "panel_open",
    "panel",
    "panel_focused",
    "popup_open",
    "palette_open",
    "recording_macro",
    "last_command",
    "vim_mode",
    "read_only",
    "side_bar_open",
    "group_has_several",
];

/// How an answer is held against a condition's value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Test {
    /// The same value. For `scope`: that scope or one of its parents.
    #[default]
    Is,
    IsNot,
    /// The pattern covers the whole text.
    Matches,
    DoesNotMatch,
    /// The pattern is found somewhere in the text.
    Contains,
    Lacks,
}

impl Test {
    pub const ALL: &'static [Test] = &[Test::Is, Test::IsNot, Test::Matches, Test::DoesNotMatch, Test::Contains, Test::Lacks];

    /// The word used in key files.
    pub const fn word(self) -> &'static str {
        match self {
            Test::Is => "is",
            Test::IsNot => "is_not",
            Test::Matches => "matches",
            Test::DoesNotMatch => "does_not_match",
            Test::Contains => "contains",
            Test::Lacks => "lacks",
        }
    }

    pub fn parse(word: &str) -> Option<Test> {
        Test::ALL.iter().copied().find(|test| test.word() == word)
    }

    /// Whether the value is a pattern.
    pub const fn takes_pattern(self) -> bool {
        !matches!(self, Test::Is | Test::IsNot)
    }

    /// The positive form, and whether this is its opposite.
    const fn split(self) -> (Test, bool) {
        match self {
            Test::Is => (Test::Is, false),
            Test::IsNot => (Test::Is, true),
            Test::Matches => (Test::Matches, false),
            Test::DoesNotMatch => (Test::Matches, true),
            Test::Contains => (Test::Contains, false),
            Test::Lacks => (Test::Contains, true),
        }
    }
}

/// One entry of a binding's `when`.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// The question: one of [`QUESTIONS`] or `setting.<name>`.
    pub ask: String,
    pub test: Test,
    pub value: Value,
    /// With several carets: whether it must hold at each of them or at one.
    pub every_caret: bool,
}

impl Condition {
    /// The setting this asks for, when it asks for one.
    pub fn setting(&self) -> Option<&str> {
        self.ask.strip_prefix("setting.")
    }

    /// Whether the answers satisfy the condition. There is one answer per caret, or just one for
    /// questions that are not about carets. No answer at all, for a key nobody knows, never does.
    pub fn holds(&self, answers: &[Value]) -> bool {
        let one = |answer: &Value| self.holds_for(answer);
        if self.every_caret { !answers.is_empty() && answers.iter().all(one) } else { answers.iter().any(one) }
    }

    fn holds_for(&self, answer: &Value) -> bool {
        let (test, opposite) = self.test.split();
        let holds = match (test, &self.value) {
            (Test::Is, Value::String(selector)) if matches!(self.ask.as_str(), "scope" | "scope_at_line_end") => {
                answer.as_str().is_some_and(|scope| selector_matches(selector, scope))
            }
            (Test::Is, value) => same(answer, value),
            (_, Value::String(pattern)) => {
                let Some(regex) = compiled(pattern, test) else { return false };
                answer.as_str().is_some_and(|text| regex.is_match(text))
            }
            // A pattern that is not text is a mistake, not something that can hold.
            _ => return false,
        };
        holds != opposite
    }
}

/// Equal values, with `1` and `1.0` the same number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// Whether a scope name is one of a selector's scopes or inside one: `string` fits `string` and
/// `string.escape` but not `stringy`. Commas separate alternatives.
pub fn selector_matches(selector: &str, scope: &str) -> bool {
    selector.split(',').any(|part| crate::scheme::is_inside(scope, part.trim()))
}

/// The regex of a condition, or why it is none.
pub(super) fn compile(pattern: &str, test: Test) -> Result<Regex, String> {
    let built = match test {
        Test::Matches | Test::DoesNotMatch => Regex::new(&format!(r"\A(?:{pattern})\z")),
        _ => Regex::new(pattern),
    };
    built.map_err(|e| match e {
        regex::Error::CompiledTooBig(_) => "the pattern is too large".to_owned(),
        // The last line of regex's message is the reason; the ones before draw the pattern.
        e => e.to_string().lines().last().unwrap_or_default().trim_start_matches("error: ").to_owned(),
    })
}

/// Compiled patterns, kept because the same few are asked for at every key press.
fn compiled(pattern: &str, test: Test) -> Option<Regex> {
    type Patterns = HashMap<(String, Test), Option<Regex>>;
    const MOST: usize = 512;
    static KNOWN: LazyLock<Mutex<Patterns>> = LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (pattern.to_owned(), test);
    if let Some(regex) = known.get(&key) {
        return regex.clone();
    }
    if known.len() >= MOST {
        known.clear();
    }
    let regex = compile(pattern, test).ok();
    known.insert(key, regex.clone());
    regex
}
