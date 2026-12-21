use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::buffer::Buffer;
use crate::edit::{Edit, OffsetMap};

/// One caret or selection. `head` is the end the caret stands on.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
    /// The display column vertical moves aim for.
    #[serde(default, skip)]
    pub goal: Option<usize>,
}

impl Sel {
    pub fn caret(at: usize) -> Self {
        Self { anchor: at, head: at, goal: None }
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head, goal: None }
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn is_reversed(&self) -> bool {
        self.head < self.anchor
    }

    /// The same direction over another range.
    pub fn with_range(&self, range: Range<usize>) -> Self {
        if self.is_reversed() { Self::new(range.end, range.start) } else { Self::new(range.start, range.end) }
    }

    /// The edges belong to it.
    pub fn contains(&self, offset: usize) -> bool {
        self.start() <= offset && offset <= self.end()
    }
}

/// Every caret and selection of a view: sorted, not overlapping, never empty. One of them is the
/// newest, which the view scrolls to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Selections {
    items: Vec<Sel>,
    newest: usize,
}

impl Default for Selections {
    fn default() -> Self {
        Self::caret(0)
    }
}

impl Selections {
    pub fn caret(at: usize) -> Self {
        Self::one(Sel::caret(at))
    }

    pub fn one(sel: Sel) -> Self {
        Self { items: vec![sel], newest: 0 }
    }

    /// `items` in any order; the last one is the newest. Touching selections join. `None` when empty.
    pub fn from_vec(items: Vec<Sel>) -> Option<Self> {
        let newest = items.len().checked_sub(1)?;
        Some(Self::with_newest(items, newest))
    }

    pub fn with_newest(items: Vec<Sel>, newest: usize) -> Self {
        if items.is_empty() {
            return Self::default();
        }
        let newest = newest.min(items.len() - 1);
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| items.get(i).map_or((0, 0), |s| (s.start(), s.end())));
        let mut out: Vec<Sel> = Vec::with_capacity(items.len());
        let mut newest_out = 0;
        for i in order {
            let Some(sel) = items.get(i).copied() else { continue };
            match out.last_mut() {
                Some(last) if joins(last, &sel) => {
                    let keep = if i == newest { sel } else { *last };
                    let joined = keep.with_range(last.start()..last.end().max(sel.end()));
                    *last = Sel { goal: keep.goal, ..joined };
                }
                _ => out.push(sel),
            }
            if i == newest {
                newest_out = out.len() - 1;
            }
        }
        Self { items: out, newest: newest_out }
    }

    pub fn all(&self) -> &[Sel] {
        &self.items
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Sel> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Always false; here because `len` is.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn newest(&self) -> Sel {
        self.items.get(self.newest).copied().unwrap_or_default()
    }

    pub fn newest_index(&self) -> usize {
        self.newest
    }

    pub fn first(&self) -> Sel {
        self.items.first().copied().unwrap_or_default()
    }

    pub fn last(&self) -> Sel {
        self.items.last().copied().unwrap_or_default()
    }

    /// Whether no selection covers any text.
    pub fn all_empty(&self) -> bool {
        self.items.iter().all(Sel::is_empty)
    }

    pub fn map(&self, f: impl FnMut(&Sel) -> Sel) -> Self {
        Self::with_newest(self.items.iter().map(f).collect(), self.newest)
    }

    /// Adds `sel` as the newest.
    pub fn add(&self, sel: Sel) -> Self {
        let mut items = self.items.clone();
        items.push(sel);
        let newest = items.len() - 1;
        Self::with_newest(items, newest)
    }

    /// Where the selections are after `edits`. A caret goes after text inserted at it; a
    /// selection does not grow over text inserted at its edges.
    pub fn after(&self, edits: &[Edit]) -> Self {
        let mut to = OffsetMap::new(edits);
        self.map(|s| to.sel(s))
    }

    /// Moved back to places in `text` that are the edge of a character.
    pub fn clamp(&self, text: &Buffer) -> Self {
        self.map(|s| Sel { anchor: text.clamp(s.anchor), head: text.clamp(s.head), goal: s.goal })
    }
}

/// Selections overlap, or one is a caret touching the other.
fn joins(a: &Sel, b: &Sel) -> bool {
    b.start() < a.end() || (b.start() == a.end() && (a.is_empty() || b.is_empty())) || (a.start() == b.start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_selections_join_but_neighbours_stay_apart() {
        let s = Selections::from_vec(vec![Sel::new(0, 3), Sel::new(3, 6), Sel::new(5, 9), Sel::caret(9)]).unwrap();
        assert_eq!(s.iter().map(Sel::range).collect::<Vec<_>>(), [0..3, 3..9]);
        assert_eq!(s.newest().range(), 3..9);
    }

    #[test]
    fn the_newest_selection_keeps_its_direction_when_joined() {
        let s = Selections::from_vec(vec![Sel::new(0, 5), Sel::new(8, 3)]).unwrap();
        assert_eq!(s.all(), [Sel::new(8, 0)]);
    }

    #[test]
    fn selections_are_in_the_order_of_the_text_and_the_newest_one_is_known() {
        let s = Selections::caret(7).add(Sel::new(5, 3)).add(Sel::caret(0)).add(Sel::caret(9));
        assert_eq!(s.all(), [Sel::caret(0), Sel::new(5, 3), Sel::caret(7), Sel::caret(9)]);
        assert_eq!((s.first(), s.last(), s.len()), (Sel::caret(0), Sel::caret(9), 4));
        let s = s.add(Sel::caret(6));
        assert_eq!((s.newest(), s.newest_index()), (Sel::caret(6), 2));
        assert!(!s.all_empty() && Selections::caret(3).add(Sel::caret(4)).all_empty());
    }

    #[test]
    fn a_selection_holds_its_edges_whatever_its_direction() {
        for sel in [Sel::new(3, 6), Sel::new(6, 3)] {
            assert_eq!([2, 3, 5, 6, 7].map(|at| sel.contains(at)), [false, true, true, true, false]);
        }
        assert_eq!([2, 3, 4].map(|at| Sel::caret(3).contains(at)), [false, true, false]);
    }

    #[test]
    fn there_is_always_a_caret() {
        assert_eq!(Selections::from_vec(vec![]), None);
        for s in [Selections::default(), Selections::with_newest(vec![], 3)] {
            assert_eq!((s.all(), s.newest(), s.is_empty()), (&[Sel::caret(0)][..], Sel::caret(0), false));
        }
    }

    #[test]
    fn selections_from_another_text_move_to_characters_of_this_one() {
        let s = Selections::caret(2).add(Sel { anchor: 99, head: 5, goal: Some(8) });
        assert_eq!(s.clamp(&Buffer::new("a\u{e9}\u{540d}x")).all(), [Sel::caret(1), Sel { anchor: 7, head: 3, goal: Some(8) }]);
    }

    #[test]
    fn carets_follow_typing_and_selections_do_not_grow() {
        let s = Selections::from_vec(vec![Sel::caret(2), Sel::new(4, 6)]).unwrap();
        let after = s.after(&[Edit::insert(2, "ab"), Edit::insert(4, "c"), Edit::insert(6, "d")]);
        assert_eq!(after.all(), [Sel::caret(4), Sel::new(7, 9)]);
    }

    #[test]
    fn selections_swallowed_by_a_deletion_become_one_caret() {
        let s = Selections::from_vec(vec![Sel::new(2, 4), Sel::caret(5)]).unwrap();
        assert_eq!(s.after(&[Edit::delete(1..8)]).all(), [Sel::caret(1)]);
    }
}
