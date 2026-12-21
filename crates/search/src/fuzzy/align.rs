//! The best alignment of one query word with a candidate.

use super::Kind;

/// Every matched character.
pub(super) const MATCH: i32 = 16;
/// Right after another matched character.
pub(super) const CONSECUTIVE: i32 = 12;
/// First character of the candidate, or of a part of the path.
pub(super) const PART_START: i32 = 12;
/// First character of a word.
pub(super) const WORD_START: i32 = 10;
/// `V` in `editorView`.
pub(super) const HUMP: i32 = 8;
/// First digit of a number.
pub(super) const NUMBER_START: i32 = 4;
/// The same case as typed; typing a capital says more.
pub(super) const SAME_CASE: i32 = 1;
pub(super) const SAME_CAPITAL: i32 = 3;
/// Characters skipped between two matched ones: the first, and each further one.
pub(super) const GAP: i32 = 3;
pub(super) const GAP_MORE: i32 = 1;
/// A character matched in the file name.
pub(super) const IN_NAME: i32 = 8;
/// The word starts in the file name, so all of it is there.
pub(super) const WHOLE_IN_NAME: i32 = 10;
/// The word is the name, the name without its extension, or the start of the name.
pub(super) const IS_NAME: i32 = 60;
pub(super) const IS_STEM: i32 = 45;
pub(super) const BEGINS_NAME: i32 = 20;
/// Words of the query that come in the order they were typed.
pub(super) const IN_ORDER: i32 = 5;
/// One point for this many characters of the candidate, up to a limit.
pub(super) const LENGTH_STEP: usize = 4;
pub(super) const LENGTH_LIMIT: usize = 48;

/// Beyond this many table cells the first alignment found has to do.
const MAX_CELLS: usize = 1 << 18;

/// "No alignment ends here". Far from overflow when added to.
const NEVER: i32 = i32::MIN / 2;

/// One word of the query.
pub(super) struct Word {
    /// As typed, and folded for comparing.
    chars: Vec<(char, char)>,
    ascii: bool,
    kind: Kind,
}

/// How good the best place for a word is, and which character it ends at.
pub(super) struct Alignment {
    pub score: i32,
    pub end: usize,
}

fn fold(c: char, kind: Kind) -> char {
    if c == '\\' && kind == Kind::Path { '/' } else { crate::fold::fold(c) }
}

impl Word {
    pub(super) fn new(word: &str, kind: Kind) -> Word {
        Word { chars: word.chars().map(|c| (c, fold(c, kind))).collect(), ascii: word.is_ascii(), kind }
    }

    /// Are the letters there, in this order?
    pub(super) fn occurs_in(&self, candidate: &str) -> bool {
        let mut wanted = self.chars.iter().map(|c| c.1);
        let Some(mut next) = wanted.next() else { return true };
        if self.ascii {
            for byte in candidate.bytes() {
                if byte.is_ascii() && fold(byte as char, self.kind) == next {
                    match wanted.next() {
                        Some(c) => next = c,
                        None => return true,
                    }
                }
            }
        } else {
            for c in candidate.chars() {
                if fold(c, self.kind) == next {
                    match wanted.next() {
                        Some(c) => next = c,
                        None => return true,
                    }
                }
            }
        }
        false
    }
}

/// A character of the candidate.
#[derive(Clone, Copy)]
struct Place {
    typed: char,
    folded: char,
    /// What a match here is worth, case aside.
    worth: i32,
    /// Byte offset in the candidate.
    offset: usize,
}

/// The candidate taken apart, and the tables. Kept between candidates to save allocations.
#[derive(Default)]
pub(super) struct Scratch {
    places: Vec<Place>,
    /// Character index where the file name starts, and where its extension does.
    name: usize,
    extension: usize,
    /// Best score of an alignment of the query so far that ends exactly here.
    before: Vec<i32>,
    now: Vec<i32>,
    /// For each cell, where the character before it matched.
    from: Vec<u32>,
    /// Earliest and latest place for each character of the word.
    first: Vec<usize>,
    last: Vec<usize>,
}

impl Scratch {
    /// Take a candidate apart.
    pub(super) fn load(&mut self, candidate: &str, kind: Kind) {
        self.places.clear();
        self.name = 0;
        let mut dot = None;
        let mut before: Option<char> = None;
        for (offset, c) in candidate.char_indices() {
            let folded = fold(c, kind);
            let is_part = |c: char| kind == Kind::Path && matches!(c, '/' | '\\');
            let start = match before {
                None => PART_START,
                Some(b) if is_part(b) => PART_START,
                Some(b) if !b.is_alphanumeric() && c.is_alphanumeric() => WORD_START,
                Some(b) if c.is_uppercase() && !b.is_uppercase() => HUMP,
                Some(b) if c.is_numeric() && !b.is_numeric() => NUMBER_START,
                _ => 0,
            };
            self.places.push(Place { typed: c, folded, worth: MATCH + start, offset });
            if is_part(c) {
                self.name = self.places.len();
                dot = None;
            } else if c == '.' && self.places.len() > self.name + 1 {
                dot = Some(self.places.len() - 1); // not the one of `.gitignore`
            }
            before = Some(c);
        }
        self.extension = dot.unwrap_or(self.places.len());
        if kind == Kind::Path {
            self.places.iter_mut().skip(self.name).for_each(|place| place.worth += IN_NAME);
        }
    }

    pub(super) fn length_cost(&self) -> i32 {
        (self.places.len() / LENGTH_STEP).min(LENGTH_LIMIT) as i32
    }

