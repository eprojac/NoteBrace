//! The search of the settings window.

use notebrace_config::pages::{Page, Row, pages};
use notebrace_engine::config::Platform;
use notebrace_meaning::{Entry, Fit, Hit, Index};

use super::types;

/// A row that was found, its page, and how well it fits.
pub type Found = (&'static Page, &'static Row, Hit);

/// Every row of this system, and the search over them.
pub struct Finder {
    pub rows: Vec<(&'static Page, &'static Row)>,
    index: Index,
    query: String,
    hits: Vec<Hit>,
}

impl Finder {
    pub fn new(platform: Platform) -> Self {
        let mut rows = Vec::new();
        let mut entries = Vec::new();
        for page in pages() {
            let kinds = if page.id == types::PAGE { types::parts() } else { &[] };
            let groups = kinds.iter().map(|p| (p.title, &p.rows)).chain(page.groups.iter().map(|g| (g.title.as_str(), &g.rows)));
            for (title, row) in groups.flat_map(|(title, rows)| rows.iter().map(move |row| (title, row))).filter(|(_, r)| r.is_for(platform)) {
                rows.push((page, row));
                entries.push(Entry {
                    title: row.title.clone(),
                    detail: row.detail.clone(),
                    place: format!("{} {title}", page.title),
                    words: row.words.split(", ").map(str::to_owned).collect(),
                });
            }
        }
        Self { rows, index: Index::new(&entries), query: String::new(), hits: Vec::new() }
    }

    /// What fits `query`, best first. True when that is something new.
    pub fn look_for(&mut self, query: &str) -> bool {
        if self.query == query {
            return false;
        }
        query.clone_into(&mut self.query);
        self.hits = self.index.search(query);
        true
    }

    /// The rows found, and how well each fits.
    pub fn found(&self, fit: Fit) -> Vec<Found> {
        self.hits.iter().filter(|h| h.fit == fit).filter_map(|h| self.rows.get(h.entry).map(|(page, row)| (*page, *row, *h))).collect()
    }
}
