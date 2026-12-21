//! Reading key files.

use super::condition::{QUESTIONS, compile};
use super::{Binding, Chord, Condition, Test};
use crate::jsonc::{self, Problems, Source, describe, shortened};
use crate::{Platform, Settings};
use craft_jsonc::{Member, Node, NodeKind};
use serde_json::Value;

/// Reads a key file for `platform`. A binding that cannot be used is left out and described, with
/// its line, in the second list; the others still count. A binding made for another platform is
/// left out without a word.
pub fn parse(text: &str, platform: Platform) -> (Vec<Binding>, Vec<String>) {
    let source = match jsonc::read(text) {
        Ok(source) => source,
        Err(problem) => return (Vec::new(), vec![problem]),
    };
    let entries = match source.root.as_ref().map(|root| (root, &root.kind)) {
        None => return (Vec::new(), Vec::new()),
        Some((_, NodeKind::Array(entries))) => entries,
        Some((root, _)) => return (Vec::new(), vec![format!("a key file must be a list in [ ], but this one is {}", describe(&root.to_value()))]),
    };
    let mut reader = Reader { source: &source, platform, problems: Problems::default() };
    let bindings = entries.iter().filter_map(|entry| reader.binding(entry)).collect();
    (bindings, reader.problems.finish())
}

/// More steps than this in one binding are a mistake.
const MOST_STEPS: usize = 8;

struct Reader<'s> {
    source: &'s Source,
    platform: Platform,
    problems: Problems,
}