    /// Align one word. Adds the byte offsets of its characters to `positions`.
    pub(super) fn align(&mut self, word: &Word, positions: Option<&mut Vec<usize>>) -> Option<Alignment> {
        self.limits(word)?;
        let mut found = self.best(word, positions)?;
        found.score += self.whole_name(word);
        Some(found)
    }

    /// Find the earliest and the latest place of each character of the word.
    fn limits(&mut self, word: &Word) -> Option<()> {
        self.first.clear();
        self.last.clear();
        let mut places = self.places.iter().enumerate();
        for (_, wanted) in &word.chars {
            self.first.push(places.find(|(_, place)| place.folded == *wanted)?.0);
        }
        let mut places = self.places.iter().enumerate().rev();
        for (_, wanted) in word.chars.iter().rev() {
            self.last.push(places.find(|(_, place)| place.folded == *wanted)?.0);
        }
        self.last.reverse();
        Some(())
    }

    /// What starting the word here is worth on top.
    fn start_worth(&self, at: usize, kind: Kind) -> i32 {
        if kind == Kind::Path && at >= self.name { WHOLE_IN_NAME } else { 0 }
    }

    fn worth(&self, at: usize, typed: char) -> i32 {
        self.places.get(at).map_or(0, |place| {
            let case = match place.typed == typed {
                true if typed.is_uppercase() => SAME_CAPITAL,
                true => SAME_CASE,
                false => 0,
            };
            place.worth + case
        })
    }

    /// Row by row over the characters of the word, each time over the places they can be at.
    fn best(&mut self, word: &Word, positions: Option<&mut Vec<usize>>) -> Option<Alignment> {
        let low = *self.first.first()?;
        let width = self.last.last()?.checked_sub(low)? + 1;
        if width.saturating_mul(word.chars.len()) > MAX_CELLS {
            return self.earliest(word, positions);
        }
        let tracing = positions.is_some();
        self.before.clear();
        self.from.clear();
        for (row, (typed, folded)) in word.chars.iter().enumerate() {
            let (first, last) = (self.first.get(row)? - low, self.last.get(row)? - low);
            // The best way to get here over a gap, and where it comes from.
            let (mut gap, mut gap_from) = (NEVER, 0);
            let begin = if row == 0 { first } else { *self.first.get(row - 1)? - low + 1 };
            // Nothing ends before `begin`. What lies after `last` is not even written down.
            self.now.clear();
            self.now.resize(begin, NEVER);
            if tracing {
                self.from.resize(row * width + begin, 0);
            }
            for at in begin..=last {
                if row > 0 {
                    gap -= GAP_MORE;
                    if let Some(i) = at.checked_sub(2)
                        && let Some(score) = self.before.get(i)
                        && score - GAP > gap
                    {
                        (gap, gap_from) = (score - GAP, i);
                    }
                }
                let worth = self.worth(low + at, *typed);
                let (score, from) = if at < first || self.places.get(low + at).is_none_or(|place| place.folded != *folded) {
                    (NEVER, 0)
                } else if row == 0 {
                    (worth + self.start_worth(low + at, word.kind), 0)
                } else {
                    let next_to = at.checked_sub(1).and_then(|i| self.before.get(i)).map_or(NEVER, |score| score + CONSECUTIVE);
                    if next_to >= gap { (next_to + worth, at.saturating_sub(1)) } else { (gap + worth, gap_from) }
                };
                self.now.push(score);
                if tracing {
                    self.from.push(from as u32);
                }
            }
            std::mem::swap(&mut self.before, &mut self.now);
        }
        // The rows were swapped after the last one. Of equal scores the earliest place wins. There is at
        // least one: each character has a place after the first place of the one before it.
        let (end, score) = self.before.iter().enumerate().fold((0, NEVER), |best, (i, score)| if *score > best.1 { (i, *score) } else { best });
        if let Some(positions) = positions {
            let mut at = end;
            for row in (0..word.chars.len()).rev() {
                positions.extend(self.places.get(low + at).map(|place| place.offset));
                if row > 0 {
                    at = *self.from.get(row * width + at)? as usize;
                }
            }
        }
        Some(Alignment { score, end: end + low })
    }

    /// The alignment that takes each character at its first place, for inputs of absurd size.
    fn earliest(&self, word: &Word, positions: Option<&mut Vec<usize>>) -> Option<Alignment> {
        let mut score = self.start_worth(*self.first.first()?, word.kind);
        let mut before: Option<usize> = None;
        for (at, (typed, _)) in self.first.iter().zip(&word.chars) {
            score += self.worth(*at, *typed);
            score += match before.map(|b| at - b - 1) {
                None => 0,
                Some(0) => CONSECUTIVE,
                Some(gap) => -GAP - GAP_MORE * (gap - 1).min(1000) as i32,
            };
            before = Some(*at);
        }
        if let Some(positions) = positions {
            positions.extend(self.first.iter().filter_map(|at| self.places.get(*at)).map(|place| place.offset));
        }
        Some(Alignment { score, end: before? })
    }

    /// Is the word, or what follows its last `/`, the name itself?
    fn whole_name(&self, word: &Word) -> i32 {
        let start = if word.kind == Kind::Path { word.chars.iter().rposition(|c| c.1 == '/').map_or(0, |i| i + 1) } else { 0 };
        let wanted = word.chars.get(start..).unwrap_or_default();
        let name = self.places.get(self.name..).unwrap_or_default();
        if wanted.is_empty() || wanted.len() > name.len() || !wanted.iter().zip(name).all(|(a, b)| a.1 == b.folded) {
            0
        } else if wanted.len() == name.len() {
            IS_NAME
        } else if self.name + wanted.len() == self.extension {
            IS_STEM
        } else {
            BEGINS_NAME
        }
    }
}
