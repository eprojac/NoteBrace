//! The TOML form of a language. A file has two parts: what the rest of the editor needs to know about
//! the language (read for every language when the registry is built), and below a line `#---` the
//! grammar (read when the language is first used). `languages/README.md` describes the format.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::scope::Scope;

/// One value or a list of them.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    pub fn as_slice(&self) -> &[String] {
        match self {
            OneOrMany::One(one) => std::slice::from_ref(one),
            OneOrMany::Many(many) => many,
        }
    }
}

/// The part above `#---`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct HeaderDef {
    pub name: String,
    pub aliases: Vec<String>,
    pub extensions: Vec<String>,
    /// Exact names, or with one `*`: `Dockerfile.*`.
    pub file_names: Vec<String>,
    /// Programs on a `#!` line.
    pub interpreters: Vec<String>,
    /// Regex on the first line of a file nothing else identified.
    pub first_line: Option<String>,
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    /// Two characters each.
    pub brackets: Vec<String>,
    pub indent: IndentDef,
    pub default_indent: Option<DefaultIndentDef>,
    /// Sections run from heading to heading instead of by indentation.
    pub fold_headings: bool,
    /// Only a building block for `extends`, or a grammar for others to embed; not offered as a
    /// language.
    pub hidden: bool,
    /// The language a hidden grammar is a variant of. Its comment signs count for such text.
    pub counts_as: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct IndentDef {
    pub increase: Option<String>,
    pub decrease: Option<String>,
    pub brackets: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefaultIndentDef {
    pub tabs: bool,
    pub width: usize,
}

/// The part below `#---`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct GrammarDef {
    /// Grammars this one starts from, merged in order.
    pub extends: Vec<String>,
    /// Contexts a file starts in, outermost first. Default `["main"]`.
    pub initial: Vec<String>,
    /// The same when the language is embedded in another one by name (a Markdown fence).
    pub embedded: Vec<String>,
    /// Words of `lists` and letters in patterns match in any case.
    pub ignore_case: Option<bool>,
    /// Extra bytes that may start, continue, or (one of them, at most) end an identifier.
    pub word_start: Option<String>,
    pub word_continue: Option<String>,
    pub word_suffix: Option<String>,
    /// Bytes that end a word although they are letters, digits or `_`. (Only for text that no rule
    /// matches: Markdown's `_` may close an emphasis right after a word.)
    pub word_break: Option<String>,
    /// A value does not last beyond the end of its line. (The shell uses it for "in a command".)
    pub reset_value: Option<bool>,
    /// A rule that does not say otherwise leaves the value as it is. (Markdown uses it for "in a
    /// paragraph".)
    pub keep_value: Option<bool>,
    pub symbols: Option<SymbolsDef>,
    pub vars: BTreeMap<String, String>,
    /// Space-separated words. `"+name"` adds to the list of the extended grammar.
    pub lists: BTreeMap<String, String>,
    pub contexts: BTreeMap<String, ContextDef>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SymbolsDef {
    pub nesting: Nesting,
    /// Deepest level listed; the default lists everything.
    #[serde(default = "no_limit")]
    pub max_depth: usize,
}

fn no_limit() -> usize {
    usize::MAX
}

/// How the depth of a symbol is found.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Nesting {
    Brackets,
    Indent,
    /// From the level of the heading.
    Heading,
    /// Keys are inside the last section header.
    Sections,
    /// By brackets, and by indentation where no bracket is open.
    Layout,
    /// Every symbol is at the top.
    Flat,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct ContextDef {
    /// Scope of text no rule matches.
    pub scope: Option<Scope>,
    /// Replaces the rules of the extended grammar.
    pub rules: Option<Vec<RuleDef>>,
    /// Added in front of, and after, the rules of the extended grammar.
    pub before: Vec<RuleDef>,
    pub after: Vec<RuleDef>,
    pub eol: Option<Eol>,
    /// What to do at a character that is not white space when no rule matches it, without taking it.
    pub otherwise: Option<String>,
    /// Closes everything above this context where it matches, whatever is open there.
    pub until: Option<String>,
    /// With `until`: instead of closing, put this context on top.
    pub interrupt: Option<String>,
    /// Closes at the first line that is not indented deeper than the opener (`carry = "indent"`).
    pub dedent: Option<bool>,
}

/// What the end of a line does to a context.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Eol {
    #[default]
    Stay,
    /// The context ends if nothing is open inside it.
    Pop,
    /// `pop`, unless the line ends in a backslash.
    PopUnlessEscaped,
    /// The context ends with everything inside it.
    Close,
    /// `close`, unless the line ends in a backslash.
    CloseUnlessEscaped,
}

