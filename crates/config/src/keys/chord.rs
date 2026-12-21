//! One step of a binding: a key with the modifiers held down.
//!
//! craft-keymap's chord folds Ctrl into Command away from the Mac, has no Windows key and no key for
//! characters such as `(` or `"`, so the editor has its own. craft-keymap still reads the less
//! common key names and supplies the names and signs shown for keys.

use crate::Platform;
use std::fmt;

/// The longest text [`Chord::parse`] looks at, in bytes.
const MAX_TEXT: usize = 100;

/// The modifiers held down with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods {
    /// Control, on every platform.
    pub ctrl: bool,
    /// Command on a Mac, the Windows key elsewhere.
    pub super_key: bool,
    /// Alt; Option on a Mac.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
}

impl Mods {
    /// Nothing held.
    pub const NONE: Mods = Mods { ctrl: false, super_key: false, alt: false, shift: false };
    /// Only Control.
    pub const CTRL: Mods = Mods { ctrl: true, ..Mods::NONE };
    /// Only Command or the Windows key.
    pub const SUPER: Mods = Mods { super_key: true, ..Mods::NONE };
    /// Only Alt or Option.
    pub const ALT: Mods = Mods { alt: true, ..Mods::NONE };
    /// Only Shift.
    pub const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };

    /// Whether Control, Alt or Super is held, so that the key does not simply type its character.
    pub const fn any_command(self) -> bool {
        self.ctrl || self.super_key || self.alt
    }
}

/// A key. Keys that type something are named by the character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// A letter (lower case), digit or sign. A space is [`Key::Space`].
    Char(char),
    /// F1 and up.
    F(u8),
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    Backspace,
    Enter,
    Tab,
    Escape,
    Space,
    /// Pause/Break.
    Break,
    /// The key that opens the context menu.
    Menu,
}

/// Names of the keys without a character. The first name of a key is the one written out.
const NAMES: &[(&str, Key)] = &[
    ("up", Key::Up),
    ("down", Key::Down),
    ("left", Key::Left),
    ("right", Key::Right),
    ("home", Key::Home),
    ("end", Key::End),
    ("pageup", Key::PageUp),
    ("pagedown", Key::PageDown),
    ("insert", Key::Insert),
    ("delete", Key::Delete),
    ("backspace", Key::Backspace),
    ("enter", Key::Enter),
    ("tab", Key::Tab),
    ("escape", Key::Escape),
    ("space", Key::Space),
    ("break", Key::Break),
    ("menu", Key::Menu),
    ("pause", Key::Break),
    ("page_up", Key::PageUp),
    ("page_down", Key::PageDown),
    ("plus", Key::Char('+')),
    ("minus", Key::Char('-')),
    ("equals", Key::Char('=')),
];

/// Signs typed with Shift on a US keyboard, and the key they are on.
const SHIFTED: &[(char, char)] = &[
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
    ('_', '-'),
    ('+', '='),
    ('{', '['),
    ('}', ']'),
    ('|', '\\'),
    (':', ';'),
    ('"', '\''),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
    ('~', '`'),
];

/// The lower-case form of a letter that has a one-character one.
fn lower(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

impl Key {
    /// The key that types `c`: the letter in lower case, Enter for a line break, and so on.
    pub fn of_char(c: char) -> Key {
        match c {
            '\r' | '\n' => Key::Enter,
            '\t' => Key::Tab,
            ' ' => Key::Space,
            '\u{8}' => Key::Backspace,
            '\u{7f}' => Key::Delete,
            '\u{1b}' => Key::Escape,
            c => Key::Char(lower(c)),
        }
    }

    /// Reads a key's name: a single character, `f5`, `pageup`, `escape`, and the names other
    /// programs use for the same keys (`esc`, `return`, `ArrowUp`, `OpenBracket`). Upper and lower
    /// case are the same.
    pub fn parse(name: &str) -> Option<Key> {
        Key::called(name).or_else(|| craft_keymap::Key::parse(name).and_then(Key::from_craft))
    }

    /// The key with this character or with this name in [`NAMES`].
    fn called(name: &str) -> Option<Key> {
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => (!c.is_control()).then(|| Key::of_char(c)),
            _ => NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, key)| *key),
        }
    }

    /// The same key in craft-keymap's terms, which cover what egui reports. `None` for the one key
    /// without a fixed meaning, the extra key of ISO keyboards.
    pub fn from_craft(key: craft_keymap::Key) -> Option<Key> {
        let name = key.name();
        if key.is_function_key() { name.get(1..)?.parse().ok().map(Key::F) } else { Key::called(name) }
    }

    /// The name shown in menus: the sign a Mac uses, the word elsewhere.
    fn label(self, platform: Platform) -> String {
        let shown = |key| craft_keymap::Chord::plain(key).display_with_return(platform, craft_keymap::ReturnGlyph::Return);
        match self {
            Key::Char(c) => c.to_uppercase().collect(),
            Key::F(n) => format!("F{n}"),
            // craft-keymap knows all the others but Break.
            key => craft_keymap::Key::parse(&key.to_string()).map_or_else(|| "Break".to_owned(), shown),
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Char(c) => write!(f, "{c}"),
            Key::F(n) => write!(f, "f{n}"),
            key => f.write_str(NAMES.iter().find(|(_, k)| k == key).map_or("", |(name, _)| name)),
        }
    }
}

