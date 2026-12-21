//! Finding things in a text of any size. The finder works on one string, and making one of a text of
//! hundreds of megabytes takes longer than searching it. So a large text is searched in pieces, by all
//! cores at once, with the same result as if it had been searched in one go.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use notebrace_search::find::{Finder, Limits, Pieces, Stop};
use notebrace_text::{Buffer, Edit};

use crate::many;

/// Up to this length a text is one string, which is kept until the text changes.
const SMALL: usize = 4 << 20;
const PIECE: usize = 1 << 20;
/// A piece may be this much longer than it should be, to end where a line does.
const LARGEST: usize = 64 << 20;
/// What is added around a piece for the tests that look at the next character.
const AROUND: usize = 8;
/// Pieces searched at once, at most.
const WAVE: usize = 64;

pub struct Seeker<'a> {
    buffer: &'a Buffer,
    finder: &'a Finder,
    how: How,
    piece: usize,
}

enum How {
    Whole(Arc<str>),
    /// No match is longer than this.
    Overlap(usize),
    Lines,
}

/// One thing found: a place, or a place and its new text.
trait Hit: Send {
    fn range(&self) -> &Range<usize>;
    fn shift(&mut self, by: usize);
}

impl Hit for Range<usize> {
    fn range(&self) -> &Range<usize> {
        self
    }
    fn shift(&mut self, by: usize) {
        *self = self.start + by..self.end + by;
    }
}

impl Hit for Edit {
    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn shift(&mut self, by: usize) {
        self.range.shift(by);
    }
}

type Hits<T> = (Vec<T>, Option<Stop>);

impl<'a> Seeker<'a> {
    pub fn new(buffer: &'a Buffer, finder: &'a Finder) -> Self {
        Self::in_pieces(buffer, finder, PIECE, SMALL)
    }

    fn in_pieces(buffer: &'a Buffer, finder: &'a Finder, piece: usize, small: usize) -> Self {
        let how = match finder.pieces() {
            _ if buffer.len() <= small => How::Whole(buffer.text()),
            Pieces::Overlap(reach) if reach <= piece => How::Overlap(reach),
            Pieces::Lines if lines_fit(buffer) => How::Lines,
            _ => How::Whole(buffer.text()),
        };
        Self { buffer, finder, how, piece }
    }

    /// Calls `visit` with each match in `range`, until it returns false. `wanted` is how many it takes at
    /// most. Returns why the search ended early.
    pub fn each(&self, range: Range<usize>, wanted: usize, mut visit: impl FnMut(Range<usize>) -> bool) -> Option<Stop> {
        self.run(
            range,
            wanted,
            &|finder, text, part, limits| {
                let found = finder.search(text, part, limits);
                (found.ranges, found.stopped)
            },
            &mut visit,
        )
    }

    /// The matches in `range`, the first `limit` of them.
    pub fn all(&self, range: Range<usize>, limit: usize) -> (Vec<Range<usize>>, Option<Stop>) {
        let mut out = Vec::new();
        let stop = self.each(range, limit, |m| {
            out.push(m);
            out.len() < limit
        });
        (out, stop)
    }

    /// The edits that replace every match in `range`, or why that cannot be done.
    pub fn replacements(&self, range: Range<usize>, replacement: &str) -> Result<Vec<Edit>, String> {
        let mut out: Vec<Edit> = Vec::new();
        let stop = self.run(
            range,
            usize::MAX,
            &|finder, text, part, limits| match finder.replacements(text, part, replacement, limits) {
                Ok(made) => (made.into_iter().map(|(range, new)| Edit::replace(range, new)).collect(), None),
                Err(_) => (Vec::new(), Some(Stop::TooSlow)),
            },
            &mut |e| {
                out.push(e);
                true
            },
        );
        match stop.and_then(Stop::problem) {
            Some(problem) => Err(problem.into()),
            None => Ok(out),
        }
    }

    /// Like [`Finder::next`].
    pub fn next(&self, from: usize, wrap: bool) -> Option<Range<usize>> {
        if let How::Whole(text) = &self.how {
            return self.finder.next(text, from, wrap);
        }
        let mut from = from.min(self.buffer.len());
        while self.buffer.clamp(from) != from {
            from += 1;
        }
        let (mut here, mut found) = (None, None);
        self.each(from..self.buffer.len(), 2, |m| {
            let slot = if m == (from..from) { &mut here } else { &mut found };
            *slot = Some(m);
            found.is_none()
        });
        if found.is_some() || !wrap {
            return found;
        }
        let first = self.all(0..self.buffer.len(), 1).0.pop();
        first.filter(|m| m.start < from).or(here)
    }

