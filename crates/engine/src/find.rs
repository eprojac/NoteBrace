//! What is searched for, and finding it in a text.

use std::ops::Range;

use notebrace_search::find::{Finder, Options, Stop};
use notebrace_text::{Edit, EditKind, Sel, Selections, word_at};

use crate::jumps::Spot;
use crate::request::Panel;
use crate::seek::Seeker;
use crate::session::{After, Session};
use crate::view::{Reveal, View, ViewId};

#[derive(Clone, Debug)]
pub struct FindState {
    pub pattern: String,
    pub replacement: String,
    /// Find as you type goes up instead of down.
    pub backwards: bool,
    /// Where Find in Files looks.
    pub filter: String,
    pub options: Options,
    /// Among bytes: what is typed is bytes or text, as the user chose. `None` goes by its looks.
    pub as_bytes: Option<bool>,
    pub wrap: bool,
    pub in_selection: bool,
    /// Mark every match, and go to the first while typing.
    pub highlight: bool,
    /// Lines around each match in the results of Find in Files.
    pub context: bool,
    /// What is wrong with the pattern.
    pub error: Option<String>,
    /// The pattern is fine but takes too long on the text in front, so not every match is known.
    pub slow: Option<String>,
    pub patterns: Vec<String>,
    pub replacements: Vec<String>,
    pub filters: Vec<String>,
    /// Where the search starts: where the caret was when the panel opened, or went since.
    pub origin: Option<(ViewId, Selections, f64)>,
    /// Where Escape goes back to while typing finds: the selections and the row from when the panel
    /// opened.
    pub back: Option<(ViewId, Selections, f64)>,
    /// The same as a place to jump back to, until the search has gone far from it.
    pub start: Option<Spot>,
    /// What a search selected last, with the revision of the text.
    pub last: Option<(ViewId, Range<usize>, u64)>,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            replacement: String::new(),
            backwards: false,
            filter: String::new(),
            options: Options::default(),
            as_bytes: None,
            wrap: true,
            in_selection: false,
            highlight: true,
            context: true,
            error: None,
            slow: None,
            patterns: Vec::new(),
            replacements: Vec::new(),
            filters: Vec::new(),
            origin: None,
            back: None,
            start: None,
            last: None,
        }
    }
}

/// Puts `text` first in a list of earlier entries.
fn keep(list: &mut Vec<String>, text: &str) {
    if !text.is_empty() {
        list.retain(|t| t != text);
        list.insert(0, text.to_owned());
        list.truncate(50);
    }
}

/// Matches marked at most.
pub const MARKED: usize = 100_000;
/// Matches Find All selects at most. Every one of them is a caret that follows each key.
pub const SELECTED: usize = 1_000_000;

