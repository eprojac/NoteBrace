//! Byte sets, and the question "which bytes can a pattern start with?", answered from its NFA.

use regex_automata::nfa::thompson::{NFA, State};
use regex_automata::util::look::Look;
use regex_automata::util::primitives::StateID;

/// A set of bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct ByteSet([u64; 4]);

impl ByteSet {
    pub const EMPTY: ByteSet = ByteSet([0; 4]);
    pub const ALL: ByteSet = ByteSet([u64::MAX; 4]);

    pub fn of(bytes: &[u8]) -> ByteSet {
        let mut set = ByteSet::EMPTY;
        bytes.iter().for_each(|b| set.insert(*b));
        set
    }

    #[inline]
    pub fn contains(&self, byte: u8) -> bool {
        self.0[(byte >> 6) as usize] & (1 << (byte & 63)) != 0
    }

    pub fn insert(&mut self, byte: u8) {
        self.0[(byte >> 6) as usize] |= 1 << (byte & 63);
    }

    pub fn insert_range(&mut self, first: u8, last: u8) {
        (first..=last).for_each(|b| self.insert(b));
    }
}

/// How a match can begin.
pub(crate) struct First {
    /// The first byte of the rest of the line; every byte when the empty string matches.
    pub bytes: ByteSet,
    /// It can match where nothing is left.
    pub at_end: bool,
}

/// What a match of the NFA can start with, from `start`.
pub(crate) fn first_bytes(nfa: &NFA, start: StateID) -> First {
    let mut seen = vec![false; nfa.states().len()];
    let mut work = vec![start];
    let mut first = First { bytes: ByteSet::EMPTY, at_end: false };
    while let Some(id) = work.pop() {
        match seen.get_mut(id.as_usize()) {
            Some(flag) if !*flag => *flag = true,
            _ => continue,
        }
        match nfa.state(id) {
            State::ByteRange { trans } => first.bytes.insert_range(trans.start, trans.end),
            State::Sparse(sparse) => sparse.transitions.iter().for_each(|t| first.bytes.insert_range(t.start, t.end)),
            State::Look { look: Look::End, .. } => first.at_end = true,
            State::Look { next, .. } | State::Capture { next, .. } => work.push(*next),
            State::Union { alternates } => work.extend(alternates.iter().copied()),
            State::BinaryUnion { alt1, alt2 } => work.extend([*alt1, *alt2]),
            State::Fail => {}
            // The compiler makes no dense states. One could begin with any byte, which is always a safe answer.
            State::Match { .. } | State::Dense(_) => return First { bytes: ByteSet::ALL, at_end: true },
        }
    }
    first
}

/// A byte of a word in any language. Every byte of a non-ASCII character counts as one, which keeps
/// the lexer on character boundaries when it steps over words.
#[inline]
pub(crate) fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

#[inline]
pub(crate) fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::nfa;

    fn firsts(pattern: &str) -> String {
        let nfa = nfa(&[pattern.to_string()], false).unwrap();
        let set = first_bytes(&nfa, nfa.start_anchored()).bytes;
        (0u8..128).filter(|b| set.contains(*b)).map(char::from).collect()
    }

    #[test]
    fn first_bytes_follow_alternatives_options_and_assertions() {
        assert_eq!(firsts("ab|cd"), "ac");
        assert_eq!(firsts(r"^\bx?[0-2]"), "012x");
        assert_eq!(firsts("[^\x00-y]"), "z{|}~\x7f");
        assert_eq!(firsts("(?:a*b?)*c"), "abc", "the way round a repetition is gone once");
        assert_eq!(firsts("[a&&b]x|c"), "c", "a class without characters starts nothing");
    }

    #[test]
    fn a_pattern_that_matches_nothing_can_start_anywhere() {
        assert_eq!(firsts("a*").len(), 128);
    }

    #[test]
    fn the_end_of_the_line_is_not_a_byte() {
        assert_eq!(firsts(r"a|$"), "a");
        let nfa = nfa(&[r"\\$|$".to_string()], false).unwrap();
        assert!(first_bytes(&nfa, nfa.start_anchored()).at_end);
    }
}
