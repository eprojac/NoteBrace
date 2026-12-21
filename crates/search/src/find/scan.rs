//! Walks through the matches of a [`Finder`] in a range of a text.

use std::ops::Range;
use std::time::{Duration, Instant};

use regex_automata::{Anchored, Input, meta, util::captures::Captures};

use super::budget::{Budget, Limits, Stop};
use super::literal::{Outcome, Table};
use super::machine::{Machine, Place, following, holds};
use super::node::Look;
use super::program::Program;
use super::{Engine, Finder, Linear, Rest, ceil_boundary, floor_boundary};

/// The linear engine cannot be interrupted, so a long text is given to it in pieces wherever that cannot
/// change the result. The clock is looked at between them. This is how small and how large a piece is,
/// not counting what it takes to end at a line break or to hold the longest match.
const PIECES: Range<usize> = 1 << 12..1 << 16;
/// Size of the first piece; tiny in tests, so that they come across many ends of pieces.
const FIRST_PIECE: usize = if cfg!(test) { 1 << 5 } else { 1 << 14 };
/// A piece should take longer than the one and less than the other.
const PIECE_TIME: Range<Duration> = Duration::from_millis(1)..Duration::from_millis(30);
/// Cutting a text is worth it up to this length of the longest match.
const MAX_REACH: usize = 1 << 16;
/// Where it can, see how fast the pattern is before the engine gets more than this at once.
const LONG: usize = 1 << 18;
/// Size of a sample, and how many there are.
const SAMPLE: usize = 1 << 14;
const SAMPLES: usize = 8;
/// Searches timed in one sample.
const SEARCHES: usize = 16;

pub(super) struct Scan<'a> {
    finder: &'a Finder,
    text: &'a str,
    end: usize,
    /// Where to look next.
    at: usize,
    /// Where the last match ended; an empty match there is not a new one.
    last_end: Option<usize>,
    /// End of the piece being searched: a line break, or `end`.
    piece: usize,
    /// Size of the pieces.
    step: usize,
    budget: Budget<'a>,
    machine: Machine,
    /// See [`Program::breaks`].
    breaks: usize,
    /// The place the backtracking matcher found the last match from.
    tried: usize,
    /// How many places to try before the filter is asked again.
    without_filter: u32,
    /// Grows while the filter does not skip anything.
    patience: u32,
    /// The linear engine has shown that it is fast enough.
    trusted: bool,
}

impl<'a> Scan<'a> {
    pub(super) fn new(finder: &'a Finder, text: &'a str, range: Range<usize>, limits: &Limits<'a>) -> Self {
        let breaks = if let Engine::Backtrack { program, .. } = &finder.engine { program.breaks(text) } else { 0 };
        Scan {
            finder,
            text,
            end: floor_boundary(text, range.end),
            at: ceil_boundary(text, range.start),
            last_end: None,
            piece: 0,
            step: FIRST_PIECE,
            budget: Budget::new(limits, text.len()),
            machine: Machine::default(),
            breaks,
            tried: 0,
            without_filter: 0,
            patience: 0,
            trusted: false,
        }
    }

    /// The next match.
    pub(super) fn next_match(&mut self) -> Result<Option<Range<usize>>, Stop> {
        loop {
            let Some(range) = self.find()? else { return Ok(None) };
            let repeated = range.is_empty() && self.last_end == Some(range.end);
            self.at = if repeated { following(self.text.as_bytes(), range.end) } else { range.end.max(self.at) };
            if !repeated {
                self.last_end = Some(range.end);
                return Ok(Some(range));
            }
        }
    }

    fn find(&mut self) -> Result<Option<Range<usize>>, Stop> {
        if self.at > self.end {
            return Ok(None);
        }
        let finder = self.finder;
        match &finder.engine {
            Engine::Nothing => Ok(None),
            Engine::Literal { head, rest } => self.find_literal(head, rest),
            Engine::Linear(linear) => self.ask(linear, self.at),
            Engine::Backtrack { program, filter } => self.find_backtracking(program, filter.as_ref()),
        }
    }

    /// The first match of a linear pattern at `from` or later. `from` is at most the end of the range.
    fn ask(&mut self, linear: &Linear, from: usize) -> Result<Option<Range<usize>>, Stop> {
        if linear.reach <= MAX_REACH {
            self.ask_in_steps(&linear.regex, from, linear.reach)
        } else if linear.by_line {
            self.ask_by_line(&linear.regex, from)
        } else {
            self.ask_at_once(&linear.regex, from, self.end)
        }
    }

    /// One call of the engine.
    fn call(&mut self, regex: &meta::Regex, from: usize, to: usize) -> Result<Option<Range<usize>>, Stop> {
        let found = regex.search(&Input::new(self.text).span(from..to)).map(|m| m.range());
        self.budget.read(found.as_ref().map_or(to, |m| m.end).saturating_sub(from), to.saturating_sub(from))?;
        Ok(found)
    }

