//! Runs a [`Program`] by trying alternatives one after the other.
//!
//! `fancy-regex` has such a matcher too, but it cannot be stopped from outside, counts every place it
//! tries against its limit (so `\bword\b` fails on a file of a few megabytes) and does not count what a
//! look-ahead reads (so `(?=.*x)y` on a long line takes hours). This one reports every step to the
//! [`Budget`], can be limited to a range, and keeps long runs of characters as one stack entry.

use regex_automata::util::look::LookMatcher;

use super::budget::{Budget, Stop};
use super::node::Look;
use super::program::{Inst, NO_END, Op, Program, char_len};
use crate::fold::fold;

/// Untried alternatives kept at once, about 24 bytes each.
const MAX_STACK: usize = 4_000_000;
/// A register that was never set.
const UNSET: usize = usize::MAX;

/// Something to do when the current way fails.
enum Entry {
    /// Go on from here instead.
    Goto { pc: u32, at: usize },
    /// Put a register back.
    Undo { register: u32, value: usize },
    /// A greedy run that can give characters back, down to `low`.
    Give { pc: u32, low: usize, high: usize },
    /// A lazy run that can take more characters.
    Take { pc: u32, at: usize, left: usize },
}

/// What the matcher needs while it runs; kept from one attempt to the next.
#[derive(Default)]
pub(super) struct Machine {
    stack: Vec<Entry>,
    registers: Vec<usize>,
}

/// Where a match is looked for.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub text: &'a str,
    /// Where the match has to start.
    pub at: usize,
    /// The match may not go beyond this; look-arounds may.
    pub end: usize,
    /// Where the search started, for `\G`.
    pub origin: usize,
    /// See [`Program::breaks`].
    pub breaks: usize,
}

impl Machine {
    /// Match at one place. True on success; the groups can be read afterwards.
    pub(super) fn run(&mut self, program: &Program, place: Place<'_>, budget: &mut Budget<'_>) -> Result<bool, Stop> {
        self.stack.clear();
        self.registers.clear();
        self.registers.resize(program.registers, UNSET);
        self.set(0, place.at);
        let mut pc = 0;
        let mut at = place.at;
        loop {
            budget.step(1)?;
            let Some(inst) = program.code.get(pc) else {
                // After the last instruction the match is complete.
                self.set(1, at);
                return Ok(true);
            };
            let next = match self.execute(program, inst, pc, at, place, budget)? {
                Some(next) => Some(next),
                None => self.fail(program, place, budget)?,
            };
            let Some(next) = next else { return Ok(false) };
            (pc, at) = next;
        }
    }

    /// The range of a group in the last match.
    pub(super) fn group(&self, number: usize) -> Option<std::ops::Range<usize>> {
        let (start, end) = (*self.registers.get(number * 2)?, *self.registers.get(number * 2 + 1)?);
        if start == UNSET || end == UNSET {
            return None;
        }
        Some(start.min(end)..end) // `\K` inside a look-ahead can put the start behind the end
    }

    #[inline]
    fn get(&self, register: usize) -> usize {
        self.registers.get(register).copied().unwrap_or(UNSET)
    }

    /// Write a register without a note about it. Returns what was in it.
    #[inline]
    fn put(&mut self, register: usize, value: usize) -> Option<usize> {
        self.registers.get_mut(register).map(|slot| std::mem::replace(slot, value))
    }

    /// Write a register so that its old value comes back when this way fails.
    #[inline]
    fn set(&mut self, register: usize, value: usize) {
        // With nothing left to try there is nothing to undo for.
        if let Some(value) = self.put(register, value)
            && !self.stack.is_empty()
        {
            self.stack.push(Entry::Undo { register: register as u32, value });
        }
    }

    #[inline]
    fn push(&mut self, entry: Entry) -> Result<(), Stop> {
        if self.stack.len() >= MAX_STACK {
            return Err(Stop::TooSlow);
        }
        self.stack.push(entry);
        Ok(())
    }

