//! A grammar ready to run: contexts and rules with everything resolved, and per context a small
//! program that finds the next rule from the next byte. The regexes of a context are only built when
//! the lexer first enters it.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

use regex_automata::meta;

use crate::bytes::{ByteSet, first_bytes};
use crate::definition::{Branch, CloserDef, CloserMode, Eol, GrammarDef, IdentKind, Nesting, OneOrMany, RuleDef, SymbolDef, SymbolsDef};
use crate::pattern::{self, Probe};
use crate::registry::{LangId, Registry};
use crate::scope::Scope;
use crate::symbols::SymbolRole;

/// Where a push goes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    Local(u16),
    /// A context of another language; without a name, the contexts it starts in.
    Foreign(LangId, Option<String>),
    /// The language a capture group names.
    Captured(u8),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum CarryPlan {
    Template(String),
    Indent,
    Same,
}

#[derive(Debug, Default)]
pub(crate) struct Action {
    pub pop: u16,
    pub push: Vec<Target>,
    pub push_next_line: Vec<Target>,
    pub carry: Option<CarryPlan>,
}

#[derive(Default)]
pub(crate) struct Conditions {
    pub after: Vec<String>,
    pub not_after: Vec<String>,
    pub next: Vec<String>,
    pub not_next: Vec<String>,
    pub followed_by: Option<Probe>,
    pub not_followed_by: Option<Probe>,
    pub at_line_start: bool,
    pub after_value: Option<bool>,
}

pub(crate) enum Matcher {
    Pattern(String),
    Word(WordTest),
    Chars { set: ByteSet, run: bool },
    Closer(CloserMode),
    Opener,
}

/// Which identifiers a rule takes.
#[derive(Clone, Copy)]
pub(crate) enum WordTest {
    /// Those in word lists, given as a bit mask.
    In(u64),
    Kind(IdentKind),
}

/// The regex of one rule alone, for its capture groups.
pub(crate) struct GroupRegex {
    pattern: String,
    /// The groups decide what the rule does. Otherwise they only name symbols.
    pub always: bool,
    regex: OnceLock<Option<meta::Regex>>,
}

impl GroupRegex {
    pub fn regex(&self, ignore_case: bool) -> Option<&meta::Regex> {
        let build = || pattern::combined(std::slice::from_ref(&self.pattern), ignore_case, true).ok();
        self.regex.get_or_init(build).as_ref()
    }
}

pub(crate) struct Rule {
    pub matcher: Matcher,
    pub conditions: Option<Box<Conditions>>,
    pub scope: Option<Scope>,
    pub captures: Vec<(usize, Scope)>,
    pub symbols: Vec<(usize, SymbolRole)>,
    pub action: Option<Box<Action>>,
    pub value: Option<bool>,
    pub peek: bool,
    pub branch: Option<Branch>,
    /// For a rule that has to know its capture groups after a match.
    pub groups: Option<GroupRegex>,
}

/// What can start at a byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Dispatch {
    Nothing,
    /// Only the rules for identifiers.
    Word,
    /// A `chars` rule without conditions, given by its place in the context.
    Chars(u16),
    /// Ask everything.
    Any,
}

pub(crate) struct PatternEntry {
    pub place: u16,
    pub first: ByteSet,
}

/// The rules of a context, sorted by what can start them.
pub(crate) struct Program {
    pub dispatch: Box<[Dispatch; 256]>,
    /// The `match` rules in one regex, in order.
    pub regex: Option<meta::Regex>,
    pub patterns: Vec<PatternEntry>,
    /// Bytes a pattern can start with.
    pub pattern_first: ByteSet,
    pub chars: Vec<u16>,
    pub words: Vec<(u16, WordTest)>,
}

pub(crate) struct Context {
    pub name: String,
    pub scope: Scope,
    /// Indices into `Grammar::rules`, includes resolved.
    pub rules: Vec<u16>,
    pub eol: Eol,
    pub otherwise: Option<Action>,
    pub closer: Option<(u16, CloserMode)>,
    /// The rule for the bracket that mirrors the closer.
    pub opener: Option<u16>,
    pub until: Option<Until>,
    pub interrupt: Option<Target>,
    pub dedent: bool,
    /// Some rule applies only at the start of a line. Then there are two programs, so that those
    /// rules cost nothing in the rest of the line.
    pub line_start_rules: bool,
    program: OnceLock<Program>,
    program_inside: OnceLock<Program>,
}

