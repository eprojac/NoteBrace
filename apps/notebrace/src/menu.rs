//! The native menu bar of a Mac, made from the engine's menus.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use craft_window::native_menu::{self, Bar, Chosen, Handler, Held, Item, Menu, MenuKind, NativeBar, Node, Options, Platform, Shortcut};
use notebrace_config::Platform as Keys;
use notebrace_config::keys::{Chord, Key, Keymap};
use notebrace_engine::Session;
use notebrace_engine::menu::{self, Entry};
use serde_json::{Value, json};

pub const NAME: &str = "NoteBrace";

const HIDE: &str = "hide";
const HIDE_OTHERS: &str = "hide-others";

/// What choosing an item does.
#[derive(Clone, PartialEq, Debug)]
pub struct Choice {
    pub command: String,
    pub args: Value,
    /// The key that chooses it, when it has one.
    pub chord: Option<Chord>,
}

/// What the user did with the menu bar.
#[derive(Clone, PartialEq, Debug)]
pub enum Picked {
    /// Chosen with the mouse.
    Run { command: String, args: Value },
    /// Its key was pressed: the same as that press in the window.
    Press(Chord),
}

/// What the menus need to know about a command.
pub struct Look {
    pub enabled: bool,
    pub keys: Option<Vec<Chord>>,
}

/// The menus as the system wants them, and what each item stands for.
pub struct Built {
    pub bar: Bar,
    pub choices: HashMap<String, Choice>,
}

struct Builder<'a> {
    look: &'a dyn Fn(&str, &Value) -> Look,
    /// A system panel has the keyboard: the edit commands are the system's, so that they reach it.
    panel: bool,
    choices: HashMap<String, Choice>,
    shape: DefaultHasher,
}

/// Makes the bar. `look` tells about each command.
pub fn build(menus: &[menu::Menu], panel: bool, look: &dyn Fn(&str, &Value) -> Look) -> Built {
    let mut b = Builder { look, panel, choices: HashMap::new(), shape: DefaultHasher::new() };
    let mut out = vec![b.app_menu()];
    for (i, m) in menus.iter().enumerate() {
        if m.title == "Help" {
            out.push(window_menu());
        }
        m.title.hash(&mut b.shape);
        let kind = if m.title == "Help" { MenuKind::Help } else { MenuKind::Plain };
        let children = b.entries(&m.entries, &i.to_string());
        out.push(Menu::new(m.title, kind, children));
    }
    let structure = b.shape.finish();
    Built { bar: Bar::new(out, structure, 0), choices: b.choices }
}

fn platform(kind: Platform, title: &str) -> Node {
    Node::Platform { kind, title: title.into() }
}

fn window_menu() -> Menu {
    let items = vec![
        platform(Platform::Minimize, "Minimise"),
        platform(Platform::Zoom, "Zoom"),
        Node::Separator,
        platform(Platform::BringAllToFront, "Bring All to Front"),
    ];
    Menu::new("Window", MenuKind::Windows, items)
}

fn of_system(command: &str) -> Option<Platform> {
    Some(match command {
        "edit.undo" => Platform::Undo,
        "edit.redo" => Platform::Redo,
        "edit.cut" => Platform::Cut,
        "edit.copy" => Platform::Copy,
        "edit.paste" => Platform::Paste,
        "select.all" => Platform::SelectAll,
        _ => return None,
    })
}