    /// Like [`Finder::prev`].
    pub fn prev(&self, before: usize, wrap: bool) -> Option<Range<usize>> {
        if let How::Whole(text) = &self.how {
            return self.finder.prev(text, before, wrap);
        }
        let before = self.buffer.clamp(before);
        let mut here = false;
        let best = self.last(before, &mut |m| {
            here |= *m == (before..before);
            m.end <= before && *m != (before..before)
        });
        if best.is_some() || !wrap {
            return best;
        }
        self.last(self.buffer.len(), &mut |_| true).filter(|m| *m != (before..before)).or(here.then_some(before..before))
    }

    /// Whether `range` is what the search finds at its start.
    pub fn is_match(&self, range: &Range<usize>) -> bool {
        if range.is_empty() {
            self.all(range.clone(), 1).0.first() == Some(range)
        } else {
            self.all(range.start..self.buffer.len(), 1).0.first() == Some(range)
        }
    }

    /// The text that replaces `found`, which is a match.
    pub fn expand(&self, found: &Range<usize>, replacement: &str) -> String {
        let (text, from) = self.around(found, self.buffer.len());
        self.finder.expand(&text, &(found.start - from..found.end - from), replacement)
    }

    /// The text a search in `part` reads, and where it starts. `to` is where the whole search ends.
    fn around(&self, part: &Range<usize>, to: usize) -> (std::borrow::Cow<'_, str>, usize) {
        let b = self.buffer;
        let (from, end) = match &self.how {
            How::Whole(text) => return (text.as_ref().into(), 0),
            How::Overlap(reach) => (b.clamp(part.start.saturating_sub(AROUND)), part.end + reach + AROUND),
            // A piece that ends where a line starts does not need that line.
            How::Lines if part.end < to => (b.line_start(b.line_of(part.start)), b.line_end_full(b.line_of(part.end.max(part.start + 1) - 1))),
            How::Lines => (b.line_start(b.line_of(part.start)), b.line_end_full(b.line_of(part.end))),
        };
        (b.slice_cow(from..end.min(b.len())), from)
    }