pub(crate) enum Until {
    Pattern(String, OnceLock<Option<meta::Regex>>),
    Closer(CloserMode),
}

/// A language's grammar.
pub(crate) struct Grammar {
    pub id: LangId,
    pub contexts: Vec<Context>,
    pub rules: Vec<Rule>,
    pub initial: Vec<Target>,
    pub embedded: Vec<Target>,
    pub ignore_case: bool,
    pub word_start: ByteSet,
    pub word_continue: ByteSet,
    pub word_suffix: ByteSet,
    pub word_break: ByteSet,
    pub symbols: SymbolsDef,
    /// Some rule asks whether the last token was a value.
    pub uses_value: bool,
    pub reset_value: bool,
    pub keep_value: bool,
    words: WordMap,
}

type WordMap = HashMap<Box<[u8]>, u64, BuildHasherDefault<WordHasher>>;

/// A quick hash for short words. The words come from our own files, so it needs no secret.
#[derive(Default)]
pub(crate) struct WordHasher(u64);

impl Hasher for WordHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let word = chunk.iter().fold(0u64, |word, byte| (word << 8) | u64::from(*byte));
            self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    fn write_usize(&mut self, n: usize) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

impl Grammar {
    /// Resolves a definition. Problems (which the tests rule out for the bundled files) leave the rule
    /// or context out and are returned.
    pub fn compile(id: LangId, def: &GrammarDef, registry: &Registry) -> (Grammar, Vec<String>) {
        Compiler { def, registry, names: BTreeMap::new(), lists: BTreeMap::new(), problems: Vec::new() }.run(id)
    }

    #[inline]
    pub fn context(&self, index: u16) -> &Context {
        // There is always at least one context, and the last one stands in for a wrong index.
        self.contexts.get(index as usize).unwrap_or_else(|| &self.contexts[self.contexts.len() - 1])
    }

    pub fn context_named(&self, name: &str) -> Option<u16> {
        self.contexts.iter().position(|c| c.name == name).map(|i| i as u16)
    }

    /// Where the identifier that starts at `at` ends.
    #[inline]
    pub fn word_end(&self, hay: &[u8], at: usize) -> usize {
        let mut end = at + 1;
        while let Some(byte) = hay.get(end)
            && self.word_continue.contains(*byte)
        {
            end += 1;
        }
        match hay.get(end) {
            Some(byte) if self.word_suffix.contains(*byte) && hay.get(end + 1) != Some(&b'=') => end + 1,
            _ => end,
        }
    }

    /// The lists a word is in, as a bit mask.
    #[inline]
    pub fn lists_of(&self, word: &[u8]) -> u64 {
        if !self.ignore_case {
            return self.words.get(word).copied().unwrap_or(0);
        }
        let mut lower = [0u8; 64];
        let Some(lower) = lower.get_mut(..word.len()) else { return 0 };
        lower.copy_from_slice(word);
        lower.make_ascii_lowercase();
        self.words.get(&*lower).copied().unwrap_or(0)
    }

    /// The program of a context, built on first use. At the start of a line it has all rules.
    #[inline]
    pub fn program<'g>(&'g self, context: &'g Context, line_start: bool) -> &'g Program {
        let all = line_start || !context.line_start_rules;
        let cell = if all { &context.program } else { &context.program_inside };
        cell.get_or_init(|| {
            let (program, problems) = self.build_program(context, all);
            for problem in problems {
                log::error!("syntax: context {:?}: {problem}", context.name);
            }
            program
        })
    }

