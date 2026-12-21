//! Places to go back to.

use std::path::PathBuf;

use notebrace_text::{Bias, Edit, Selections, map_offset};

use crate::document::DocId;
use crate::session::Session;

/// A place the caret jumped away from.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub doc: DocId,
    /// To open it again when it was closed.
    pub path: Option<PathBuf>,
    pub offset: usize,
}

#[derive(Default, Debug)]
pub struct Jumps {
    back: Vec<Spot>,
    forward: Vec<Spot>,
}

const KEPT: usize = 200;

impl Jumps {
    pub fn push(&mut self, spot: Spot) {
        if self.back.last() != Some(&spot) {
            self.back.push(spot);
            if self.back.len() > KEPT {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }
    pub fn follow(&mut self, doc: DocId, edits: &[Edit]) {
        for s in self.back.iter_mut().chain(&mut self.forward).filter(|s| s.doc == doc) {
            s.offset = map_offset(edits, s.offset, Bias::Before);
        }
    }
    pub fn can_go(&self, forward: bool) -> bool {
        !if forward { &self.forward } else { &self.back }.is_empty()
    }
}

impl Session {
    pub fn here(&self) -> Option<Spot> {
        let (view, doc) = self.pair(self.active_view()?)?;
        let offset = view.bytes.map_or(view.sels.newest().head, |b| b.head as usize);
        Some(Spot { doc: doc.id, path: doc.path.clone(), offset })
    }

    /// Remembers where the caret is before a jump.
    pub fn note_jump(&mut self) {
        if let Some(spot) = self.here() {
            self.jumps.push(spot);
        }
    }

    /// Goes to the place before the last jump, or forward again.
    pub fn go(&mut self, forward: bool) -> bool {
        let here = self.here();
        loop {
            let from = if forward { &mut self.jumps.forward } else { &mut self.jumps.back };
            let Some(spot) = from.pop() else { return false };
            if here.as_ref() == Some(&spot) {
                continue;
            }
            let open = self.tabs().find(|v| self.view(*v).is_some_and(|v| v.doc == spot.doc));
            let view = open.or_else(|| spot.path.as_ref().and_then(|p| self.open_file(p, false).ok()));
            let Some(view) = view else { continue };
            if let Some(here) = here {
                if forward { &mut self.jumps.back } else { &mut self.jumps.forward }.push(here);
            }
            self.activate(view);
            if self.shows_bytes(view) {
                self.go_to_byte(view, spot.offset as u64);
            } else {
                self.jump_to(view, Selections::caret(spot.offset));
            }
            return true;
        }
    }
}