    /// Where to cut `range`.
    fn cuts(&self, range: &Range<usize>) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut at = range.start;
        loop {
            let far = at + self.piece;
            let end = match &self.how {
                How::Whole(_) => range.end,
                How::Overlap(_) => self.buffer.clamp(far).max(at + 1),
                How::Lines => self.buffer.line_end_full(self.buffer.line_of(far)),
            };
            if end >= range.end {
                out.push(at..range.end);
                return out;
            }
            out.push(at..end);
            at = end;
        }
    }

    /// Searches one piece: the matches that start in it. `start` is where the search begins, which may be
    /// before the piece.
    fn search<T: Hit>(&self, part: &Range<usize>, start: usize, to: usize, run: &Run<'_, T>, limits: &Limits<'_>) -> Hits<T> {
        let (text, from) = self.around(&(start..part.end), to);
        let end = match &self.how {
            How::Overlap(reach) => (part.end + reach).min(to),
            _ => part.end,
        };
        let finder = if matches!(self.how, How::Whole(_)) { None } else { Some(self.finder.clone()) };
        let (mut hits, mut stop) = run(finder.as_ref().unwrap_or(self.finder), &text, start - from..end - from, limits);
        hits.iter_mut().for_each(|h| h.shift(from));
        if start < part.start {
            hits.retain(|h| h.range().start >= part.start);
        }
        // What starts at the end of a piece is the next one's, and everything before it has been found.
        while part.end < to && hits.pop_if(|h| h.range().start >= part.end).is_some() {
            stop = stop.filter(|s| *s != Stop::Limit);
        }
        (hits, stop)
    }

    fn run<T: Hit>(&self, range: Range<usize>, wanted: usize, run: &Run<'_, T>, visit: &mut dyn FnMut(T) -> bool) -> Option<Stop> {
        let until = Instant::now() + Limits::default().time;
        let cuts = self.cuts(&range);
        let search = |part: &Range<usize>, wanted: usize| {
            let left = until.saturating_duration_since(Instant::now());
            // Nothing is too slow before it has begun.
            let limits = Limits { matches: wanted, time: left.max(Duration::from_millis(1)), cancel: None };
            self.search(part, part.start, range.end, run, &limits)
        };
        // Where the last match ended.
        let mut done = range.start;
        let (mut at, mut wave) = (0, 1);
        while let Some(parts) = cuts.get(at..cuts.len().min(at + wave)).filter(|p| !p.is_empty()) {
            let found = many::map(parts.len(), |i| parts.get(i).map(|part| search(part, wanted)));
            for (part, found) in parts.iter().zip(found) {
                let Some((mut hits, mut stop)) = found else { continue };
                if hits.first().is_some_and(|h| h.range().start < done) {
                    // The last match of the piece before reaches into this one, and the search goes on behind it.
                    (hits, stop) = if done < part.end { search(&(done..part.end), wanted) } else { Default::default() };
                }
                for hit in hits {
                    done = hit.range().end;
                    if !visit(hit) {
                        return None;
                    }
                }
                // A search that reached the limit has given all that were wanted.
                if stop.is_some() {
                    return stop;
                }
            }
            at += parts.len();
            wave = (wave * 8).min(WAVE);
        }
        None
    }

    /// The last match that starts at or before `limit` and is `good`.
    fn last(&self, limit: usize, good: &mut dyn FnMut(&Range<usize>) -> bool) -> Option<Range<usize>> {
        let cuts = self.cuts(&(0..self.buffer.len()));
        let mut end = cuts.partition_point(|c| c.start <= limit);
        let mut wave = 1;
        while end > 0 {
            let parts = cuts.get(end.saturating_sub(wave)..end).unwrap_or_default();
            let found = many::map(parts.len(), |i| {
                let Some(part) = parts.get(i) else { return Vec::new() };
                let run = |finder: &Finder, text: &str, part: Range<usize>, limits: &Limits<'_>| (finder.search(text, part, limits).ranges, None);
                self.search(part, self.joint(part.start), self.buffer.len(), &run, &Limits::default()).0
            });
            for hits in found.into_iter().rev() {
                if let Some(hit) = hits.into_iter().rev().find(|m| good(m)) {
                    return Some(hit);
                }
            }
            end -= parts.len();
            wave = (wave * 8).min(WAVE);
        }
        None
    }

    /// A place at or before `at` from which a search finds the same matches as one from the top. With `aa`
    /// in a row of letters it matters where that starts; after enough text without a match it does not.
    fn joint(&self, at: usize) -> usize {
        let How::Overlap(reach) = &self.how else { return at };
        // One character cannot overlap itself.
        if at == 0 || self.finder.pattern().chars().nth(1).is_none() {
            return at;
        }
        let mut back = reach * 8;
        loop {
            let start = self.buffer.clamp(at.saturating_sub(back));
            // How far a match found by another search could reach.
            let mut free = if start == 0 { 0 } else { start + reach };
            let (text, from) = self.around(&(start..at), self.buffer.len());
            let mut best = (start == 0).then_some(0);
            for m in self.finder.search(&text, start - from..text.len(), &Limits::default()).ranges {
                let m = m.start + from..m.end + from;
                if m.start >= at {
                    break;
                }
                if m.start >= free {
                    best = Some(m.start);
                }
                free = m.end + reach;
            }
            if at >= free {
                return at;
            }
            if let Some(best) = best {
                return best;
            }
            back *= 16;
        }
    }
}

type Run<'r, T> = dyn Fn(&Finder, &str, Range<usize>, &Limits<'_>) -> Hits<T> + Sync + 'r;

/// Whether the text can be cut at the ends of lines.
fn lines_fit(buffer: &Buffer) -> bool {
    (0..buffer.len() / LARGEST + 1).all(|i| buffer.line_len(buffer.line_of(i * LARGEST)) < LARGEST)
}

#[cfg(test)]
mod tests {
    use notebrace_search::find::Options;