    pub fn until_regex<'g>(&self, pattern: &str, cell: &'g OnceLock<Option<meta::Regex>>) -> Option<&'g meta::Regex> {
        cell.get_or_init(|| pattern::combined(&[pattern.to_string()], self.ignore_case, false).ok()).as_ref()
    }

    /// Builds every regex and returns what went wrong. For tests.
    #[cfg(test)]
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for context in &self.contexts {
            out.extend(self.build_program(context, true).1.into_iter().map(|p| format!("{}: {p}", context.name)));
            if let Some(Until::Pattern(p, cell)) = &context.until
                && self.until_regex(p, cell).is_none()
            {
                out.push(format!("{}: bad until {p:?}", context.name));
            }
        }
        let broken = self.rules.iter().filter_map(|rule| rule.groups.as_ref()).filter(|groups| groups.regex(self.ignore_case).is_none());
        out.extend(broken.map(|groups| format!("bad captures {:?}", groups.pattern)));
        out
    }

    fn build_program(&self, context: &Context, line_start: bool) -> (Program, Vec<String>) {
        let mut problems = Vec::new();
        let mut sources: Vec<(u16, &String)> = Vec::new();
        let mut chars = Vec::new();
        let mut words = Vec::new();
        for (place, index) in context.rules.iter().enumerate() {
            let place = place as u16;
            let usable = |rule: &&Rule| line_start || !rule.conditions.as_ref().is_some_and(|c| c.at_line_start);
            match self.rules.get(*index as usize).filter(usable).map(|rule| &rule.matcher) {
                Some(Matcher::Pattern(pattern)) => sources.push((place, pattern)),
                Some(Matcher::Chars { .. }) => chars.push(place),
                Some(Matcher::Word(test)) => words.push((place, *test)),
                Some(Matcher::Closer(_) | Matcher::Opener) | None => {}
            }
        }
        let build = |sources: &[(u16, &String)]| {
            let list: Vec<String> = sources.iter().map(|(_, p)| (*p).clone()).collect();
            let nfa = pattern::nfa(&list, self.ignore_case)?;
            Ok::<_, String>((nfa, pattern::combined(&list, self.ignore_case, false)?))
        };
        let mut built = None;
        if !sources.is_empty() {
            built = build(&sources)
                .or_else(|_| {
                    // Leave out the broken ones.
                    sources.retain(|(_, pattern)| match pattern::nfa(std::slice::from_ref(*pattern), self.ignore_case) {
                        Ok(_) => true,
                        Err(e) => {
                            problems.push(e);
                            false
                        }
                    });
                    build(&sources)
                })
                .ok();
        }
        let mut patterns = Vec::new();
        let mut pattern_first = ByteSet::EMPTY;
        if let Some((nfa, _)) = &built {
            for ((place, _), pid) in sources.iter().zip(nfa.patterns()) {
                let first = nfa.start_pattern(pid).map_or(ByteSet::ALL, |start| first_bytes(nfa, start).bytes);
                patterns.push(PatternEntry { place: *place, first });
            }
            (0..=255u8).filter(|b| patterns.iter().any(|p| p.first.contains(*b))).for_each(|b| pattern_first.insert(b));
        }
        let mut dispatch = Box::new([Dispatch::Nothing; 256]);
        for (byte, slot) in dispatch.iter_mut().enumerate() {
            let byte = byte as u8;
            let word = words.first().map(|(place, _)| *place).filter(|_| self.word_start.contains(byte));
            let pattern = patterns.iter().find(|p| p.first.contains(byte)).map(|p| p.place);
            let char_rule = chars
                .iter()
                .copied()
                .find(|place| matches!(self.rule_at(context, *place).map(|r| &r.matcher), Some(Matcher::Chars { set, .. }) if set.contains(byte)));
            *slot = match (pattern, char_rule, word) {
                (None, None, None) => Dispatch::Nothing,
                (None, None, Some(_)) => Dispatch::Word,
                (pattern, Some(c), word) if pattern.is_none_or(|p| c < p) && word.is_none_or(|w| c < w) => {
                    match self.rule_at(context, c).is_some_and(|r| r.conditions.is_none()) {
                        true => Dispatch::Chars(c),
                        false => Dispatch::Any,
                    }
                }
                _ => Dispatch::Any,
            };
        }
        (Program { dispatch, regex: built.map(|(_, regex)| regex), patterns, pattern_first, chars, words }, problems)
    }

    /// The rule at a place in a context.
    #[inline]
    pub fn rule_at(&self, context: &Context, place: u16) -> Option<&Rule> {
        context.rules.get(place as usize).and_then(|index| self.rules.get(*index as usize))
    }
}

