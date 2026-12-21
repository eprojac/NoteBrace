//! `:set` for the few options that the editor has a setting for.

use serde_json::{Value, json};

use crate::ed::{Ed, Res, say};

/// The options: the name, the short name, and the setting of the editor.
const KNOWN: &[(&str, &str, &str)] = &[
    ("number", "nu", "line_numbers"),
    ("relativenumber", "rnu", "count_from_caret"),
    ("wrap", "wrap", "wrap_lines"),
    ("ignorecase", "ic", ""),
    ("list", "list", "visible_blanks"),
];

fn find(name: &str) -> Option<(&'static str, &'static str)> {
    KNOWN.iter().find(|(full, short, _)| *full == name || *short == name).map(|(full, _, setting)| (*full, *setting))
}

impl Ed<'_> {
    /// One word after `:set`: `nu`, `nonu`, `invnu`, `nu!` or `nu?`
    pub(super) fn set_one(&mut self, one: &str) -> Res {
        let off = one.strip_prefix("no").and_then(find);
        let other = one.strip_suffix('!').or_else(|| one.strip_prefix("inv")).and_then(find);
        let asked = one.strip_suffix('?').and_then(find);
        let (option, on) = match (find(one), off, other, asked) {
            (Some(option), ..) => (option, true),
            (_, Some(option), ..) => (option, false),
            (.., Some(option), _) => (option, !self.is_on(option)),
            (.., Some(option)) => {
                self.h.say(&self.told(option));
                return Ok(());
            }
            _ => return say(format!("There is no such option: {one}")),
        };
        let value: Value = match option.0 {
            "ignorecase" => {
                self.ignore_case = on;
                return Ok(());
            }
            "list" => if on { "always" } else { "selected" }.into(),
            _ => on.into(),
        };
        self.run("settings.set", json!({ "name": option.1, "value": value, "window": true }))
    }

    /// `:set` alone says how all of them are.
    pub(super) fn tell_settings(&mut self, asked: &str) -> Res {
        if asked.is_empty() {
            let all: Vec<String> = KNOWN.iter().map(|(name, _, setting)| self.told((name, setting))).collect();
            self.h.say(&all.join("  "));
        }
        Ok(())
    }

    fn is_on(&self, option: (&str, &str)) -> bool {
        match option.0 {
            "ignorecase" => self.ignore_case,
            "list" => self.h.setting(option.1) == "always",
            _ => self.h.setting(option.1) == true,
        }
    }

    fn told(&self, option: (&str, &str)) -> String {
        format!("{}{}", if self.is_on(option) { "" } else { "no" }, option.0)
    }
}
