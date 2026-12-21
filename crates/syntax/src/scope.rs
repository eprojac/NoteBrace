//! What a piece of text is, and the token that says so.

use serde::Deserialize;

/// The meaning of a piece of source text. Colour schemes style the dotted [`Scope::name`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Scope {
    Text,
    Comment,
    DocComment,
    Keyword,
    KeywordControl,
    KeywordOperator,
    Storage,
    StorageModifier,
    String,
    StringEscape,
    StringRegex,
    StringInterpolation,
    Number,
    Constant,
    Variable,
    VariableParameter,
    VariableLanguage,
    Function,
    FunctionDef,
    Type,
    TypeDef,
    Namespace,
    Macro,
    Attribute,
    Property,
    Tag,
    TagAttribute,
    Punctuation,
    Bracket,
    Operator,
    Heading,
    Bold,
    Italic,
    Strike,
    Link,
    Code,
    Quote,
    ListMarker,
    Inserted,
    Deleted,
    Changed,
    Invalid,
    Label,
}

impl Scope {
    /// Every scope, in declaration order (so `ALL[scope as usize] == scope`).
    pub const ALL: &'static [Scope] = &[
        Scope::Text,
        Scope::Comment,
        Scope::DocComment,
        Scope::Keyword,
        Scope::KeywordControl,
        Scope::KeywordOperator,
        Scope::Storage,
        Scope::StorageModifier,
        Scope::String,
        Scope::StringEscape,
        Scope::StringRegex,
        Scope::StringInterpolation,
        Scope::Number,
        Scope::Constant,
        Scope::Variable,
        Scope::VariableParameter,
        Scope::VariableLanguage,
        Scope::Function,
        Scope::FunctionDef,
        Scope::Type,
        Scope::TypeDef,
        Scope::Namespace,
        Scope::Macro,
        Scope::Attribute,
        Scope::Property,
        Scope::Tag,
        Scope::TagAttribute,
        Scope::Punctuation,
        Scope::Bracket,
        Scope::Operator,
        Scope::Heading,
        Scope::Bold,
        Scope::Italic,
        Scope::Strike,
        Scope::Link,
        Scope::Code,
        Scope::Quote,
        Scope::ListMarker,
        Scope::Inserted,
        Scope::Deleted,
        Scope::Changed,
        Scope::Invalid,
        Scope::Label,
    ];

    /// Dotted name, general to specific. A colour scheme matches the longest prefix it knows.
    pub fn name(self) -> &'static str {
        match self {
            Scope::Text => "text",
            Scope::Comment => "comment",
            Scope::DocComment => "comment.doc",
            Scope::Keyword => "keyword",
            Scope::KeywordControl => "keyword.control",
            Scope::KeywordOperator => "keyword.operator",
            Scope::Storage => "storage",
            Scope::StorageModifier => "storage.modifier",
            Scope::String => "string",
            Scope::StringEscape => "string.escape",
            Scope::StringRegex => "string.regex",
            Scope::StringInterpolation => "string.interpolation",
            Scope::Number => "number",
            Scope::Constant => "constant",
            Scope::Variable => "variable",
            Scope::VariableParameter => "variable.parameter",
            Scope::VariableLanguage => "variable.language",
            Scope::Function => "function.call",
            Scope::FunctionDef => "entity.function",
            Scope::Type => "type",
            Scope::TypeDef => "entity.type",
            Scope::Namespace => "namespace",
            Scope::Macro => "macro",
            Scope::Attribute => "attribute",
            Scope::Property => "property",
            Scope::Tag => "tag",
            Scope::TagAttribute => "tag.attribute",
            Scope::Punctuation => "punctuation",
            Scope::Bracket => "punctuation.bracket",
            Scope::Operator => "operator",
            Scope::Heading => "markup.heading",
            Scope::Bold => "markup.bold",
            Scope::Italic => "markup.italic",
            Scope::Strike => "markup.strike",
            Scope::Link => "markup.link",
            Scope::Code => "markup.code",
            Scope::Quote => "markup.quote",
            Scope::ListMarker => "markup.list",
            Scope::Inserted => "diff.inserted",
            Scope::Deleted => "diff.deleted",
            Scope::Changed => "diff.changed",
            Scope::Invalid => "invalid",
            Scope::Label => "label",
        }
    }

    /// Ordinary and documentation comments.
    pub fn is_comment(self) -> bool {
        matches!(self, Scope::Comment | Scope::DocComment)
    }

    /// Text inside a string literal, its escapes and regex literals; not the code interpolated into it.
    pub fn is_string(self) -> bool {
        matches!(self, Scope::String | Scope::StringEscape | Scope::StringRegex)
    }
}

/// A byte range in one line. The tokens of a line are sorted and do not overlap; a gap between them
/// is [`Scope::Text`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub scope: Scope,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_scope_in_order_with_a_unique_name() {
        for (i, scope) in Scope::ALL.iter().enumerate() {
            assert_eq!(*scope as usize, i);
        }
        assert_eq!(Scope::ALL.len(), Scope::Label as usize + 1);
        let mut names: Vec<_> = Scope::ALL.iter().map(|s| s.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Scope::ALL.len());
    }

    #[test]
    fn interpolated_code_is_not_a_string() {
        assert!(Scope::StringEscape.is_string());
        assert!(!Scope::StringInterpolation.is_string());
        assert!(Scope::DocComment.is_comment());
        assert!(!Scope::Code.is_comment());
    }
}
