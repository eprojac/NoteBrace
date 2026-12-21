//! The machine that runs a grammar over one line.
//!
//! At each position the next byte tells which kinds of rules can start there. Words and brackets are
//! handled without a regex; for the rest the context's patterns run as one regex anchored at the
//! position. Text no rule wants is stepped over a whole word at a time, so a rule never starts in the
//! middle of a word.

use std::cell::RefCell;
use std::sync::Arc;

use regex_automata::util::primitives::PatternID;
use regex_automata::{Anchored, Input};

use crate::bytes::{is_blank, is_word_byte};
use crate::definition::{Branch, CloserMode, Eol, IdentKind};
use crate::grammar::{Action, CarryPlan, Conditions, Context, Dispatch, Grammar, GroupRegex, Matcher, Program, Rule, Target, Until, WordTest};
use crate::pattern::Probe;
use crate::registry::{LangId, Registry, registry};
use crate::scope::{Scope, Token};
use crate::state::{Carry, Frame, LineState, Saved};
use crate::symbols::SymbolRole;

/// Different contexts open at once; more are ignored. (The same one repeated counts once.)
const MAX_FRAMES: usize = 400;
/// How far one rule may look. Longer tokens come out in pieces and are joined.
const WINDOW: usize = 2048;
/// Once failed looks have cost this much on one line, the window shrinks, so that a hostile line
/// costs time in proportion to its length.
const PATIENCE: usize = 16 << 20;
const SMALL_WINDOW: usize = 128;
/// `#if` inside of `#if` that are told apart.
const MAX_BRANCHES: usize = 64;
/// Context changes without progress before the lexer steps on.
const MAX_STILL: u32 = 64;

/// A symbol seen while lexing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Event {
    pub role: SymbolRole,
    pub start: usize,
    pub end: usize,
}

/// Lexes one line. `line` has no line ending. Clears and fills `out`, and returns the state for the
/// next line.
pub fn lex_line(state: &LineState, line: &str, out: &mut Vec<Token>) -> LineState {
    run(registry(), state, line, out, None)
}

/// [`lex_line`] with the languages of a registry, also reporting symbols.
pub(crate) fn run(registry: &'static Registry, state: &LineState, line: &str, out: &mut Vec<Token>, events: Option<&mut Vec<Event>>) -> LineState {
    out.clear();
    let bytes = line.as_bytes();
    let full = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    // Token positions are u32.
    let full = full.get(..u32::MAX as usize).unwrap_or(full);
    let mut scratch = SCRATCH.take();
    scratch.frames.clear();
    scratch.frames.extend_from_slice(&state.0.frames);
    scratch.guards.clear();
    let grammar = registry.grammar(LangId::PLAIN);
    let context = grammar.context(0);
    let mut machine = Machine {
        registry,
        full,
        hay: full,
        pos: 0,
        emitted: 0,
        first_text: text_at(full, 0),
        interrupted_first: false,
        frames: scratch.frames,
        guards: scratch.guards,
        branches: state.0.branches.clone(),
        pending: Vec::new(),
        value: state.0.value,
        grammar,
        context,
        program: grammar.program(context, true),
        at_start: false,
        spent: 0,
        still: 0,
        still_at: 0,
        matched_at: 0,
        changed: false,
        out,
        events,
    };
    machine.line();
    let same = !machine.changed || (machine.frames == state.0.frames && machine.branches == state.0.branches);
    let next = if !same || machine.value != state.0.value {
        LineState::new(machine.frames.clone(), std::mem::take(&mut machine.branches), machine.value)
    } else {
        state.clone()
    };
    let Machine { frames, guards, .. } = machine;
    SCRATCH.set(Scratch { frames, guards });
    next
}