impl Builder<'_> {
    /// The menu with the app's name, which every Mac app has.
    fn app_menu(&mut self) -> Menu {
        let held = |option| Held { command: true, option, ..Held::default() };
        let hide = Item::new(HIDE, format!("Hide {NAME}")).shortcut(Some(Shortcut { held: held(false), code: "KeyH" }));
        let others = Item::new(HIDE_OTHERS, "Hide Others").shortcut(Some(Shortcut { held: held(true), code: "KeyH" }));
        let items = vec![
            self.item("about", &format!("About {NAME}"), "app.about", &json!({}), None),
            Node::Separator,
            self.item("settings", "Settings…", "settings.open", &json!({}), None),
            Node::Separator,
            platform(Platform::Services, "Services"),
            Node::Separator,
            Node::Item(hide),
            Node::Item(others),
            platform(Platform::ShowAll, "Show All"),
            Node::Separator,
            self.item("quit", &format!("Quit {NAME}"), "app.quit", &json!({}), None),
        ];
        Menu::new(NAME, MenuKind::Plain, items)
    }

    fn entries(&mut self, entries: &[Entry], at: &str) -> Vec<Node> {
        let mut out = Vec::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let id = format!("{at}.{i}");
            match entry {
                Entry::Line => {
                    "-".hash(&mut self.shape);
                    out.push(Node::Separator);
                }
                Entry::Sub(label, entries) => {
                    (&id, label, entries.len()).hash(&mut self.shape);
                    out.push(Node::Submenu { label: label.clone(), children: self.entries(entries, &id) });
                }
                Entry::Item(item) => match of_system(item.command).filter(|_| self.panel) {
                    Some(kind) => {
                        (&id, "system").hash(&mut self.shape);
                        out.push(platform(kind, &item.label));
                    }
                    None => out.push(self.item(&id, &item.label, item.command, &item.args, item.checked)),
                },
            }
        }
        out
    }

    fn item(&mut self, id: &str, label: &str, command: &str, args: &Value, checked: Option<bool>) -> Node {
        let Look { enabled, keys } = (self.look)(command, args);
        let keys = keys.unwrap_or_default();
        let shown = match keys.as_slice() {
            [one] => shortcut(one).map(|s| (*one, s)),
            _ => None,
        };
        // AppKit has no place for two presses in a row, nor for keys it would keep from the text.
        let label = match (&shown, keys.is_empty()) {
            (None, false) => format!("{label}   {}", keys.iter().map(|c| c.label(Keys::Mac)).collect::<Vec<_>>().join(" ")),
            _ => label.to_owned(),
        };
        let equivalent = shown.map(|(_, s)| s);
        (id, checked.is_some(), equivalent.map(|s| (s.code, s.held.command, s.held.control, s.held.option, s.held.shift))).hash(&mut self.shape);
        self.choices.insert(id.to_owned(), Choice { command: command.to_owned(), args: args.clone(), chord: shown.map(|(c, _)| c) });
        Node::Item(Item::new(id, label).enabled(enabled).checked(checked).shortcut(equivalent))
    }
}

/// The signs of a US keyboard: the name of the key, the sign, and the one above it.
const SIGNS: &[(&str, char, char)] = &[
    ("Digit1", '1', '!'),
    ("Digit2", '2', '@'),
    ("Digit3", '3', '#'),
    ("Digit4", '4', '$'),
    ("Digit5", '5', '%'),
    ("Digit6", '6', '^'),
    ("Digit7", '7', '&'),
    ("Digit8", '8', '*'),
    ("Digit9", '9', '('),
    ("Digit0", '0', ')'),
    ("Minus", '-', '_'),
    ("Equal", '=', '+'),
    ("BracketLeft", '[', '{'),
    ("BracketRight", ']', '}'),
    ("Backslash", '\\', '|'),
    ("Semicolon", ';', ':'),
    ("Quote", '\'', '"'),
    ("Comma", ',', '<'),
    ("Period", '.', '>'),
    ("Slash", '/', '?'),
    ("Backquote", '`', '~'),
];
const LETTERS: [&str; 26] = [
    "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK", "KeyL", "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR",
    "KeyS", "KeyT", "KeyU", "KeyV", "KeyW", "KeyX", "KeyY", "KeyZ",
];
const FUNCTION: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];

/// The physical key that types `key`, and whether with Shift.
fn code(key: Key) -> Option<(&'static str, bool)> {
    let name = match key {
        Key::Char(c) if c.is_ascii_alphabetic() => LETTERS.get(usize::from(c.to_ascii_lowercase() as u8 - b'a'))?,
        Key::Char(c) => {
            return SIGNS.iter().find(|(_, plain, shifted)| *plain == c || *shifted == c).map(|(name, _, shifted)| (*name, *shifted == c));
        }
        Key::F(n) => FUNCTION.get(usize::from(n).checked_sub(1)?)?,
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Delete => "Delete",
        Key::Backspace => "Backspace",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Space => "Space",
        Key::Insert | Key::Break | Key::Menu => return None,
    };
    Some((name, false))
}

/// `chord` as a key of a menu item. Only with Command or Control: AppKit takes such a key before
/// the window sees it, which for anything else would take it from the text.
fn shortcut(chord: &Chord) -> Option<Shortcut> {
    let mods = chord.mods;
    let (code, shifted) = code(chord.key).filter(|_| mods.super_key || mods.ctrl)?;
    let held = Held { command: mods.super_key, control: mods.ctrl, option: mods.alt, shift: mods.shift || shifted };
    Some(Shortcut { held, code })
}

/// The menu bar on the screen.
pub struct MenuBar {
    /// `None` on systems without one. Nothing is ever chosen there.
    native: Option<NativeBar>,
    heard: Receiver<(String, Chosen)>,
    choices: HashMap<String, Choice>,
    pace: Pace,
}

