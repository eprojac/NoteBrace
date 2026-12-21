//! Answers to the questions key bindings ask about the caret and the window.

use notebrace_config::keys::{Chord, Condition, Key, Pressed};
use serde_json::{Value, json};

use crate::session::Session;

impl Session {
    /// Whether a key binding's condition holds now. An unknown question never does.
    pub fn holds(&self, c: &Condition) -> bool {
        self.answers(c).is_some_and(|a| c.holds(&a))
    }

    /// One answer, or one for each caret.
    fn answers(&self, c: &Condition) -> Option<Vec<Value>> {
        let one = |v: Value| Some(vec![v]);
        let pair = self.active_view().and_then(|v| self.pair(v));
        if let Some(name) = c.setting() {
            let settings = pair.map_or_else(|| self.settings().clone(), |(_, d)| d.settings.clone());
            return settings.get(name).map(|v| vec![v]);
        }
        match c.ask.as_str() {
            "suggestions_open" => return one(json!(self.completion.is_some())),
            "suggestion_is_meant" => return one(json!(self.completion.as_ref().is_some_and(|c| c.is_meant()))),
            "popup_open" => return one(json!(self.completion.is_some() || self.popup)),
            "palette_open" => return one(json!(self.palette.is_some())),
            "panel_open" => return one(json!(self.panel.is_some())),
            "panel" => return one(json!(self.panel.map_or("", |p| p.name()))),
            "panel_focused" => return one(json!(self.panel_focused)),
            "recording_macro" => return one(json!(self.macros.recording)),
            "last_command" => return one(json!(self.last_command)),
            "vim_mode" => return one(json!(self.vim_mode_name())),
            "side_bar_open" => return one(json!(self.settings().side_bar)),
            "group_has_several" => return one(json!(self.groups.get(self.focused).is_some_and(|g| g.shown.len() > 1))),
            _ => {}
        }
        let (view, doc) = pair?;
        let b = &doc.buffer;
        let each = |f: &dyn Fn(&notebrace_text::Sel) -> Value| Some(view.sels.iter().map(f).collect::<Vec<_>>());
        match c.ask.as_str() {
            "nothing_selected" => each(&|s| json!(s.is_empty())),
            "carets" => one(json!(view.sels.len())),
            "selected_text" => each(&|s| json!(b.slice(s.range()))),
            "before_caret" => each(&|s| json!(b.before(s.start()))),
            "after_caret" => each(&|s| json!(b.after(s.end()))),
            // At the end of a token, the caret counts as inside it only when the token goes on.
            "scope" => each(&|s| json!(doc.scope_typed_at(s.head).name())),
            "scope_at_line_end" => each(&|s| json!(doc.scope_typed_at(b.line_end(b.line_of(s.head))).name())),
            "language" => each(&|s| json!(doc.language_at(s.head).key)),
            "snippet_before_caret" => one(json!(crate::cmd::snippet_at(self, view, doc).is_some())),
            "snippet_has_next" => one(json!(view.snippet.as_ref().is_some_and(|f| f.current + 1 < f.stops.len()))),
            "snippet_has_previous" => one(json!(view.snippet.as_ref().is_some_and(|f| f.current > 0))),
            "read_only" => one(json!(doc.read_only)),
            _ => None,
        }
    }
}

/// What became of a key press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handled {
    /// It ran a command, or ended the steps of a binding that led nowhere.
    Ran,
    /// The first steps of a longer binding.
    Waiting,
    No,
}

/// Commands that act on the caret. A key that runs one does nothing while a field has the keyboard.
fn in_text(command: &str) -> bool {
    ["text.", "caret.", "edit.", "select.", "lines.", "suggestion.", "snippet."].iter().any(|area| command.starts_with(area))
}

impl Session {
    /// Takes a key press with the keyboard in the text.
    pub fn press(&mut self, chord: Chord) -> Handled {
        let chord = self.freed_of_vim(chord);
        self.press_vim(chord).unwrap_or_else(|| self.take_press(chord, false))
    }

    /// Takes a key press while a field outside the text has the keyboard.
    pub fn press_in_field(&mut self, chord: Chord) -> Handled {
        self.take_press(self.freed_of_vim(chord), true)
    }

    fn take_press(&mut self, chord: Chord, field: bool) -> Handled {
        if let Some(id) = self.active_view() {
            self.know_scopes(id);
        }
        let mut map = std::mem::take(&mut self.prefs.keymap);
        let pressed = if self.alone() { map.press_alone(chord, &|c| self.holds(c)) } else { map.press(chord, &|c| self.holds(c)) };
        let binding = match &pressed {
            Pressed::Run(i) => map.bindings().get(*i).cloned(),
            _ => None,
        };
        // Back before anything runs: a command may read the key files again.
        self.prefs.keymap = map;
        let platform = self.prefs.platform;
        let label = |steps: &[Chord]| steps.iter().map(|c| c.label(platform)).collect::<Vec<_>>().join(" ");
        match (pressed, binding) {
            (_, Some(b)) if field && in_text(&b.command) => Handled::No,
            (_, Some(b)) => {
                if b.keys.len() > 1 {
                    // The steps so far are still in the status bar.
                    self.say("");
                }
                self.run_shown(&b.command, &b.args);
                Handled::Ran
            }
            (Pressed::Waiting(steps), _) => {
                let text = format!("{} …", label(&steps));
                self.say(text);
                Handled::Waiting
            }
            (Pressed::Nothing { pending }, _) if !pending.is_empty() => {
                if !field && self.vim_replays(&pending, chord) {
                    return Handled::Ran;
                }
                if chord.key != Key::Escape {
                    let text = format!("{} does nothing", label(&[pending, vec![chord]].concat()));
                    self.say(text);
                } else {
                    self.say("");
                }
                Handled::Ran
            }
            _ => Handled::No,
        }
    }

    /// Takes typed text: each character may have a binding, such as the one that closes a bracket.
    pub fn type_text(&mut self, text: &str) {
        self.type_on(text, None);
    }

    /// The same for text of one key, with the character that this key types on a US keyboard.
    pub fn type_on(&mut self, text: &str, place: Option<char>) {
        if self.type_vim(text, place) {
            return;
        }
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && self.press(Chord::character(c)) != Handled::No
        {
            return;
        }
        self.run_shown("text.insert", &json!({"characters": text}));
    }
}
