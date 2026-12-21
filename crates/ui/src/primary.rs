//! What Linux keeps beside the clipboard: the text that was selected last, in any program. A click
//! with the middle button pastes it.

use egui::{Context, Event, OutputCommand, Pos2, Ui};
use notebrace_engine::view::ViewId;
use notebrace_engine::{Document, Session, View};
use notebrace_text::{Sel, Selections};

/// Whether the system keeps the last selection.
pub const KEPT: bool = cfg!(target_os = "linux");

/// How far the pointer may go between press and release, as far as egui lets a click wander.
const STILL: f32 = 6.0;
/// The longest selection that is offered. Every step of one that grows makes a copy of it.
const MOST: usize = 16 << 20;

/// A click with the middle button that may become a paste. The text comes with the press or some
/// passes after it, and the button may turn out to drag, so both are waited for.
#[derive(Default)]
pub struct Click {
    at: Option<Pos2>,
    text: Option<String>,
}

impl Click {
    pub fn press(&mut self, at: Pos2) {
        *self = Self { at: Some(at), text: None };
    }

    /// Whether it can still become a paste with the pointer at `pos`. After a drag it cannot.
    pub fn waits(&mut self, pos: Pos2) -> bool {
        if self.at.is_some_and(|at| at.distance(pos) > STILL) {
            *self = Self::default();
        }
        self.at.is_some()
    }

    /// Where to paste what, once the button is up and the text is there.
    pub fn take(&mut self, ui: &Ui) -> Option<(Pos2, String)> {
        let at = self.at?;
        let (came, down) = ui.input(|i| {
            let text = i.events.iter().find_map(|e| if let Event::MiddleClickPaste { text, .. } = e { Some(text) } else { None });
            (text.cloned(), i.pointer.middle_down())
        });
        self.text = came.or(self.text.take());
        if down {
            return None;
        }
        let text = self.text.take()?;
        self.at = None;
        Some((at, text.replace("\r\n", "\n").replace('\r', "\n")))
    }
}

/// Tells the system what is selected, each time the keyboard or the mouse selected something else.
#[derive(Default)]
pub struct Offer {
    seen: Option<(ViewId, u64, Selections)>,
}

impl Offer {
    /// Looks at the text in front after a pass.
    pub fn look(&mut self, ctx: &Context, s: &Session) {
        if !KEPT || ctx.input(|i| !i.focused || i.pointer.any_down()) {
            return;
        }
        let front = s.active_view().filter(|id| !s.shows_bytes(*id));
        let Some((id, (view, doc))) = front.and_then(|id| Some((id, s.pair(id)?))) else { return };
        let rev = doc.buffer.rev();
        if self.seen.as_ref().is_some_and(|(seen, then, sels)| (*seen, *then) == (id, rev) && *sels == view.sels) {
            return;
        }
        let before = self.seen.replace((id, rev, view.sels.clone()));
        // What was selected when the user came to the text is not a new selection.
        if before.is_some_and(|(seen, ..)| seen == id)
            && let Some(text) = selected(view, doc)
        {
            ctx.send_cmd(OutputCommand::TextSelectionSettled(text));
        }
    }
}

fn selected(view: &View, doc: &Document) -> Option<String> {
    let parts: Vec<Sel> = view.sels.iter().filter(|x| !x.is_empty()).copied().collect();
    let size: usize = parts.iter().map(|x| x.end() - x.start()).sum();
    let text = || parts.iter().map(|x| doc.buffer.slice(x.range())).collect::<Vec<_>>().join("\n");
    (size > 0 && size <= MOST).then(text)
}
