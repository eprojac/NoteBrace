use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::buffer::Buffer;
use crate::edit::Edit;
use crate::selection::Selections;

/// What kind of change a step is. Typing and deleting in a run share one undo step.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum EditKind {
    Type,
    DeleteLeft,
    DeleteRight,
    /// Never joins another step.
    Other,
}

/// A pause this long starts a new step.
const PAUSE: Duration = Duration::from_millis(1500);
/// Steps kept per document.
const LIMIT: usize = 20_000;

/// One thing Undo takes back.
#[derive(Clone, Debug)]
pub struct Step {
    /// `(edits, their inverse)`, in the order they were made.
    pub changes: Vec<(Vec<Edit>, Vec<Edit>)>,
    pub before: Selections,
    pub after: Selections,
    pub kind: EditKind,
    at: Instant,
    /// The last typed character was a space, so a letter starts a new step.
    ended_word: bool,
    id: u64,
}

/// A [`Step`] as it is kept between runs.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptStep {
    changes: Vec<(Vec<Edit>, Vec<Edit>)>,
    before: Selections,
    after: Selections,
    kind: EditKind,
}

impl KeptStep {
    /// About how many bytes it takes.
    fn size(step: &Step) -> usize {
        let edits = |list: &[Edit]| list.iter().map(|e| e.text.len() + 40).sum::<usize>();
        step.changes.iter().map(|(a, b)| edits(a) + edits(b)).sum::<usize>() + (step.before.all().len() + step.after.all().len()) * 40
    }

    fn of(step: &Step) -> Self {
        Self { changes: step.changes.clone(), before: step.before.clone(), after: step.after.clone(), kind: step.kind }
    }

    fn step(self, id: u64) -> Step {
        Step { changes: self.changes, before: self.before, after: self.after, kind: self.kind, at: Instant::now(), ended_word: false, id }
    }
}

/// The last steps of a [`History`], to go on with after a restart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KeptHistory {
    undo: Vec<KeptStep>,
    /// The one to redo first comes last.
    redo: Vec<KeptStep>,
    /// After how many steps the text was as saved.
    saved: Option<usize>,
}

/// Goes from one end of a step to the other: makes its changes in `b`. False when they, or the selections at
/// either end, do not belong to the text.
fn replay<'a>(b: &mut Buffer, from: &Selections, changes: impl Iterator<Item = &'a Vec<Edit>>, to: &Selections) -> bool {
    let stand = |b: &Buffer, sels: &Selections| sels.iter().all(|s| s.end() <= b.len());
    if !stand(b, from) {
        return false;
    }
    for edits in changes {
        if !fits(b, edits) {
            return false;
        }
        b.apply(edits);
    }
    stand(b, to)
}

/// `edits` can be made in `b`.
fn fits(b: &Buffer, edits: &[Edit]) -> bool {
    let mut from = 0;
    edits.iter().all(|e| {
        let ok = e.range.start >= from && e.range.start <= e.range.end && e.range.end <= b.len();
        from = e.range.end;
        ok && b.clamp(e.range.start) == e.range.start && b.clamp(e.range.end) == e.range.end
    })
}

/// Undo and redo of one document.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// How many old steps were given up because there were too many.
    gone: usize,
    next_id: u64,
    /// The id of the step on top when the text was saved; `None` once that state is lost.
    saved: Option<u64>,
    /// Something other than typing happened since the last step.
    sealed: bool,
}

impl History {
    pub fn new() -> Self {
        Self { saved: Some(0), ..Self::default() }
    }

    fn top(&self) -> u64 {
        self.undo.last().map_or(0, |s| s.id)
    }

