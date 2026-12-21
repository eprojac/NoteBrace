//! Fuzzy matching for the palettes: the letters of the query, in order, anywhere in the candidate.
//!
//! The score says how good the place is: letters at the starts of words, at camelCase humps, next to
//! each other and in the right case count more, gaps count less, and short candidates win over long
//! ones. The alignment is the best one, not the first one. A query of several words matches when each
//! word matches, in any order.

mod align;
#[cfg(test)]
mod tests;

use align::{Scratch, Word};

/// How well a candidate fits a query.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Match {
    /// Higher is better. Only comparable between candidates for the same query.
    pub score: i32,
    /// Byte offsets of the matched characters in the candidate, ascending.
    pub positions: Vec<usize>,
}

/// What the candidates are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Names, captions, symbols.
    Text,
    /// Paths with `/` or `\`: the file name counts more than the folders.
    Path,
}

/// Words of a query that count. Nobody types more, but a whole text can be pasted.
const MAX_WORDS: usize = 32;
/// With fewer candidates than this, threads cost more than they save.
const WORTH_THREADS: usize = 4_000;
const MAX_THREADS: usize = 8;

/// Score a name or a caption. `None` when it does not match; an empty query matches with score 0.
pub fn score(query: &str, candidate: &str) -> Option<Match> {
    Query::new(query, Kind::Text).matched(candidate, &mut Scratch::default())
}

/// Score a path: letters in the file name count more than those in the folders, the exact file name
/// counts most. A `/` (or `\`) in the query matches the end of a folder.
pub fn score_path(query: &str, path: &str) -> Option<Match> {
    Query::new(query, Kind::Path).matched(path, &mut Scratch::default())
}

/// The best candidates for a query, best first: index and match. Equal ones keep their order, and an
/// empty query returns the first ones.
///
/// Scores as [`score_path`] does, so it serves files as well as captions and symbols: without a `/`
/// the whole candidate is the name. For captions that contain slashes there is [`rank_text`].
pub fn rank<T>(query: &str, items: &[T], key: impl Fn(&T) -> &str, limit: usize) -> Vec<(usize, Match)> {
    rank_as(Kind::Path, query, items, key, limit)
}

/// [`rank`] with the scores of [`score`]: a slash is a character like any other.
pub fn rank_text<T>(query: &str, items: &[T], key: impl Fn(&T) -> &str, limit: usize) -> Vec<(usize, Match)> {
    rank_as(Kind::Text, query, items, key, limit)
}

fn rank_as<T>(kind: Kind, query: &str, items: &[T], key: impl Fn(&T) -> &str, limit: usize) -> Vec<(usize, Match)> {
    let query = Query::new(query, kind);
    if query.words.is_empty() || limit == 0 {
        return (0..items.len().min(limit)).map(|i| (i, Match::default())).collect();
    }
    let keys: Vec<&str> = items.iter().map(key).collect();
    let mut scores = score_all(&query, &keys);
    let better = |a: &(i32, usize), b: &(i32, usize)| b.0.cmp(&a.0).then(a.1.cmp(&b.1));
    if scores.len() > limit {
        scores.select_nth_unstable_by(limit - 1, better);
        scores.truncate(limit);
    }
    scores.sort_unstable_by(better);
    // Where the letters are only matters for the ones that are shown.
    let mut scratch = Scratch::default();
    scores.into_iter().filter_map(|(_, i)| Some((i, query.matched(keys.get(i)?, &mut scratch)?))).collect()
}

/// Score and index of every candidate that matches, in no particular order.
fn score_all(query: &Query, keys: &[&str]) -> Vec<(i32, usize)> {
    let score_part = |offset: usize, part: &[&str]| -> Vec<(i32, usize)> {
        let mut scratch = Scratch::default();
        part.iter().enumerate().filter_map(|(i, key)| Some((query.score(key, &mut scratch)?, offset + i))).collect()
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(MAX_THREADS);
    if keys.len() < WORTH_THREADS || threads < 2 {
        return score_part(0, keys);
    }
    let size = keys.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let parts: Vec<_> =
            keys.chunks(size).enumerate().map(|(n, part)| (n * size, part, scope.spawn(move || score_part(n * size, part)))).collect();
        parts.into_iter().flat_map(|(offset, part, thread)| thread.join().unwrap_or_else(|_| score_part(offset, part))).collect()
    })
}

/// A query taken apart.
struct Query {
    words: Vec<Word>,
    kind: Kind,
}

impl Query {
    fn new(query: &str, kind: Kind) -> Query {
        Query { words: query.split_whitespace().take(MAX_WORDS).map(|word| Word::new(word, kind)).collect(), kind }
    }

    /// The score alone, which is what ranking needs.
    fn score(&self, candidate: &str, scratch: &mut Scratch) -> Option<i32> {
        self.run(candidate, scratch, None)
    }

    fn matched(&self, candidate: &str, scratch: &mut Scratch) -> Option<Match> {
        let mut positions = Vec::new();
        let score = self.run(candidate, scratch, Some(&mut positions))?;
        positions.sort_unstable();
        positions.dedup();
        Some(Match { score, positions })
    }

    fn run(&self, candidate: &str, scratch: &mut Scratch, mut positions: Option<&mut Vec<usize>>) -> Option<i32> {
        if self.words.is_empty() {
            return Some(0);
        }
        // Most candidates end here, so this comes before any other work.
        if !self.words.iter().all(|word| word.occurs_in(candidate)) {
            return None;
        }
        scratch.load(candidate, self.kind);
        let mut total = 0;
        let mut after = None;
        for word in &self.words {
            let found = scratch.align(word, positions.as_deref_mut())?;
            total += found.score;
            // Words in the order they were typed are a little better than words in any order.
            if after.is_some_and(|end| found.end > end) {
                total += align::IN_ORDER;
            }
            after = Some(found.end);
        }
        Some(total - scratch.length_cost())
    }
}