    /// No match is longer than `reach`, so what is found well before the end of a piece is what a search
    /// of the whole text finds.
    fn ask_in_steps(&mut self, regex: &meta::Regex, mut from: usize, reach: usize) -> Result<Option<Range<usize>>, Stop> {
        loop {
            let to = floor_boundary(self.text, from.saturating_add(self.step + reach)).min(self.end);
            let found = self.call(regex, from, to)?;
            if to == self.end || found.as_ref().is_some_and(|found| found.start + reach <= to) {
                return Ok(found);
            }
            self.next_piece()?;
            // A match that starts before this would have been seen whole.
            from = from.max(floor_boundary(self.text, to - reach));
        }
    }

    /// No match contains a line break, so a piece can end at any of them.
    fn ask_by_line(&mut self, regex: &meta::Regex, mut from: usize) -> Result<Option<Range<usize>>, Stop> {
        while from <= self.end {
            if self.piece < from || self.piece == 0 {
                let far = from.saturating_add(self.step);
                let line_break = self.text.as_bytes().get(far..self.end).and_then(|rest| rest.iter().position(|b| *b == b'\n'));
                self.piece = line_break.map_or(self.end, |i| far + i);
            }
            if let Some(found) = self.ask_at_once(regex, from, self.piece)? {
                return Ok(Some(found));
            }
            self.next_piece()?;
            from = self.piece + 1;
        }
        Ok(None)
    }

    /// Look at the clock and choose the size of the next piece.
    fn next_piece(&mut self) -> Result<(), Stop> {
        let time = self.budget.look()?;
        if time > PIECE_TIME.end {
            self.step = (self.step / 4).max(PIECES.start);
        } else if time < PIECE_TIME.start {
            self.step = (self.step * 4).min(PIECES.end);
        }
        Ok(())
    }

    /// A pattern without a longest match, in a text without a place to cut it.
    fn ask_at_once(&mut self, regex: &meta::Regex, from: usize, to: usize) -> Result<Option<Range<usize>>, Stop> {
        if !self.trusted && to.saturating_sub(from) > LONG {
            self.sample(regex, from, to)?;
            self.trusted = true;
        }
        self.call(regex, from, to)
    }

    /// A pattern like `a[\s\S]{1000}b+` can take microseconds for every byte. Try it on short stretches
    /// all over the text, and give up when one search of all of it could take longer than there is time.
    fn sample(&self, regex: &meta::Regex, from: usize, to: usize) -> Result<(), Stop> {
        let length = to.saturating_sub(from);
        let left = self.budget.left().as_secs_f64();
        let mut seconds = 0.0;
        for place in 0..SAMPLES {
            let start = floor_boundary(self.text, from + length.saturating_sub(SAMPLE) / (SAMPLES - 1) * place);
            let stop = floor_boundary(self.text, start + SAMPLE).min(to);
            let mut cost = self.cost(regex, start, stop);
            if cost * length as f64 * 4.0 > left {
                // The engine prepares itself while it runs, and other programs take their time too.
                cost = cost.min(self.cost(regex, start, stop));
            }
            seconds += cost * length as f64 / SAMPLES as f64;
            if seconds >= left {
                return Err(Stop::TooSlow);
            }
        }
        Ok(())
    }

    /// Seconds for each byte of the slowest search in a stretch of the text, if it reads up to the end
    /// of it. Even a search that finds something near by can do that: `a[\s\S]*b|a`.
    fn cost(&self, regex: &meta::Regex, start: usize, stop: usize) -> f64 {
        let (mut at, mut worst) = (start, 0.0f64);
        for _ in 0..SEARCHES {
            if at > start + (stop - start) / 2 {
                break;
            }
            let clock = Instant::now();
            let found = regex.search(&Input::new(self.text).span(at..stop));
            worst = worst.max(clock.elapsed().as_secs_f64() / (stop - at).max(1) as f64);
            let Some(found) = found else { break };
            at = following(self.text.as_bytes(), at).max(found.end());
        }
        worst
    }

    fn find_literal(&mut self, head: &Linear, rest: &Rest) -> Result<Option<Range<usize>>, Stop> {
        let whole_word = self.finder.options.whole_word;
        let mut from = self.at;
        match rest {
            Rest::None => loop {
                let Some(found) = self.ask(head, from)? else { return Ok(None) };
                if !whole_word || holds(Look::Uncut, self.text, found.start) && holds(Look::Uncut, self.text, found.end) {
                    return Ok(Some(found));
                }
                // Until this word ends, no other match can start at a word edge.
                from = following(self.text.as_bytes(), found.start);
                while from < self.end && !holds(Look::Uncut, self.text, from) {
                    from = following(self.text.as_bytes(), from);
                }
                self.budget.read(from - found.start, 0)?;
            },
            Rest::Exact => {
                let pattern = &*self.finder.pattern;
                let place = self.text.get(from..self.end).and_then(|text| text.find(pattern));
                self.budget.read(place.unwrap_or(self.end - from) + pattern.len(), 0)?;
                Ok(place.map(|place| from + place..from + place + pattern.len()))
            }
            Rest::Compared(table) => self.find_compared(head, table, from, whole_word),
        }
    }