/// How the closer remembered from the opener is found.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CloserMode {
    /// Anywhere.
    Here,
    /// Alone on the line.
    Line,
    /// Alone on the line, after white space.
    IndentedLine,
    /// First on the line after white space, and not the start of a longer word.
    LineStart,
    /// A run of at least as many of the same character, alone on the line (Markdown).
    Fence,
}

/// What a `closer` rule looks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "kebab-case", expecting = "expected `here`, `line`, `indented-line`, `line-start`, `fence` or `opener`")]
pub(crate) enum CloserDef {
    /// Not the closer but the bracket that mirrors it, so that brackets can nest.
    Opener,
    #[serde(untagged)]
    Closer(CloserMode),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum IdentKind {
    Any,
    /// Starts with a capital, and is not all capitals unless it is one letter.
    Type,
    /// Two or more capitals, digits and underscores.
    Constant,
    /// Starts with a capital.
    Capital,
    /// Ends in `_t`.
    PosixType,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Pop {
    Once(bool),
    Times(u16),
}

impl Pop {
    pub fn times(self) -> u16 {
        match self {
            Pop::Once(yes) => yes as u16,
            Pop::Times(n) => n,
        }
    }
}

/// `"function"` for the whole match, or by capture group: `{ 2 = "function" }`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum SymbolDef {
    Whole(String),
    Groups(BTreeMap<String, String>),
}

/// Text of which only one part is compiled: `#if`, `#else`, `#endif`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Branch {
    Open,
    /// Goes back to what was open before the first part.
    Next,
    Close,
}

/// One rule: exactly one of the first seven fields, then conditions, then what it does.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct RuleDef {
    /// A regex on bytes. `@{name}` is a variable of `vars`.
    #[serde(rename = "match")]
    pub pattern: Option<String>,
    /// Identifiers in these `lists`.
    pub words: Option<OneOrMany>,
    pub ident: Option<IdentKind>,
    /// A run of these characters; one of them when the rule changes the context.
    pub chars: Option<String>,
    pub closer: Option<CloserDef>,
    /// The rules of another context of this grammar.
    pub include: Option<String>,

    /// Only right after / not right after one of these.
    pub after: Option<OneOrMany>,
    pub not_after: Option<OneOrMany>,
    /// Only if, spaces aside, one of these follows; `"$"` is the end of the line.
    pub next: Option<OneOrMany>,
    pub not_next: Option<OneOrMany>,
    /// Regex on the text right after the match.
    pub followed_by: Option<String>,
    pub not_followed_by: Option<String>,
    /// Only white space comes before it on the line.
    pub at_line_start: bool,
    /// Only if the last token was (was not) a value, so that `/` divides (starts a regex).
    pub after_value: Option<bool>,

    pub scope: Option<Scope>,
    pub captures: BTreeMap<String, Scope>,
    pub symbol: Option<SymbolDef>,
    /// Whether a value ends here. By default only plain identifiers are one.
    pub value: Option<bool>,
    /// Match, record and change context, but leave the text to the next rule.
    pub peek: bool,
    pub pop: Option<Pop>,
    /// `"name"`, `"language:name"`, `"language:"`, or `"$1"`: the language named by group 1.
    pub push: Option<OneOrMany>,
    /// `pop` and `push`.
    pub set: Option<OneOrMany>,
    /// Pushed when this line ends (here-documents).
    pub push_next_line: Option<OneOrMany>,
    /// Remembered by the first pushed context: a text with `$1` (`$~1` mirrors brackets), `indent` for
    /// the indentation of the line, or `same` for what this context remembers.
    pub carry: Option<String>,
    /// `open` at `#if`, `next` at `#else`, `close` at `#endif`: every part begins with the contexts that
    /// were open before the first.
    pub branch: Option<Branch>,
}