impl MenuBar {
    /// Puts the bar for `session` up.
    pub fn install(session: &Session, wake: Arc<dyn Fn() + Send + Sync>) -> MenuBar {
        let built = of_session(session, false);
        let native = NativeBar::install(&built.bar, Options::default().window_list(true), wake.clone());
        let (send, heard) = mpsc::channel();
        let handler = handler(send, wake);
        if let Some(native) = &native {
            native.set_handler(handler);
        }
        MenuBar { native, heard, choices: built.choices, pace: Pace::default() }
    }

    /// Whether a system panel, such as Save As, has the keyboard.
    pub fn panel_has_keys(&self) -> bool {
        self.native.as_ref().is_some_and(NativeBar::system_panel_has_keys)
    }

    /// What was chosen since the last call.
    pub fn take(&self) -> Vec<Picked> {
        let picked: Vec<Picked> = self.heard.try_iter().filter_map(|(id, chosen)| Some(pick(self.choices.get(&id)?, chosen))).collect();
        if !picked.is_empty() {
            log::debug!("from the menu bar: {picked:?}");
        }
        picked
    }

    /// Brings the menus in step with the window in front. Returns when to ask again.
    pub fn follow(&mut self, window: u64, session: &Session, panel: bool, now: Instant) -> Option<Duration> {
        let native = self.native.as_mut()?;
        let want = Shown { window, changes: session.changes, panel };
        let wait = self.pace.wait(want, native.tracking(), now)?;
        if !wait.is_zero() {
            return Some(wait);
        }
        let built = of_session(session, panel);
        native.apply(&built.bar);
        self.choices = built.choices;
        self.pace.rebuilt(want, native.failed());
        None
    }
}

/// What the items do when they are chosen: most are kept for [`MenuBar::take`].
fn handler(send: Sender<(String, Chosen)>, wake: Arc<dyn Fn() + Send + Sync>) -> Handler {
    Arc::new(move |id: &str, chosen: Chosen| {
        if let Some(act) = by_system(id) {
            act();
        } else {
            let _ = send.send((id.to_owned(), chosen));
            wake();
        }
    })
}

/// What the system does for an item that is not about NoteBrace's windows.
fn by_system(id: &str) -> Option<fn()> {
    match id {
        HIDE => Some(native_menu::hide_app),
        HIDE_OTHERS => Some(native_menu::hide_other_apps),
        _ => None,
    }
}

/// What the menus are about.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shown {
    window: u64,
    changes: u64,
    /// A system panel has the keyboard.
    panel: bool,
}

/// When the menus are made again.
#[derive(Default)]
struct Pace {
    shown: Option<Shown>,
    /// What they should show, and since when.
    wanted: Option<(Shown, Instant)>,
}

/// Menus follow after a pause: nobody looks at them while typing.
const PAUSE: Duration = Duration::from_millis(250);

impl Pace {
    /// How long until the menus should show `want`, which can be now. `None` when they do. While one
    /// is `open` it stays as it is.
    fn wait(&mut self, want: Shown, open: bool, now: Instant) -> Option<Duration> {
        if self.shown == Some(want) {
            self.wanted = None;
            return None;
        }
        let since = self.wanted.filter(|(wanted, _)| *wanted == want).map_or(now, |(_, since)| since);
        self.wanted = Some((want, since));
        // Another window, or a panel that came or went, shows at once.
        let typing = self.shown.is_some_and(|shown| (shown.window, shown.panel) == (want.window, want.panel));
        Some(match (open, typing) {
            (true, _) => PAUSE,
            (false, true) => PAUSE.saturating_sub(now.saturating_duration_since(since)),
            (false, false) => Duration::ZERO,
        })
    }

    /// The menus were made for `want`. When that `failed` the old ones are still there, until the next
    /// change.
    fn rebuilt(&mut self, want: Shown, failed: bool) {
        if failed {
            log::warn!("the menu bar could not be rebuilt");
        }
        *self = Pace { shown: Some(want), wanted: None };
    }
}

fn pick(choice: &Choice, chosen: Chosen) -> Picked {
    // Return in an open menu is a key as well, but not the item's.
    let by_key = chosen.key_down && (chosen.held.command || chosen.held.control);
    match choice.chord {
        // Cut, Undo and the like mean the field that has the keyboard, however they are chosen.
        Some(chord) if by_key || of_system(&choice.command).is_some() => Picked::Press(chord),
        _ => Picked::Run { command: choice.command.clone(), args: choice.args.clone() },
    }
}

