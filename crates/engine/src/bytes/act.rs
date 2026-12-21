//! What commands do in a tab that shows bytes.

use notebrace_bytes::form::Form;
use serde_json::Value;

use super::{Shown, parse_offset};
use crate::clipboard::Copied;
use crate::cmd::OK;
use crate::request::Request;
use crate::session::Session;
use crate::view::{Reveal, ViewId};
use crate::{CmdError, CmdResult, CommandSpec, p};

/// The most bytes that are copied at once, and the most rows of a rectangle.
pub const COPIED: u64 = 16 << 20;
const COPIED_ROWS: u64 = 200_000;

const HIDDEN: &str = "This file may hold secrets, and Hide Secrets is on";

/// Commands that work in a text, by the start of their names.
const ABOUT_TEXT: &[&str] = &[
    "bookmark.",
    "caret.",
    "diff.",
    "edit.",
    "find.replaceAll",
    "find.replaceNext",
    "find.sameWord",
    "find.selectAll",
    "find.useSelectionForReplace",
    "fold.",
    "go.definition",
    "go.nextChange",
    "go.nextMisspelling",
    "go.previousChange",
    "go.previousMisspelling",
    "go.symbol",
    "go.text",
    "go.uses",
    "lines.",
    "select.",
    "snippet.",
    "spelling.",
    "suggestion.",
    "text.",
    "tools.countWords",
    "tools.expandAbbreviation",
    "tools.showScope",
    "tools.snippets",
    "tools.suggest",
    "view.encoding",
    "view.indentation",
    "view.language",
    "view.lineEnding",
    "view.overwrite",
    "view.wrap",
];
/// Of these, the ones that do something with bytes as well, or with no file at all.
const ABOUT_BYTES: &[&str] = &[
    "caret.move",
    "caret.moveTo",
    "caret.set",
    "edit.copy",
    "edit.newline",
    "edit.setClipboard",
    "find.useSelection",
    "go.symbolInProject",
    "select.all",
    "select.single",
    "view.languageForEnding",
];

/// Why a command does nothing in a tab that shows bytes.
fn refused(spec: &CommandSpec) -> Option<&'static str> {
    if ABOUT_BYTES.contains(&spec.id) || !ABOUT_TEXT.iter().any(|start| spec.id.starts_with(start)) {
        return None;
    }
    Some(if spec.edits { "bytes are only shown here and cannot be changed" } else { "this needs the file as text: View > Show as Text" })
}

fn failed(e: impl Into<String>) -> CmdError {
    CmdError::Failed(e.into())
}

