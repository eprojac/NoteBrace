//! Patterns the linear engine cannot run (look-around, back-references, atomic groups) compiled to a
//! small instruction list for the backtracking matcher in [`super::machine`].

use std::collections::HashMap;

use super::node::{Look, Node, Set};

/// Instructions a pattern may compile to; far more than any pattern written by hand.
const MAX_PROGRAM: usize = 50_000;
/// A look-behind of varying length is tried at each length, up to this many.
const MAX_BEHIND_SPREAD: usize = 100;

/// Repeat count that means "without end".
pub(super) const NO_END: usize = usize::MAX;

#[derive(Clone, Debug)]
pub(super) enum Op {
    /// These characters.
    Text(Box<str>),
    /// One character of a class.
    One(usize),
    /// A run of characters of a class.
    Run {
        class: usize,
        min: usize,
        max: usize,
        greedy: bool,
    },
    Look(Look),
    FinalBreaks,
    /// Try `first`; when that fails, `second`.
    Split {
        first: usize,
        second: usize,
    },
    Jump(usize),
    /// Keep the position in a register.
    Save(usize),
    /// Go back to the position in a register.
    Return(usize),
    /// Fail unless the position is the one in the register.
    At(usize),
    /// Start counting a loop: turns in `count`, where the last turn began in `count + 1`.
    LoopStart(usize),
    Loop {
        count: usize,
        /// Leave after a turn that matched nothing.
        stop_when_empty: bool,
        min: usize,
        max: usize,
        greedy: bool,
        exit: usize,
    },
    /// Go back this many characters.
    Back(usize),
    Backref {
        group: usize,
        fold: bool,
    },
    HasGroup(usize),
    /// Keep the number of untried alternatives in a register.
    Mark(usize),
    /// Forget the alternatives added since the mark.
    Commit(usize),
    /// Undo everything since the mark, then fail.
    Reject(usize),
    Continue,
}

#[derive(Clone, Debug)]
pub(super) struct Inst {
    pub op: Op,
    /// Inside a look-around, which sees the text beyond the searched range.
    pub free: bool,
}

#[derive(Debug)]
pub(super) struct Program {
    /// A match is complete when the last instruction has been run.
    pub code: Vec<Inst>,
    pub classes: Vec<Class>,
    /// Two for each group (the whole match is group 0), then the ones the compiler needs.
    pub registers: usize,
    /// The pattern contains `\K`: a match may start after the place it was found from.
    pub keeps_out: bool,
    /// The pattern contains `\Z`.
    final_breaks: bool,
}

impl Program {
    /// Where the line breaks at the end of the text begin, if the pattern asks for it.
    pub(super) fn breaks(&self, text: &str) -> usize {
        if self.final_breaks { text.trim_end_matches('\n').len() } else { 0 }
    }
}

/// A set of characters, quick to ask about ASCII.
#[derive(Debug)]
pub(super) struct Class {
    ascii: u128,
    other: Other,
}

#[derive(Debug)]
enum Other {
    None,
    All,
    /// The characters of two bytes (Latin, Greek, Cyrillic, Hebrew, Arabic) are looked up, for the rest
    /// the regular expression is asked.
    Ask(Box<(Looked, regex::Regex)>),
}

/// One bit for each character below U+0800.
type Looked = [u64; 32];

fn look_up(regex: &regex::Regex) -> Looked {
    let mut bits = [0u64; 32];
    for (word, code) in bits.iter_mut().zip((0..0x800u32).step_by(64)) {
        for c in (code..code + 64).filter(|code| *code >= 0x80).filter_map(char::from_u32) {
            if regex.is_match(c.encode_utf8(&mut [0; 4])) {
                *word |= 1 << (c as u32 % 64);
            }
        }
    }
    bits
}

const ALL_ASCII: u128 = u128::MAX;

impl Class {
    fn new(set: &Set) -> Result<Class, String> {
        Ok(match set {
            Set::Any => Class { ascii: ALL_ASCII, other: Other::All },
            Set::NotNewline => Class { ascii: ALL_ASCII & !(1 << b'\n'), other: Other::All },
            Set::Char(c) if c.is_ascii() => Class { ascii: 1 << *c as u32, other: Other::None },
            _ => {
                let mut source = String::from(r"\A(?:");
                set.print(&mut source);
                source.push_str(r")\z");
                let regex = regex::Regex::new(&source).map_err(|e| super::explain_syntax(&e.to_string()))?;
                let ascii = (0..128u8).filter(|b| regex.is_match((*b as char).encode_utf8(&mut [0; 4]))).fold(0, |mask, b| mask | 1u128 << b);
                // Unless the class says otherwise, a plain letter has no partner outside ASCII.
                let plain = matches!(set, Set::Folded(c) if c.is_ascii() && !matches!(c.to_ascii_lowercase(), 'k' | 's'));
                Class { ascii, other: if plain { Other::None } else { Other::Ask(Box::new((look_up(&regex), regex))) } }
            }
        })
    }

