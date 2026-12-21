//! From egui's events to the chords of the key files.

use egui::{Event, Modifiers};
use notebrace_config::keys::{Chord, Key, Mods};

pub fn mods(m: &Modifiers) -> Mods {
    if cfg!(target_os = "macos") {
        Mods { ctrl: m.ctrl, super_key: m.mac_cmd || m.command, alt: m.alt, shift: m.shift }
    } else {
        Mods { ctrl: m.ctrl || m.command, super_key: false, alt: m.alt, shift: m.shift }
    }
}

/// Whether the key that adds carets and opens beside is down: Command on a Mac, else Control.
pub fn adding(m: &Modifiers) -> bool {
    m.command || (cfg!(target_os = "macos") && m.mac_cmd)
}

fn primary(c: char) -> Chord {
    let mac = cfg!(target_os = "macos");
    Chord::new(Mods { ctrl: !mac, super_key: mac, ..Mods::NONE }, Key::Char(c))
}

fn known(key: egui::Key) -> Option<Key> {
    // craft-keymap has no Break.
    if key == egui::Key::Pause { Some(Key::Break) } else { Key::from_craft(craft_keymap::Key::from_egui(key)?) }
}

/// The signs that a US keyboard types without Shift.
const WITHOUT_SHIFT: &str = "`-=[]\\;',./";

/// The chord `event` presses while `held` is down. Typed characters are not chords: they come as text.
pub fn chord(event: &Event, held: &Modifiers) -> Option<Chord> {
    match event {
        // egui reports these by meaning. On Windows it takes Delete with Shift for cutting, whatever else is
        // held, while Ctrl+X counts only alone: a cut with Shift is that Delete, which each scheme gives its own
        // meaning (in Vim, Ctrl+X takes one away from a number).
        Event::Copy => Some(primary('c')),
        Event::Cut if held.shift => Some(Chord::new(mods(held), Key::Delete)),
        Event::Cut => Some(primary('x')),
        Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
            let mut chord = Chord::new(mods(modifiers), known(*key).or_else(|| physical_key.and_then(known))?);
            // Where a sign needs Shift, such as / on a German keyboard, Ctrl, Shift and that key are Ctrl+/.
            let elsewhere = physical_key.is_some_and(|place| place != *key);
            if elsewhere && matches!(chord.key, Key::Char(c) if WITHOUT_SHIFT.contains(c)) {
                chord.mods.shift = false;
            }
            (!chord.is_typed()).then_some(chord)
        }
        _ => None,
    }
}

/// The character that a key types on a US keyboard.
pub fn on_us_keyboard(key: egui::Key, shift: bool) -> Option<char> {
    let key = Key::from_craft(craft_keymap::Key::from_egui(key)?)?;
    Chord::new(Mods { shift, ..Mods::NONE }, key).typed_on_us_keys()
}

/// The key press egui would report for `chord`.
pub fn event(chord: Chord) -> Option<Event> {
    let name = match chord.key {
        Key::Char(c) => c.to_uppercase().to_string(),
        Key::F(n) => format!("F{n}"),
        Key::Break => "Pause".into(),
        // Both sides call the others by the same names.
        key => format!("{key:?}"),
    };
    let mac = cfg!(target_os = "macos");
    let m = chord.mods;
    let modifiers =
        Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: mac && m.super_key, command: if mac { m.super_key } else { m.ctrl } };
    Some(Event::Key { key: egui::Key::from_name(&name)?, physical_key: None, pressed: true, repeat: false, modifiers })
}

pub fn paste() -> Chord {
    primary('v')
}

#[cfg(test)]
mod tests {
    use super::*;
    use notebrace_config::Platform;
    use notebrace_config::keys::{KeyScheme, defaults};

    fn written(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }

    #[test]
    fn signs_are_found_where_the_keyboard_has_them() {
        use egui::Key as K;
        let held = Modifiers { command: true, ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), ..Modifiers::NONE };
        for (keyboard, types, place, shift, keys) in [
            ("US", K::Slash, K::Slash, false, "primary+/"),
            ("US", K::Questionmark, K::Slash, true, "primary+shift+/"),
            ("US", K::Backslash, K::Backslash, true, "primary+shift+\\"),
            ("German", K::Slash, K::Num7, true, "primary+/"),
            ("German", K::Minus, K::Slash, false, "primary+-"),
            // egui has no name for what these type, and says where they are.
            ("German", K::OpenBracket, K::OpenBracket, false, "primary+["),
            ("German", K::OpenBracket, K::OpenBracket, true, "primary+shift+["),
            ("French", K::Slash, K::Period, true, "primary+/"),
            ("French", K::Period, K::Comma, true, "primary+."),
            ("French", K::Num2, K::Num2, true, "primary+shift+2"),
            ("French", K::A, K::Q, true, "primary+shift+a"),
        ] {
            let modifiers = Modifiers { shift, ..held };
            let event = Event::Key { key: types, physical_key: Some(place), pressed: true, repeat: false, modifiers };
            let chord = chord(&event, &modifiers).unwrap();
            assert!(chord.same_press(&written(keys)), "{keyboard}: {types:?} gives {chord} and not {keys}");
        }
    }

    #[test]
    fn every_key_of_the_schemes_arrives_as_it_is_written() {
        let platform = Platform::current();
        for scheme in KeyScheme::ALL {
            let steps = defaults(*scheme, platform).iter().flat_map(|b| &b.keys).filter(|step| !step.is_typed());
            for step in steps {
                let event = event(*step).unwrap_or_else(|| panic!("{scheme:?}: nothing sends {step}"));
                let arrived = chord(&event, &Modifiers::NONE).unwrap_or_else(|| panic!("{scheme:?}: {step} gets lost"));
                assert!(arrived.same_press(step), "{scheme:?}: {step} arrives as {arrived}");
            }
        }
    }

    #[test]
    fn cutting_is_told_from_deleting_to_the_end_of_the_line() {
        let held = |ctrl, shift| Modifiers { ctrl, shift, command: ctrl && !cfg!(target_os = "macos"), ..Modifiers::NONE };
        let alt = Modifiers { alt: true, shift: true, ..Modifiers::NONE };
        for (modifiers, keys) in [
            (held(true, false), "primary+x"),
            (held(false, true), "shift+delete"),
            (held(true, true), "ctrl+shift+delete"),
            (alt, "alt+shift+delete"),
        ] {
            assert_eq!(chord(&Event::Cut, &modifiers), Some(written(keys)), "{modifiers:?}");
        }
    }
}
