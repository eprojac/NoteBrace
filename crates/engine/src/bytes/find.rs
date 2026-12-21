//! Find in a tab that shows bytes.

use std::ops::Range;
use std::time::Duration;

use notebrace_bytes::search::{Needle, all, looks_like_bytes, parse_bytes, seek};
use serde_json::{Value, json};

use super::{Search, Seeking, Shown};
use crate::find::{FindState, MARKED};
use crate::request::Panel;
use crate::session::Session;
use crate::view::{Reveal, ViewId};

/// How long a key waits for a match before the search goes on in the background.
const AT_ONCE: Duration = Duration::from_millis(60);
/// Selected bytes that are taken into the field at most.
const TAKEN: u64 = 64;

impl FindState {
    /// Whether what is typed stands for bytes: as the user chose, or else by its looks.
    pub fn means_bytes(&self) -> bool {
        self.as_bytes.unwrap_or_else(|| looks_like_bytes(&self.pattern))
    }

    /// Takes what is typed for the other of the two. Back at what it looks like, its looks decide again.
    pub(crate) fn switch_bytes(&mut self) {
        let on = !self.means_bytes();
        self.as_bytes = (on != looks_like_bytes(&self.pattern)).then_some(on);
    }

    fn needle(&mut self) -> Option<Needle> {
        self.error = None;
        if self.pattern.is_empty() {
            return None;
        }
        let needle = if self.means_bytes() {
            parse_bytes(&self.pattern).ok_or_else(|| "Bytes are written as de ad be ef.".to_owned()).and_then(|b| Needle::bytes(&b))
        } else {
            Needle::text(&self.pattern, self.options.case_sensitive)
        };
        needle.map_err(|e| self.error = Some(e)).ok()
    }
}

impl super::Bytes {
    /// The matches to mark between two offsets.
    pub fn found_in(&self, range: Range<u64>) -> &[Range<u64>] {
        let found = &self.search.found;
        let from = found.partition_point(|m| m.end <= range.start);
        let to = found.partition_point(|m| m.start < range.end).max(from);
        found.get(from..to).unwrap_or_default()
    }

    /// Every match that was counted.
    pub fn found(&self) -> &[Range<u64>] {
        &self.search.found
    }

    /// Whether matches are still being counted.
    pub fn is_counting(&self) -> bool {
        self.search.counting.is_some()
    }

    /// How far a search for the next match is, from 0 to 1, while it goes on.
    pub fn sought(&self) -> Option<f32> {
        self.search.seeking.as_ref().map(|s| (s.job.bytes_read() as f32 / self.len().max(1) as f32).min(1.0))
    }
}

impl Session {
    /// [`Session::refresh_found`] for bytes: counts the matches in the background while a find panel
    /// is open.
    pub(crate) fn refresh_found_bytes(&mut self, id: ViewId) {
        let wanted = matches!(self.panel, Some(Panel::Find | Panel::Replace | Panel::Live)) && self.find.highlight;
        if !wanted {
            if let Some((_, bytes)) = self.bytes_mut(id)
                && bytes.search.needle.is_some()
            {
                bytes.search = Search { seeking: bytes.search.seeking.take(), last: bytes.search.last.take(), ..Search::default() };
            }
            return;
        }
        if self.bytes(id).is_some_and(|(_, b)| b.search.needle.is_none() && !b.is_empty()) {
            let needle = self.find.needle();
            let wake = self.wake.clone();
            if let (Some(needle), Some((_, bytes))) = (needle, self.bytes_mut(id)) {
                bytes.search.found.clear();
                bytes.search.counting = Some(all(bytes.source.clone(), needle.clone(), MARKED, wake));
                bytes.search.needle = Some(needle);
            }
        }
        if let Some((_, bytes)) = self.bytes_mut(id)
            && let Some(job) = &mut bytes.search.counting
        {
            bytes.search.found.extend(std::iter::from_fn(|| job.take()).flatten());
            bytes.search.counting.take_if(|job| job.is_done());
        }
    }

