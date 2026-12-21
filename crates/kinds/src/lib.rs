//! The kinds of files NoteBrace opens: one list for the settings window, for what the packages tell
//! each system, and for making NoteBrace the app that a double click opens them with.
//!
//! The list is `data/kinds.toml`. Offering NoteBrace ("Open With") is the packages' job and never
//! takes a file away from another app. Only [`make_default`] does that, when the user asks for it,
//! and [`give_back`] undoes it.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable, clippy::indexing_slicing, clippy::string_slice)
)]

#[cfg(any(unix, test))]
mod change;
mod data;
pub mod package;
#[cfg(all(unix, not(target_os = "macos")))]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(target_family = "wasm")]
#[path = "web.rs"]
mod system;

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, RwLock};

pub use data::{Kind, kinds, other_meaning};

/// Which app a double click on a file opens now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opener {
    Ours,
    /// The name of the app.
    Other(String),
    Nobody,
    Unknown,
}

/// What became of a request about endings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub done: Vec<String>,
    /// Endings nobody asked about that changed as well, because the system counts them as the same
    /// type of file: "yml" goes with "yaml".
    pub also: Vec<String>,
    /// The ending and why.
    pub refused: Vec<(String, String)>,
    /// What the user still has to do, as a sentence.
    pub next_step: Option<String>,
}

/// Whether NoteBrace can become the app for an ending here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ability {
    Direct,
    /// Only the user can, in the system's settings. The sentence says so.
    ThroughSystemSettings(String),
    /// The reason, as a sentence.
    No(String),
}

/// The name the desktop entry, the bundle and the icon have on every system.
pub const APP_ID: &str = "com.eprojac.notebrace";

#[cfg(unix)]
impl Ability {
    /// An error with the reason, unless a change can be made from here.
    fn direct(self) -> Result<(), String> {
        match self {
            Ability::Direct => Ok(()),
            Ability::ThroughSystemSettings(why) | Ability::No(why) => Err(why),
        }
    }
}

static MEMORY: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Names the file that keeps which app opened an ending before NoteBrace. Call it at the start;
/// nothing is changed without it, because nothing could be given back.
pub fn remember_in(file: PathBuf) {
    *MEMORY.write().unwrap_or_else(PoisonError::into_inner) = Some(file);
}

/// One change at a time: each reads what is remembered and writes it again at the end.
static CHANGE: Mutex<()> = Mutex::new(());

#[cfg(unix)]
fn memory() -> Result<change::Memory, String> {
    let file = MEMORY.read().unwrap_or_else(PoisonError::into_inner).clone();
    file.map(change::Memory::read).ok_or_else(|| "There is no place to remember which apps opened these files before".to_owned())
}

/// What a double click on a file with this ending opens now. It asks the system, which can take a
/// moment: do not call it on the thread that draws.
pub fn opener(ending: &str) -> Opener {
    valid_ending(ending).map_or(Opener::Unknown, |ending| system::opener(&ending))
}

/// Whether [`make_default`] can do something here.
pub fn ability() -> Ability {
    system::ability()
}

/// How many types of files [`make_default`] would change. Recent versions of macOS ask the user
/// about each of them, so it is worth saying before. Slow, like [`opener`].
pub fn types_to_change(endings: &[String]) -> usize {
    system::types_to_change(endings)
}

/// NoteBrace opens files with these endings from now on. macOS can ask the user about each type of
/// file, and this waits for the answers. On Windows the user has to choose: see
/// [`Outcome::next_step`]. Slow, like [`opener`].
pub fn make_default(endings: &[String]) -> Result<Outcome, String> {
    let _turn = CHANGE.lock().unwrap_or_else(PoisonError::into_inner);
    system::make_default(endings)
}

/// The app that had them before opens them again, or the one the system chooses. Slow, like
/// [`opener`].
pub fn give_back(endings: &[String]) -> Result<Outcome, String> {
    let _turn = CHANGE.lock().unwrap_or_else(PoisonError::into_inner);
    system::give_back(endings)
}

/// Tells Windows about NoteBrace and its kinds of files, for the installer. It takes nothing from
/// another app. Says what it did.
pub fn register() -> Result<String, String> {
    #[cfg(windows)]
    return system::change(system::Registry::register, "NoteBrace is listed under Open with.");
    #[cfg(not(windows))]
    Ok(NOTHING_TO_DO.to_owned())
}

/// Takes back everything [`register`] and [`make_default`] wrote on Windows.
pub fn unregister() -> Result<String, String> {
    #[cfg(windows)]
    return system::change(system::Registry::unregister, "NoteBrace is no longer listed under Open with.");
    #[cfg(not(windows))]
    Ok(NOTHING_TO_DO.to_owned())
}

#[cfg(not(windows))]
const NOTHING_TO_DO: &str = "There is nothing to do: on this system the installed app itself says which files it opens.";

/// The ending a user means, without the dot and in lower case: ".Env" is "env" and "*.rs" is "rs".
/// `None` for what cannot be one. The systems know only the part after the last dot, so "d.ts" is
/// none either.
pub fn valid_ending(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.strip_prefix('*').unwrap_or(text);
    let text = text.strip_prefix('.').unwrap_or(text);
    let fits = (1..=LONGEST).contains(&text.len())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'))
        && text.contains(|c: char| c.is_ascii_alphanumeric());
    fits.then(|| text.to_ascii_lowercase())
}

/// Longer ones are names, not endings.
const LONGEST: usize = 40;

/// The endings that were asked about, cleaned and once each.
#[cfg(any(unix, windows, test))]
fn cleaned(endings: &[String], outcome: &mut Outcome) -> Vec<String> {
    let mut clean = Vec::new();
    for text in endings {
        match valid_ending(text) {
            Some(ending) if !clean.contains(&ending) => clean.push(ending),
            Some(_) => {}
            None => outcome.refused.push((text.clone(), "It is not an ending".to_owned())),
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ending_is_read_the_way_people_write_it() {
        for (text, ending) in [(".Env", "env"), ("*.rs", "rs"), (" md ", "md"), ("c++", "c++"), ("code-workspace", "code-workspace"), ("7z", "7z")] {
            assert_eq!(valid_ending(text).as_deref(), Some(ending), "{text}");
        }
    }

    #[test]
    fn what_cannot_be_an_ending_is_none() {
        for text in ["", " ", ".", "*", "*.", "..", "a b", "d.ts", "a/b", "a\\b", "r?", "*.*", "--", "\"rs\"", "a;b", "a=b", "\u{e9}", "a\nb"] {
            assert_eq!(valid_ending(text), None, "{text:?}");
        }
        assert_eq!(valid_ending(&"a".repeat(41)), None);
    }

    #[test]
    fn each_ending_counts_once_and_the_rest_is_refused() {
        let mut outcome = Outcome::default();
        assert_eq!(cleaned(&["rs", ".Env", "*.RS", "a b", "env"].map(str::to_owned), &mut outcome), ["rs", "env"]);
        assert_eq!(outcome, Outcome { refused: vec![("a b".to_owned(), "It is not an ending".to_owned())], ..Outcome::default() });
        assert_eq!(opener("a b"), Opener::Unknown);
    }

    #[cfg(not(windows))]
    #[test]
    fn only_windows_has_a_registry() {
        assert_eq!(register(), unregister());
        assert!(register().unwrap().contains("nothing to do"));
    }
}