struct Compiler<'a> {
    def: &'a GrammarDef,
    registry: &'a Registry,
    names: BTreeMap<&'a str, u16>,
    lists: BTreeMap<&'a str, u64>,
    problems: Vec<String>,
}

impl<'a> Compiler<'a> {
    fn run(mut self, id: LangId) -> (Grammar, Vec<String>) {
        let def = self.def;
        self.names = def.contexts.keys().enumerate().map(|(i, name)| (name.as_str(), i as u16)).collect();
        let ignore_case = def.ignore_case.unwrap_or(false);
        let mut words = WordMap::default();
        for (i, (name, list)) in def.lists.iter().enumerate() {
            let bit = 1u64.checked_shl(i as u32).unwrap_or(0);
            if bit == 0 {
                self.problems.push("more than 64 word lists".into());
            }
            self.lists.insert(name, bit);
            for word in list.split_ascii_whitespace() {
                let word = if ignore_case { word.to_ascii_lowercase() } else { word.to_string() };
                *words.entry(word.into_bytes().into_boxed_slice()).or_default() |= bit;
            }
        }
        // Every context's own rules first, then its includes by index.
        let mut rules = Vec::new();
        let mut own: BTreeMap<&str, Vec<Result<u16, &str>>> = BTreeMap::new();
        for (name, context) in &def.contexts {
            let list = own.entry(name).or_default();
            for rule in context.rules.iter().flatten() {
                if let Some(include) = &rule.include {
                    list.push(Err(include));
                } else if let Some(rule) = self.rule(name, rule, ignore_case) {
                    list.push(Ok(rules.len() as u16));
                    rules.push(rule);
                }
            }
        }
        let mut contexts = Vec::new();
        for (name, context) in &def.contexts {
            let mut flat = Vec::new();
            self.flatten(name, &own, &mut flat, 0);
            let matchers = || (0u16..).zip(&flat).filter_map(|(place, index)| rules.get(*index as usize).map(|rule: &Rule| (place, &rule.matcher)));
            let closer = matchers().find_map(|(place, matcher)| match matcher {
                Matcher::Closer(mode) => Some((place, *mode)),
                _ => None,
            });
            let opener = matchers().find(|(_, matcher)| matches!(matcher, Matcher::Opener)).map(|(place, _)| place);
            let until = context.until.as_deref().and_then(|until| match until {
                "closer" => closer.map(|(_, mode)| Until::Closer(mode)),
                text => self.pattern(name, text).map(|p| Until::Pattern(p, OnceLock::new())),
            });
            let otherwise = context.otherwise.as_deref().map(|text| match text {
                "pop" => Action { pop: 1, ..Action::default() },
                target => Action { pop: 1, push: self.target(name, target).into_iter().collect(), ..Action::default() },
            });
            let at_start = |index: &u16| rules.get(*index as usize).and_then(|r| r.conditions.as_ref()).is_some_and(|c| c.at_line_start);
            let line_start_rules = flat.iter().any(at_start);
            contexts.push(Context {
                name: name.clone(),
                scope: context.scope.unwrap_or(Scope::Text),
                rules: flat,
                eol: context.eol.unwrap_or_default(),
                otherwise,
                closer,
                opener,
                until,
                interrupt: context.interrupt.as_deref().and_then(|text| self.target(name, text)),
                dedent: context.dedent.unwrap_or(false),
                line_start_rules,
                program: OnceLock::new(),
                program_inside: OnceLock::new(),
            });
        }
        if contexts.is_empty() {
            contexts.push(Context {
                name: "main".into(),
                scope: Scope::Text,
                rules: Vec::new(),
                eol: Eol::Stay,
                otherwise: None,
                closer: None,
                opener: None,
                until: None,
                interrupt: None,
                dedent: false,
                line_start_rules: false,
                program: OnceLock::new(),
                program_inside: OnceLock::new(),
            });
        }
        let initial = match def.initial.is_empty() {
            true => vec![Target::Local(self.names.get("main").copied().unwrap_or(0))],
            false => def.initial.iter().filter_map(|text| self.target("initial", text)).collect(),
        };
        let embedded = match def.embedded.is_empty() {
            true => initial.clone(),
            false => def.embedded.iter().filter_map(|text| self.target("embedded", text)).collect(),
        };
        let mut word_start = ByteSet::EMPTY;
        word_start.insert_range(b'a', b'z');
        word_start.insert_range(b'A', b'Z');
        word_start.insert_range(0x80, 0xff);
        word_start.insert(b'_');
        let mut word_continue = word_start;
        word_continue.insert_range(b'0', b'9');
        for byte in def.word_start.iter().flat_map(|s| s.bytes()) {
            word_start.insert(byte);
        }
        for byte in def.word_continue.iter().flat_map(|s| s.bytes()) {
            word_continue.insert(byte);
        }
        let uses_value = rules.iter().any(|rule: &Rule| rule.conditions.as_ref().is_some_and(|c| c.after_value.is_some()));
        let grammar = Grammar {
            id,
            contexts,
            rules,
            initial,
            embedded,
            ignore_case,
            word_start,
            word_continue,
            word_suffix: ByteSet::of(def.word_suffix.as_deref().unwrap_or("").as_bytes()),
            word_break: ByteSet::of(def.word_break.as_deref().unwrap_or("").as_bytes()),
            symbols: def.symbols.unwrap_or(SymbolsDef { nesting: Nesting::Brackets, max_depth: usize::MAX }),
            uses_value,
            reset_value: def.reset_value.unwrap_or(false),
            keep_value: def.keep_value.unwrap_or(false),
            words,
        };
        (grammar, self.problems)
    }