fn of_session(session: &Session, panel: bool) -> Built {
    let keymap: &Keymap = &session.prefs.keymap;
    build(&menu::bar(session, true), panel, &|command, args| Look {
        enabled: session.is_enabled(command),
        keys: keymap.shortcut(command, args).map(|b| b.keys.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl MenuBar {
        /// A bar that is not on the screen, and what chooses the item for a command in it.
        pub fn pretend(session: &Session) -> (MenuBar, impl Fn(&str) + use<>) {
            let (send, heard) = mpsc::channel();
            let choices = of_session(session, false).choices;
            let ids: HashMap<String, String> = choices.iter().map(|(id, c)| (c.command.clone(), id.clone())).collect();
            let handler = handler(send, Arc::new(|| {}));
            (MenuBar { native: None, heard, choices, pace: Pace::default() }, move |command| handler(&ids[command], Chosen::default()))
        }
    }

    fn entry(label: &str, command: &'static str, checked: Option<bool>) -> Entry {
        Entry::Item(menu::Item { label: label.into(), command, args: json!({}), checked })
    }
    fn menus(wrap: bool, recent: &str) -> Vec<menu::Menu> {
        vec![
            menu::Menu { title: "Edit", entries: vec![entry("Undo", "edit.undo", None), Entry::Line, entry("Upper Case", "text.upper", None)] },
            menu::Menu {
                title: "View",
                entries: vec![entry("Word Wrap", "view.wrap", Some(wrap)), Entry::Sub("Recent".into(), vec![entry(recent, "file.open", None)])],
            },
            menu::Menu { title: "Help", entries: vec![entry("Help", "help.open", None)] },
        ]
    }
    fn look(command: &str, _: &Value) -> Look {
        let keys: &[&str] = match command {
            "edit.undo" => &["super+z"],
            "text.upper" => &["super+k", "super+u"],
            "view.wrap" => &["f9"],
            "app.quit" => &["super+q"],
            _ => &[],
        };
        let keys: Vec<Chord> = keys.iter().map(|k| Chord::parse(k).unwrap()).collect();
        Look { enabled: command != "edit.undo", keys: (!keys.is_empty()).then_some(keys) }
    }
    fn item<'a>(built: &'a Built, id: &str) -> &'a Item {
        built.bar.items().into_iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn items_show_their_state_and_their_key() {
        let built = build(&menus(true, "a"), false, &look);
        let titles: Vec<&str> = built.bar.menus.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles, [NAME, "Edit", "View", "Window", "Help"]);
        let undo = item(&built, "0.0");
        assert_eq!((undo.enabled, undo.shortcut.map(|s| s.code)), (false, Some("KeyZ")));
        assert_eq!(item(&built, "1.0").checked, Some(true));
        assert_eq!(built.choices["1.1.0"].command, "file.open");
        assert_eq!(item(&built, "quit").shortcut.map(|s| s.code), Some("KeyQ"));
    }

    #[test]
    fn keys_the_system_cannot_show_are_in_the_label() {
        let built = build(&menus(true, "a"), false, &look);
        let upper = item(&built, "0.2");
        assert_eq!((upper.label.as_str(), upper.shortcut), ("Upper Case   ⌘K ⌘U", None));
        assert_eq!(built.choices["0.2"].chord, None);
        let wrap = item(&built, "1.0");
        assert_eq!((wrap.label.as_str(), wrap.shortcut), ("Word Wrap   F9", None), "a key that also works in the text stays there");
    }

    #[test]
    fn labels_and_ticks_do_not_rebuild_the_menus() {
        let shape = |m: &[menu::Menu], panel| build(m, panel, &look).bar.structure;
        let one = shape(&menus(true, "a"), false);
        assert_eq!(one, shape(&menus(false, "b"), false));
        assert_ne!(one, shape(&menus(true, "a")[..2], false));
        assert_ne!(one, shape(&menus(true, "a"), true));
    }

    #[test]
    fn a_system_panel_gets_the_systems_edit_commands() {
        let built = build(&menus(true, "a"), true, &look);
        assert_eq!(built.bar.menus[1].children[0], platform(Platform::Undo, "Undo"));
        assert!(!built.choices.contains_key("0.0"));
    }

    #[test]
    fn signs_above_others_are_written_with_shift() {
        let of = |text: &str| shortcut(&Chord::parse(text).unwrap()).map(|s| (s.code, s.held.shift));
        assert_eq!(of("super+]"), Some(("BracketRight", false)));
        assert_eq!(of("super+shift+]"), Some(("BracketRight", true)));
        assert_eq!(of("super++"), Some(("Equal", true)));
        assert_eq!(of("super+shift+p"), Some(("KeyP", true)));
        assert_eq!(of("ctrl+super+up"), Some(("ArrowUp", false)));
        assert_eq!(of("f12"), None);
        assert_eq!(of("alt+a"), None);
        assert_eq!(of("super+é"), None);
    }

    #[test]
    fn every_key_that_a_menu_can_show_is_shown() {
        let of = |text: &str| shortcut(&Chord::parse(&format!("super+{text}")).unwrap()).map(|s| s.code);
        for (key, code) in [
            ("up", "ArrowUp"),
            ("down", "ArrowDown"),
            ("left", "ArrowLeft"),
            ("right", "ArrowRight"),
            ("home", "Home"),
            ("end", "End"),
            ("pageup", "PageUp"),
            ("pagedown", "PageDown"),
            ("delete", "Delete"),
            ("backspace", "Backspace"),
            ("enter", "Enter"),
            ("tab", "Tab"),
            ("escape", "Escape"),
            ("space", "Space"),
            ("f1", "F1"),
            ("f12", "F12"),
        ] {
            assert_eq!(of(key), Some(code), "{key}");
        }
        assert_eq!([of("insert"), of("f13")], [None, None]);
    }

    #[test]
    fn the_menus_follow_at_once_to_another_window_and_after_a_pause_while_typing() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        let want = |window, changes, panel| Shown { window, changes, panel };
        let ms = |ms| Some(Duration::from_millis(ms));
        assert_eq!(pace.wait(want(1, 0, false), false, start), ms(0), "the first time");
        pace.rebuilt(want(1, 0, false), false);
        assert_eq!(pace.wait(want(1, 0, false), false, start), None);

        assert_eq!(pace.wait(want(1, 1, false), false, start), ms(250));
        assert_eq!(pace.wait(want(1, 1, false), false, after(100)), ms(150));
        assert_eq!(pace.wait(want(1, 2, false), false, after(200)), ms(250), "from the last change on");
        assert_eq!(pace.wait(want(1, 2, false), false, after(900)), ms(0));
        assert_eq!(pace.wait(want(1, 2, false), true, after(900)), ms(250), "not under the mouse");
        assert_eq!(pace.wait(want(1, 0, false), false, after(901)), None, "back to what they show");

        assert_eq!(pace.wait(want(2, 0, false), false, start), ms(0), "another window");
        assert_eq!(pace.wait(want(1, 0, true), false, start), ms(0), "a system panel");
        pace.rebuilt(want(1, 0, true), true);
        assert_eq!(pace.wait(want(1, 0, true), false, start), None, "what failed is not tried over and over");
    }

    #[test]
    fn the_system_hides_the_apps_itself() {
        let built = build(&menus(true, "a"), false, &look);
        for id in [HIDE, HIDE_OTHERS] {
            assert!(item(&built, id).enabled && by_system(id).is_some(), "{id}");
        }
        assert!(by_system("0.0").is_none());
        // Hiding the apps of whoever runs the tests on a Mac would be rude. Elsewhere it does nothing.
        if !cfg!(target_os = "macos") {
            let (send, heard) = mpsc::channel();
            handler(send, Arc::new(|| {}))(HIDE, Chosen::default());
            assert!(heard.try_recv().is_err(), "the app has nothing to do");
        }
    }

    #[test]
    fn a_key_is_a_press_and_a_click_a_command() {
        let chosen = |key_down, command| {
            let mut chosen = Chosen::default();
            (chosen.key_down, chosen.held.command) = (key_down, command);
            chosen
        };
        let choice = |command: &str, keys: &str| Choice { command: command.into(), args: json!({}), chord: Some(Chord::parse(keys).unwrap()) };
        let (save, undo) = (choice("file.save", "super+s"), choice("edit.undo", "super+z"));
        let run = Picked::Run { command: "file.save".into(), args: json!({}) };
        assert_eq!(pick(&save, chosen(true, true)), Picked::Press(Chord::parse("super+s").unwrap()));
        assert_eq!(pick(&save, chosen(false, false)), run);
        assert_eq!(pick(&save, chosen(true, false)), run, "Return in the open menu");
        assert_eq!(pick(&undo, chosen(false, false)), Picked::Press(Chord::parse("super+z").unwrap()), "the undo of a field stays in the field");
        assert!(matches!(pick(&Choice { chord: None, ..undo }, chosen(false, false)), Picked::Run { .. }));
    }
}
