//! A list that is quick to change in many places, one after the other.

use std::ops::Range;

/// A list with a gap. Inserting and removing costs the way from the last place to the next one, so a
/// command at ten thousand cursors walks over the list once and not ten thousand times.
pub(crate) struct GapList<T> {
    front: Vec<T>,
    /// What comes after the gap, last item first.
    back: Vec<T>,
}

impl<T: Default> GapList<T> {
    pub fn new() -> GapList<T> {
        GapList { front: Vec::new(), back: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.front.len() + self.back.len()
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        match index.checked_sub(self.front.len()) {
            None => self.front.get(index),
            Some(after) => self.back.get(self.back.len().checked_sub(after + 1)?),
        }
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        match index.checked_sub(self.front.len()) {
            None => self.front.get_mut(index),
            Some(after) => {
                let place = self.back.len().checked_sub(after + 1)?;
                self.back.get_mut(place)
            }
        }
    }

    pub fn push(&mut self, item: T) {
        self.move_gap(self.len());
        self.front.push(item);
    }

    pub fn truncate(&mut self, len: usize) {
        if len < self.len() {
            self.move_gap(len);
            self.back.clear();
        }
    }

    /// Puts `new` empty items in the place of a range.
    pub fn replace(&mut self, range: Range<usize>, new: usize) {
        if range.len() == new {
            for index in range {
                self.get_mut(index).map(std::mem::take);
            }
            return;
        }
        self.move_gap(range.end);
        self.front.truncate(range.start);
        self.front.resize_with(self.front.len() + new, T::default);
    }

    fn move_gap(&mut self, to: usize) {
        if to < self.front.len() {
            self.back.extend(self.front.drain(to..).rev());
        } else {
            let from = self.back.len().saturating_sub(to - self.front.len());
            self.front.extend(self.back.drain(from..).rev());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GapList;

    fn all(list: &GapList<u32>) -> Vec<u32> {
        assert_eq!(list.get(list.len()), None);
        (0..list.len()).map(|i| *list.get(i).unwrap()).collect()
    }

    #[test]
    fn it_behaves_like_a_plain_list_whatever_the_order_of_the_changes() {
        let (mut list, mut plain, mut seed) = (GapList::new(), Vec::new(), 7u64);
        let mut random = |limit: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % limit
        };
        for round in 1..3000u32 {
            let start = random(plain.len() + 1);
            let end = start + random(5).min(plain.len() - start);
            let new = random(5);
            match round % 5 {
                0 => {
                    list.push(round);
                    plain.push(round);
                }
                1 if round % 100 == 1 => {
                    list.truncate(start);
                    plain.truncate(start);
                }
                2 if start < plain.len() => {
                    *list.get_mut(start).unwrap() = round;
                    plain[start] = round;
                }
                _ => {
                    list.replace(start..end, new);
                    plain.splice(start..end, vec![0; new]);
                }
            }
            assert_eq!(all(&list), plain, "round {round}");
        }
        assert!(list.get(usize::MAX).is_none() && list.get_mut(usize::MAX).is_none());
    }
}