/// Splits a file at the `#---` line.
pub(crate) fn split(source: &str) -> (&str, &str) {
    source.split_once("\n#---\n").unwrap_or((source, ""))
}

impl GrammarDef {
    /// Puts `child` on top of `self`.
    pub fn extend(&mut self, child: GrammarDef) {
        fn set<T>(slot: &mut Option<T>, value: Option<T>) {
            if value.is_some() {
                *slot = value;
            }
        }
        if !child.initial.is_empty() {
            self.initial = child.initial;
        }
        if !child.embedded.is_empty() {
            self.embedded = child.embedded;
        }
        set(&mut self.ignore_case, child.ignore_case);
        set(&mut self.word_start, child.word_start);
        set(&mut self.word_continue, child.word_continue);
        set(&mut self.word_suffix, child.word_suffix);
        set(&mut self.word_break, child.word_break);
        set(&mut self.reset_value, child.reset_value);
        set(&mut self.keep_value, child.keep_value);
        set(&mut self.symbols, child.symbols);
        self.vars.extend(child.vars);
        for (name, words) in child.lists {
            match name.strip_prefix('+') {
                Some(name) => {
                    let list = self.lists.entry(name.to_string()).or_default();
                    list.push(' ');
                    list.push_str(&words);
                }
                None => {
                    self.lists.insert(name, words);
                }
            }
        }
        for (name, context) in child.contexts {
            let base = self.contexts.entry(name).or_default();
            let mut rules = context.before;
            rules.extend(context.rules.or_else(|| base.rules.take()).unwrap_or_default());
            rules.extend(context.after);
            base.rules = Some(rules);
            set(&mut base.scope, context.scope);
            set(&mut base.eol, context.eol);
            set(&mut base.otherwise, context.otherwise);
            set(&mut base.until, context.until);
            set(&mut base.interrupt, context.interrupt);
            set(&mut base.dedent, context.dedent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> GrammarDef {
        let mut def = GrammarDef::default();
        def.extend(toml::from_str(text).unwrap());
        def
    }

    #[test]
    fn a_child_adds_rules_around_the_parents_and_words_to_its_lists() {
        let mut base = parse(
            r#"
            lists.a = "one two"
            lists.b = "x"
            [contexts.main]
            scope = "comment"
            rules = [{ chars = "b" }]
            "#,
        );
        base.extend(
            toml::from_str(
                r#"
                lists."+a" = "three"
                lists.b = "y"
                [contexts.main]
                before = [{ chars = "a" }]
                after = [{ chars = "c" }]
                "#,
            )
            .unwrap(),
        );
        assert_eq!(base.lists["a"], "one two three");
        assert_eq!(base.lists["b"], "y");
        let main = &base.contexts["main"];
        let order: Vec<_> = main.rules.as_ref().unwrap().iter().map(|r| r.chars.clone().unwrap()).collect();
        assert_eq!(order, ["a", "b", "c"]);
        assert_eq!(main.scope, Some(Scope::Comment));
    }

    #[test]
    fn a_misspelt_field_is_an_error() {
        assert!(toml::from_str::<GrammarDef>("[contexts.main]\nrules = [{ chrs = 'a' }]").is_err());
    }
}
