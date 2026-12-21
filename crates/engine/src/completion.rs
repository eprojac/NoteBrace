//! Suggestions while typing: words in open texts, definitions in the project, snippets.

use std::collections::{HashMap, HashSet};

use notebrace_config::settings::SuggestionOrder;
use notebrace_search::fuzzy;
use notebrace_syntax::SymbolKind;
use notebrace_text::{Buffer, is_word_char};

use crate::holes::Look;
use crate::view::ViewId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    Word,
    Symbol(SymbolKind),
    Snippet,
    Tag,
}

impl ItemKind {
    /// The letter beside the suggestion.
    pub fn letter(self) -> char {
        match self {
            Self::Word => 'w',
            Self::Symbol(kind) => kind.letter(),
            Self::Snippet => 's',
            Self::Tag => '<',
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Symbol(kind) => kind.label(),
            Self::Snippet => "snippet",
            Self::Tag => "tag",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    pub detail: String,
    /// The body when it is a snippet.
    pub snippet: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Shown {
    pub item: Item,
    /// Bytes of the label that match what was typed.
    pub positions: Vec<usize>,
}

/// The open list.
#[derive(Clone, Debug)]
pub struct Completion {
    pub view: ViewId,
    /// Where the word being completed starts, at the newest caret.
    pub start: usize,
    pub typed: String,
    pub shown: Vec<Shown>,
    pub selected: usize,
    /// Asked for with a key, so it stays with nothing typed.
    pub manual: bool,
    /// Someone went through the list with the keys.
    pub moved: bool,
    /// What was typed is a word as it is: in use elsewhere in the text, or one of the language's.
    pub whole: bool,
    pool: Vec<Item>,
    /// Words too short to suggest.
    short: HashSet<String>,
}

/// Rows the list keeps.
const SHOWN: usize = 120;
/// Text read around the caret for words.
const WINDOW: usize = 600_000;

impl Completion {
    pub fn new(view: ViewId, start: usize, typed: String, pool: Vec<Item>, manual: bool) -> Option<Self> {
        Self::with_short(view, start, typed, pool, HashSet::new(), manual)
    }

    /// `short` are words that are known but not worth suggesting.
    pub fn with_short(view: ViewId, start: usize, typed: String, pool: Vec<Item>, short: HashSet<String>, manual: bool) -> Option<Self> {
        let (shown, moved, whole) = (Vec::new(), false, false);
        let mut this = Self { view, start, typed: String::new(), shown, selected: 0, manual, moved, whole, pool, short };
        this.filter(typed).then_some(this)
    }

    /// Whether Enter means the suggestion and not a new line: it was picked or asked for, or it goes on from
    /// what was typed, and that is not a word yet.
    pub fn is_meant(&self) -> bool {
        let goes_on = |item: &Item| item.snippet.is_none() && item.label != self.typed && item.label.starts_with(&self.typed);
        self.moved || self.manual || (!self.whole && self.typed.chars().nth(1).is_some() && self.current().is_some_and(goes_on))
    }

    /// Narrows the open list to what is typed now. `order` says when the entries may change places.
    pub fn narrow(&mut self, typed: String, order: SuggestionOrder) -> bool {
        let before = std::mem::take(&mut self.shown);
        let marked = before.get(self.selected).map(|s| s.item.clone());
        if !self.filter(typed) {
            return false;
        }
        let good = |item: &Item| item.label.starts_with(&self.typed) && !self.shown.iter().any(|s| s.item.label == self.typed);
        let keep = match order {
            SuggestionOrder::BestFirst => false,
            SuggestionOrder::Settled => marked.as_ref().is_some_and(good),
            SuggestionOrder::Fixed => true,
        };
        if keep {
            let place = |s: &Shown| before.iter().position(|b| b.item == s.item).unwrap_or(usize::MAX);
            self.shown.sort_by_cached_key(place);
            self.selected = marked.and_then(|m| self.shown.iter().position(|s| s.item == m)).unwrap_or(0);
        }
        true
    }

    /// Lists what fits `typed`, the best first. False when nothing is left to suggest.
    pub fn filter(&mut self, typed: String) -> bool {
        self.typed = typed;
        self.selected = 0;
        self.moved = false;
        self.whole = self.short.contains(&self.typed) || self.pool.iter().any(|item| item.label == self.typed);
        let mut ranked: Vec<(i32, usize, Vec<usize>)> = self
            .pool
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let m = fuzzy::score(&self.typed, &item.label)?;
                let same_start = item.label.starts_with(&self.typed) as i32 * 40;
                let kind = match item.kind {
                    ItemKind::Snippet if item.label == self.typed => 60,
                    // The word as it is comes before longer ones.
                    _ if item.label == self.typed => 50,
                    ItemKind::Symbol(_) | ItemKind::Tag => 12,
                    ItemKind::Snippet => 4,
                    ItemKind::Word => 0,
                };
                // The pool is in order of nearness: what is close to the caret wins a tie.
                Some((m.score + same_start + kind - (i.min(400) / 20) as i32, i, m.positions))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        ranked.truncate(SHOWN);
        self.shown = ranked.into_iter().filter_map(|(_, i, positions)| Some(Shown { item: self.pool.get(i)?.clone(), positions })).collect();
        // Nothing is left to suggest once the word stands there.
        self.shown.iter().any(|s| s.item.label != self.typed || s.item.snippet.is_some())
    }

    pub fn current(&self) -> Option<&Item> {
        self.shown.get(self.selected).map(|s| &s.item)
    }

    pub fn step(&mut self, by: isize) {
        let n = self.shown.len().max(1) as isize;
        self.selected = (self.selected as isize + by).rem_euclid(n) as usize;
        self.moved = true;
    }

    /// Ten further, or to the end.
    pub fn page(&mut self, down: bool) {
        self.moved = true;
        self.selected = if down { (self.selected + 10).min(self.shown.len().saturating_sub(1)) } else { self.selected.saturating_sub(10) };
    }
}

/// The shortest word worth suggesting.
pub const SHORTEST: usize = 3;

/// Distinct words of `buffer` near `at`, nearest first. Words being typed at `carets`, which are in
/// order, are left out.
/// `hidden` says where secrets are that nobody should be offered.
pub fn words_near(buffer: &Buffer, at: usize, carets: &[usize], limit: usize, hidden: Option<&Look>) -> Vec<String> {
    let (mut from, to) = (buffer.clamp(at.saturating_sub(WINDOW)), buffer.clamp(at.saturating_add(WINDOW).min(buffer.len())));
    if hidden.is_some() {
        // A secret is known by what stands before it on its line.
        from = from.min(buffer.line_start(buffer.line_of(from)).max(from.saturating_sub(WINDOW)));
        from = buffer.clamp(from);
    }
    let text = buffer.slice_cow(from..to);
    let text = if let Some(look) = hidden { look.blanked(&text).into() } else { text };
    let mut best: HashMap<&str, usize> = HashMap::new();
    let mut start: Option<usize> = None;
    let mut take = |a: usize, b: usize| {
        let word = text.get(a..b).unwrap_or_default();
        let typed = carets.get(carets.partition_point(|c| *c < from + a)).is_some_and(|c| *c <= from + b);
        if word.len() > 80 || word.starts_with(|c: char| c.is_ascii_digit()) || typed {
            return;
        }
        let distance = (from + a).abs_diff(at);
        best.entry(word).and_modify(|d| *d = (*d).min(distance)).or_insert(distance);
    };
    for (i, c) in text.char_indices() {
        if is_word_char(c) || c == '$' {
            start.get_or_insert(i);
        } else if let Some(a) = start.take() {
            take(a, i);
        }
    }
    if let Some(a) = start {
        take(a, text.len());
    }
    let mut words: Vec<(&str, usize)> = best.into_iter().collect();
    words.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(b.0)));
    words.into_iter().take(limit).map(|(w, _)| w.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(label: &str) -> Item {
        Item { label: label.into(), kind: ItemKind::Word, detail: String::new(), snippet: None }
    }

    #[test]
    fn words_come_nearest_first_without_the_one_being_typed() {
        let b = Buffer::new("alpha beta gamma alp beta");
        assert_eq!(words_near(&b, 20, &[20], 10, None), ["beta", "gamma", "alpha"]);
        // Neither is it when it is typed at another caret too, but it is a word where nobody types.
        let b = Buffer::new("cou\ncou\ncounter");
        assert_eq!(words_near(&b, 3, &[3, 7], 10, None), ["counter"]);
        assert_eq!(words_near(&b, 3, &[3], 10, None), ["cou", "counter"]);
    }

    #[test]
    fn a_word_that_stands_there_is_not_replaced_by_a_longer_one() {
        let list = |typed: &str| Completion::new(ViewId(1), 0, typed.into(), vec![word("foobar"), word("foo")], false);
        let c = list("foo").unwrap();
        assert_eq!((c.current().unwrap().label.as_str(), c.whole, c.is_meant()), ("foo", true, false));
        let mut c = list("fo").unwrap();
        assert!(!c.whole && c.is_meant());
        assert!(c.filter("foob".into()) && c.is_meant());
        assert!(!c.filter("foobar".into()));
        // One letter, and letters from the middle of a word, are no reason to take Enter away.
        assert!(!list("f").unwrap().is_meant());
        let mut c = list("bar").unwrap();
        assert!(!c.is_meant());
        c.step(1);
        assert!(c.is_meant());
    }

    #[test]
    fn entries_keep_their_places_as_the_settings_say() {
        let pool = || vec![word("preset"), word("press"), word("pres_x"), word("prestige")];
        let labels = |c: &Completion| c.shown.iter().map(|s| s.item.label.clone()).collect::<Vec<_>>();
        let first = |order: SuggestionOrder, typed: &str| {
            let mut c = Completion::new(ViewId(1), 0, "pre".into(), pool(), false).unwrap();
            let all = labels(&c);
            assert!(c.narrow(typed.into(), order));
            let now = labels(&c);
            let kept = now.windows(2).all(|w| all.iter().position(|a| *a == w[0]) < all.iter().position(|a| *a == w[1]));
            (kept, c.current().unwrap().label.clone())
        };
        assert!(first(SuggestionOrder::Fixed, "pres").0 && first(SuggestionOrder::Settled, "pres").0);
        // The marked word does not fit any more.
        assert_eq!(first(SuggestionOrder::Settled, "prest").1, "prestige");
    }

    #[test]
    fn the_list_narrows_while_typing_and_closes_when_nothing_fits() {
        let mut c = Completion::new(ViewId(1), 0, "re".into(), vec![word("render_row"), word("request"), word("other")], false).unwrap();
        assert_eq!(c.shown.len(), 2);
        assert!(c.filter("req".into()));
        assert_eq!(c.current().unwrap().label, "request");
        assert!(!c.filter("reqz".into()));
    }
}
