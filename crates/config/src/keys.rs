//! Key bindings: what a key press means, depending on where the caret is.
//!
//! A key file is a JSON list with comments:
//!
//! ```json
//! [
//!   { "keys": "super+k super+d", "run": "select.skipNext" },
//!   { "keys": "backspace", "run": "text.deletePair", "when": [
//!     { "ask": "nothing_selected", "is": true, "every_caret": true }
//!   ] }
//! ]
//! ```
//!
//! `keys` holds the steps in the order they are pressed, with a space between them. A binding counts
//! only while everything in its `when` holds. When several bindings fit, the last one listed wins,
//! so a binding without conditions comes first and its special cases after it, and the user's file
//! comes after the defaults. An empty `run` takes a key away without giving it a new use. `with`
//! holds what the command needs to know. With a `platform`
//! (`macOS`, `Windows` or `Linux`) a binding counts only there, so that one file serves several.

mod chord;
mod condition;
mod file;
mod map;

pub use chord::{Chord, ChordError, Key, Mods};
pub use condition::{Condition, QUESTIONS, Test, selector_matches};
pub use file::parse;
pub use map::{Keymap, Pressed};

use crate::Platform;
pub use crate::settings::KeyScheme;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

impl KeyScheme {
    /// Its name, as people know it. The names of other editors say only whose keys these are like.
    pub const fn title(self) -> &'static str {
        match self {
            KeyScheme::NoteBrace => "NoteBrace",
            KeyScheme::VsCode => "VS Code",
            KeyScheme::Sublime => "Sublime Text",
            KeyScheme::Vim => "Vim",
        }
    }

    /// Whose keys they are, in a few words.
    pub const fn about(self) -> &'static str {
        match self {
            KeyScheme::NoteBrace => "The editor's own keys",
            KeyScheme::VsCode => "Keys as in VS Code",
            KeyScheme::Sublime => "Keys as in Sublime Text",
            KeyScheme::Vim => "Modes and commands as in Vim, and a few keys that every app has",
        }
    }
}

/// One line of a key file.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// The steps, in the order they are pressed. Never empty in a binding that was read from a file.
    pub keys: Vec<Chord>,
    /// The command's id; empty when the binding only takes the keys away from earlier ones.
    pub command: String,
    /// The command's arguments: an object, or null for none.
    pub args: Value,
    /// Everything that has to hold for the binding to count.
    pub when: Vec<Condition>,
}

/// Every scheme on every platform.
struct Files {
    shared: &'static str,
    notebrace: &'static str,
    vscode: &'static str,
    sublime: &'static str,
    vim: &'static str,
}

macro_rules! files {
    ($system:literal) => {
        Files {
            shared: include_str!(concat!("../data/keys/shared-", $system, ".jsonc")),
            notebrace: include_str!(concat!("../data/keys/notebrace-", $system, ".jsonc")),
            vscode: include_str!(concat!("../data/keys/vscode-", $system, ".jsonc")),
            sublime: include_str!(concat!("../data/keys/sublime-", $system, ".jsonc")),
            vim: include_str!(concat!("../data/keys/vim-", $system, ".jsonc")),
        }
    };
}

static MAC: Files = files!("mac");
static OTHER: Files = files!("other");

/// The default key file of a scheme on a platform, with its comments, as it is shown to the user: the
/// keys that all schemes share come first, then those of the scheme.
pub fn default_text(scheme: KeyScheme, platform: Platform) -> String {
    let files = if platform.is_mac() { &MAC } else { &OTHER };
    let parts: &[&str] = match scheme {
        KeyScheme::NoteBrace => &[files.shared, files.notebrace],
        KeyScheme::VsCode => &[files.shared, files.vscode],
        KeyScheme::Sublime => &[files.shared, files.sublime],
        KeyScheme::Vim => &[files.shared, files.vim],
    };
    let (about, _) = files.shared.split_once("\n[").unwrap_or_default();
    let lists: Vec<&str> = parts.iter().map(|part| list(part)).collect();
    format!("// Key bindings: {} on {}.\n//\n{about}\n[\n{}\n]\n", scheme.title(), system(platform), lists.join(",\n\n"))
}

/// What stands between the brackets of a key file.
fn list(text: &str) -> &str {
    let inside = text.split_once("[\n").and_then(|(_, rest)| rest.rsplit_once(']')).map_or("", |(inside, _)| inside);
    inside.trim_end().trim_end_matches(',')
}

fn system(platform: Platform) -> &'static str {
    if platform.is_mac() { "a Mac" } else { "Windows and Linux" }
}

/// The bindings of a scheme on a platform.
pub fn defaults(scheme: KeyScheme, platform: Platform) -> &'static [Binding] {
    static ALL: LazyLock<HashMap<(KeyScheme, Platform), Vec<Binding>>> = LazyLock::new(|| {
        let platforms = [Platform::Mac, Platform::Windows, Platform::Linux];
        let each = KeyScheme::ALL.iter().flat_map(|scheme| platforms.map(|platform| (*scheme, platform)));
        // The tests see to it that there are no mistakes to report.
        each.map(|(scheme, platform)| ((scheme, platform), parse(&default_text(scheme, platform), platform).0)).collect()
    });
    let platform = if matches!(platform, Platform::Mac | Platform::Windows) { platform } else { Platform::Linux };
    ALL.get(&(scheme, platform)).map(Vec::as_slice).unwrap_or_default()
}
