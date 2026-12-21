//! Settings that take one of a few words.

use super::field::{Field, wrong};
use serde::{Deserialize, Serialize};
use serde_json::Value;

macro_rules! choices {
    ($($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $word:literal),+ $(,)? })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
        pub enum $name { $($(#[$vdoc])* #[serde(rename = $word)] $variant),+ }

        impl $name {
            /// Every choice, in the order a menu lists them.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The word used in the settings file.
            pub const fn word(self) -> &'static str {
                match self { $($name::$variant => $word),+ }
            }
        }

        impl Field for $name {
            fn read(value: &Value) -> Result<$name, String> {
                let word = value.as_str();
                $name::ALL.iter().copied().find(|c| Some(c.word()) == word).ok_or_else(|| wrong(&one_of(&[$($word),+]), value))
            }
            fn write(&self) -> Value {
                Value::String(self.word().to_owned())
            }
        }
    )*};
}

/// "one of "a", "b" or "c"".
fn one_of(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|w| format!("\"{w}\"")).collect();
    let (rest, last) = quoted.split_at(quoted.len().saturating_sub(1));
    format!("one of {} or {}", rest.join(", "), last.concat())
}

choices! {
    /// Which keys do what, before the user's own key file.
    KeyScheme {
        /// The editor's own.
        NoteBrace = "notebrace",
        /// Those of VS Code.
        VsCode = "vscode",
        /// Those of Sublime Text.
        Sublime = "sublime",
        /// Modes and commands of Vim, and a few keys that every app has.
        Vim = "vim",
    }

    /// What happens to data that comes on one line.
    BeautifyData {
        /// Asks whether to lay it out.
        Offer = "offer",
        /// Lays it out at once.
        Always = "always",
        /// Leaves it as it is.
        Never = "never",
    }

    /// When language servers are started. They may run code of the project they look at.
    LanguageServers {
        /// When somebody asks for something that needs one.
        WhenAsked = "when_asked",
        /// With the first file of a language.
        WithProject = "with_project",
        /// Never.
        Off = "off",
    }

    /// How the caret shows and hides.
    CaretMotion {
        /// Fades in and out.
        Fade = "fade",
        /// Switches on and off.
        Blink = "blink",
        /// Fades out slowly and comes back at once.
        Pulse = "pulse",
        /// Stays on.
        Steady = "steady",
    }

    /// Where spaces and tabs are drawn as marks.
    VisibleBlanks {
        /// Nowhere.
        Never = "never",
        /// In selected text.
        Selected = "selected",
        /// Everywhere.
        Always = "always",
    }

    /// Which indent guides are drawn.
    IndentLine {
        /// Every level of every line.
        Every = "every",
        /// The level the caret is in, in a stronger colour.
        Current = "current",
    }

    /// The line ending of new files.
    DefaultLineEnding {
        /// What this system uses.
        System = "system",
        /// `\n`.
        Unix = "unix",
        /// `\r\n`.
        Windows = "windows",
    }

    /// Whether the completion list keeps its order while more letters are typed.
    SuggestionOrder {
        /// Sorts again at every letter.
        BestFirst = "best_first",
        /// Sorts again only when the first entry no longer fits well.
        Settled = "settled",
        /// Never sorts again.
        Fixed = "fixed",
    }

    /// Which spaces at the end of lines are removed on save.
    TrimOnSave {
        /// None.
        Never = "never",
        /// All but those before a caret.
        ExceptCaret = "except_caret",
        /// All.
        Always = "always",
    }

    /// What is saved before a build starts.
    BuildSaves {
        /// Nothing.
        None = "none",
        /// The file in front.
        File = "file",
        /// Every changed file.
        All = "all",
    }
}

/// Whether long lines wrap. Written as `true`, `false` or `"auto"`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(try_from = "Value", into = "Value")]
pub enum WrapLines {
    /// Always.
    On,
    /// Never.
    Off,
    /// In languages made of prose, such as Markdown and plain text.
    Auto,
}

impl Field for WrapLines {
    fn read(value: &Value) -> Result<WrapLines, String> {
        match value {
            Value::Bool(true) => Ok(WrapLines::On),
            Value::Bool(false) => Ok(WrapLines::Off),
            Value::String(word) if word == "auto" => Ok(WrapLines::Auto),
            _ => Err(wrong("true, false or \"auto\"", value)),
        }
    }
    fn write(&self) -> Value {
        match self {
            WrapLines::On => Value::Bool(true),
            WrapLines::Off => Value::Bool(false),
            WrapLines::Auto => Value::String("auto".to_owned()),
        }
    }
}

impl TryFrom<Value> for WrapLines {
    type Error = String;
    fn try_from(value: Value) -> Result<WrapLines, String> {
        WrapLines::read(&value).map_err(|why| format!("wrap_lines {why}"))
    }
}

impl From<WrapLines> for Value {
    fn from(wrap: WrapLines) -> Value {
        wrap.write()
    }
}