impl Session {
    /// Why a command cannot run now.
    pub(crate) fn refusal(&self, spec: &CommandSpec) -> Option<&'static str> {
        let on_bytes = || self.active_view().is_some_and(|v| self.shows_bytes(v));
        (spec.enabled)(self).or_else(|| if on_bytes() { refused(spec) } else { None })
    }

    /// Runs the commands that mean something else where bytes show. `None` leaves them to the usual
    /// way.
    pub(crate) fn run_on_bytes(&mut self, id: &str, a: &Value) -> Option<CmdResult> {
        let view = self.active_view().filter(|v| self.shows_bytes(*v))?;
        let reads = ["edit.copy", "find.next", "find.previous", "find.useSelection"].contains(&id);
        if reads && self.hides_bytes(view) {
            return Some(Err(CmdError::Disabled(HIDDEN.into())));
        }
        match id {
            "caret.move" => self.move_in_bytes(view, a),
            "caret.moveTo" => return Some(self.move_to_byte(view, a)),
            "caret.set" => {
                let at = p::usize(a, "offset")? as u64;
                self.select_bytes(view, p::usize(a, "anchor").map_or(at, |x| x as u64), at, false, Some(Reveal::Centre));
            }
            "select.all" => {
                let last = self.bytes(view)?.1.len().saturating_sub(1);
                self.select_bytes(view, 0, last, false, None);
            }
            "select.single" => {
                if !self.stop_seeking(view) {
                    let head = self.bytes(view)?.0.head;
                    self.select_bytes(view, head, head, false, None);
                }
            }
            "edit.copy" => {
                let form = if self.bytes(view)?.0.shown == Shown::Text { Form::Text } else { Form::Hex };
                return Some(self.copy_bytes(view, form).map_err(failed).and(OK));
            }
            "edit.newline" => {
                let (bytes, _) = self.bytes(view)?;
                if bytes.shown.has_rows() {
                    return Some(Err(CmdError::Disabled("bytes are only shown here and cannot be changed".into())));
                }
                self.show_bytes_as(view, Shown::Hex);
            }
            "go.line" => return Some(self.run("go.offset", &Value::Null)),
            "go.centre" => self.view_mut(view)?.reveal = Some(Reveal::ForceCentre),
            "view.scrollLines" => {
                let by = p::f64(a, "amount").unwrap_or(1.0);
                let rows = self.rows_of_bytes(view);
                let v = self.view_mut(view)?;
                v.scroll_row = (v.scroll_row - by).clamp(0.0, rows.saturating_sub(v.rows as u64) as f64);
            }
            "find.next" | "find.previous" => return Some(self.find_in_bytes(view, id == "find.next", p::flag(a, "stay")).map_err(failed)),
            "find.useSelection" => return Some(self.find_these_bytes(view).map_err(failed).and(OK)),
            _ => return None,
        }
        Some(OK)
    }

    /// Rows there are to scroll through.
    pub fn rows_of_bytes(&self, id: ViewId) -> u64 {
        self.bytes(id).map_or(1, |(view, bytes)| match view.shown {
            Shown::Text => bytes.strings.len() as u64,
            _ => view.rows(bytes.len()),
        })
    }

    /// Selects from `anchor` to `head`, where the caret goes. Both are bytes of the selection.
    pub fn select_bytes(&mut self, id: ViewId, anchor: u64, head: u64, rect: bool, reveal: Option<Reveal>) {
        let Some((bytes, data)) = self.bytes_mut(id) else { return };
        let len = data.len();
        (bytes.anchor, bytes.head, bytes.rect) = (anchor, head, rect);
        bytes.clamp(len);
        self.change_view(id, |view| view.reveal = reveal.or(view.reveal));
        self.changes += 1;
    }

    fn move_in_bytes(&mut self, id: ViewId, a: &Value) {
        let (by, forward, extend) = (p::str(a, "by").unwrap_or("characters"), p::flag(a, "forward"), p::flag(a, "extend"));
        let rows = self.view(id).map_or(1, |v| v.rows) as u64;
        let Some((view, bytes)) = self.bytes_mut(id) else { return };
        if view.shown == Shown::Text {
            let step = if by == "pages" { rows.saturating_sub(1).max(1) as usize } else { 1 };
            let at = bytes.string_at(view.head);
            let to = if forward { at.map_or(0, |i| i + step) } else { at.unwrap_or(0).saturating_sub(step) };
            if let Some(s) = bytes.strings.get(to.min(bytes.strings.len().saturating_sub(1))) {
                view.select(s.at..s.at + s.len);
                // The caret at the start, so that the next step starts here.
                std::mem::swap(&mut view.head, &mut view.anchor);
            }
        } else {
            let to = view.step(by, forward, rows, bytes.len());
            view.put(to, extend);
        }
        self.change_view(id, |view| view.reveal = Some(Reveal::Nearest));
    }

    fn move_to_byte(&mut self, id: ViewId, a: &Value) -> CmdResult {
        let (to, extend) = (p::req_str(a, "to")?, p::flag(a, "extend"));
        if matches!(to, "fileStart" | "fileEnd") {
            self.note_jump();
        }
        let Some((view, bytes)) = self.bytes_mut(id) else { return OK };
        let at = view.place(to, bytes.len()).ok_or_else(|| CmdError::Disabled("there are no brackets among bytes".into()))?;
        view.put(at, extend);
        self.change_view(id, |view| view.reveal = Some(Reveal::Nearest));
        OK
    }

    /// Goes to the offset `text` names.
    pub fn go_to_offset(&mut self, id: ViewId, text: &str) -> Result<(), String> {
        let (view, bytes) = self.bytes(id).ok_or("this tab shows no bytes")?;
        let at = parse_offset(text, view.head)
            .ok_or_else(|| format!("“{}” leads to no byte. Write 1234, 0x4D2, or +16 to go on from the caret.", text.trim()))?;
        let Some(last) = bytes.len().checked_sub(1) else { return Err("This file is empty.".into()) };
        if at > last {
            return Err(format!("The last byte is at {last}, which is 0x{last:X}."));
        }
        self.note_jump();
        self.go_to_byte(id, at);
        Ok(())
    }

    /// Puts the caret on a byte, in a form that has rows of them.
    pub fn go_to_byte(&mut self, id: ViewId, at: u64) {
        if self.bytes(id).is_some_and(|(v, _)| !v.shown.has_rows()) {
            self.show_bytes_as(id, Shown::Hex);
        }
        self.select_bytes(id, at, at, false, Some(Reveal::Centre));
    }

    /// Shows the bytes of `id` in another form. The caret stays where it is.
    pub fn show_bytes_as(&mut self, id: ViewId, shown: Shown) {
        let Some((view, _)) = self.bytes_mut(id).filter(|(v, b)| v.shown != shown && (shown != Shown::Picture || b.is_picture())) else { return };
        view.shown = shown;
        self.change_view(id, |view| {
            view.reveal = Some(Reveal::Centre);
            (view.scroll_row, view.scroll_x) = (0.0, 0.0);
        });
        self.changes += 1;
    }

    /// Copies what is selected. Returns how many bytes that were.
    pub fn copy_bytes(&mut self, id: ViewId, form: Form) -> Result<u64, String> {
        if self.hides_bytes(id) {
            return Err(HIDDEN.into());
        }
        let (view, bytes) = self.bytes(id).ok_or("this tab shows no bytes")?;
        let selected = view.selected(bytes.len());
        let count = selected.len();
        if count == 0 {
            return Err("there are no bytes to copy".into());
        }
        if count > COPIED || selected.count > COPIED_ROWS {
            return Err(format!("{} are selected, which is too much to copy. At most {} can be copied at once.", size(count), size(COPIED)));
        }
        let rows: Vec<Vec<u8>> = (0..selected.count).map(|i| bytes.source.bytes(selected.piece(i))).collect();
        let text = form.write(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
        self.ask(Request::SetClipboard(text.clone()));
        self.clipboard.push(Copied::new(text));
        Ok(count)
    }
}

/// A number of bytes in words: `12 bytes`, `3.4 MB`.
pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "bytes";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1000.0 {
            break;
        }
        (value, unit) = (value / 1024.0, next);
    }
    match unit {
        "bytes" if bytes == 1 => "1 byte".into(),
        "bytes" => format!("{bytes} bytes"),
        _ if value < 10.0 => format!("{value:.1} {unit}"),
        _ => format!("{value:.0} {unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_in_words() {
        for (bytes, text) in [(0, "0 bytes"), (1, "1 byte"), (999, "999 bytes"), (1536, "1.5 KB"), (16 << 20, "16 MB"), (5 << 30, "5.0 GB")] {
            assert_eq!(size(bytes), text);
        }
    }
}
