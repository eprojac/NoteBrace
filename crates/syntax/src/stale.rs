//! Which lines have to be lexed again.

use std::ops::Range;

/// Ranges of lines in order, none of them empty. Like [`GapList`](crate::gap::GapList) it is split at
/// the place of the last change: the ranges after it move together, by changing one number.
#[derive(Default)]
pub(crate) struct Stale {
    before: Vec<Range<usize>>,
    /// Last range first. `shift` is still to be added to these.
    after: Vec<Range<usize>>,
    /// Wraps around for a move towards the start.
    shift: usize,
}

impl Stale {
    /// The first line to lex again.
    pub fn first(&self) -> Option<usize> {
        self.before.first().map(|r| r.start).or_else(|| Some(self.peek()?.start))
    }

    /// Takes the first line off the list.
    pub fn drop_first(&mut self) {
        self.split_at(0);
        if let Some(first) = self.pop() {
            self.put_back(first.start + 1..first.end);
        }
    }

    /// A range of lines became `new` other ones: forgets it, and moves what comes after.
    pub fn replace(&mut self, gone: Range<usize>, new: usize) {
        self.split_at(gone.start);
        let (mut left, mut right) = (0..0, 0..0);
        while self.peek().is_some_and(|r| r.start < gone.end) {
            let Some(range) = self.pop() else { break };
            if range.start < gone.start {
                left = range.start..gone.start;
            }
            if range.end > gone.end {
                right = gone.end..range.end;
            }
        }
        self.put_back(right);
        self.shift = self.shift.wrapping_add(new).wrapping_sub(gone.len());
        self.put(left);
    }

    /// Adds lines.
    pub fn mark(&mut self, mut lines: Range<usize>) {
        if lines.is_empty() {
            return;
        }
        self.split_at(lines.start.saturating_sub(1));
        while self.peek().is_some_and(|r| r.start <= lines.end) {
            let Some(range) = self.pop() else { break };
            lines = lines.start.min(range.start)..lines.end.max(range.end);
        }
        self.put(lines);
    }

    /// Splits the list so that `before` has the ranges that end at this line or above.
    fn split_at(&mut self, line: usize) {
        while let Some(range) = self.before.pop_if(|r| r.end > line) {
            self.put_back(range);
        }
        while self.peek().is_some_and(|r| r.end <= line) {
            let Some(range) = self.pop() else { break };
            self.put(range);
        }
    }

    fn peek(&self) -> Option<Range<usize>> {
        self.after.last().map(|r| r.start.wrapping_add(self.shift)..r.end.wrapping_add(self.shift))
    }

    fn pop(&mut self) -> Option<Range<usize>> {
        let range = self.peek();
        self.after.pop();
        range
    }

    fn put(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.before.push(range);
        }
    }

    fn put_back(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.after.push(range.start.wrapping_sub(self.shift)..range.end.wrapping_sub(self.shift));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Stale;

    #[test]
    fn it_knows_the_same_lines_as_one_flag_per_line() {
        let mut seed = 3u64;
        let mut random = |limit: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % limit.max(1)
        };
        for _ in 0..200 {
            let (mut stale, mut flags) = (Stale::default(), vec![false; 60]);
            for _ in 0..60 {
                let start = random(flags.len() + 1);
                let end = start + random(6).min(flags.len() - start);
                match random(4) {
                    0 | 1 => {
                        stale.mark(start..end);
                        flags[start..end].fill(true);
                    }
                    2 => {
                        let new = random(5);
                        stale.replace(start..end, new);
                        flags.splice(start..end, vec![false; new]);
                    }
                    _ => {
                        stale.drop_first();
                        if let Some(first) = flags.iter().position(|f| *f) {
                            flags[first] = false;
                        }
                    }
                }
                assert_eq!(stale.first(), flags.iter().position(|f| *f));
            }
            for line in (0..flags.len()).filter(|i| flags[*i]) {
                assert_eq!(stale.first(), Some(line));
                stale.drop_first();
            }
            assert_eq!(stale.first(), None);
        }
    }
}