    /// Run one instruction. `None` when it fails, else where to go on.
    #[inline]
    fn execute(
        &mut self,
        program: &Program,
        inst: &Inst,
        pc: usize,
        at: usize,
        place: Place<'_>,
        budget: &mut Budget<'_>,
    ) -> Result<Option<(usize, usize)>, Stop> {
        let text = place.text;
        let bytes = text.as_bytes();
        let limit = if inst.free { text.len() } else { place.end };
        let next = pc + 1;
        let go = |yes: bool, at: usize| if yes { Some((next, at)) } else { None };
        Ok(match &inst.op {
            Op::Text(wanted) => {
                let end = at + wanted.len();
                go(end <= limit && bytes.get(at..end) == Some(wanted.as_bytes()), end)
            }
            Op::One(class) => program.classes.get(*class).and_then(|class| class.step(text, at, limit)).map(|at| (next, at)),
            Op::Run { class, min, max, greedy } => {
                let Some(class) = program.classes.get(*class) else { return Ok(None) };
                let mut low = at;
                if *greedy && *min <= 1 && *max == NO_END && class.is_everything() {
                    // Everything up to the end, without looking at it.
                    if *min == 1 {
                        let Some(first) = class.step(text, at, limit) else { return Ok(None) };
                        low = first;
                    }
                    if low < limit {
                        self.push(Entry::Give { pc: next as u32, low, high: limit })?;
                    }
                    return Ok(Some((next, limit.max(low))));
                }
                for _ in 0..*min {
                    let Some(end) = class.step(text, low, limit) else { return Ok(None) };
                    low = end;
                }
                budget.step((low - at) / 8)?;
                let left = max - min;
                if left == 0 {
                    return Ok(Some((next, low)));
                }
                if !greedy {
                    self.push(Entry::Take { pc: pc as u32, at: low, left })?;
                    return Ok(Some((next, low)));
                }
                let mut high = low;
                let mut taken = 0;
                while taken < left
                    && let Some(end) = class.step(text, high, limit)
                {
                    high = end;
                    taken += 1;
                }
                budget.step((high - low) / 8)?;
                if high > low {
                    self.push(Entry::Give { pc: next as u32, low, high })?;
                }
                Some((next, high))
            }
            Op::Look(look) => go(holds(*look, text, at), at),
            Op::FinalBreaks => go(at >= place.breaks, at),
            Op::Split { first, second } => {
                self.push(Entry::Goto { pc: *second as u32, at })?;
                Some((*first, at))
            }
            Op::Jump(target) => Some((*target, at)),
            Op::Save(register) => {
                self.set(*register, at);
                Some((next, at))
            }
            Op::Return(register) => Some((next, self.get(*register))),
            Op::At(register) => go(self.get(*register) == at, at),
            Op::LoopStart(count) => {
                self.set(*count, 0);
                self.set(count + 1, UNSET);
                Some((next, at))
            }
            Op::Loop { count, stop_when_empty, min, max, greedy, exit } => {
                let turns = self.get(*count);
                // After a turn that matched nothing, all the others can match nothing too.
                if turns == *max || *stop_when_empty && self.get(count + 1) == at {
                    return Ok(Some((*exit, at)));
                }
                self.set(*count, turns + 1);
                if *stop_when_empty {
                    self.set(count + 1, at);
                }
                if turns < *min {
                    return Ok(Some((next, at)));
                }
                let (now, later) = if *greedy { (next, *exit) } else { (*exit, next) };
                self.push(Entry::Goto { pc: later as u32, at })?;
                Some((now, at))
            }
            Op::Back(count) => {
                let mut to = at;
                for _ in 0..*count {
                    let Some(before) = previous(bytes, to) else { return Ok(None) };
                    to = before;
                }
                Some((next, to))
            }
            Op::Backref { group, fold } => {
                let (start, end) = (self.get(group * 2), self.get(group * 2 + 1));
                let Some(wanted) = text.get(start..end) else { return Ok(None) }; // unset is out of range
                budget.step(wanted.len() / 8)?;
                let to = if *fold {
                    let Some(rest) = text.get(at..limit) else { return Ok(None) };
                    same_folded(wanted, rest).map(|len| at + len)
                } else {
                    let to = at + wanted.len();
                    (to <= limit && bytes.get(at..to) == Some(wanted.as_bytes())).then_some(to)
                };
                to.map(|to| (next, to))
            }
            Op::HasGroup(group) => go(self.get(group * 2) != UNSET && self.get(group * 2 + 1) != UNSET, at),
            Op::Mark(register) => {
                // The entry that puts the register back is part of what was there before.
                let height = self.stack.len() + usize::from(!self.stack.is_empty());
                self.set(*register, height);
                Some((next, at))
            }
            Op::Commit(register) => {
                let height = self.get(*register).min(self.stack.len());
                budget.step(self.stack.len() - height)?;
                let mut kept = height;
                for i in height..self.stack.len() {
                    if matches!(self.stack.get(i), Some(Entry::Undo { .. })) {
                        self.stack.swap(kept, i);
                        kept += 1;
                    }
                }
                self.stack.truncate(kept);
                Some((next, at))
            }
            Op::Reject(register) => {
                let height = self.get(*register);
                budget.step(self.stack.len().saturating_sub(height))?;
                while self.stack.len() > height {
                    if let Some(Entry::Undo { register, value }) = self.stack.pop() {
                        self.put(register as usize, value);
                    }
                }
                None
            }
            Op::Continue => go(at == place.origin, at),
        })
    }