impl FindState {
    pub fn finder(&mut self) -> Option<Finder> {
        self.error = None;
        if self.pattern.is_empty() {
            return None;
        }
        match Finder::new(&self.pattern, &self.options) {
            Ok(finder) => Some(finder),
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    /// What to find, or why that cannot be looked for.
    fn wanted(&mut self) -> Result<Finder, String> {
        self.finder().ok_or_else(|| self.error.clone().unwrap_or_else(|| "nothing to find yet".into()))
    }

    pub fn remember(&mut self) {
        keep(&mut self.patterns, &self.pattern);
        keep(&mut self.replacements, &self.replacement);
        keep(&mut self.filters, &self.filter);
    }

    /// Searches for exactly `text` from now on.
    pub fn look_for(&mut self, text: &str) {
        self.pattern = if self.options.regex { notebrace_search::find::escape(text) } else { text.to_owned() };
    }
}

impl Session {
    /// The part of the text Find looks at, when it is limited.
    fn area(&self, id: ViewId) -> Option<Vec<Range<usize>>> {
        self.view(id).map(|v| v.find_area.clone()).filter(|a| self.find.in_selection && !a.is_empty())
    }

    /// The matches in the text of `view`, inside the area when one is set, the first `limit` of them. The
    /// second part says why some may be missing.
    fn matches(&mut self, id: ViewId, limit: usize) -> (Vec<Range<usize>>, Option<String>) {
        let Some(finder) = self.find.finder() else { return Default::default() };
        let Some(doc) = self.doc_of(id) else { return Default::default() };
        let seek = Seeker::new(&doc.buffer, &finder);
        let mut all = Vec::new();
        for part in self.area(id).unwrap_or_else(|| std::iter::once(0..doc.buffer.len()).collect()) {
            let (mut found, stopped) = seek.all(part, limit - all.len());
            all.append(&mut found);
            if let Some(why) = stopped.and_then(Stop::problem) {
                return (all, Some(why.into()));
            }
            if all.len() >= limit {
                break;
            }
        }
        (all, None)
    }

    /// What the field `at` of the panel held before, the last first, without what is hidden now.
    pub fn earlier(&self, at: usize) -> Vec<String> {
        let f = &self.find;
        let list = match at {
            0 => &f.patterns,
            1 => &f.replacements,
            _ => &f.filters,
        };
        list.iter().filter(|text| self.veiled(text) == **text).cloned().collect()
    }

    /// The matches to mark in `shown`, a part of the text of `view` that is on screen. In a text with
    /// more of them than are kept, those are looked for now.
    pub fn marks(&self, id: ViewId, shown: Range<usize>) -> Vec<Range<usize>> {
        if !matches!(self.panel, Some(Panel::Find | Panel::Replace | Panel::Live)) {
            return self.vim_marks(id, shown);
        }
        let Some((view, doc)) = self.pair(id).filter(|_| self.find.highlight) else { return Vec::new() };
        let found = &view.found;
        let from = found.partition_point(|r| r.end < shown.start);
        let to = found.partition_point(|r| r.start <= shown.end).max(from);
        let known = found.get(from..to).unwrap_or_default().to_vec();
        if found.len() < MARKED || to < found.len() || self.area(id).is_some() {
            return known;
        }
        let Ok(finder) = Finder::new(&self.find.pattern, &self.find.options) else { return known };
        let last = found.last().map_or(0, |m| m.end);
        let b = &doc.buffer;
        let start = b.line_start(b.line_of(shown.start)).max(shown.start.saturating_sub(4096)).max(last);
        Seeker::new(b, &finder).all(b.clamp(start)..shown.end.max(start), 10_000).0.into_iter().chain(known).collect()
    }

    /// Marks the matches in the text of `view` while a find panel is open.
    pub fn refresh_found(&mut self, id: ViewId) {
        if self.shows_bytes(id) {
            return self.refresh_found_bytes(id);
        }
        let wanted = matches!(self.panel, Some(Panel::Find | Panel::Replace | Panel::Live));
        let Some((view, doc)) = self.pair(id) else { return };
        if !wanted {
            return self.change_view(id, View::forget_found);
        }
        let rev = doc.buffer.rev();
        if view.found_rev == rev {
            return;
        }
        let (found, slow) = self.matches(id, MARKED);
        self.find.slow = slow;
        self.change_view(id, |v| (v.found, v.found_rev) = (found, rev));
    }

    /// The pattern or an option is different: marks again and, while typing, goes to the first match.
    pub fn find_changed(&mut self, go: bool) {
        for v in self.views.values_mut() {
            v.found_rev = u64::MAX;
        }
        self.forget_found_bytes();
        let Some(id) = self.active_view() else { return };
        if self.panel == Some(Panel::Files) {
            self.find.finder();
            return;
        }
        if self.shows_bytes(id) {
            return self.find_changed_in_bytes(id, go);
        }
        self.refresh_found(id);
        if !go || !self.find.highlight {
            return;
        }
        // Someone may have gone elsewhere in the text while the panel was open.
        let Some(view) = self.view(id) else { return };
        let own = self.find.last.as_ref().is_some_and(|(v, r, _)| *v == id && *r == view.sels.newest().range());
        let here = (id, view.sels.clone(), view.scroll_row);
        let known = self.find.origin.clone().filter(|o| o.0 == id && (own || o.1 == here.1));
        let (_, sels, scroll) = known.unwrap_or_else(|| {
            (self.find.origin, self.find.back) = (Some(here.clone()), Some(here.clone()));
            here
        });
        let backwards = self.find.backwards && self.panel == Some(Panel::Live);
        match self.find.finder().and_then(|f| self.next_match(id, &f, sels.newest().start(), !backwards)) {
            Some(range) => self.show_found(id, range),
            None => self.change_view(id, |v| (v.sels, v.scroll_row) = (sels, scroll)),
        }
    }

    /// Selects a match. Going far is a jump to come back from, once for a search.
    fn show_found(&mut self, id: ViewId, range: Range<usize>) {
        let searching = self.panel.is_some_and(|p| p != Panel::Output);
        let start = if searching { self.find.start.take() } else { self.here() };
        self.show_range(id, range.clone());
        let Some((view, doc)) = self.pair(id) else { return };
        let line = |at| doc.buffer.line_of(doc.buffer.clamp(at));
        let far = |s: &Spot| s.doc != doc.id || line(s.offset).abs_diff(line(view.sels.newest().head)) > 10;
        let (far, rev) = (start.as_ref().is_some_and(far), doc.buffer.rev());
        self.find.last = Some((id, range, rev));
        match start {
            Some(start) if far => self.jumps.push(start),
            start if searching => self.find.start = start,
            _ => {}
        }
    }

    /// The match after `from`, or before it. An empty one right there counts only when there is no other.
    fn next_match(&self, id: ViewId, finder: &Finder, from: usize, forward: bool) -> Option<Range<usize>> {
        let doc = self.doc_of(id)?;
        let seek = Seeker::new(&doc.buffer, finder);
        let wrap = self.find.wrap;
        if let Some(area) = self.area(id) {
            let all: Vec<Range<usize>> = area.into_iter().flat_map(|r| seek.all(r, usize::MAX).0).collect();
            let mut others = all.iter().filter(|m| **m != (from..from));
            return if forward {
                others.find(|m| m.start >= from).or_else(|| all.first().filter(|_| wrap)).cloned()
            } else {
                others.rfind(|m| m.end <= from).or_else(|| all.last().filter(|_| wrap)).cloned()
            };
        }
        if forward { seek.next(from, wrap) } else { seek.prev(from, wrap) }
    }

    /// Selects the next or previous match. The error says why there is none.
    pub fn find_step(&mut self, id: ViewId, forward: bool) -> Result<Range<usize>, String> {
        let finder = self.find.wanted()?;
        let at = self.view(id).map(|v| v.sels.newest()).unwrap_or_default();
        let from = if forward { at.end() } else { at.start() };
        let found = self.next_match(id, &finder, from, forward).ok_or("no match")?;
        self.find.remember();
        let wrapped = if forward { found.start < from } else { found.start > from };
        if wrapped {
            self.say(if forward { "Found from the top" } else { "Found from the end" });
        }
        self.show_found(id, found.clone());
        self.find.origin = self.view(id).map(|v| (id, v.sels.clone(), v.scroll_row));
        Ok(found)
    }

    /// Where the selected match is among all of them, counted from one, and how many there are.
    pub fn match_position(&self, id: ViewId) -> (Option<usize>, usize) {
        if let Some(found) = self.match_among_bytes(id) {
            return found;
        }
        let Some(view) = self.view(id) else { return (None, 0) };
        let range = view.sels.newest().range();
        (view.found.binary_search_by_key(&(range.start, range.end), |m| (m.start, m.end)).ok().map(|i| i + 1), view.found.len())
    }

    /// Replaces the selected match and goes on to the next one.
    pub fn replace_step(&mut self, id: ViewId) -> Result<bool, String> {
        let finder = self.find.wanted()?;
        let (view, doc) = self.pair(id).ok_or("no file is open")?;
        let sel = view.sels.newest().range();
        let seek = Seeker::new(&doc.buffer, &finder);
        // `^` matches wherever the caret is in a first column: only the place Find went to counts.
        let went = !sel.is_empty() || self.find.last == Some((id, sel.clone(), doc.buffer.rev()));
        let is_match = went && seek.is_match(&sel);
        if is_match {
            let new = seek.expand(&sel, &self.find.replacement);
            let end = sel.start + new.len();
            // The caret after the new text, so the search goes on behind it.
            self.edit(id, vec![Edit::replace(sel, new)], After::To(Selections::caret(end)), EditKind::Other);
        }
        let found = self.find_step(id, true);
        if !is_match {
            found?;
        }
        Ok(is_match)
    }

    /// Replaces every match. Returns how many there were.
    pub fn replace_all(&mut self, id: ViewId) -> Result<usize, String> {
        let finder = self.find.wanted()?;
        let area = self.area(id);
        let (view, doc) = self.pair(id).ok_or("no file is open")?;
        let seek = Seeker::new(&doc.buffer, &finder);
        let mut edits: Vec<Edit> = Vec::new();
        for part in area.unwrap_or_else(|| std::iter::once(0..doc.buffer.len()).collect()) {
            // All of them or none: half of a text replaced is worse than a slow pattern.
            edits.append(&mut seek.replacements(part, &self.find.replacement)?);
        }
        let count = edits.len();
        let sels = view.sels.after(&notebrace_text::normalise(edits.clone()));
        self.find.remember();
        self.edit(id, edits, After::To(sels), EditKind::Other);
        self.change_view(id, |v| v.reveal = None);
        Ok(count)
    }

    /// Selects every match.
    pub fn find_all(&mut self, id: ViewId) -> Result<usize, String> {
        let (matches, slow) = self.matches(id, SELECTED + 1);
        if let Some(e) = self.find.error.clone().or(slow) {
            return Err(e);
        }
        if matches.len() > SELECTED {
            return Err("there are over a million matches, too many to select".into());
        }
        let count = matches.len();
        let sels = Selections::from_vec(matches.into_iter().map(|m| Sel::new(m.start, m.end)).collect()).ok_or("no match")?;
        self.find.remember();
        self.set_sels(id, sels, Some(Reveal::Nearest));
        self.change_view(id, View::open_folds_at_carets);
        Ok(count)
    }

    /// The selected text, or the word at the caret: `(text, from a word)`.
    pub fn text_to_find(&self, id: ViewId) -> Option<(String, bool)> {
        let (view, doc) = self.pair(id)?;
        let sel = view.sels.newest();
        let word = if sel.is_empty() { word_at(&doc.buffer, sel.head, &doc.settings.word_breaks) } else { sel.range() };
        // The field would show what is hidden in the text.
        if self.is_hidden(id, &word) {
            return None;
        }
        if !sel.is_empty() {
            return Some((doc.buffer.slice(word), false));
        }
        let text = doc.buffer.slice(word);
        (!text.trim().is_empty()).then_some((text, true))
    }

    pub fn open_panel(&mut self, panel: Panel) {
        let already = self.panel.is_some_and(|p| p != Panel::Output);
        let looking = self.panel == Some(Panel::Live) && self.panel_focused;
        self.panel = Some(panel);
        if panel == Panel::Output {
            return;
        }
        if !already {
            self.find.start = self.here();
        }
        let front = self.active_view();
        if let Some(id) = front.filter(|v| self.shows_bytes(*v)) {
            self.find_from_here(id);
        } else if let Some(id) = front
            && let Some((view, doc)) = self.pair(id)
        {
            let sel = view.sels.newest();
            let text = doc.buffer.slice(sel.range());
            let several = text.contains('\n');
            let (take, limit) =
                (doc.settings.find_starts_with_selection && !sel.is_empty() && !several, doc.settings.find_inside_selected_lines && several);
            self.find.origin = Some((id, view.sels.clone(), view.scroll_row));
            let found = self.find.last.as_ref().is_some_and(|(v, r, _)| *v == id && *r == sel.range());
            // Asking for it once more goes on with the same search.
            if !(looking && found && self.find.back.as_ref().is_some_and(|b| b.0 == id)) {
                self.find.back = self.find.origin.clone();
                self.find.last = None;
            }
            // The field would show what is hidden in the text.
            if take && !self.is_hidden(id, &sel.range()) {
                self.find.look_for(&text);
            }
            if limit && panel != Panel::Files {
                self.limit_find(true);
            }
        }
        self.find_changed(false);
        self.ask(crate::Request::FocusPanel);
    }

    /// Limits Find to what is selected now, or lifts the limit.
    pub fn limit_find(&mut self, on: bool) {
        self.find.in_selection = on;
        if let Some(id) = self.active_view() {
            self.change_view(id, |v| v.find_area = v.sels.iter().filter(|s| on && !s.is_empty()).map(Sel::range).collect());
        }
        self.find_changed(false);
    }

    /// Closes the panel with Escape. What was found while typing was only looked at: the caret goes
    /// back, unless it went somewhere else since.
    pub fn cancel_panel(&mut self) {
        if let Some(id) = self.active_view().filter(|v| self.shows_bytes(*v)) {
            self.stop_seeking(id);
            if self.panel == Some(Panel::Live) {
                self.find_back_in_bytes(id);
            }
        }
        let back = self.find.back.take().filter(|_| self.panel == Some(Panel::Live));
        let found = self.find.last.as_ref().map(|(v, r, _)| (*v, r.clone()));
        self.close_panel();
        if let Some((id, sels, row)) = back
            && self.active_view() == Some(id)
            && let Some((view, doc)) = self.pair_mut(id)
            && found == Some((id, view.sels.newest().range()))
        {
            view.sels = sels.clamp(&doc.buffer);
            view.scroll_row = row;
            view.reveal = None;
        }
    }

    pub fn close_panel(&mut self) -> bool {
        let was = self.panel.take();
        self.panel_focused = false;
        if was.is_some() {
            self.find.in_selection = false;
            self.find.back = None;
            self.find.slow = None;
            for v in self.views.values_mut() {
                v.forget_found();
                v.find_area.clear();
            }
            self.ask(crate::Request::FocusEditor);
        }
        was.is_some()
    }
}
