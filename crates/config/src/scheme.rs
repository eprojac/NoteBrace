//! Colour schemes: how code is coloured, and the interface colours that go with it.
//!
//! A scheme starts from twelve colours. Everything else is worked out from them: the colour of each
//! syntax scope, the gutter, guides and find marks here, and the window around the text in
//! [`Chrome`]. Where a colour would be hard to read on its ground, its lightness is moved until
//! code reaches a contrast of 4.5 and quiet text (comments, line numbers) 3; a scheme file that asks
//! for high contrast gets 7 for both. Colours and rules a file spells out are used as written.

mod chrome;
mod derive;
mod file;
mod rgba;

pub use chrome::Chrome;
pub use file::{load_dir, parse};
pub use rgba::Rgba;

use derive::Palette;
use std::sync::LazyLock;

/// How a piece of text is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub color: Rgba,
    /// A ground of its own, as changed lines in a diff have.
    pub background: Option<Rgba>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

/// The parts of a style a rule sets; the rest comes from the scope's parents.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Patch {
    color: Option<Rgba>,
    background: Option<Rgba>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
}

#[derive(Clone, PartialEq, Debug)]
struct Rule {
    /// One dotted scope name.
    scope: String,
    patch: Patch,
}

macro_rules! scheme {
    ($($(#[$doc:meta])* $name:ident,)*) => {
        /// A colour scheme. The fields are the colours of the text area.
        #[derive(Clone, PartialEq, Debug)]
        pub struct Scheme {
            /// A short name without spaces, such as `clay-dark`.
            pub id: String,
            /// The name shown to the user.
            pub name: String,
            /// One line about the scheme; may be empty.
            pub about: String,
            /// Light text on a dark ground.
            pub dark: bool,
            /// Selected text gets this colour; with `None` it keeps its own.
            pub selection_foreground: Option<Rgba>,
            $($(#[$doc])* pub $name: Rgba,)*
            rules: Vec<Rule>,
            palette: Palette,
        }

        impl Scheme {
            /// The names of the text area's colours, as a scheme file can set them.
            pub const COLORS: &'static [&'static str] = &[$(stringify!($name),)* "selection_foreground"];

            /// Changes the colours that `given` has something for.
            fn set_colors(&mut self, given: impl Fn(&str) -> Result<Option<Rgba>, String>) -> Result<(), String> {
                $(self.$name = given(stringify!($name))?.unwrap_or(self.$name);)*
                self.selection_foreground = given("selection_foreground")?.or(self.selection_foreground);
                Ok(())
            }
        }
    };
}

scheme! {
    /// The ground of the text.
    background,
    /// Text no rule colours.
    foreground,
    caret,
    /// The ground of the line the caret is on.
    line_highlight,
    /// The ground of selected text.
    selection,
    /// The ground of selected text while something else has the keyboard.
    inactive_selection,
    /// The outline around selected text.
    selection_border,
    /// The outline around other places with the selected word.
    occurrence,
    /// The ground of every match while the find panel is open.
    find_match,
    /// The frame round the match find has stopped at, which is selected as well.
    find_current,
    gutter_background,
    /// Line numbers.
    gutter_foreground,
    /// The number of the caret's line.
    gutter_active,
    /// Indent guides.
    guide,
    /// The guide of the block the caret is in.
    guide_active,
    /// The vertical line at a column.
    ruler,
    /// The marks for spaces and tabs.
    whitespace,
    /// The outline or underline of matching brackets and tags.
    bracket_match,
    /// Fold arrows and the sign that stands for folded text.
    fold_marker,
    /// The shade under the top edge and beside the minimap; partly transparent.
    shadow,
    /// Gutter marks of changed lines.
    diff_added,
    diff_modified,
    diff_deleted,
    /// The line under misspelt words.
    misspelling,
    /// Build errors shown in the text.
    error,
    /// Build warnings shown in the text.
    warning,
    /// The part of the minimap that is on screen; partly transparent.
    minimap_viewport,
    /// The scheme's main colour.
    accent,
}

impl Scheme {
    /// The style of a scope such as `string.escape`. A rule for `string` covers everything inside
    /// it, and a rule for `string.escape` then changes what it names; between rules for the same
    /// scope the last one counts.
    pub fn style(&self, scope_name: &str) -> Style {
        let mut style = Style { color: self.foreground, background: None, bold: false, italic: false, underline: false, strike: false };
        let ends = scope_name.match_indices('.').map(|(i, _)| i).chain([scope_name.len()]);
        for part in ends.filter_map(|end| scope_name.get(..end)) {
            for Rule { patch, .. } in self.rules.iter().filter(|rule| rule.scope == part) {
                style.color = patch.color.unwrap_or(style.color);
                style.background = patch.background.or(style.background);
                style.bold = patch.bold.unwrap_or(style.bold);
                style.italic = patch.italic.unwrap_or(style.italic);
                style.underline = patch.underline.unwrap_or(style.underline);
                style.strike = patch.strike.unwrap_or(style.strike);
            }
        }
        style
    }

    /// The colours of the window around the text.
    pub fn chrome(&self) -> Chrome {
        chrome::derive(self)
    }

    /// Whether the user means this scheme: its name or id, in upper or lower case.
    pub fn is_called(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name.trim()) || self.id.eq_ignore_ascii_case(name.trim())
    }
}

/// Whether a dotted scope name is `outer` or inside it: `string.escape` is inside `string`.
pub(crate) fn is_inside(scope: &str, outer: &str) -> bool {
    !outer.is_empty() && scope.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The schemes that come with the editor. The first is the default.
pub fn builtin() -> &'static [Scheme] {
    // The tests see to it that this file has no mistakes.
    static SCHEMES: LazyLock<Vec<Scheme>> = LazyLock::new(|| file::parse_list(BUILTIN_TEXT).unwrap_or_default());
    &SCHEMES
}

const BUILTIN_TEXT: &str = include_str!("../data/schemes.jsonc");

/// The scheme a settings file names, first among the user's own, then among the built-in ones.
pub fn find<'a>(user: &'a [Scheme], name: &str) -> Option<&'a Scheme> {
    user.iter().chain(builtin()).find(|scheme| scheme.is_called(name))
}
