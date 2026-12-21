//! How a window is split into groups of tabs.

use serde::{Deserialize, Serialize};

use crate::view::ViewId;

/// Groups placed on a grid. `cells[i]` is group `i`: `[left, top, right, bottom]` as indices into
/// the grid lines `columns` and `rows`, which run from 0 to 1.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layout {
    pub columns: Vec<f32>,
    pub rows: Vec<f32>,
    pub cells: Vec<[usize; 4]>,
}

impl Default for Layout {
    fn default() -> Self {
        Self::columns(1)
    }
}

fn even(n: usize) -> Vec<f32> {
    (0..=n).map(|i| i as f32 / n as f32).collect()
}

impl Layout {
    pub fn columns(n: usize) -> Self {
        let n = n.max(1);
        Self { columns: even(n), rows: even(1), cells: (0..n).map(|i| [i, 0, i + 1, 1]).collect() }
    }
    pub fn rows(n: usize) -> Self {
        let n = n.max(1);
        Self { columns: even(1), rows: even(n), cells: (0..n).map(|i| [0, i, 1, i + 1]).collect() }
    }
    pub fn grid(across: usize, down: usize) -> Self {
        let cells = (0..down).flat_map(|r| (0..across).map(move |c| [c, r, c + 1, r + 1])).collect();
        Self { columns: even(across), rows: even(down), cells }
    }
    /// The named layouts of `view.panes`.
    pub fn named(kind: &str) -> Option<Self> {
        Some(match kind {
            "one" => Self::columns(1),
            "two-beside" => Self::columns(2),
            "three-beside" => Self::columns(3),
            "four-beside" => Self::columns(4),
            "two-stacked" => Self::rows(2),
            "three-stacked" => Self::rows(3),
            "two-by-two" => Self::grid(2, 2),
            _ => return None,
        })
    }
    /// The layout New Group makes: one more column, or a wider grid from five on.
    pub fn with_groups(n: usize) -> Self {
        match n {
            0..=4 => Self::columns(n),
            5 | 6 => Self::grid(3, 2).cut(n),
            7 | 8 => Self::grid(4, 2).cut(n),
            _ => Self::grid(3, 3),
        }
    }
    /// Where line `i` between the columns, or between the rows, runs: from which line across it to
    /// which. It does not cross a group that takes up both sides of it.
    pub fn runs(&self, columns: bool, i: usize) -> Vec<(usize, usize)> {
        let (along, across) = if columns { (0, 1) } else { (1, 0) };
        let edge = |k: usize| self.cells.iter().any(|c| (c[along] == i || c[along + 2] == i) && (c[across]..c[across + 2]).contains(&k));
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for k in (0..if columns { self.rows.len() } else { self.columns.len() }).filter(|k| edge(*k)) {
            match runs.last_mut() {
                Some(last) if last.1 == k => last.1 = k + 1,
                _ => runs.push((k, k + 1)),
            }
        }
        runs
    }

    /// Only the first `n` cells, the last of them as wide as what is left of its row.
    fn cut(mut self, n: usize) -> Self {
        self.cells.truncate(n);
        let right = self.columns.len() - 1;
        self.cells.iter_mut().skip(n - 1).for_each(|last| last[2] = right);
        self
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    /// A layout read from a file, when it makes sense.
    pub fn checked(self) -> Option<Self> {
        let lines = |v: &[f32]| v.len() >= 2 && v.iter().all(|x| x.is_finite()) && v.is_sorted_by(|a, b| a < b);
        let cell = |c: &[usize; 4]| c[0] < c[2] && c[1] < c[3] && c[2] < self.columns.len() && c[3] < self.rows.len();
        (lines(&self.columns) && lines(&self.rows) && !self.is_empty() && self.cells.iter().all(cell)).then_some(self)
    }
}

/// One pane: its tabs and which of them show.
#[derive(Clone, Default, Debug)]
pub struct Group {
    pub tabs: Vec<ViewId>,
    /// Tabs shown side by side. The active one is always among them; empty only without tabs.
    pub shown: Vec<ViewId>,
    pub active: Option<ViewId>,
    /// Most recently active first.
    pub recent: Vec<ViewId>,
    /// Going through the recent tabs with the key held down: the order from before, and where in it.
    pub walk: Option<(Vec<ViewId>, usize)>,
}

impl Group {
    pub fn activate(&mut self, id: ViewId) {
        self.active = Some(id);
        if !self.shown.contains(&id) {
            self.shown = vec![id];
        }
        self.touch(id);
    }
    pub fn touch(&mut self, id: ViewId) {
        self.recent.retain(|v| *v != id);
        self.recent.insert(0, id);
    }
    /// The next tab in order of last use, or the one before. The order stays as it was until
    /// [`Self::end_walk`].
    pub fn walk(&mut self, forward: bool) -> Option<ViewId> {
        let (order, at) = self.walk.take().unwrap_or_else(|| {
            // Tabs nobody went to yet, as after a start, come last.
            let rest = self.tabs.iter().filter(|v| !self.recent.contains(v));
            (self.recent.iter().chain(rest).copied().collect(), 0)
        });
        let n = order.len();
        let at = (at + if forward { 1 } else { n.saturating_sub(1) }).checked_rem(n)?;
        let id = order.get(at).copied();
        self.walk = Some((order, at));
        id
    }
    /// The tab shown is the one that was looked for.
    pub fn end_walk(&mut self) {
        if let (Some((order, _)), Some(id)) = (self.walk.take(), self.active) {
            self.recent = order;
            self.touch(id);
        }
    }
    /// Adds `id` to the tabs shown side by side, or takes it away.
    pub fn toggle_shown(&mut self, id: ViewId) {
        if self.shown.contains(&id) && self.shown.len() > 1 {
            self.shown.retain(|v| *v != id);
            if self.active == Some(id) {
                self.active = self.shown.last().copied();
            }
        } else if !self.shown.contains(&id) {
            self.shown.push(id);
            let tabs = &self.tabs;
            self.shown.sort_by_key(|v| tabs.iter().position(|t| t == v));
            self.active = Some(id);
            self.touch(id);
        }
    }
    /// Takes `id` out. The most recent tab left becomes active.
    pub fn remove(&mut self, id: ViewId) {
        let at = self.tabs.iter().position(|v| *v == id);
        self.tabs.retain(|v| *v != id);
        self.shown.retain(|v| *v != id);
        self.recent.retain(|v| *v != id);
        self.walk = None;
        if self.active == Some(id) {
            let next = self
                .shown
                .last()
                .or(self.recent.first())
                .copied()
                .or_else(|| at.and_then(|i| self.tabs.get(i.min(self.tabs.len().saturating_sub(1))).copied()));
            self.active = None;
            if let Some(next) = next {
                self.activate(next);
            }
        }
    }
}
