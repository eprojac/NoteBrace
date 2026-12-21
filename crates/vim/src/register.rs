//! What is yanked and deleted, and where it is kept.

use std::collections::HashMap;

use crate::ed::{Ed, Fail, Res, say};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Chars,
    /// Whole lines, each with its line break.
    Lines,
    /// A piece of each line, this many columns wide.
    Block(usize),
}

impl Kind {
    pub fn sign(self) -> String {
        match self {
            Kind::Chars => "v".into(),
            Kind::Lines => "V".into(),
            Kind::Block(width) => format!("\x16{width}"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Register {
    pub kind: Kind,
    pub text: String,
}

impl Register {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }

    /// Text from elsewhere is made of lines when it ends as one.
    fn plain(text: String) -> Self {
        Self { kind: if text.ends_with('\n') { Kind::Lines } else { Kind::Chars }, text }
    }

    fn append(&mut self, more: Register) {
        match (self.kind, more.kind) {
            (Kind::Lines, Kind::Lines) | (Kind::Chars, Kind::Chars | Kind::Block(_)) => self.text.push_str(&more.text),
            (Kind::Lines, _) => {
                self.text.push_str(&more.text);
                self.text.push('\n');
            }
            (_, kind) => {
                self.text.push('\n');
                self.text.push_str(&more.text);
                if kind == Kind::Lines {
                    self.kind = kind;
                }
            }
        }
    }
}

/// Under `"` is what was deleted without a name. `a` to `z`, `0` and `+` have their own.
#[derive(Debug, Default)]
pub struct Registers {
    all: HashMap<char, Register>,
    /// The one that was written last, which a command without a name reads.
    last: Option<char>,
}

/// Whether a command can name this register. Nothing is kept in `_`.
pub fn is_register(name: char) -> bool {
    name.is_ascii_alphabetic() || "\"0+_".contains(name)
}

impl Registers {
    /// Keeps text under a name. Where the name is a capital letter the text is added.
    fn store(&mut self, name: char, new: Register) {
        let key = name.to_ascii_lowercase();
        match self.all.get_mut(&key).filter(|_| name.is_ascii_uppercase()) {
            Some(old) => old.append(new),
            None => _ = self.all.insert(key, new),
        }
        self.last = Some(key);
    }

    pub fn get(&self, name: char) -> Option<&Register> {
        match name {
            '"' => self.all.get(&self.last?),
            name => self.all.get(&name.to_ascii_lowercase()),
        }
    }

    /// Keeps recorded keys. What was written last stays so.
    pub fn record(&mut self, name: char, register: Register) {
        self.all.insert(name, register);
    }
}

impl Ed<'_> {
    fn write(&mut self, name: char, new: Register) {
        if name == '+' {
            self.h.set_clipboard(new.text.clone());
        }
        if name != '_' {
            self.registers.store(name, new);
        }
    }

    /// With the setting for it, text without a name goes to the clipboard too.
    fn onto_clipboard(&mut self, new: &Register) {
        if self.reg.is_none_or(|name| name == '"') && self.h.options().clipboard {
            self.write('+', new.clone());
        }
    }

    pub fn yank(&mut self, new: Register) {
        self.onto_clipboard(&new);
        self.write(self.reg.filter(|name| *name != '"').unwrap_or('0'), new);
    }

    pub fn keep_deleted(&mut self, new: Register) {
        self.onto_clipboard(&new);
        match self.reg {
            // It is kept without a name too, and stays there when the named one gets something else.
            Some(name) if name.is_ascii_alphabetic() => {
                self.write(name, new.clone());
                self.write('"', new);
            }
            // Named as the one without a name, it is kept as a yank is.
            Some('"') => self.write('0', new),
            name => self.write(name.unwrap_or('"'), new),
        }
    }

    pub fn register(&mut self, name: Option<char>) -> Option<Register> {
        match name {
            Some('+') => {
                let text = self.h.clipboard();
                // It is known how it was cut as long as it is the own text.
                let own = self.registers.get('+').filter(|own| own.text == text).cloned();
                own.or_else(|| (!text.is_empty()).then(|| Register::plain(text)))
            }
            None | Some('"') if self.h.options().clipboard => self.register(Some('+')),
            Some('_') => Some(Register::default()),
            name => self.registers.get(name.unwrap_or('"')).cloned(),
        }
    }

    /// The same, or what to say when it is empty.
    pub fn register_or_say(&mut self, name: Option<char>) -> Res<Register> {
        self.register(name).ok_or_else(|| Fail::Say(format!("Nothing is in register {}", name.unwrap_or('"'))))
    }

    /// `"`: the register for the next command.
    pub fn name_register(&mut self, name: char) -> Res {
        if !is_register(name) {
            return say(format!("There is no register {name}"));
        }
        self.reg = Some(name);
        Ok(())
    }
}