    fn flatten(&mut self, name: &str, own: &BTreeMap<&str, Vec<Result<u16, &str>>>, out: &mut Vec<u16>, depth: usize) {
        let Some(list) = own.get(name) else {
            self.problems.push(format!("include of unknown context {name:?}"));
            return;
        };
        if depth > 16 {
            self.problems.push(format!("context {name:?} includes itself"));
            return;
        }
        for entry in list {
            match entry {
                // The first place counts when a rule arrives twice.
                Ok(index) if !out.contains(index) => out.push(*index),
                Ok(_) => {}
                Err(include) => self.flatten(include, own, out, depth + 1),
            }
        }
    }

    fn pattern(&mut self, context: &str, text: &str) -> Option<String> {
        pattern::expand(text, &self.def.vars).map_err(|e| self.problems.push(format!("{context}: {e}"))).ok()
    }

    fn probe(&mut self, context: &str, text: &Option<String>, ignore_case: bool) -> Option<Probe> {
        let pattern = self.pattern(context, text.as_deref()?)?;
        Probe::new(&pattern, ignore_case).map_err(|e| self.problems.push(format!("{context}: {e}"))).ok()
    }

    fn target(&mut self, context: &str, text: &str) -> Option<Target> {
        if let Some(group) = text.strip_prefix('$') {
            return group.parse().ok().map(Target::Captured);
        }
        if let Some((lang, name)) = text.split_once(':') {
            let Some(id) = self.registry.grammar_by_key(lang) else {
                self.problems.push(format!("{context}: unknown language {lang:?}"));
                return None;
            };
            return Some(Target::Foreign(id, (!name.is_empty()).then(|| name.to_string())));
        }
        let found = self.names.get(text).copied();
        if found.is_none() {
            self.problems.push(format!("{context}: unknown context {text:?}"));
        }
        found.map(Target::Local)
    }

    fn targets(&mut self, context: &str, list: &Option<OneOrMany>) -> Vec<Target> {
        list.iter().flat_map(|l| l.as_slice()).filter_map(|text| self.target(context, text)).collect()
    }