    /// Where the character at `at` ends, if it is in the class and lies before `limit`. Both places are
    /// between two characters.
    #[inline]
    pub(super) fn step(&self, text: &str, at: usize, limit: usize) -> Option<usize> {
        if at >= limit {
            return None;
        }
        let byte = *text.as_bytes().get(at)?;
        if byte < 128 {
            return (self.ascii >> byte & 1 == 1).then_some(at + 1);
        }
        let end = at + char_len(byte);
        let inside = match &self.other {
            Other::None => false,
            Other::All => true,
            Other::Ask(ask) if end - at == 2 => {
                // 110aaaaa 10aabbbb: the last six bits are the place in the word.
                let last = text.as_bytes().get(at + 1).copied().unwrap_or_default();
                ask.0.get(usize::from(byte & 0x1F)).is_some_and(|word| word >> (last & 0x3F) & 1 == 1)
            }
            Other::Ask(ask) => text.get(at..end).is_some_and(|c| ask.1.is_match(c)),
        };
        inside.then_some(end)
    }

    /// True for "any character at all".
    pub(super) fn is_everything(&self) -> bool {
        self.ascii == ALL_ASCII && matches!(self.other, Other::All)
    }
}

/// Length of the character that starts with this byte.
#[inline]
pub(super) fn char_len(first: u8) -> usize {
    match first {
        0..0x80 => 1,
        0x80..0xE0 => 2,
        0xE0..0xF0 => 3,
        _ => 4,
    }
}

pub(super) fn compile(node: &Node, groups: usize) -> Result<Program, String> {
    let mut compiler = Compiler { registers: (groups + 1) * 2, ..Compiler::default() };
    compiler.visit(node)?;
    let Compiler { code, classes, registers, keeps_out, .. } = compiler;
    let final_breaks = code.iter().any(|inst| matches!(inst.op, Op::FinalBreaks));
    Ok(Program { code, classes, registers, keeps_out, final_breaks })
}

#[derive(Default)]
struct Compiler {
    code: Vec<Inst>,
    classes: Vec<Class>,
    known: HashMap<Set, usize>,
    widths: HashMap<usize, (usize, usize)>,
    registers: usize,
    /// How many look-arounds enclose the node being compiled.
    around: usize,
    keeps_out: bool,
}

impl Compiler {
    fn push(&mut self, op: Op) -> Result<usize, String> {
        if self.code.len() >= MAX_PROGRAM {
            return Err("The pattern is too large".into());
        }
        self.code.push(Inst { op, free: self.around > 0 });
        Ok(self.code.len() - 1)
    }

    /// Leave room for an instruction that goes to a place which is not known yet.
    fn hole(&mut self) -> Result<usize, String> {
        self.push(Op::Jump(0))
    }

    /// Write the instruction that room was left for.
    fn fill(&mut self, hole: usize, op: Op) {
        let inst = Inst { op, free: self.around > 0 };
        self.code.splice(hole..=hole, [inst]);
    }

    /// Fill a hole with the choice between what was compiled since and what comes next. A greedy one
    /// tries what was compiled since first.
    fn fill_choice(&mut self, hole: usize, greedy: bool) {
        let (inside, after) = (hole + 1, self.code.len());
        let (first, second) = if greedy { (inside, after) } else { (after, inside) };
        self.fill(hole, Op::Split { first, second });
    }

    fn register(&mut self) -> usize {
        self.registers += 1;
        self.registers - 1
    }

    fn class(&mut self, set: &Set) -> Result<usize, String> {
        if let Some(known) = self.known.get(set) {
            return Ok(*known);
        }
        self.classes.push(Class::new(set)?);
        self.known.insert(set.clone(), self.classes.len() - 1);
        Ok(self.classes.len() - 1)
    }

    fn visit(&mut self, node: &Node) -> Result<(), String> {
        match node {
            Node::Empty => {}
            Node::Set(Set::Char(c)) => {
                self.push(Op::Text(c.to_string().into()))?;
            }
            Node::Set(set) => {
                let class = self.class(set)?;
                self.push(Op::One(class))?;
            }
            Node::Look(look) => {
                self.push(Op::Look(*look))?;
            }
            Node::FinalBreaks => {
                self.push(Op::FinalBreaks)?;
            }
            Node::Concat(list) => self.concat(list)?,
            Node::Alt(list) => self.alternatives(list.len(), |this, i| list.get(i).map_or(Ok(()), |child| this.visit(child)))?,
            Node::Group(number, child) => {
                self.push(Op::Save(number * 2))?;
                self.visit(child)?;
                self.push(Op::Save(number * 2 + 1))?;
                let width = child.width(&mut self.widths);
                self.widths.insert(*number, width);
            }
            Node::Repeat { child, min, max, greedy } => self.repeat(child, *min, *max, *greedy)?,
            Node::Around { child, behind, negated } => self.around(child, *behind, *negated)?,
            Node::Backref { group, fold } => {
                self.push(Op::Backref { group: *group, fold: *fold })?;
            }
            Node::HasGroup(group) => {
                self.push(Op::HasGroup(*group))?;
            }
            Node::Atomic(child) => {
                let mark = self.register();
                self.push(Op::Mark(mark))?;
                self.visit(child)?;
                self.push(Op::Commit(mark))?;
            }
            Node::KeepOut => {
                self.keeps_out = true;
                self.push(Op::Save(0))?;
            }
            Node::Continue => {
                self.push(Op::Continue)?;
            }
            Node::If { condition, yes, no } => {
                let mark = self.register();
                self.push(Op::Mark(mark))?;
                let choice = self.hole()?;
                self.visit(condition)?;
                self.push(Op::Commit(mark))?;
                self.visit(yes)?;
                let jump = self.hole()?;
                self.fill_choice(choice, true);
                self.visit(no)?;
                self.fill(jump, Op::Jump(self.code.len()));
            }
        }
        Ok(())
    }