    fn find_compared(&mut self, head: &Linear, table: &Table, mut from: usize, whole_word: bool) -> Result<Option<Range<usize>>, Stop> {
        loop {
            let Some(start) = self.ask(head, from)? else { return Ok(None) };
            match table.find(self.text, start.start, self.end, whole_word, &mut self.budget)? {
                Outcome::Found(found) => return Ok(Some(found)),
                Outcome::Lost(at) => from = at,
                Outcome::End => return Ok(None),
            }
        }
    }

    fn find_backtracking(&mut self, program: &Program, filter: Option<&Linear>) -> Result<Option<Range<usize>>, Stop> {
        let mut at = self.at;
        while at <= self.end {
            if let Some(filter) = filter {
                if self.without_filter > 0 {
                    self.without_filter -= 1;
                } else {
                    let Some(found) = self.ask(filter, at)? else { return Ok(None) };
                    // Asking costs more than trying. Ask less often while it does not help.
                    self.patience = if found.start > at + 16 { 0 } else { (self.patience * 2 + 1).min(255) };
                    self.without_filter = self.patience;
                    at = found.start;
                }
            }
            let place = Place { text: self.text, at, end: self.end, origin: self.at, breaks: self.breaks };
            if self.machine.run(program, place, &mut self.budget)?
                && let Some(range) = self.machine.group(0)
            {
                self.tried = at;
                // `\K` in a look-behind can put the start into the match before.
                return Ok(Some(range.start.max(self.at)..range.end));
            }
            at = following(self.text.as_bytes(), at);
        }
        Ok(None)
    }

    /// The groups of the match that [`Scan::next_match`] has just returned.
    pub(super) fn groups(&mut self, found: &Range<usize>) -> Groups {
        let mut groups = match &self.finder.engine {
            Engine::Linear(linear) => {
                // The time for this is looked at when the next match is searched for.
                _ = self.budget.read(found.len() * 8, 0);
                linear_groups(&linear.regex, self.text, found, self.finder.groups + 1)
            }
            // A plain text has no groups, and the matcher that was never used knows of none.
            _ => (0..=self.finder.groups).map(|i| self.machine.group(i)).collect(),
        };
        whole(&mut groups, found);
        groups
    }
}

/// The groups of one match, the whole match first.
pub(super) type Groups = Vec<Option<Range<usize>>>;

/// Group 0 is the match.
fn whole(groups: &mut Groups, found: &Range<usize>) {
    match groups.first_mut() {
        Some(group) => *group = Some(found.clone()),
        None => groups.push(Some(found.clone())),
    }
}

/// Find out what the groups of a known match are. Without any when it is no match.
pub(super) fn groups(finder: &Finder, text: &str, found: &Range<usize>, limits: &Limits<'_>) -> Groups {
    let asked = finder.groups > 0 && text.get(found.clone()).is_some();
    let mut groups = match &finder.engine {
        Engine::Linear(linear) if asked => linear_groups(&linear.regex, text, found, finder.groups + 1),
        Engine::Backtrack { program, .. } if asked => backtracked_groups(finder, program, text, found, limits).unwrap_or_default(),
        _ => Vec::new(),
    };
    whole(&mut groups, found);
    groups
}

fn linear_groups(regex: &meta::Regex, text: &str, found: &Range<usize>, count: usize) -> Groups {
    let mut captures: Captures = regex.create_captures();
    // The match is the first choice at its place, and stays it when the text after it is out of reach.
    regex.search_captures(&Input::new(text).span(found.clone()).anchored(Anchored::Yes), &mut captures);
    match captures.get_match() {
        Some(whole) if whole.range() == *found => (0..count).map(|i| captures.get_group(i).map(|span| span.range())).collect(),
        _ => Vec::new(),
    }
}

/// How far before a match to start looking for the place it was found from, in bytes.
const BEFORE: [usize; 4] = [1 << 8, 1 << 12, 1 << 16, usize::MAX];

fn backtracked_groups(finder: &Finder, program: &Program, text: &str, found: &Range<usize>, limits: &Limits<'_>) -> Option<Groups> {
    if program.keeps_out {
        // The match was found from somewhere before its start: search again from further and further
        // back, until the search passes a few places before it comes to the one that leads to the match.
        for distance in BEFORE {
            let start = floor_boundary(text, found.start.saturating_sub(distance));
            let mut scan = Scan::new(finder, text, start..text.len(), limits);
            while let Ok(Some(range)) = scan.next_match()
                && range.start <= found.start
            {
                if range == *found && (scan.tried > start || start == 0) {
                    return Some(scan.groups(found));
                }
            }
            if start == 0 {
                break;
            }
        }
    }
    // The text after a match can matter for an atomic group; the end of a searched range can, too.
    let breaks = program.breaks(text);
    let mut machine = Machine::default();
    [text.len(), found.end].into_iter().find_map(|end| {
        let place = Place { text, at: found.start, end, origin: found.start, breaks };
        let matched = machine.run(program, place, &mut Budget::new(limits, text.len())) == Ok(true) && machine.group(0).as_ref() == Some(found);
        matched.then(|| (0..=finder.groups).map(|i| machine.group(i)).collect())
    })
}