    /// The current text is what the file holds.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.top());
        self.sealed = true;
    }

    /// The file no longer holds any state in this history.
    pub fn forget_saved(&mut self) {
        self.saved = None;
    }

    pub fn is_saved(&self) -> bool {
        self.saved == Some(self.top())
    }

    /// Ends the run of typing: the next edit is a step of its own.
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many steps led here, also those that are too old to be undone.
    pub fn undo_depth(&self) -> usize {
        self.gone + self.undo.len()
    }

    /// Adds a change that belongs to the last one: Undo takes back both.
    pub fn extend_last(&mut self, edits: Vec<Edit>, inverse: Vec<Edit>, after: Selections) {
        if let Some(last) = self.undo.last_mut() {
            last.changes.push((edits, inverse));
            last.after = after;
        }
    }

    pub fn record(&mut self, edits: Vec<Edit>, inverse: Vec<Edit>, before: Selections, after: Selections, kind: EditKind) {
        // Ids are not used twice, so a saved state among these steps is never found again.
        self.redo.clear();
        let now = Instant::now();
        let starts_word = kind == EditKind::Type && edits.iter().any(|e| e.text.chars().any(|c| !c.is_whitespace()));
        // White space put elsewhere, such as at the start of the line, ends no word.
        let at_caret = |e: &Edit| before.iter().any(|s| s.range() == e.range);
        let ended_word = kind == EditKind::Type && edits.iter().all(|e| e.text.chars().all(char::is_whitespace) && at_caret(e));
        let is_saved = self.is_saved();
        if let Some(last) = self.undo.last_mut()
            && !self.sealed
            && !is_saved
            && kind != EditKind::Other
            && last.kind == kind
            && now.duration_since(last.at) < PAUSE
            && !(last.ended_word && starts_word)
            && last.after == before
        {
            last.changes.push((edits, inverse));
            last.after = after;
            last.at = now;
            last.ended_word = ended_word;
            return;
        }
        self.sealed = false;
        self.next_id += 1;
        self.undo.push(Step { changes: vec![(edits, inverse)], before, after, kind, at: now, ended_word, id: self.next_id });
        if self.undo.len() > LIMIT {
            let first = self.undo.remove(0);
            self.gone += 1;
            // What was below the first step cannot be reached any more; what it led to is the start now.
            self.saved = match self.saved {
                Some(0) => None,
                Some(id) if id == first.id => Some(0),
                saved => saved,
            };
        }
    }

    /// The newest steps, as many as fit in `room` bytes.
    pub fn keep(&self, room: usize) -> KeptHistory {
        let mut left = room;
        let mut newest = |steps: &[Step]| {
            let count = steps
                .iter()
                .rev()
                .take_while(|s| {
                    let size = KeptStep::size(s);
                    let fits = size <= left;
                    left = left.saturating_sub(size);
                    fits
                })
                .count();
            steps.len() - count
        };
        let (undo, redo) = (newest(&self.undo), newest(&self.redo));
        let place = |id: u64| match id {
            0 => Some(0),
            id => self
                .undo
                .iter()
                .position(|s| s.id == id)
                .map(|i| i + 1)
                .or_else(|| self.redo.iter().rev().position(|s| s.id == id).map(|i| self.undo.len() + i + 1)),
        };
        let last = self.undo.len() + self.redo.len() - redo;
        KeptHistory {
            saved: self.saved.and_then(place).filter(|at| (undo..=last).contains(at)).map(|at| at - undo),
            undo: self.undo[undo..].iter().map(KeptStep::of).collect(),
            redo: self.redo[redo..].iter().map(KeptStep::of).collect(),
        }
    }

    /// The history [`Self::keep`] wrote down, for a document that holds `text` again. `None` when its
    /// steps do not belong to this text.
    pub fn back(kept: KeptHistory, text: &Buffer) -> Option<Self> {
        let (mut past, mut future) = (text.clone(), text.clone());
        let undone = kept.undo.iter().rev().all(|s| replay(&mut past, &s.after, s.changes.iter().rev().map(|(_, inverse)| inverse), &s.before));
        let redone = kept.redo.iter().rev().all(|s| replay(&mut future, &s.before, s.changes.iter().map(|(edits, _)| edits), &s.after));
        let (undo, all) = (kept.undo.len() as u64, (kept.undo.len() + kept.redo.len()) as u64);
        (undone && redone).then(|| Self {
            undo: kept.undo.into_iter().zip(1..).map(|(s, id)| s.step(id)).collect(),
            redo: kept.redo.into_iter().zip((undo + 1..=all).rev()).map(|(s, id)| s.step(id)).collect(),
            gone: 0,
            next_id: all,
            saved: kept.saved.map(|at| at as u64),
            sealed: true,
        })
    }

    /// Joins every step made since the history had `depth` steps into one.
    pub fn join_since(&mut self, depth: usize) {
        self.sealed = true;
        let from = depth.saturating_sub(self.gone).min(self.undo.len());
        let joined = self.undo.split_off(from).into_iter().reduce(|mut all, step| {
            all.changes.extend(step.changes);
            Step { changes: all.changes, before: all.before, kind: EditKind::Other, ..step }
        });
        self.undo.extend(joined);
    }

    /// Takes the newest step off. The caller applies each inverse, last change first, and
    /// restores `before`.
    pub fn undo(&mut self) -> Option<Step> {
        let step = self.undo.pop()?;
        self.redo.push(step.clone());
        self.sealed = true;
        Some(step)
    }

    /// Puts back the step undone last. The caller applies each change in order and restores `after`.
    pub fn redo(&mut self) -> Option<Step> {
        let step = self.redo.pop()?;
        self.undo.push(step.clone());
        self.sealed = true;
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Buffer, Sel};

    struct Doc {
        b: Buffer,
        h: History,
        s: Selections,
    }

    impl Doc {
        fn new(text: &str) -> Self {
            Self { b: Buffer::new(text), h: History::new(), s: Selections::caret(text.len()) }
        }
        fn edit(&mut self, edits: Vec<Edit>, kind: EditKind) {
            let inverse = self.b.apply(&edits);
            let after = self.s.after(&edits);
            self.h.record(edits, inverse, self.s.clone(), after.clone(), kind);
            self.s = after;
        }
        fn type_text(&mut self, text: &str) {
            for c in text.chars() {
                let at = self.s.newest().head;
                self.edit(vec![Edit::insert(at, c)], EditKind::Type);
            }
        }
        fn undo(&mut self) {
            let step = self.h.undo().unwrap();
            for (_, inverse) in step.changes.iter().rev() {
                self.b.apply(inverse);
            }
            self.s = step.before;
        }
        fn redo(&mut self) {
            let step = self.h.redo().unwrap();
            for (edits, _) in &step.changes {
                self.b.apply(edits);
            }
            self.s = step.after;
        }
        /// The same document after a restart, with the steps that fit in `room`.
        fn restarted(&self, room: usize) -> Self {
            let written = serde_json::to_string(&self.h.keep(room)).unwrap();
            let mut doc = Self::new(&self.b.text());
            doc.h = History::back(serde_json::from_str(&written).unwrap(), &doc.b).unwrap();
            doc
        }
    }

    #[test]
    fn typing_is_undone_a_word_at_a_time() {
        let mut d = Doc::new("");
        d.type_text("let x");
        d.undo();
        assert_eq!(&*d.b.text(), "let ");
        d.undo();
        assert_eq!(&*d.b.text(), "");
        d.redo();
        d.redo();
        assert_eq!(&*d.b.text(), "let x");
        assert_eq!(d.s.all(), [Sel::caret(5)]);
    }

    #[test]
    fn sealed_typing_is_a_step_of_its_own() {
        let mut d = Doc::new("");
        d.type_text("ab");
        d.h.seal();
        d.type_text("c");
        d.undo();
        assert_eq!((&*d.b.text(), d.h.can_undo(), d.h.can_redo()), ("ab", true, true));
        d.type_text("d");
        assert!(!d.h.can_redo(), "what was undone is gone once something else is typed");
    }

    #[test]
    fn typing_after_a_pause_is_a_step_of_its_own() {
        let mut d = Doc::new("");
        d.type_text("a");
        let last = d.h.undo.last_mut().unwrap();
        last.at = last.at.checked_sub(PAUSE).unwrap();
        d.type_text("b");
        d.undo();
        assert_eq!(&*d.b.text(), "a");
    }

    #[test]
    fn a_change_that_belongs_to_the_last_one_is_undone_with_it() {
        let mut d = Doc::new("<a></a>");
        d.edit(vec![Edit::insert(2, "b")], EditKind::Other);
        let edits = vec![Edit::insert(7, "b")];
        let inverse = d.b.apply(&edits);
        d.h.extend_last(edits.clone(), inverse.clone(), Selections::caret(3));
        d.undo();
        assert_eq!((&*d.b.text(), d.s.all()), ("<a></a>", &[Sel::caret(7)][..]));
        d.redo();
        assert_eq!((&*d.b.text(), d.s.all()), ("<ab></ab>", &[Sel::caret(3)][..]));
        let mut nothing = History::new();
        nothing.extend_last(edits, inverse, Selections::caret(3));
        assert!(!nothing.can_undo(), "without a step before it there is none to belong to");
    }

    #[test]
    fn a_saved_state_that_can_still_be_reached_outlives_a_new_branch() {
        let mut d = Doc::new("");
        d.type_text("a");
        d.h.mark_saved();
        d.type_text("b");
        d.undo();
        d.type_text("c");
        d.undo();
        assert!(d.h.is_saved());
        d.h.forget_saved();
        assert!(!d.h.is_saved(), "somebody else changed the file");
    }

    #[test]
    fn the_saved_state_is_found_again_by_undo_and_lost_by_a_new_branch() {
        let mut d = Doc::new("a");
        assert!(d.h.is_saved());
        d.type_text("b");
        assert!(!d.h.is_saved());
        d.h.mark_saved();
        d.type_text("c");
        assert!(!d.h.is_saved());
        d.undo();
        assert!(d.h.is_saved());
        d.undo();
        d.type_text("z");
        d.undo();
        assert!(!d.h.is_saved(), "the saved text can no longer be reached");
    }

    #[test]
    fn steps_join_into_one_for_a_compound_command() {
        let mut d = Doc::new("x");
        let depth = d.h.undo_depth();
        d.edit(vec![Edit::insert(0, "1")], EditKind::Other);
        d.edit(vec![Edit::insert(0, "2")], EditKind::Other);
        d.h.join_since(depth);
        assert_eq!(&*d.b.text(), "21x");
        d.undo();
        assert_eq!((&*d.b.text(), d.s.all()), ("x", &[Sel::caret(1)][..]), "with the caret where it was before the command");
        assert!(!d.h.can_undo());
        d.redo();
        assert_eq!((&*d.b.text(), d.s.all()), ("21x", &[Sel::caret(3)][..]));
    }

    #[test]
    fn steps_go_on_after_a_restart() {
        let mut d = Doc::new("start ");
        d.type_text("one ");
        d.h.mark_saved();
        d.type_text("two ");
        d.type_text("three");
        d.undo();
        let mut e = d.restarted(10_000);
        assert!(!e.h.is_saved());
        e.redo();
        assert_eq!(&*e.b.text(), "start one two three");
        e.undo();
        e.undo();
        assert_eq!(&*e.b.text(), "start one ");
        assert!(e.h.is_saved());
        e.undo();
        assert_eq!(&*e.b.text(), "start ");
        assert!(!e.h.can_undo());
    }

    #[test]
    fn what_is_typed_after_a_restart_is_a_step_of_its_own() {
        let mut d = Doc::new("");
        d.type_text("ab");
        let mut d = d.restarted(10_000);
        d.type_text("c");
        d.undo();
        assert_eq!(&*d.b.text(), "ab");
    }

    #[test]
    fn with_little_room_the_newest_steps_are_kept() {
        let mut d = Doc::new("");
        d.h.mark_saved();
        for _ in 0..10 {
            d.edit(vec![Edit::insert(0, "x".repeat(100))], EditKind::Other);
        }
        let mut few = d.restarted(1000);
        assert!((1..10).contains(&few.h.undo_depth()));
        while few.h.can_undo() {
            few.undo();
        }
        assert!(!few.h.is_saved(), "the saved state is before them");
        assert!(!d.restarted(0).h.can_undo());
    }

    #[test]
    fn after_a_restart_the_saved_state_is_where_it_was() {
        const STEPS: usize = 3;
        for saved in 0..=STEPS {
            for now in 0..=STEPS {
                let mut d = Doc::new("");
                for step in 0..=STEPS {
                    if step == saved {
                        d.h.mark_saved();
                    }
                    if step < STEPS {
                        d.edit(vec![Edit::insert(step, "x")], EditKind::Other);
                    }
                }
                (now..STEPS).for_each(|_| d.undo());
                let mut d = d.restarted(10_000);
                while d.h.can_undo() {
                    d.undo();
                }
                for step in 0..=STEPS {
                    assert_eq!(d.h.is_saved(), step == saved, "step {step}, saved at {saved}, stopped at {now}");
                    assert_eq!((d.b.len(), d.h.can_redo()), (step, step < STEPS));
                    if step < STEPS {
                        d.redo();
                    }
                }
            }
        }
    }

    #[test]
    fn kept_steps_that_do_not_fit_the_text_are_refused() {
        let mut d = Doc::new("text");
        d.edit(vec![Edit::insert(0, "("), Edit::insert(4, ")")], EditKind::Other);
        d.type_text("b");
        d.undo();
        let kept = serde_json::to_value(d.h.keep(10_000)).unwrap();
        let back_in = |text: &Buffer, kept: &serde_json::Value| History::back(serde_json::from_value(kept.clone()).unwrap(), text);
        let back = |kept: &serde_json::Value| back_in(&d.b, kept);
        assert!(back(&kept).is_some());
        assert!(back_in(&Buffer::new("(te"), &kept).is_none(), "a shorter text");
        assert!(back_in(&Buffer::new("\u{e9}text"), &kept).is_none(), "a step in the middle of a character");
        for place in [
            "/undo/0/after/items/0/head",
            "/undo/0/before/items/0/anchor",
            "/undo/0/changes/0/1/0/range/end",
            "/undo/0/changes/0/1/0/range/start",
            "/redo/0/before/items/0/head",
            "/redo/0/after/items/0/head",
            "/redo/0/changes/0/0/0/range/end",
        ] {
            let mut wrong = kept.clone();
            *wrong.pointer_mut(place).unwrap() = 99.into();
            assert!(back(&wrong).is_none(), "{place}");
        }
        let mut wrong = kept;
        wrong["undo"][0]["changes"][0][1].as_array_mut().unwrap().reverse();
        assert!(back(&wrong).is_none(), "edits that are not in the order of the text");
    }

    #[test]
    fn the_oldest_steps_go_and_take_the_saved_state_along() {
        for (saved_after, found_after) in [(0, None), (1, Some(1)), (2, Some(2))] {
            let mut d = Doc::new("");
            for step in 0..=LIMIT {
                if step == saved_after {
                    d.h.mark_saved();
                }
                d.edit(vec![Edit::insert(0, "x")], EditKind::Other);
            }
            let mut found = None;
            while d.h.can_undo() {
                d.undo();
                found = found.or(d.h.is_saved().then(|| d.b.len()));
            }
            assert_eq!((&*d.b.text(), found), ("x", found_after), "saved after {saved_after}");
        }
    }

    #[test]
    fn a_command_is_one_step_also_when_old_steps_are_given_up_for_it() {
        let mut d = Doc::new("");
        for _ in 0..LIMIT {
            d.edit(vec![Edit::insert(0, "x")], EditKind::Other);
        }
        let depth = d.h.undo_depth();
        for text in ["1", "2", "3"] {
            d.edit(vec![Edit::insert(0, text)], EditKind::Other);
        }
        d.h.join_since(depth);
        assert!(d.b.text().starts_with("321x"));
        d.undo();
        assert_eq!(d.b.len(), LIMIT);
    }
}