    fn rule(&mut self, context: &str, def: &RuleDef, ignore_case: bool) -> Option<Rule> {
        let mut action = Action {
            pop: def.pop.map_or(0, |p| p.times()) + def.set.is_some() as u16,
            push: self.targets(context, if def.set.is_some() { &def.set } else { &def.push }),
            push_next_line: self.targets(context, &def.push_next_line),
            carry: None,
        };
        action.carry = def.carry.as_ref().map(|text| match text.as_str() {
            "indent" => CarryPlan::Indent,
            "same" => CarryPlan::Same,
            text => CarryPlan::Template(text.to_string()),
        });
        let acts = action.pop > 0 || !action.push.is_empty() || !action.push_next_line.is_empty();
        let matcher = if let Some(text) = &def.pattern {
            Matcher::Pattern(self.pattern(context, text)?)
        } else if let Some(lists) = &def.words {
            let mut mask = 0;
            for name in lists.as_slice() {
                match self.lists.get(name.as_str()) {
                    Some(bit) => mask |= bit,
                    None => self.problems.push(format!("{context}: unknown list {name:?}")),
                }
            }
            Matcher::Word(WordTest::In(mask))
        } else if let Some(kind) = def.ident {
            Matcher::Word(WordTest::Kind(kind))
        } else if let Some(chars) = &def.chars {
            Matcher::Chars { set: ByteSet::of(chars.as_bytes()), run: !acts }
        } else if let Some(closer) = def.closer {
            match closer {
                CloserDef::Opener => Matcher::Opener,
                CloserDef::Closer(mode) => Matcher::Closer(mode),
            }
        } else {
            self.problems.push(format!("{context}: a rule that matches nothing"));
            return None;
        };
        let list = |l: &Option<OneOrMany>| l.as_ref().map(|l| l.as_slice().to_vec()).unwrap_or_default();
        let conditions = Conditions {
            after: list(&def.after),
            not_after: list(&def.not_after),
            next: list(&def.next),
            not_next: list(&def.not_next),
            followed_by: self.probe(context, &def.followed_by, ignore_case),
            not_followed_by: self.probe(context, &def.not_followed_by, ignore_case),
            at_line_start: def.at_line_start,
            after_value: def.after_value,
        };
        let conditional = !(conditions.after.is_empty()
            && conditions.not_after.is_empty()
            && conditions.next.is_empty()
            && conditions.not_next.is_empty()
            && conditions.followed_by.is_none()
            && conditions.not_followed_by.is_none()
            && !conditions.at_line_start
            && conditions.after_value.is_none());
        let mut captures: Vec<(usize, Scope)> = Vec::new();
        for (group, scope) in &def.captures {
            match group.parse() {
                Ok(group) => captures.push((group, *scope)),
                Err(_) => self.problems.push(format!("{context}: capture {group:?} is not a number")),
            }
        }
        captures.sort_by_key(|(group, _)| *group);
        let mut symbols = Vec::new();
        let mut symbol = |group: usize, role: &str, problems: &mut Vec<String>| match SymbolRole::parse(role) {
            Some(role) => symbols.push((group, role)),
            None => problems.push(format!("{context}: unknown symbol kind {role:?}")),
        };
        match &def.symbol {
            None => {}
            Some(SymbolDef::Whole(role)) => symbol(0, role, &mut self.problems),
            Some(SymbolDef::Groups(groups)) => {
                groups.iter().for_each(|(group, role)| symbol(group.parse().unwrap_or(usize::MAX), role, &mut self.problems))
            }
        }
        let captured = |targets: &[Target]| targets.iter().any(|t| matches!(t, Target::Captured(_)));
        let always = !captures.is_empty()
            || captured(&action.push)
            || captured(&action.push_next_line)
            || matches!(&action.carry, Some(CarryPlan::Template(t)) if t.contains('$'));
        let groups = match &matcher {
            Matcher::Pattern(pattern) if always || symbols.iter().any(|(group, _)| *group > 0) => {
                Some(GroupRegex { pattern: pattern.clone(), always, regex: OnceLock::new() })
            }
            _ => None,
        };
        Some(Rule {
            matcher,
            conditions: conditional.then(|| Box::new(conditions)),
            scope: def.scope,
            captures,
            symbols,
            action: acts.then(|| Box::new(action)),
            value: def.value,
            peek: def.peek,
            branch: def.branch,
            groups,
        })
    }
}