/// Buffers kept between lines.
#[derive(Default)]
struct Scratch {
    frames: Vec<Frame>,
    guards: Vec<Guard>,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

/// A context with an `until`, and where on this line it ends.
struct Guard {
    frame: usize,
    at: Option<usize>,
}

struct Machine<'a> {
    registry: &'static Registry,
    /// The line.
    full: &'a [u8],
    /// The line up to the next place where a guard closes.
    hay: &'a [u8],
    pos: usize,
    /// Everything before this is in `out`.
    emitted: usize,
    /// Where the white space at the start of the line ends, or that after the mark of a quote.
    first_text: usize,
    /// An interruption before any text of the line is going on.
    interrupted_first: bool,
    frames: Vec<Frame>,
    guards: Vec<Guard>,
    branches: Vec<Saved>,
    /// Contexts that start on the next line, by opener.
    pending: Vec<Vec<Frame>>,
    value: bool,
    grammar: &'static Grammar,
    context: &'static Context,
    program: &'static Program,
    /// The program is the one for the start of a line, and the context has another for the rest.
    at_start: bool,
    spent: usize,
    still: u32,
    still_at: usize,
    /// Where the rule being applied matched.
    matched_at: usize,
    changed: bool,
    out: &'a mut Vec<Token>,
    events: Option<&'a mut Vec<Event>>,
}

/// The capture groups of a match.
type Groups = Vec<Option<(usize, usize)>>;