impl Reader<'_> {
    fn report(&mut self, node: &Node, problem: impl std::fmt::Display) {
        self.problems.add(|| format!("line {}: {problem}", self.source.line(node)));
    }

    /// The members of an object, or a report that `what` is not one.
    fn members<'n>(&mut self, node: &'n Node, what: &str) -> Option<&'n [Member]> {
        if let NodeKind::Object { members, .. } = &node.kind {
            return Some(members);
        }
        self.report(node, format_args!("{what} must be a group in {{ }}, but it is {}", describe(&node.to_value())));
        None
    }

    fn binding(&mut self, entry: &Node) -> Option<Binding> {
        let members = self.members(entry, "a binding")?;
        let (mut keys, mut command, mut args, mut when) = (None, None, Some(Value::Null), Some(Vec::new()));
        let mut platform = Some(self.platform);
        // Every part is read, so that all mistakes of a binding are reported at once.
        for Member { key, value, .. } in members {
            match key.as_str() {
                "keys" => keys = Some(self.keys(value)),
                "run" => command = Some(self.command(value)),
                "with" => args = self.args(value),
                "when" => when = self.when(value),
                "platform" => platform = self.platform(value),
                other => {
                    self.report(value, format_args!("\"{}\" means nothing in a binding; use keys, run, with, when and platform", shortened(other)));
                }
            }
        }
        if keys.is_none() {
            self.report(entry, "this binding has no \"keys\"");
        }
        if command.is_none() {
            self.report(entry, "this binding has no \"run\"");
        }
        let binding = Binding { keys: keys??, command: command??, args: args?, when: when? };
        (platform? == self.platform).then_some(binding)
    }

    fn platform(&mut self, node: &Node) -> Option<Platform> {
        let name = if let NodeKind::Scalar(Value::String(name)) = &node.kind { name.trim().to_ascii_lowercase() } else { String::new() };
        match name.as_str() {
            "macos" | "mac" => Some(Platform::Mac),
            "windows" => Some(Platform::Windows),
            "linux" => Some(Platform::Linux),
            _ => {
                self.report(node, format_args!("\"platform\" must be \"macOS\", \"Windows\" or \"Linux\", but it is {}", describe(&node.to_value())));
                None
            }
        }
    }

    fn keys(&mut self, node: &Node) -> Option<Vec<Chord>> {
        let NodeKind::Scalar(Value::String(text)) = &node.kind else {
            self.report(node, format_args!("\"keys\" must be text such as \"ctrl+k ctrl+d\", but it is {}", describe(&node.to_value())));
            return None;
        };
        let count = text.split_whitespace().count();
        if count == 0 {
            self.report(node, "\"keys\" is empty");
            return None;
        }
        if count > MOST_STEPS {
            self.report(node, format_args!("\"keys\" has {count} steps; a binding can have {MOST_STEPS}"));
            return None;
        }
        let mut chords = Vec::with_capacity(count);
        for step in text.split_whitespace() {
            match Chord::parse_for(step, self.platform) {
                Ok(chord) => chords.push(chord),
                Err(problem) => self.report(node, problem),
            }
        }
        (chords.len() == count).then_some(chords)
    }

    fn command(&mut self, node: &Node) -> Option<String> {
        match &node.kind {
            NodeKind::Scalar(Value::String(command)) => Some(command.trim().to_owned()),
            _ => {
                self.report(node, format_args!("\"run\" must be a command's name in double quotes, but it is {}", describe(&node.to_value())));
                None
            }
        }
    }

    fn args(&mut self, node: &Node) -> Option<Value> {
        let members = self.members(node, "\"with\"")?;
        Some(if members.is_empty() { Value::Null } else { node.to_value() })
    }

    fn when(&mut self, node: &Node) -> Option<Vec<Condition>> {
        let NodeKind::Array(entries) = &node.kind else {
            self.report(node, format_args!("\"when\" must be a list in [ ], but it is {}", describe(&node.to_value())));
            return None;
        };
        let conditions: Vec<Condition> = entries.iter().filter_map(|entry| self.condition(entry)).collect();
        // With a condition missing the binding would count where it should not.
        (conditions.len() == entries.len()).then_some(conditions)
    }

    fn condition(&mut self, entry: &Node) -> Option<Condition> {
        let members = self.members(entry, "an entry of \"when\"")?;
        let mut usable = true;
        let mut condition = Condition { ask: String::new(), test: Test::Is, value: Value::Bool(true), every_caret: false };
        let mut tested: Option<&Node> = None;
        for Member { key, value, .. } in members {
            let mut want = |what: &str| {
                usable = false;
                self.report(value, format_args!("\"{key}\" must be {what}, but it is {}", describe(&value.to_value())));
            };
            match (key.as_str(), &value.kind) {
                ("ask", NodeKind::Scalar(Value::String(text))) => condition.ask = text.clone(),
                ("ask", _) => want("a question in double quotes"),
                ("every_caret", NodeKind::Scalar(Value::Bool(every))) => condition.every_caret = *every,
                ("every_caret", _) => want("true or false"),
                (other, _) => match Test::parse(other) {
                    Some(_) if tested.is_some() => {
                        usable = false;
                        self.report(value, "a condition can hold its question against one thing only; write a second condition");
                    }
                    Some(test) => {
                        (condition.test, condition.value) = (test, value.to_value());
                        tested = Some(value);
                    }
                    None => {
                        let words = "use ask, every_caret and one of is, is_not, matches, does_not_match, contains and lacks";
                        self.report(value, format_args!("\"{}\" means nothing in a condition; {words}", shortened(other)));
                    }
                },
            }
        }
        if !usable {
            return None;
        }
        if condition.ask.is_empty() {
            self.report(entry, "this condition has no \"ask\"");
            return None;
        }
        if condition.test.takes_pattern() {
            let problem = match &condition.value {
                Value::String(pattern) => {
                    compile(pattern, condition.test).err().map(|why| format!("the pattern \"{}\" cannot be used: {why}", shortened(pattern)))
                }
                other => Some(format!("\"{}\" needs a pattern in double quotes, not {}", condition.test.word(), describe(other))),
            };
            if let Some(problem) = problem {
                self.report(tested.unwrap_or(entry), problem);
                return None;
            }
        }
        // Reported but kept: it never holds here, and a newer version may know the question.
        let known = match condition.setting() {
            Some(name) => Settings::NAMES.contains(&name),
            None => QUESTIONS.contains(&condition.ask.as_str()),
        };
        if !known {
            self.report(entry, format_args!("the editor cannot answer \"{}\", so this binding never counts", shortened(&condition.ask)));
        }
        Some(condition)
    }
}