    use super::*;

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % sides
        }
    }

    #[test]
    fn pieces_give_what_the_whole_text_gives() {
        let words = ["a", "aa", "ab", "aba", " ", "  ", "\n", "\n\n", "é", "É", "x1", "_", "-", "ba", "αβ"];
        let plain = ["a", "aa", "aaa", "aba", "abab", "é", "\n", "a\na", " ", "  ", "ba a", "zz", "x1", "αβ"];
        let regex = [
            "a+", "^", "$", "^a", "b$", r"\bab\b", "a.*b", "(a)(b)?", r"(?<=a)b", r"a(?!b)", r"\w+", "^$", "a|ab", r"\s", r"\Aa", "[^b]+", r"a\Kb",
            r"(a)\1",
        ];
        let mut dice = Dice(11);
        let (mut cut, mut whole) = (0, 0);
        for round in 0..1500 {
            let text: String = (0..dice.roll(140)).map(|_| words[dice.roll(if round % 3 == 0 { 4 } else { words.len() })]).collect();
            let is_regex = dice.roll(2) == 0;
            let pattern = if is_regex { regex[dice.roll(regex.len())] } else { plain[dice.roll(plain.len())] };
            let options = Options { regex: is_regex, case_sensitive: dice.roll(2) == 0, whole_word: dice.roll(3) == 0, preserve_case: false };
            let finder = Finder::new(pattern, &options).unwrap();
            let buffer = Buffer::new(&text);
            let reach = if let Pieces::Overlap(reach) = finder.pieces() { reach } else { 1 };
            let seek = Seeker::in_pieces(&buffer, &finder, reach.max(1 + dice.roll(40)), 0);
            if matches!(seek.how, How::Whole(_)) {
                whole += 1
            } else {
                cut += 1
            }
            let what = format!("{pattern:?} {options:?} in {text:?}");
            let any = |dice: &mut Dice| buffer.clamp(dice.roll(text.len() + 1));
            let (a, b) = (any(&mut dice), any(&mut dice));
            for range in [0..text.len(), a.min(b)..a.max(b)] {
                let all = finder.find_in(&text, range.clone());
                assert_eq!(seek.all(range.clone(), usize::MAX).0, all, "{range:?} {what}");
                let some = dice.roll(5);
                assert_eq!(seek.all(range.clone(), some).0, all[..some.min(all.len())], "{range:?} {what}");
                let edits: Vec<_> = finder.replacements(&text, range.clone(), "<$0$1>", &Limits::default()).unwrap();
                let edits: Vec<_> = edits.into_iter().map(|(range, new)| Edit::replace(range, new)).collect();
                assert_eq!(seek.replacements(range.clone(), "<$0$1>").unwrap(), edits, "{range:?} {what}");
                for m in all.iter().take(5) {
                    assert_eq!(seek.expand(m, "<$0$1>"), finder.expand(&text, m, "<$0$1>"), "{m:?} {what}");
                }
            }
            for wrap in [false, true] {
                // Also from inside of a character.
                for at in [a, b, 0, text.len(), dice.roll(text.len() + 1)] {
                    assert_eq!(seek.next(at, wrap), finder.next(&text, at, wrap), "next from {at}, {wrap}, {what}");
                    assert_eq!(seek.prev(at, wrap), finder.prev(&text, at, wrap), "prev from {at}, {wrap}, {what}");
                }
            }
            for m in [a.min(b)..a.max(b), a..a].into_iter().chain(finder.find_all(&text)) {
                let is = if m.is_empty() {
                    finder.find_in(&text, m.clone()).contains(&m)
                } else {
                    finder.next(&text, m.start, false).as_ref() == Some(&m)
                };
                assert_eq!(seek.is_match(&m), is, "{m:?} {what}");
            }
        }
        assert!(cut > 1000 && whole > 50, "{cut} {whole}");
    }

    #[test]
    fn a_large_text_is_not_made_one_string_for_a_plain_search() {
        let buffer = Buffer::new(&"some text, all the same, ".repeat(SMALL / 20));
        let finder = |pattern: &str, regex| Finder::new(pattern, &Options { regex, ..Options::default() }).unwrap();
        let (plain, bounded, open) = (finder("text", false), finder("^some", true), finder("[^x]+", true));
        assert!(matches!(Seeker::new(&buffer, &plain).how, How::Overlap(16)));
        assert!(matches!(Seeker::new(&buffer, &bounded).how, How::Lines));
        assert!(matches!(Seeker::new(&buffer, &open).how, How::Whole(_)));
        let small = Buffer::new("text");
        assert!(matches!(Seeker::new(&small, &plain).how, How::Whole(_)));
    }
}