/// A key with the modifiers held down.
///
/// Two chords are equal when they are written the same way. To find out whether a press fits a
/// binding use [`same_press`](Chord::same_press): on a US keyboard `super++` and `super+shift+=`
/// are one and the same press.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    pub mods: Mods,
    pub key: Key,
}

/// Why a chord's text could not be read. The message is for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChordError {
    /// Nothing was written.
    Empty,
    /// Modifiers without a key, such as `ctrl+shift+`.
    MissingKey(String),
    /// A word before a `+` that is no modifier.
    UnknownModifier(String),
    /// The same modifier twice.
    Repeated(String),
    /// A key nobody knows.
    UnknownKey(String),
    /// Several steps in one text, such as `super+k super+b`.
    Steps(String),
    /// Far longer than any chord.
    TooLong,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChordError::Empty => f.write_str("a key is written as an empty text"),
            ChordError::MissingKey(text) => write!(f, "\"{text}\" has no key after the modifiers"),
            ChordError::UnknownModifier(word) => write!(f, "\"{word}\" is not a modifier; use super, ctrl, alt, shift or primary"),
            ChordError::Repeated(word) => write!(f, "the modifier \"{word}\" is there twice"),
            ChordError::UnknownKey(word) => write!(f, "there is no key called \"{word}\""),
            ChordError::Steps(text) => write!(f, "\"{text}\" holds more than one step; write each step as its own entry of \"keys\""),
            ChordError::TooLong => f.write_str("a key is written with far too much text"),
        }
    }
}

impl std::error::Error for ChordError {}

impl Chord {
    /// `key` held with `mods`. A capital letter names the same key as the small one; whether Shift
    /// is down is up to `mods`.
    pub fn new(mods: Mods, key: Key) -> Chord {
        let key = match key {
            Key::Char(c) => Key::of_char(c),
            key => key,
        };
        Chord { mods, key }
    }

    /// The chord of a typed character, whatever keys were pressed to type it: `(` is `(`, and a
    /// capital letter is the letter with Shift.
    ///
    /// The front end sends typed text through here and key presses with Control, Alt or Super
    /// through [`new`](Chord::new). A press that only types its character must not be sent twice:
    /// see [`is_typed`](Chord::is_typed).
    pub fn character(c: char) -> Chord {
        let shift = lower(c) != c;
        Chord { mods: Mods { shift, ..Mods::NONE }, key: Key::of_char(c) }
    }

    /// Whether this press types a character, so that it arrives as text and not as a key press.
    pub const fn is_typed(&self) -> bool {
        matches!(self.key, Key::Char(_) | Key::Space) && !self.mods.any_command()
    }

    /// The character this press types, when that is all it does.
    pub fn typed(&self) -> Option<char> {
        match self.key {
            Key::Char(c) if self.is_typed() => Some(if self.mods.shift { c.to_uppercase().next().unwrap_or(c) } else { c }),
            Key::Space if self.is_typed() => Some(' '),
            _ => None,
        }
    }

    /// The same for a key named by what it types without Shift on a US keyboard: with Shift, `6` is `^`.
    pub fn typed_on_us_keys(&self) -> Option<char> {
        let sign = SHIFTED.iter().find(|(_, key)| self.mods.shift && self.key == Key::Char(*key));
        self.typed().map(|c| sign.map_or(c, |(sign, _)| *sign))
    }

    /// Reads a chord such as `ctrl+shift+k`, `super++`, `f5` or `(` for the platform this runs on.
    pub fn parse(text: &str) -> Result<Chord, ChordError> {
        Chord::parse_for(text, Platform::current())
    }

