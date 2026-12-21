//! The way between the state of Vim and the carets of the editor, and what one key press leads to.

use notebrace_text::{Sel, Selections};

use crate::ed::{Ed, Fail, Want};
use crate::repeat::Item;
use crate::text::{Pos, Text};
use crate::{Mode, Vim};

/// More lines of a block are not shown as selected.
const MOST_PIECES: usize = 20_000;

impl Vim {
    /// Another text is in front.
    fn change_text(&mut self, id: u64) {
        let place = self.places.remove(&id).unwrap_or_default();
        self.places.insert(self.text_id, std::mem::replace(&mut self.place, place));
        self.text_id = id;
        self.want = Want::Here;
        self.put = None;
        self.mode = Mode::Normal;
    }
}

impl Ed<'_> {
    /// Takes over what happened to the text and the carets since the last key.
    pub fn sync_in(&mut self) {
        let id = self.h.text_id();
        if id != self.text_id {
            self.v.change_text(id);
        }
        let (carets, rev) = (self.h.carets(), self.h.text().rev());
        if self.put.as_ref() == Some(&carets) && self.place.rev == rev {
            return;
        }
        self.v.place.seen(self.h.text());
        if self.mode == Mode::Command {
            return;
        }
        self.want = Want::Here;
        let (text, newest) = (Text::new(self.h.text(), true, 1), carets.newest());
        if !newest.is_empty() {
            let b = text.buffer();
            let last = |offset: usize| text.pos(b.prev_grapheme(offset));
            let (anchor, cur) =
                if newest.is_reversed() { (last(newest.anchor), newest.head) } else { (text.pos(newest.anchor), b.prev_grapheme(newest.head)) };
            if self.mode.is_typing() {
                _ = self.leave_insert(false);
            }
            (self.anchor, self.cur) = (anchor, text.pos(cur));
            if !self.mode.is_visual() {
                self.clear_command();
                self.mode = Mode::Visual;
            }
            return;
        }
        let at = text.pos(newest.head);
        self.below = at.line > 0 && at.line == text.last();
        if self.mode.is_typing() && at != self.cur {
            self.stop_typing();
        }
        if self.mode.is_visual() {
            self.leave_visual();
        }
        self.cur = at;
    }

    /// The carets as they belong to the state of Vim.
    pub fn sync_out(&mut self) {
        let text = self.text();
        let at = text.offset(self.cur);
        let carets = match self.mode {
            Mode::Command => return,
            // Several carets type at the same time, and go on doing so.
            Mode::Insert | Mode::Replace if self.h.carets().newest() == Sel::caret(at) => {
                self.put = Some(self.h.carets());
                return;
            }
            mode if mode.is_visual() => self.selected(&text),
            _ => Selections::caret(at),
        };
        self.h.set_carets(carets.clone());
        self.put = Some(carets);
    }

    /// What is selected, as the editor shows it.
    fn selected(&self, text: &Text) -> Selections {
        let (from, to) = (self.anchor.min(self.cur), self.anchor.max(self.cur));
        let back = self.cur < self.anchor;
        let sel = |start: usize, end: usize| if back { Sel::new(end, start) } else { Sel::new(start, end) };
        match self.mode {
            Mode::VisualLine => {
                let end = text.buffer().line_end_full(to.line);
                Selections::one(sel(text.start(from.line), end))
            }
            Mode::VisualBlock => {
                let (a, b) = (text.columns(text.clamp(self.anchor, true)), text.columns(text.clamp(self.cur, true)));
                let (first, last) = (a.0.min(b.0), a.1.max(b.1) - 1);
                let lines = from.line..=to.line;
                let pieces = lines.take(MOST_PIECES).map(|line| {
                    let start = text.at_column(line, first);
                    let end = if self.want == Want::End { text.len(line) } else { text.after(Pos::new(line, text.at_column(line, last))) };
                    sel(text.offset(Pos::new(line, start)), text.offset(Pos::new(line, end.max(start))))
                });
                let newest = if back { 0 } else { to.line - from.line };
                Selections::with_newest(pieces.collect(), newest.min(MOST_PIECES - 1))
            }
            _ => {
                let end =
                    if to.col < text.len(to.line) { text.offset(Pos::new(to.line, text.after(to))) } else { text.buffer().line_end_full(to.line) };
                Selections::one(sel(text.offset(from), end))
            }
        }
    }

    /// Works on one key, and on what it plays.
    pub fn work(&mut self, key: char) {
        self.item(Item::Key(key));
        self.work_off();
    }

    pub fn item(&mut self, item: Item) {
        if std::mem::take(&mut self.ran) {
            self.sync_in();
        }
        let done = match item {
            Item::Key(key) => match self.mode {
                Mode::Insert | Mode::Replace => self.insert_key(key),
                Mode::Command => self.line_key(key),
                _ => self.normal_key(key),
            },
            Item::Text { back, text, behind } => self.type_text(back, &text, behind),
            Item::Repeated => {
                let done = if self.mode.is_typing() { self.leave_insert(true) } else { Ok(()) };
                self.end_of_repeat(done.is_ok());
                done
            }
        };
        if let Err(fail) = &done {
            self.failed(fail);
        }
        self.go_on_inserting();
    }

    /// Something could not be done: nothing that waits is played any more.
    fn failed(&mut self, fail: &Fail) {
        self.queue.clear();
        self.playing = false;
        self.end_of_repeat(false);
        if let Fail::Say(text) = fail {
            self.h.say(text);
        }
    }

    /// After a key: the step of undo is complete, unless typing goes on.
    pub fn settle(&mut self) {
        if !self.mode.is_typing() && self.mode != Mode::Command {
            self.finish_step();
        }
        if std::mem::take(&mut self.ran) {
            self.sync_in();
        }
        if matches!(self.mode, Mode::Normal) {
            self.cur = self.text().clamp(self.cur, self.once.is_some());
        }
        self.sync_out();
    }

    /// Gives up what was begun.
    pub fn give_up(&mut self) {
        let here = self.h.text_id() == self.text_id;
        self.clear_command();
        self.shown.clear();
        self.once = None;
        (self.line, self.asking) = (None, None);
        if here && self.mode.is_typing() {
            self.sync_in();
            _ = self.leave_insert(false);
        } else if self.mode.is_visual() {
            self.leave_visual();
        }
        self.mode = Mode::Normal;
        self.finish_step();
        if here {
            self.sync_in();
            self.settle();
        }
    }
}