impl Machine<'_> {
    fn line(&mut self) {
        self.close_dedented();
        self.rebuild_guards();
        self.refresh();
        loop {
            if self.pos < self.hay.len() {
                self.step();
            } else if !self.reach_guard() {
                break;
            }
        }
        self.flush(self.full.len());
        self.end_line();
    }

    /// Points `grammar`, `context` and `program` at the top of the stack.
    fn refresh(&mut self) {
        let Some(top) = self.frames.last() else { return };
        self.grammar = self.registry.grammar(top.lang);
        self.context = self.grammar.context(top.context);
        self.at_start = self.context.line_start_rules && self.pos <= self.first_text;
        self.program = self.grammar.program(self.context, self.at_start);
    }

    fn context_of(&self, frame: &Frame) -> &'static Context {
        self.registry.grammar(frame.lang).context(frame.context)
    }

    // ---- one step -------------------------------------------------------------------------------

    fn step(&mut self) {
        let Some(byte) = self.hay.get(self.pos).copied() else { return };
        if self.at_start && self.pos > self.first_text {
            self.at_start = false;
            self.program = self.grammar.program(self.context, false);
        }
        if let Some((place, mode)) = self.context.closer
            && let Some(Carry::Text(text)) = self.frames.last().map(|f| &f.carry)
            && let Some(len) = closer_at(mode, text.as_bytes(), self.hay, self.pos, self.pos <= self.first_text)
            && let Some(rule) = self.grammar.rule_at(self.context, place)
        {
            self.apply(rule, self.pos + len);
            return;
        }
        if let Some(place) = self.context.opener
            && let Some(Carry::Text(text)) = self.frames.last().map(|f| &f.carry)
            && mirrored(char::from(byte)) != char::from(byte)
            && text.chars().eq([mirrored(char::from(byte))])
            && let Some(rule) = self.grammar.rule_at(self.context, place)
        {
            self.apply(rule, self.pos + 1);
            return;
        }
        match self.program.dispatch[byte as usize] {
            Dispatch::Nothing => self.miss(byte),
            Dispatch::Word => {
                let end = self.grammar.word_end(self.hay, self.pos);
                match self.word_rule(end, 0, u16::MAX).and_then(|place| self.grammar.rule_at(self.context, place)) {
                    Some(rule) if !rule.peek => self.apply(rule, end),
                    Some(_) => self.any(byte),
                    None => self.miss_word(end),
                }
            }
            Dispatch::Chars(place) => {
                let Some(rule) = self.grammar.rule_at(self.context, place) else { return self.miss(byte) };
                let end = self.chars_end(rule, place);
                self.apply(rule, end);
            }
            Dispatch::Any => self.any(byte),
        }
    }

    /// The end of a run for a `chars` rule: it stops where another rule could start.
    fn chars_end(&self, rule: &Rule, place: u16) -> usize {
        let mut end = self.pos + 1;
        if let Matcher::Chars { set, run: true } = &rule.matcher {
            let same = |b: &u8| set.contains(*b) && self.program.dispatch[*b as usize] == Dispatch::Chars(place);
            while self.hay.get(end).is_some_and(same) {
                end += 1;
            }
        }
        end
    }

    /// No rule starts here: leave the context if it says so, or step over the character or word.
    fn miss(&mut self, byte: u8) {
        if is_space(byte) {
            self.pos += 1;
            while self.hay.get(self.pos).is_some_and(|b| is_space(*b)) {
                self.pos += 1;
            }
            return;
        }
        if let Some(action) = &self.context.otherwise {
            return self.fall_through(action);
        }
        self.pos += 1;
        let breaks = self.grammar.word_break;
        let in_word = |byte: u8| is_word_byte(byte) && !breaks.contains(byte);
        self.read_text(in_word(byte));
        if in_word(byte) {
            while self.hay.get(self.pos).is_some_and(|b| in_word(*b)) {
                self.pos += 1;
            }
        }
    }

    fn miss_word(&mut self, end: usize) {
        if let Some(action) = &self.context.otherwise {
            return self.fall_through(action);
        }
        self.pos = end;
        self.read_text(true);
    }

    /// Text no rule took is a value if it is a word. A comment changes nothing.
    fn read_text(&mut self, word: bool) {
        if !self.context.scope.is_comment() {
            self.value = word && self.grammar.uses_value;
        }
    }

    fn fall_through(&mut self, action: &Action) {
        self.flush(self.pos);
        self.act(action, &[]);
        self.stood_still();
    }

    /// Counts context changes without progress and steps on when there are too many.
    fn stood_still(&mut self) {
        if self.still_at != self.pos {
            self.still_at = self.pos;
            self.still = 0;
        }
        self.still += 1;
        if self.still > MAX_STILL {
            self.pos = self.boundary(self.pos + 1);
            self.still = 0;
        }
    }

    /// Tries every kind of rule, in their order.
    fn any(&mut self, byte: u8) {
        let mut from = 0;
        loop {
            let Some((place, end)) = self.find(byte, from) else {
                if !self.program.words.is_empty() && self.grammar.word_start.contains(byte) {
                    return self.miss_word(self.grammar.word_end(self.hay, self.pos));
                }
                return self.miss(byte);
            };
            let Some(rule) = self.grammar.rule_at(self.context, place) else { return self.miss(byte) };
            self.apply(rule, end);
            if !rule.peek || rule.action.is_some() {
                return;
            }
            from = place + 1;
        }
    }

    /// The first rule from place `from` that matches here, and the end of its match.
    fn find(&mut self, byte: u8, from: u16) -> Option<(u16, usize)> {
        let mut best = if self.program.pattern_first.contains(byte) { self.find_pattern(byte, from) } else { None };
        for place in &self.program.chars {
            if *place >= best.map_or(u16::MAX, |(place, _)| place) {
                break;
            }
            if *place >= from
                && let Some(rule) = self.grammar.rule_at(self.context, *place)
                && matches!(&rule.matcher, Matcher::Chars { set, .. } if set.contains(byte))
                && self.holds(rule, self.pos + 1)
            {
                best = Some((*place, self.chars_end(rule, *place)));
                break;
            }
        }
        if !self.program.words.is_empty() && self.grammar.word_start.contains(byte) {
            let end = self.grammar.word_end(self.hay, self.pos);
            if let Some(place) = self.word_rule(end, from, best.map_or(u16::MAX, |(place, _)| place)) {
                best = Some((place, end));
            }
        }
        best
    }

    fn window(&self) -> usize {
        if self.spent > PATIENCE { SMALL_WINDOW } else { WINDOW }
    }

    fn find_pattern(&mut self, byte: u8, from: u16) -> Option<(u16, usize)> {
        let program = self.program;
        let regex = program.regex.as_ref()?;
        let limit = self.hay.len().min(self.pos + self.window());
        let input = Input::new(self.hay).range(self.pos..limit);
        let mut next = 0;
        if from == 0 {
            match regex.search_half(&input.clone().anchored(Anchored::Yes)) {
                None => {
                    self.spent += limit - self.pos;
                    return None;
                }
                Some(found) => {
                    let index = found.pattern().as_usize();
                    if let Some(place) = self.accept(index, found.offset()) {
                        return Some((place, found.offset()));
                    }
                    self.spent += found.offset().saturating_sub(self.pos);
                    next = index + 1;
                }
            }
        }
        for (index, entry) in program.patterns.iter().enumerate().skip(next) {
            if entry.place < from || !entry.first.contains(byte) {
                continue;
            }
            let Ok(pattern) = PatternID::new(index) else { break };
            if let Some(found) = regex.search_half(&input.clone().anchored(Anchored::Pattern(pattern)))
                && let Some(place) = self.accept(index, found.offset())
            {
                return Some((place, found.offset()));
            }
            self.spent += limit - self.pos;
        }
        None
    }

    /// The place of a pattern that matched up to `end`, if its conditions hold.
    fn accept(&mut self, pattern: usize, end: usize) -> Option<u16> {
        let place = self.program.patterns.get(pattern)?.place;
        let rule = self.grammar.rule_at(self.context, place)?;
        let useful = end > self.pos || rule.peek || rule.action.is_some();
        (useful && self.holds(rule, end)).then_some(place)
    }

    /// The first rule for identifiers, in places `from..below`, that takes the word ending at `end`.
    fn word_rule(&mut self, end: usize, from: u16, below: u16) -> Option<u16> {
        let word = self.hay.get(self.pos..end)?;
        let mut lists = None;
        let program = self.program;
        for (place, test) in &program.words {
            if *place >= below {
                break;
            }
            if *place < from {
                continue;
            }
            let fits = match test {
                WordTest::In(mask) => *lists.get_or_insert_with(|| self.grammar.lists_of(word)) & mask != 0,
                WordTest::Kind(kind) => is_kind(*kind, word),
            };
            if fits && self.holds(self.grammar.rule_at(self.context, *place)?, end) {
                return Some(*place);
            }
        }
        None
    }

    // ---- conditions -----------------------------------------------------------------------------

    #[inline]
    fn holds(&mut self, rule: &Rule, end: usize) -> bool {
        match &rule.conditions {
            None => true,
            Some(conditions) => self.conditions_hold(conditions, end),
        }
    }

    /// All but `at_line_start`: such a rule is only in the program for the start of a line.
    fn conditions_hold(&mut self, c: &Conditions, end: usize) -> bool {
        if c.after_value.is_some_and(|wanted| wanted != self.value) {
            return false;
        }
        let before = self.hay.get(..self.pos).unwrap_or_default();
        let ends = |list: &[String]| list.iter().any(|text| before.ends_with(text.as_bytes()));
        if (!c.after.is_empty() && !ends(&c.after)) || ends(&c.not_after) {
            return false;
        }
        if !c.next.is_empty() || !c.not_next.is_empty() {
            let rest = self.hay.get(end..).unwrap_or_default();
            let blanks = rest.iter().take_while(|b| is_blank(**b)).count();
            let rest = rest.get(blanks..).unwrap_or_default();
            let starts = |list: &[String]| list.iter().any(|text| if text == "$" { rest.is_empty() } else { rest.starts_with(text.as_bytes()) });
            if (!c.next.is_empty() && !starts(&c.next)) || starts(&c.not_next) {
                return false;
            }
        }
        if let Some(probe) = &c.followed_by
            && !self.probe(probe, end)
        {
            return false;
        }
        !c.not_followed_by.as_ref().is_some_and(|probe| self.probe(probe, end))
    }

    fn probe(&mut self, probe: &Probe, at: usize) -> bool {
        match probe.test(self.hay, at, self.window()) {
            None => false,
            Some(true) => true,
            Some(false) => {
                self.spent += self.window().min(self.hay.len().saturating_sub(at));
                false
            }
        }
    }

    // ---- what a rule does -----------------------------------------------------------------------

    /// The first character boundary at or after `at`.
    fn boundary(&self, at: usize) -> usize {
        let mut at = at.min(self.hay.len());
        while self.hay.get(at).is_some_and(|b| b & 0xC0 == 0x80) {
            at += 1;
        }
        at
    }

    fn apply(&mut self, rule: &'static Rule, end: usize) {
        let start = self.pos;
        let end = self.boundary(end.max(start));
        let groups = match &rule.groups {
            Some(groups) if groups.always || self.events.is_some() => self.capture(groups, start, end),
            _ => Groups::new(),
        };
        if let Some(events) = &mut self.events {
            for (group, role) in &rule.symbols {
                let range = if *group == 0 { Some((start, end)) } else { groups.get(*group).copied().flatten() };
                if let Some((start, end)) = range {
                    events.push(Event { role: *role, start, end });
                }
            }
            if let Some(branch) = rule.branch {
                events.push(Event { role: SymbolRole::Branch(branch), start, end });
            }
        }
        self.flush(start);
        if !rule.peek && end > start {
            let scope = rule.scope.unwrap_or(self.context.scope);
            let mut at = start;
            for (group, inner) in &rule.captures {
                if let Some((from, to)) = groups.get(*group).copied().flatten()
                    && from >= at
                {
                    self.emit(at, from, scope);
                    self.emit(from, to, *inner);
                    at = to;
                }
            }
            self.emit(at, end, scope);
            self.pos = end;
            self.emitted = end;
            if self.grammar.uses_value {
                self.value = rule.value.unwrap_or(self.value && (scope.is_comment() || self.grammar.keep_value));
            }
        }
        if let Some(branch) = rule.branch {
            self.branch(branch);
        }
        if let Some(action) = &rule.action {
            self.matched_at = start;
            self.act(action, &groups);
            if self.pos == start {
                self.stood_still();
            }
        }
    }

    /// Each part of an `#if` begins with the contexts that were open before it. The first part that changes them
    /// decides what is open after the `#endif`, so `{` in one `#ifdef` and `}` in another one with an `#else` match.
    fn branch(&mut self, branch: Branch) {
        self.changed = true;
        match branch {
            Branch::Open if self.branches.len() < MAX_BRANCHES => {
                self.branches.push(Saved { lang: self.grammar.id, frames: Arc::from(self.frames.as_slice()), first: None });
            }
            Branch::Open => {}
            Branch::Next => {
                if let Some(saved) = self.branches.last_mut() {
                    if saved.first.is_none() && *saved.frames != *self.frames {
                        saved.first = Some(Arc::from(self.frames.as_slice()));
                    }
                    let frames = saved.frames.clone();
                    self.reopen(&frames);
                }
            }
            Branch::Close => {
                if let Some(first) = self.branches.pop().and_then(|saved| saved.first) {
                    self.reopen(&first);
                }
            }
        }
    }

    fn reopen(&mut self, frames: &[Frame]) {
        self.frames.clear();
        self.frames.extend_from_slice(frames);
        self.value = false;
        self.rebuild_guards();
        self.refresh();
    }

    /// Runs the rule alone for its groups. The match is already known, which bounds the search.
    fn capture(&self, groups: &GroupRegex, start: usize, end: usize) -> Groups {
        let Some(regex) = groups.regex(self.grammar.ignore_case) else { return Groups::new() };
        let mut captures = regex.create_captures();
        regex.search_captures(&Input::new(self.hay).range(start..end).anchored(Anchored::Yes), &mut captures);
        let whole = |(from, to): (usize, usize)| (self.boundary(from), self.boundary(to));
        (0..captures.group_len()).map(|i| captures.get_group(i).map(|span| whole((span.start, span.end)))).collect()
    }

    fn emit(&mut self, start: usize, end: usize, scope: Scope) {
        if scope == Scope::Text || start >= end {
            return;
        }
        let (start, end) = (start as u32, end as u32);
        match self.out.last_mut() {
            Some(last) if last.end == start && last.scope == scope => last.end = end,
            _ => self.out.push(Token { start, end, scope }),
        }
    }

    /// Gives the text before `to` that no rule took the scope of the context.
    fn flush(&mut self, to: usize) {
        if self.emitted < to {
            self.emit(self.emitted, to, self.context.scope);
            self.emitted = to;
        }
    }

    fn act(&mut self, action: &Action, groups: &[Option<(usize, usize)>]) {
        self.changed = true;
        let mut resumed = false;
        // `same` means what the context remembers before it is closed.
        let mut same = match action.carry {
            Some(CarryPlan::Same) => self.frames.last().map(|f| f.carry.clone()),
            _ => None,
        };
        for _ in 0..action.pop {
            resumed |= self.pop();
        }
        for (i, target) in action.push.iter().enumerate() {
            let carry = match i {
                0 => same.take().unwrap_or_else(|| self.carry(action.carry.as_ref(), groups)),
                _ => Carry::None,
            };
            for mut frame in self.frames_for(target, carry, groups) {
                // What replaces an interrupting context goes on interrupting.
                frame.interrupts = std::mem::take(&mut resumed);
                self.push(frame);
            }
        }
        if !action.push_next_line.is_empty() && self.pending.len() < MAX_FRAMES {
            let mut list = Vec::new();
            for (i, target) in action.push_next_line.iter().enumerate() {
                let carry = if i == 0 { self.carry(action.carry.as_ref(), groups) } else { Carry::None };
                list.extend(self.frames_for(target, carry, groups));
            }
            self.pending.push(list);
        }
        if resumed {
            self.rebuild_guards();
            if std::mem::take(&mut self.interrupted_first) {
                self.first_text = text_at(self.full, self.pos);
            }
        }
        self.refresh();
    }

    fn frames_for(&self, target: &Target, carry: Carry, groups: &[Option<(usize, usize)>]) -> Vec<Frame> {
        let mut out = Vec::new();
        match target {
            Target::Local(context) => out.push(Frame::new(self.grammar.id, *context)),
            Target::Foreign(lang, name) => self.registry.enter(*lang, name.as_deref(), &mut out, 1),
            Target::Captured(group) => {
                let name = groups.get(*group as usize).copied().flatten().map(|span| self.text(span));
                if let Some(lang) = name.and_then(|name| self.registry.by_name(&name)).filter(|lang| *lang != LangId::PLAIN) {
                    self.registry.enter(lang, None, &mut out, 1);
                }
            }
        }
        if let Some(first) = out.first_mut() {
            first.carry = carry;
        }
        out
    }

    fn text(&self, (start, end): (usize, usize)) -> String {
        String::from_utf8_lossy(self.hay.get(start..end).unwrap_or_default()).into_owned()
    }

    fn carry(&self, plan: Option<&CarryPlan>, groups: &[Option<(usize, usize)>]) -> Carry {
        match plan {
            None | Some(CarryPlan::Same) => Carry::None,
            Some(CarryPlan::Indent) => Carry::Indent(opener_indent(self.hay, self.matched_at) as u32),
            Some(CarryPlan::Template(template)) => {
                let mut out = String::new();
                let mut chars = template.chars().peekable();
                while let Some(c) = chars.next() {
                    if c != '$' {
                        out.push(c);
                        continue;
                    }
                    let mirror = chars.next_if_eq(&'~').is_some();
                    let group = chars.next().and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
                    let text = groups.get(group).copied().flatten().map(|span| self.text(span)).unwrap_or_default();
                    match mirror {
                        true => out.extend(text.chars().map(mirrored)),
                        false => out.push_str(&text),
                    }
                }
                Carry::Text(Arc::from(out))
            }
        }
    }

    /// Opens a context, and looks for the end of it on this line when it has an `until`.
    fn push(&mut self, frame: Frame) {
        let guarded = self.context_of(&frame).until.is_some();
        if !guarded
            && let Some(top) = self.frames.last_mut()
            && top.absorbs(&frame)
        {
            top.repeat += 1;
            return;
        }
        if self.frames.len() >= MAX_FRAMES {
            return;
        }
        self.frames.push(frame);
        self.add_guard(self.frames.len() - 1);
    }

    /// Closes the top context; the outermost stays. True when that ends an interruption.
    fn pop(&mut self) -> bool {
        let count = self.frames.len();
        match self.frames.last_mut() {
            Some(top) if top.repeat > 1 => {
                top.repeat -= 1;
                false
            }
            Some(top) if count > 1 => {
                let resumed = top.interrupts;
                self.frames.pop();
                self.drop_guards(|guard| guard.frame < count - 1);
                resumed
            }
            _ => false,
        }
    }

    // ---- guards ---------------------------------------------------------------------------------

    fn drop_guards(&mut self, keep: impl Fn(&Guard) -> bool) {
        if self.guards.last().is_some_and(|g| !keep(g)) {
            self.guards.retain(keep);
            self.limit();
        }
    }

    /// Cuts `hay` at the next guard.
    fn limit(&mut self) {
        let end = self.guards.iter().rev().find_map(|g| g.at).unwrap_or(self.full.len());
        self.hay = self.full.get(..end).unwrap_or(self.full);
    }

    /// If the context at `frame` has an `until`: finds where it ends, within the guards around it.
    fn add_guard(&mut self, frame: usize) {
        let Some(top) = self.frames.get(frame) else { return };
        let grammar = self.registry.grammar(top.lang);
        let at = match &grammar.context(top.context).until {
            None => return,
            Some(Until::Pattern(text, cell)) => {
                let input = Input::new(self.hay).range(self.pos.min(self.hay.len())..);
                grammar.until_regex(text, cell).and_then(|regex| regex.search(&input)).map(|found| found.start())
            }
            Some(Until::Closer(mode)) => match &top.carry {
                Carry::Text(text) if self.pos == 0 => closer_at(*mode, text.as_bytes(), self.hay, self.first_text, true).map(|_| self.first_text),
                _ => None,
            },
        };
        self.guards.push(Guard { frame, at });
        self.limit();
    }

    fn rebuild_guards(&mut self) {
        self.guards.clear();
        self.hay = self.full;
        if self.frames.len() == 1 && self.context_of(&self.frames[0]).until.is_none() {
            return;
        }
        for i in 0..self.frames.len() {
            if self.frames.get(i).is_some_and(|frame| frame.interrupts) {
                self.suspend_interrupted();
            }
            self.add_guard(i);
        }
    }

    /// Drops the innermost guard that can be interrupted and those inside it.
    fn suspend_interrupted(&mut self) {
        let can = |g: &Guard| self.frames.get(g.frame).is_some_and(|f| self.context_of(f).interrupt.is_some());
        let at = self.guards.iter().rposition(can).unwrap_or(self.guards.len());
        self.guards.truncate(at);
        self.limit();
    }

    /// At the end of `hay`: close or interrupt the guard there. False when none is left, at the end of the line.
    fn reach_guard(&mut self) -> bool {
        // The innermost guard with an end is the one `hay` was cut at, if only at its end: an empty line ends a quote.
        let Some(index) = self.guards.iter().rposition(|guard| guard.at.is_some()) else { return false };
        let end = self.hay.len();
        self.flush(end);
        self.changed = true;
        let frame = self.guards[index].frame;
        self.guards.truncate(index);
        self.limit();
        let interrupt = self.frames.get(frame).and_then(|f| Some((f.lang, self.context_of(f).interrupt.as_ref()?)));
        match interrupt {
            Some((lang, Target::Local(context))) => {
                let mut top = Frame::new(lang, *context);
                top.interrupts = true;
                self.interrupted_first = end <= self.first_text;
                self.push(top);
            }
            _ => {
                self.frames.truncate(frame + 1);
            }
        }
        self.refresh();
        self.stood_still();
        true
    }

    // ---- line ends ------------------------------------------------------------------------------

    /// Closes the contexts that end where the indentation does.
    fn close_dedented(&mut self) {
        if self.first_text >= self.full.len() {
            return;
        }
        let ended = |f: &Frame| matches!(f.carry, Carry::Indent(column) if self.first_text <= column as usize) && self.context_of(f).dedent;
        if let Some(at) = self.frames.iter().position(ended) {
            self.frames.truncate(at.max(1));
            self.value = false;
            self.changed = true;
        }
    }

    fn end_line(&mut self) {
        let escaped = self.full.iter().rev().take_while(|b| **b == b'\\').count() % 2 == 1;
        let closes = |f: &Frame| match self.context_of(f).eol {
            Eol::Close => true,
            Eol::CloseUnlessEscaped => !escaped,
            Eol::Pop | Eol::PopUnlessEscaped | Eol::Stay => false,
        };
        if let Some(at) = self.frames.iter().position(closes) {
            // What was a value in there is none out here, but a comment changes nothing.
            self.value &= self.frames.get(at).is_some_and(|f| self.context_of(f).scope.is_comment());
            self.frames.truncate(at.max(1));
            self.changed = true;
        }
        let pops = |f: &Frame| match self.context_of(f).eol {
            Eol::Pop => true,
            Eol::PopUnlessEscaped => !escaped,
            _ => false,
        };
        let open = self.frames.iter().rposition(|f| !pops(f)).map_or(0, |at| at + 1).max(1);
        if open < self.frames.len() {
            self.frames.truncate(open);
            self.changed = true;
        }
        if !self.branches.is_empty() {
            let frames = &self.frames;
            self.branches.retain(|saved| frames.iter().any(|f| f.lang == saved.lang));
            self.changed = true;
        }
        for list in std::mem::take(&mut self.pending).into_iter().rev() {
            for frame in list {
                if self.frames.len() < MAX_FRAMES {
                    self.frames.push(frame);
                    self.changed = true;
                }
            }
        }
        self.value &= self.frames.last().is_some_and(|top| {
            let grammar = self.registry.grammar(top.lang);
            grammar.uses_value && (escaped || !grammar.reset_value)
        });
        // A blank line ends a paragraph, or a statement.
        self.value &= text_at(self.full, 0) < self.full.len();
    }
}

