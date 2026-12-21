//! One key press as one character, so that keys and registers hold the same thing: what is recorded can
//! be read, changed and played.

use notebrace_config::keys::{Chord, Key, Mods};

pub const ESC: char = '\x1b';
pub const ENTER: char = '\r';
pub const TAB: char = '\t';
/// Keys without a character. These code points are kept for private use, and some systems use them so.
pub const UP: char = '\u{f700}';
pub const DOWN: char = '\u{f701}';
pub const LEFT: char = '\u{f702}';
pub const RIGHT: char = '\u{f703}';
pub const DELETE: char = '\u{f728}';
pub const HOME: char = '\u{f729}';
pub const END: char = '\u{f72b}';
pub const PAGE_UP: char = '\u{f72c}';
pub const PAGE_DOWN: char = '\u{f72d}';
pub const BACKSPACE: char = '\u{f7ff}';

const NAMED: [(Key, char); 13] = [
    (Key::Escape, ESC),
    (Key::Enter, ENTER),
    (Key::Tab, TAB),
    (Key::Up, UP),
    (Key::Down, DOWN),
    (Key::Left, LEFT),
    (Key::Right, RIGHT),
    (Key::Delete, DELETE),
    (Key::Home, HOME),
    (Key::End, END),
    (Key::PageUp, PAGE_UP),
    (Key::PageDown, PAGE_DOWN),
    (Key::Backspace, BACKSPACE),
];

/// The character that Ctrl and a letter stand for.
pub const fn ctrl(letter: char) -> char {
    (letter.to_ascii_uppercase() as u8 ^ 0x40) as char
}

/// The character for a key press. `None` when Vim knows no such key.
pub fn of_chord(chord: Chord) -> Option<char> {
    let Mods { ctrl: held, super_key, alt, shift } = chord.mods;
    if super_key || alt {
        return None;
    }
    match chord.key {
        // A terminal sends the same for Ctrl+[ and Escape, and people are used to it.
        Key::Char(c) if held => (c.is_ascii_alphabetic() || c == '[').then(|| ctrl(c)).filter(|_| !shift),
        Key::Char(c) if shift => c.to_uppercase().next(),
        Key::Char(c) => Some(c),
        Key::Space if !held => Some(' '),
        Key::Escape => Some(ESC),
        // With Shift or Ctrl these select text or go further, which the editor does.
        key if held || (shift && !matches!(key, Key::Enter | Key::Backspace)) => None,
        key => NAMED.iter().find(|(named, _)| *named == key).map(|(_, c)| *c),
    }
}

/// The key press of a character.
pub fn to_chord(c: char) -> Chord {
    match NAMED.iter().find(|(_, named)| *named == c) {
        Some((key, _)) => Chord::new(Mods::NONE, *key),
        None if c.is_ascii_control() => Chord::new(Mods::CTRL, Key::Char((c as u8 ^ 0x40) as char)),
        None => Chord::character(c),
    }
}

/// Whether the character is a key that types nothing.
pub fn is_named(c: char) -> bool {
    ('\u{f700}'..='\u{f7ff}').contains(&c)
}

/// How a key is shown in what is typed so far: `^W`, `<up>`.
pub fn shown(c: char) -> String {
    match c {
        c if c.is_ascii_control() => format!("^{}", (c as u8 ^ 0x40) as char),
        c if is_named(c) => NAMED.iter().find(|(_, named)| *named == c).map_or_else(String::new, |(key, _)| format!("<{key}>")),
        c => c.into(),
    }
}