    /// [`Session::find_changed`] for bytes. `go` looks for the first match from where typing began.
    pub(crate) fn find_changed_in_bytes(&mut self, id: ViewId, go: bool) {
        let hidden = self.hides_bytes(id);
        let backwards = self.find.backwards && self.panel == Some(Panel::Live);
        let Some((view, bytes)) = self.bytes_mut(id) else { return };
        // Someone may have gone elsewhere while the panel was open.
        let here = view.selected(bytes.len()).piece(0);
        let own = bytes.search.last.as_ref() == Some(&here);
        let origin = bytes.search.origin.filter(|_| own).unwrap_or(here.start);
        bytes.search = Search { origin: Some(origin), last: bytes.search.last.take(), ..Search::default() };
        if hidden {
            return;
        }
        let needle = self.find.needle();
        self.refresh_found_bytes(id);
        if !go || !self.find.highlight {
            return;
        }
        match needle {
            Some(needle) => self.seek_bytes(id, needle, origin..origin, !backwards, true),
            None => self.select_bytes(id, origin, origin, false, Some(Reveal::Nearest)),
        }
    }

    /// A find panel opened: typing starts to search from here.
    pub(crate) fn find_from_here(&mut self, id: ViewId) {
        let take = self.settings().find_starts_with_selection && !self.hides_bytes(id);
        let Some((view, bytes)) = self.bytes_mut(id) else { return };
        let head = view.selected(bytes.len()).start;
        bytes.search.origin = Some(head);
        let several = !view.is_caret() && !view.rect && view.shown.has_rows() && view.selected(bytes.len()).len() <= TAKEN;
        // What was found last is selected too, and is in the field as it was typed.
        let found = bytes.search.last.as_ref().is_some_and(|m| *m == view.selected(bytes.len()).piece(0));
        if take && several && !found {
            let _ = self.find_these_bytes(id);
        }
    }

    /// Looks for the selected bytes from now on.
    pub(super) fn find_these_bytes(&mut self, id: ViewId) -> Result<(), String> {
        let (view, bytes) = self.bytes(id).ok_or("this tab shows no bytes")?;
        let selected = view.selected(bytes.len());
        if selected.len() > TAKEN || selected.count > 1 {
            return Err(format!("Select up to {TAKEN} bytes to look for them."));
        }
        let digits: Vec<String> = bytes.source.bytes(selected.piece(0)).iter().map(|b| format!("{b:02x}")).collect();
        // One byte alone would look like text.
        self.find.pattern = if let [one] = digits.as_slice() { format!("0x{one}") } else { digits.join(" ") };
        self.find.as_bytes = None;
        self.find_changed(false);
        Ok(())
    }

    /// Goes to the next or previous match. When finding it takes long, the search goes on in the
    /// background.
    pub(super) fn find_in_bytes(&mut self, id: ViewId, forward: bool, stay: bool) -> Result<Value, String> {
        let quick = self.panel == Some(Panel::Live);
        let forward = forward != (self.find.backwards && quick);
        let needle = self.find.needle().ok_or_else(|| self.find.error.clone().unwrap_or_else(|| "nothing to find yet".into()))?;
        self.find.remember();
        let (view, bytes) = self.bytes(id).ok_or("this tab shows no bytes")?;
        let here = view.selected(bytes.len()).piece(0);
        let at_match = bytes.search.last.as_ref() == Some(&here);
        // Typing has found it already: Enter stays there.
        if !(quick && stay && at_match) {
            // A match that starts right at the caret counts, unless it is the one found last.
            let from = if at_match { here } else { view.head..view.head };
            self.seek_bytes(id, needle, from, forward, false);
        }
        if quick && stay {
            self.close_panel();
        }
        let last = self.bytes(id).and_then(|(_, b)| b.search.last.clone());
        Ok(last.map_or(Value::Null, |m| json!({"start": m.start, "end": m.end})))
    }