    /// Characters in a row become one comparison.
    fn concat(&mut self, list: &[Node]) -> Result<(), String> {
        let mut text = String::new();
        for child in list {
            if let Node::Set(Set::Char(c)) = child {
                text.push(*c);
                continue;
            }
            if !text.is_empty() {
                self.push(Op::Text(std::mem::take(&mut text).into()))?;
            }
            self.visit(child)?;
        }
        if !text.is_empty() {
            self.push(Op::Text(text.into()))?;
        }
        Ok(())
    }

    fn alternatives(&mut self, count: usize, mut one: impl FnMut(&mut Self, usize) -> Result<(), String>) -> Result<(), String> {
        let mut jumps = Vec::new();
        for i in 0..count {
            if i + 1 == count {
                one(self, i)?;
            } else {
                let choice = self.hole()?;
                one(self, i)?;
                jumps.push(self.hole()?);
                self.fill_choice(choice, true);
            }
        }
        let after = self.code.len();
        jumps.into_iter().for_each(|jump| self.fill(jump, Op::Jump(after)));
        Ok(())
    }

    fn repeat(&mut self, child: &Node, min: usize, max: usize, greedy: bool) -> Result<(), String> {
        if let Node::Set(set) = child {
            let class = self.class(set)?;
            self.push(Op::Run { class, min, max, greedy })?;
            return Ok(());
        }
        let may_be_empty = child.width(&mut self.widths.clone()).0 == 0;
        // Without an end, a turn that matches nothing has to be the last one. With an end that only saves
        // time, and is wrong when the next turn can refer to a group this one has set.
        let stop_when_empty = may_be_empty && (max == NO_END || !child.refers_back());
        match (min, max) {
            (0, 1) => {
                let choice = self.hole()?;
                self.visit(child)?;
                self.fill_choice(choice, greedy);
            }
            (0, NO_END) if !may_be_empty => {
                let choice = self.hole()?;
                self.visit(child)?;
                self.push(Op::Jump(choice))?;
                self.fill_choice(choice, greedy);
            }
            _ => {
                let count = self.register();
                self.register();
                self.push(Op::LoopStart(count))?;
                let start = self.hole()?;
                self.visit(child)?;
                self.push(Op::Jump(start))?;
                let exit = self.code.len();
                self.fill(start, Op::Loop { count, stop_when_empty, min, max, greedy, exit });
            }
        }
        Ok(())
    }

    fn around(&mut self, child: &Node, behind: bool, negated: bool) -> Result<(), String> {
        let (mark, from) = (self.register(), self.register());
        self.push(Op::Mark(mark))?;
        self.push(Op::Save(from))?;
        let choice = if negated { Some(self.hole()?) } else { None };
        self.around += 1;
        let inside = if behind { self.behind(child, from) } else { self.visit(child) };
        self.around -= 1;
        inside?;
        match choice {
            Some(choice) => {
                self.push(Op::Reject(mark))?;
                self.fill_choice(choice, true);
            }
            None => {
                self.push(Op::Commit(mark))?;
                self.push(Op::Return(from))?;
            }
        }
        Ok(())
    }

    /// Step back and match forward to where we came from.
    fn behind(&mut self, child: &Node, from: usize) -> Result<(), String> {
        if let Node::Alt(list) = child {
            return self.alternatives(list.len(), |this, i| list.get(i).map_or(Ok(()), |one| this.behind(one, from)));
        }
        let (min, max) = child.width(&mut self.widths.clone());
        if max.saturating_sub(min) > MAX_BEHIND_SPREAD {
            return Err("A look-behind needs a limited length: use {0,20} instead of * or +".into());
        }
        self.alternatives(max - min + 1, |this, i| {
            this.push(Op::Back(min + i))?;
            this.visit(child)?;
            if min != max {
                this.push(Op::At(from))?;
            }
            Ok(())
        })
    }
}
