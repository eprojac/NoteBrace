//! What shows of Vim: its mode, the keys typed so far, the line for commands and searches, and the caret.

use egui::{Align2, Id, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use notebrace_engine::{Session, VimMode};

use crate::draw;
use crate::editor::Cx;
use crate::theme::{c, strong_font, ui_font};

/// How the caret looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Caret {
    Line,
    Block,
    /// Under the character that is replaced, or that a command waits for.
    Under,
    /// The keyboard is in the line at the bottom.
    Away,
}

/// The caret of the mode, or `None` where Vim is not in use.
pub fn caret(s: &Session) -> Option<Caret> {
    let vim = s.vim()?;
    Some(match vim.mode() {
        VimMode::Command => Caret::Away,
        VimMode::Insert => Caret::Line,
        _ if vim.mode() == VimMode::Replace || !vim.pending().is_empty() => Caret::Under,
        _ => Caret::Block,
    })
}

/// The mode at the left end of the status bar, and the keys so far at `right`. Returns where the rest of
/// the bar begins and ends.
pub fn status(ui: &Ui, s: &Session, rect: Rect, right: f32, cx: &Cx<'_>) -> (f32, f32) {
    let (left, h) = (rect.left() + 12.0, &cx.theme.chrome);
    let Some(vim) = s.vim() else { return (left, right) };
    let (p, mid) = (ui.painter_at(rect), rect.center().y + 0.5);
    let text = vim.recording().map_or_else(|| vim.mode().title().to_owned(), |to| format!("{}   recording @{to}", vim.mode().title()));
    let color = if vim.mode() == VimMode::Normal { h.status_text } else { h.text_match };
    let r = draw::put(&p, left, mid, draw::line(&p, &text, strong_font(11.5), c(color), (right - left) * 0.5));
    ui.interact(r, Id::unique("vim mode"), Sense::hover()).widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &text));
    let keys = s.veiled(vim.pending());
    if keys.is_empty() {
        return (r.right() + 18.0, right);
    }
    let g = draw::line(&p, &keys, ui_font(12.0), c(h.status_text), (right - r.right()) * 0.5);
    let at = right - g.size().x - 10.0;
    let keys_at = draw::put(&p, at, mid, g);
    ui.interact(keys_at, Id::unique("vim keys"), Sense::hover()).widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &keys));
    (r.right() + 18.0, at)
}

/// The line for a command or a search, over the status bar, while it is open. It has the keyboard: when
/// the window loses it, the line closes.
pub fn line(ui: &Ui, s: &Session, bar: Rect, cx: &Cx<'_>) {
    let Some((text, at)) = s.vim().and_then(|vim| vim.command_line()) else { return };
    let (h, p) = (&cx.theme.chrome, ui.painter_at(bar));
    let (before, text) = (s.veiled(text.get(..at).unwrap_or_default()), s.veiled(text));
    p.rect_filled(bar, 0, c(h.status_bar));
    p.hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, c(h.border)));
    let font = egui::FontId::monospace(12.5);
    let width = |text: &str| p.layout_no_wrap(text.to_owned(), font.clone(), c(h.text)).size().x;
    let (caret, composed) = (width(&before), width(cx.preedit));
    // A long line shows the part around the caret.
    let room = bar.width() - 24.0;
    let left = bar.left() + 12.0 - (caret + composed + 12.0 - room).max(0.0);
    let mid = bar.center().y + 0.5;
    let caret = Rect::from_center_size(pos2((left + caret + composed).round(), mid), vec2(2.0, 16.0));
    p.text(pos2(left, mid), Align2::LEFT_CENTER, &text, font.clone(), c(h.text));
    if !cx.preedit.is_empty() {
        let r = Rect::from_min_max(pos2(caret.left() - composed, bar.top() + 3.0), pos2(caret.right(), bar.bottom() - 3.0));
        p.rect_filled(r, 0, c(h.status_bar));
        p.text(pos2(r.left(), mid), Align2::LEFT_CENTER, cx.preedit, font, c(h.text));
        p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, c(h.text)));
    }
    let id = Id::unique("vim line");
    ui.interact(bar, id, Sense::hover()).widget_info(|| {
        let mut info = WidgetInfo::text_edit(true, &text, &text, "");
        info.label = Some(if text.starts_with(':') { "Command".into() } else { "Search".into() });
        info
    });
    p.rect_filled(caret, 0, c(cx.theme.scheme.caret).gamma_multiply(cx.caret));
    let ime = egui::output::IMEOutput::new(id, 0, egui::IMEPurpose::Normal, bar, caret);
    ui.output_mut(|o| o.ime = Some(ime));
}