    fn seek_bytes(&mut self, id: ViewId, needle: Needle, from: Range<u64>, forward: bool, typing: bool) {
        let (wake, wrap) = (self.wake.clone(), self.find.wrap);
        let Some((_, bytes)) = self.bytes_mut(id) else { return };
        let mut job = seek(bytes.source.clone(), needle, from, forward, wrap, wake);
        let first = job.wait(AT_ONCE);
        let seeking = Seeking { view: id, forward, typing, job };
        match first {
            Some(sought) => self.take_sought(&seeking, sought),
            None => bytes.search.seeking = Some(seeking),
        }
    }

    fn take_sought(&mut self, by: &Seeking, sought: super::Sought) {
        let id = by.view;
        let Some((view, bytes)) = self.bytes_mut(id) else { return };
        let Some(range) = sought.range else {
            let origin = bytes.search.origin;
            match origin.filter(|_| by.typing) {
                Some(at) => self.select_bytes(id, at, at, false, Some(Reveal::Nearest)),
                None => self.complain("No match"),
            }
            return;
        };
        let far = view.head.abs_diff(range.start) > 10 * view.width;
        bytes.search.last = Some(range.clone());
        if !view.shown.has_rows() {
            view.shown = Shown::Hex;
        }
        if far && !by.typing && self.active_view() == Some(id) {
            self.note_jump();
        }
        self.select_bytes(id, range.start, range.end - 1, false, Some(Reveal::Centre));
        if sought.wrapped && !by.typing {
            self.say(if by.forward { "Found from the top" } else { "Found from the end" });
        }
    }

    /// Stops a search for the next match. False when there is none.
    pub(crate) fn stop_seeking(&mut self, id: ViewId) -> bool {
        self.bytes_mut(id).is_some_and(|(_, b)| b.search.seeking.take().is_some())
    }

    /// Escape in Find While Typing: back to where it began, unless the caret went elsewhere since.
    pub(crate) fn find_back_in_bytes(&mut self, id: ViewId) {
        let Some((view, bytes)) = self.bytes_mut(id) else { return };
        let here = view.selected(bytes.len()).piece(0);
        let origin = bytes.search.origin.take().filter(|_| bytes.search.last.as_ref() == Some(&here));
        bytes.search.seeking = None;
        if let Some(at) = origin {
            self.select_bytes(id, at, at, false, Some(Reveal::Nearest));
        }
    }

    /// Picks up what searches found in the background, and files that turned out to be other versions.
    /// True when something looks different.
    pub(crate) fn tick_bytes(&mut self) -> bool {
        let mut found = Vec::new();
        let mut stale = Vec::new();
        for doc in self.docs.values_mut() {
            let Some(bytes) = &mut doc.bytes else { continue };
            if bytes.source.has_changed() {
                stale.push(doc.id);
            }
            let sought = bytes.search.seeking.as_mut().and_then(|s| s.job.take());
            let over = bytes.search.seeking.take_if(|s| sought.is_some() || s.job.is_done());
            found.extend(over.zip(sought));
        }
        let changed = !found.is_empty();
        for (seeking, sought) in found {
            self.take_sought(&seeking, sought);
        }
        stale.into_iter().fold(changed, |changed, doc| self.follow_bytes(doc) || changed)
    }

    /// What is looked for is different: the matches are counted again.
    pub(crate) fn forget_found_bytes(&mut self) {
        for bytes in self.docs.values_mut().filter_map(|d| d.bytes.as_mut()) {
            bytes.search.needle = None;
            bytes.search.counting = None;
            bytes.search.found.clear();
        }
    }

    /// Whether a search for the next match goes on in the background.
    pub(crate) fn is_seeking(&self) -> bool {
        self.docs.values().any(|d| d.bytes.as_ref().is_some_and(|b| b.search.seeking.is_some()))
    }

    /// [`Session::match_position`] for bytes.
    pub(crate) fn match_among_bytes(&self, id: ViewId) -> Option<(Option<usize>, usize)> {
        let (view, bytes) = self.bytes(id)?;
        let here = view.selected(bytes.len()).piece(0);
        let found = &bytes.search.found;
        Some((found.binary_search_by_key(&(here.start, here.end), |m| (m.start, m.end)).ok().map(|i| i + 1), found.len()))
    }
}