    /// Reads a chord for `platform`, which decides what `primary` means: Command on a Mac, Control
    /// elsewhere. The modifiers are `ctrl` (`control`), `super` (`cmd`, `command`, `meta`, `win`),
    /// `alt` (`option`, `opt`), `shift` and `primary`.
    pub fn parse_for(text: &str, platform: Platform) -> Result<Chord, ChordError> {
        if text.len() > MAX_TEXT {
            return Err(ChordError::TooLong);
        }
        let text = text.trim();
        let mut mods = Mods::NONE;
        let mut rest = text;
        loop {
            // A + in first place is the key itself, never a separator.
            let first = rest.chars().next().ok_or(ChordError::Empty)?.len_utf8();
            let Some((word, after)) = rest.get(first..).and_then(|r| r.find('+')).and_then(|i| rest.split_at_checked(first + i)) else { break };
            let word = word.trim();
            let after = after.get(1..).unwrap_or_default().trim_start();
            if word.contains(char::is_whitespace) {
                return Err(ChordError::Steps(text.to_owned()));
            }
            let slot = modifier(&mut mods, word, platform).ok_or_else(|| ChordError::UnknownModifier(word.to_owned()))?;
            if std::mem::replace(slot, true) {
                return Err(ChordError::Repeated(word.to_owned()));
            }
            if after.is_empty() {
                return Err(ChordError::MissingKey(text.to_owned()));
            }
            rest = after;
        }
        let name = rest.trim();
        if modifier(&mut Mods::default(), name, platform).is_some() {
            return Err(ChordError::MissingKey(text.to_owned()));
        }
        let Some(key) = Key::parse(name) else {
            let several = name.contains(char::is_whitespace);
            return Err(if several { ChordError::Steps(text.to_owned()) } else { ChordError::UnknownKey(name.to_owned()) });
        };
        // A capital letter on its own is the typed capital.
        if !mods.any_command() && name.chars().count() == 1 && name.chars().any(|c| lower(c) != c) {
            mods.shift = true;
        }
        Ok(Chord { mods, key })
    }

    /// Whether a press of `self` is a press of `other`: equal, or the two ways to write one press
    /// on a US keyboard, where `+` is Shift and `=`.
    pub fn same_press(&self, other: &Chord) -> bool {
        self == other || self.on_us_keys() == other.on_us_keys()
    }

    /// The chord in terms of the unshifted keys of a US keyboard.
    pub(super) fn on_us_keys(&self) -> Chord {
        let Key::Char(c) = self.key else { return *self };
        match SHIFTED.iter().find(|(sign, _)| *sign == c) {
            Some((_, base)) => Chord { mods: Mods { shift: true, ..self.mods }, key: Key::Char(*base) },
            None => Chord { mods: self.mods, key: Key::of_char(c) },
        }
    }

    /// What stands on each key that is down: `⇧`, `⌘` and `P` on a Mac, `Ctrl`, `Shift` and `P` elsewhere.
    pub fn caps(&self, platform: Platform) -> Vec<String> {
        let Mods { ctrl, super_key, alt, shift } = self.mods;
        let signs = match platform {
            Platform::Mac => [(ctrl, "⌃"), (alt, "⌥"), (shift, "⇧"), (super_key, "⌘")],
            Platform::Windows => [(super_key, "Win"), (ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")],
            _ => [(super_key, "Super"), (ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")],
        };
        let held = signs.iter().filter(|(on, _)| *on).map(|(_, sign)| (*sign).to_owned());
        held.chain([self.key.label(platform)]).collect()
    }

    /// The chord as menus show it: `⌃⌥⇧⌘K` on a Mac, `Ctrl+Alt+Shift+K` elsewhere.
    pub fn label(&self, platform: Platform) -> String {
        self.caps(platform).join(if platform.is_mac() { "" } else { "+" })
    }
}

fn modifier<'m>(mods: &'m mut Mods, word: &str, platform: Platform) -> Option<&'m mut bool> {
    match word.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(&mut mods.ctrl),
        "super" | "cmd" | "command" | "meta" | "win" => Some(&mut mods.super_key),
        "alt" | "option" | "opt" => Some(&mut mods.alt),
        "shift" => Some(&mut mods.shift),
        "primary" if platform.is_mac() => Some(&mut mods.super_key),
        "primary" => Some(&mut mods.ctrl),
        _ => None,
    }
}

/// The form key files use: `ctrl+super+alt+shift+k`. [`Chord::parse`] reads it back.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Mods { ctrl, super_key, alt, shift } = self.mods;
        for (on, name) in [(ctrl, "ctrl+"), (super_key, "super+"), (alt, "alt+"), (shift, "shift+")] {
            if on {
                f.write_str(name)?;
            }
        }
        write!(f, "{}", self.key)
    }
}
