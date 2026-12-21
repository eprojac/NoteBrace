//! The key bindings in use, and the keys pressed so far.

use super::{Binding, Chord, Condition};
use crate::Platform;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;

/// What a key press led to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// Run the binding with this index in [`Keymap::bindings`].
    Run(usize),
    /// The first steps of a longer binding; these are the steps so far.
    Waiting(Vec<Chord>),
    /// No binding. `pending` holds the steps that were waiting and led nowhere; the press that ended
    /// them is used up. When it is empty, the press is free for other uses, such as typing.
    Nothing { pending: Vec<Chord> },
}

/// Bindings in layers, the later ones winning, and the steps of a binding that is not complete yet.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    bindings: Vec<Binding>,
    /// The layer of each binding.
    layers: Vec<usize>,
    /// Bindings that can never run, because a later one without conditions has their keys.
    hidden: Vec<bool>,
    pending: Vec<Chord>,
}

impl Keymap {
    /// The bindings of all layers: the defaults first, the user's file last.
    pub fn new(layers: Vec<Vec<Binding>>) -> Keymap {
        let mut map = Keymap::default();
        for (layer, bindings) in layers.into_iter().enumerate() {
            map.layers.resize(map.layers.len() + bindings.len(), layer);
            map.bindings.extend(bindings);
        }
        map.hidden = hidden(&map.bindings, &map.layers);
        map
    }

    /// Every binding, in the order of the layers.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Takes one key press. `query` says whether a condition holds where the caret is now; see
    /// [`Condition::holds`].
    ///
    /// Among the bindings that fit the steps so far and whose conditions hold, the last one listed
    /// runs. A longer binding goes before a shorter one, so its first step waits for the next; only
    /// a shorter one from a later layer wins over it. A step that fits nothing gives up the steps
    /// before it, and so does Escape.
    pub fn press(&mut self, chord: Chord, query: &dyn Fn(&Condition) -> bool) -> Pressed {
        self.take(chord, query, true)
    }

    /// Takes one key press as [`Keymap::press`] does, but no longer binding waits for it: one that began
    /// with it led nowhere.
    pub fn press_alone(&mut self, chord: Chord, query: &dyn Fn(&Condition) -> bool) -> Pressed {
        self.take(chord, query, false)
    }

    fn take(&mut self, chord: Chord, query: &dyn Fn(&Condition) -> bool, wait: bool) -> Pressed {
        let before = std::mem::take(&mut self.pending);
        let mut steps = before.clone();
        steps.push(chord);
        let (mut complete, mut longer) = (None, None);
        for (i, binding) in self.bindings.iter().enumerate().rev() {
            let is_longer = binding.keys.len() > steps.len();
            let wanted = if is_longer { &mut longer } else { &mut complete };
            // There is nothing to wait for in a longer binding that only takes its keys away.
            if (is_longer && (binding.command.is_empty() || !wait))
                || wanted.is_some()
                || self.hidden.get(i) != Some(&false)
                || !starts_with(&binding.keys, &steps)
            {
                continue;
            }
            if binding.when.iter().all(query) {
                *wanted = Some(i);
            }
            if complete.is_some() && longer.is_some() {
                break;
            }
        }
        let layer = |i: usize| self.layers.get(i).copied();
        match (complete, longer) {
            (Some(i), Some(long)) if layer(i) > layer(long) => self.run(i, before),
            (_, Some(_)) => {
                self.pending.clone_from(&steps);
                Pressed::Waiting(steps)
            }
            (Some(i), None) => self.run(i, before),
            (None, None) => Pressed::Nothing { pending: before },
        }
    }

    /// Whether a press would run a binding, or begin one, that `wanted` picks by what it does and by
    /// whether it comes from a later layer than the first, such as the user's own file.
    pub fn leads(&self, chord: Chord, query: &dyn Fn(&Condition) -> bool, wanted: &dyn Fn(&Binding, bool) -> bool) -> bool {
        let later = self.layers.iter().map(|layer| *layer > 0);
        self.bindings
            .iter()
            .zip(later)
            .any(|(b, later)| !b.command.is_empty() && starts_with(&b.keys, &[chord]) && wanted(b, later) && b.when.iter().all(query))
    }

    fn run(&self, index: usize, before: Vec<Chord>) -> Pressed {
        match self.bindings.get(index) {
            Some(binding) if !binding.command.is_empty() => Pressed::Run(index),
            _ => Pressed::Nothing { pending: before },
        }
    }