    /// Take the latest alternative. `None` when there is none left.
    fn fail(&mut self, program: &Program, place: Place<'_>, budget: &mut Budget<'_>) -> Result<Option<(usize, usize)>, Stop> {
        let bytes = place.text.as_bytes();
        while let Some(entry) = self.stack.pop() {
            budget.step(1)?;
            match entry {
                Entry::Goto { pc, at } => return Ok(Some((pc as usize, at))),
                Entry::Undo { register, value } => _ = self.put(register as usize, value),
                Entry::Give { pc, low, high } => {
                    // When a fixed text follows, only the places where it can start are worth a try.
                    let first = match program.code.get(pc as usize) {
                        Some(Inst { op: Op::Text(text), .. }) => text.as_bytes().first().copied(),
                        _ => None,
                    };
                    let mut to = high;
                    let found = loop {
                        let Some(before) = previous(bytes, to).filter(|before| *before >= low) else { break false };
                        to = before;
                        if first.is_none() || bytes.get(to).copied() == first {
                            break true;
                        }
                    };
                    budget.step((high - to) / 8)?;
                    if found {
                        if to > low {
                            self.stack.push(Entry::Give { pc, low, high: to });
                        }
                        return Ok(Some((pc as usize, to)));
                    }
                }
                Entry::Take { pc, at, left } => {
                    let Some(Inst { op: Op::Run { class, .. }, free }) = program.code.get(pc as usize) else { continue };
                    let limit = if *free { place.text.len() } else { place.end };
                    if let Some(at) = program.classes.get(*class).and_then(|class| class.step(place.text, at, limit)) {
                        if left > 1 {
                            self.stack.push(Entry::Take { pc, at, left: left - 1 });
                        }
                        return Ok(Some((pc as usize + 1, at)));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// Where the character before `at` starts.
#[inline]
pub(super) fn previous(bytes: &[u8], at: usize) -> Option<usize> {
    let mut to = at.checked_sub(1)?;
    while bytes.get(to).is_some_and(|b| b & 0xC0 == 0x80) {
        to = to.checked_sub(1)?;
    }
    Some(to)
}

/// Where the character after the one at `at` starts. May be one beyond the end.
#[inline]
pub(super) fn following(bytes: &[u8], at: usize) -> usize {
    at + bytes.get(at).map_or(1, |b| char_len(*b))
}

/// Length of the start of `text` that equals `wanted` when case does not count.
pub(super) fn same_folded(wanted: &str, text: &str) -> Option<usize> {
    let mut rest = text.chars();
    for a in wanted.chars() {
        let b = rest.next()?;
        if a != b && fold(a) != fold(b) {
            return None;
        }
    }
    Some(text.len() - rest.as_str().len())
}

/// Does the test hold between the characters around `at`?
pub(super) fn holds(look: Look, text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    match look {
        Look::TextStart => at == 0,
        Look::TextEnd => at == bytes.len(),
        Look::LineStart => at == 0 || bytes.get(at - 1) == Some(&b'\n'),
        Look::LineEnd => at == bytes.len() || bytes.get(at) == Some(&b'\n'),
        Look::WordStart => !word_before(bytes, at) && word_after(bytes, at),
        Look::WordEnd => word_before(bytes, at) && !word_after(bytes, at),
        Look::WordEdge => word_before(bytes, at) != word_after(bytes, at),
        Look::NotWordEdge => word_before(bytes, at) == word_after(bytes, at),
        Look::Uncut => !(word_before(bytes, at) && word_after(bytes, at)),
    }
}

/// Is the character before `at` part of a word?
#[inline]
fn word_before(bytes: &[u8], at: usize) -> bool {
    match at.checked_sub(1).and_then(|i| bytes.get(i)) {
        None => false,
        Some(b) if b.is_ascii() => b.is_ascii_alphanumeric() || *b == b'_',
        // This fails only when the Unicode tables are compiled out, which they are not.
        Some(_) => !LookMatcher::new().is_word_start_half_unicode(bytes, at).unwrap_or(true),
    }
}

/// Is the character at `at` part of a word?
#[inline]
fn word_after(bytes: &[u8], at: usize) -> bool {
    match bytes.get(at) {
        None => false,
        Some(b) if b.is_ascii() => b.is_ascii_alphanumeric() || *b == b'_',
        Some(_) => !LookMatcher::new().is_word_end_half_unicode(bytes, at).unwrap_or(true),
    }
}