#[inline]
fn is_space(byte: u8) -> bool {
    byte == b' ' || (b'\t'..=b'\r').contains(&byte)
}

/// Where the white space from `at` on ends.
fn text_at(line: &[u8], at: usize) -> usize {
    line.get(at..).and_then(|rest| rest.iter().position(|b| !is_space(*b))).map_or(line.len(), |len| at + len)
}

fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        c => c,
    }
}

fn is_kind(kind: IdentKind, word: &[u8]) -> bool {
    let capital = word.first().is_some_and(u8::is_ascii_uppercase);
    match kind {
        IdentKind::Any => true,
        IdentKind::Capital => capital,
        IdentKind::PosixType => word.len() > 2 && word.ends_with(b"_t"),
        IdentKind::Type => capital && !is_kind(IdentKind::Constant, word),
        IdentKind::Constant => {
            word.is_ascii() && !word.iter().any(u8::is_ascii_lowercase) && word.iter().filter(|b| b.is_ascii_uppercase()).count() > 1
        }
    }
}

/// The length of the remembered closer at `at`, if it stands there in the way `mode` asks for.
/// `first` says that only white space comes before `at`.
fn closer_at(mode: CloserMode, text: &[u8], hay: &[u8], at: usize, first: bool) -> Option<usize> {
    let opening = *text.first()?;
    let rest = hay.get(at..)?;
    if rest.first() != Some(&opening) || (mode != CloserMode::Here && !first) {
        return None;
    }
    let fits = match mode {
        CloserMode::Here => rest.starts_with(text),
        CloserMode::Line => at == 0 && rest == text,
        CloserMode::IndentedLine => rest.trim_ascii_end() == text,
        CloserMode::LineStart => rest.starts_with(text) && !rest.get(text.len()).is_some_and(|b| is_word_byte(*b)),
        CloserMode::Fence => {
            let run = rest.iter().take_while(|b| **b == opening).count();
            return (run >= text.len() && rest.get(run..)?.iter().all(|b| is_space(*b))).then_some(run);
        }
    };
    fits.then_some(text.len())
}

/// The column what is nested under the opener has to be deeper than: its line's indentation, where
/// the dash of a YAML list item counts as indentation. The opener itself starts at `before`.
pub(crate) fn opener_indent(line: &[u8], before: usize) -> usize {
    let mut at = 0;
    let mut dash = None;
    loop {
        while line.get(at).is_some_and(|b| is_blank(*b)) {
            at += 1;
        }
        if at < before && matches!(line.get(at), Some(b'-' | b'?')) && line.get(at + 1).is_some_and(|b| is_blank(*b)) {
            dash = Some(at);
            at += 1;
        } else {
            break;
        }
    }
    if at >= before { dash.unwrap_or(0) } else { at }
}