    /// Forgets the steps pressed so far, for instance when the window loses the keyboard.
    pub fn cancel(&mut self) {
        self.pending.clear();
    }

    /// The steps pressed so far of a longer binding.
    pub fn pending(&self) -> &[Chord] {
        &self.pending
    }

    /// The binding a menu shows beside a command: one that works everywhere before one with
    /// conditions, then one from a later layer, then the first listed. Bindings whose keys were given
    /// to something else are passed over.
    pub fn shortcut(&self, command: &str, args: &Value) -> Option<&Binding> {
        let fits = |b: &Binding| !b.command.is_empty() && b.command == command && same_args(&b.args, args);
        let candidates = self.bindings.iter().zip(&self.layers).zip(&self.hidden).filter(|((b, _), hidden)| !**hidden && fits(b));
        candidates.min_by_key(|((b, layer), _)| (!b.when.is_empty(), Reverse(**layer))).map(|((b, _), _)| b)
    }

    /// The bindings that run something: those whose keys were given to something else are left out.
    pub fn in_force(&self) -> impl Iterator<Item = &Binding> {
        self.bindings.iter().zip(&self.hidden).filter(|(b, hidden)| !**hidden && !b.command.is_empty()).map(|(b, _)| b)
    }

    /// The keys of a binding as a menu shows them: `⌘K ⌘B` on a Mac, `Ctrl+K Ctrl+B` elsewhere.
    pub fn label(binding: &Binding, platform: Platform) -> String {
        let steps: Vec<String> = binding.keys.iter().map(|chord| chord.label(platform)).collect();
        steps.join(" ")
    }
}

fn starts_with(keys: &[Chord], steps: &[Chord]) -> bool {
    keys.len() >= steps.len() && keys.iter().zip(steps).all(|(key, step)| key.same_press(step))
}

/// No arguments and an empty group are the same.
fn same_args(a: &Value, b: &Value) -> bool {
    let none = |v: &Value| v.is_null() || v.as_object().is_some_and(serde_json::Map::is_empty);
    a == b || (none(a) && none(b))
}

/// Marks the bindings that cannot run any more: a later binding without conditions has the same keys, or
/// keys that get in the way under the rules of [`Keymap::press`].
fn hidden(bindings: &[Binding], layers: &[usize]) -> Vec<bool> {
    let steps: Vec<Vec<Chord>> = bindings.iter().map(|b| b.keys.iter().map(Chord::on_us_keys).collect()).collect();
    let everywhere = |i: usize| bindings.get(i).is_some_and(|b| b.when.is_empty());
    let layer = |i: usize| layers.get(i).copied().unwrap_or(0);

    let mut last: HashMap<&[Chord], usize> = HashMap::new();
    for (i, keys) in steps.iter().enumerate().filter(|(i, _)| everywhere(*i)) {
        last.insert(keys, i);
    }
    let mut hidden: Vec<bool> =
        steps.iter().enumerate().map(|(i, keys)| keys.is_empty() || last.get(keys.as_slice()).is_some_and(|j| *j > i)).collect();

    // The latest layer in which each beginning of a longer binding is taken.
    let mut begins: HashMap<&[Chord], usize> = HashMap::new();
    for (i, keys) in steps.iter().enumerate() {
        let counts = hidden.get(i) == Some(&false) && everywhere(i) && bindings.get(i).is_some_and(|b| !b.command.is_empty());
        for part in (1..keys.len()).filter_map(|n| keys.get(..n)).filter(|_| counts) {
            let latest = begins.entry(part).or_insert(0);
            *latest = (*latest).max(layer(i));
        }
    }
    // A shorter binding waits for ever behind a longer one of its own or a later layer …
    for (i, keys) in steps.iter().enumerate() {
        if begins.get(keys.as_slice()).is_some_and(|latest| *latest >= layer(i)) {
            hidden[i] = true;
        }
    }
    // … and one that does run cuts off the longer ones of earlier layers.
    let idle: Vec<bool> = hidden.clone();
    for (i, keys) in steps.iter().enumerate() {
        let mut shorter = (1..keys.len()).filter_map(|n| last.get(keys.get(..n)?));
        if shorter.any(|j| layer(*j) > layer(i) && !idle[*j]) {
            hidden[i] = true;
        }
    }
    hidden
}
