//! The panel beside the rows: what the bytes at the caret mean. A click copies a value.

use egui::{FontId, Id, Rect, Role, Sense, Stroke, Ui, WidgetInfo, vec2};
use notebrace_engine::Session;
use notebrace_engine::bytes::raw::meaning::meanings;
use notebrace_engine::view::ViewId;
use serde_json::json;

use super::grouped;
use crate::draw;
use crate::editor::{Cx, run};
use crate::settings::controls::{self, At, HIGH, segments_width};
use crate::theme::{c, strong_font, ui_font};

const LINE: f32 = 25.0;

#[derive(Default)]
pub struct Values {
    /// Numbers are read with their high byte first.
    big: bool,
}

/// A line of the panel: its name, what it says, and what a click copies.
struct Value {
    name: &'static str,
    text: Option<String>,
    copy: String,
}

impl Value {
    fn new(name: &'static str, text: Option<String>) -> Self {
        // Of a character with its number, only the character.
        let copy = text.as_deref().and_then(|t| t.split("  ").next()).unwrap_or_default().to_owned();
        Self { name, text, copy }
    }
}

impl Values {
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, id: ViewId, rect: Rect, cx: &mut Cx<'_>, controls: &mut Vec<Id>) {
        let Some((view, data)) = s.bytes(id) else { return };
        let selected = view.selected(data.len());
        let h = cx.theme.chrome;
        ui.painter().rect_filled(rect, 0, c(h.panel));
        ui.painter().vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, c(h.border)));
        // Takes the clicks beside the values. Tab does not stop here.
        ui.interact(rect, Id::unique(("bytes values", id.0)), Sense::CLICK);
        let start = selected.start;
        let mut places = vec![Value::new("Offset", Some(start.to_string())), Value::new("Offset, hexadecimal", Some(format!("0x{start:X}")))];
        if !view.is_caret() {
            let length = selected.len();
            let rows = if selected.count > 1 { format!(" in {} rows", grouped(selected.count)) } else { String::new() };
            places.push(Value { name: "Selected", text: Some(format!("{}{rows}", grouped(length))), copy: length.to_string() });
        }
        let bytes = data.source.bytes(start..start + 8);
        let title = if view.is_caret() { "At the Caret" } else { "Selection" };
        let row = format!("bytes {} values", id.0);
        let at = At { t: cx.theme, row: &row, title: "Order of bytes", dim: false };

        let inside = rect.shrink2(vec2(12.0, 0.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("bytes values", id.0)).max_rect(inside));
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut copied = None;
        egui::ScrollArea::vertical().id_salt("values").auto_shrink(false).show(&mut ui, |ui| {
            ui.set_width(inside.width());
            let mut lines = |ui: &mut Ui, controls: &mut Vec<Id>, list: Vec<Value>| {
                for value in list {
                    controls.extend(value.text.is_some().then(|| at.id(value.name)));
                    if line(ui, at, &value) {
                        copied = Some(value.copy);
                    }
                }
            };
            heading(ui, title, cx);
            lines(ui, controls, places);
            heading(ui, "Read As", cx);
            let labels = [("Little Endian", !self.big), ("Big Endian", self.big)];
            let (r, _) = ui.allocate_exact_size(vec2(inside.width(), HIGH + 8.0), Sense::hover());
            let wide = segments_width(ui.painter(), labels.map(|l| l.0));
            if let Some(picked) = controls::segments(ui, Rect::from_min_size(r.min, vec2(wide, HIGH)), at, &labels) {
                self.big = picked == 1;
            }
            controls.extend((0..labels.len()).map(|i| at.id(i)));
            let read = meanings(&bytes).into_iter().map(|m| Value::new(m.name, if self.big { m.big } else { m.little }));
            lines(ui, controls, read.collect());
            ui.add_space(12.0);
        });
        if let Some(text) = copied {
            s.say(format!("Copied {text}"));
            cx.acts.push(run("edit.setClipboard", json!({"text": text})));
        }
    }
}

fn heading(ui: &mut Ui, text: &str, cx: &Cx<'_>) {
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let p = ui.painter();
    draw::put(p, r.left(), r.center().y + 3.0, draw::line(p, text, strong_font(12.0), c(cx.theme.chrome.text_soft), r.width()));
    b.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// One value. What does not fit beside its name goes under it. True when it was clicked.
fn line(ui: &mut Ui, at: At<'_>, value: &Value) -> bool {
    let h = &at.t.chrome;
    let shown = value.text.as_deref().map_or("\u{2013}", |text| drawable(ui, text));
    let width = ui.available_width();
    let p = ui.painter().clone();
    let ink = if value.text.is_some() { h.panel_text } else { h.text_faint };
    let name = draw::line(&p, value.name, ui_font(12.0), c(h.text_soft), width);
    let text = draw::line(&p, shown, FontId::monospace(12.0), c(ink), width);
    let beside = name.size().x + text.size().x + 12.0 <= width;
    let (r, _) = ui.allocate_exact_size(vec2(width, if beside { LINE } else { LINE * 2.0 - 8.0 }), Sense::hover());
    let first = r.top() + LINE / 2.0;
    let b = ui.interact(r, at.id(value.name), if value.text.is_some() { Sense::click() } else { Sense::hover() });
    if b.hovered() && value.text.is_some() {
        ui.painter().rect_filled(r.expand2(vec2(6.0, 0.0)), 5, c(h.button));
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    draw::put(p, r.left(), first, name);
    draw::put(p, r.right() - text.size().x, if beside { first } else { first + LINE - 8.0 }, text);
    controls::ring(ui, &b, r.expand2(vec2(3.0, -2.0)), 5, at.t);
    b.widget_info(|| WidgetInfo::labeled(Role::Button, value.text.is_some(), format!("{}: {shown}", value.name)));
    let b = if value.text.is_some() { b.on_hover_text("Click to copy") } else { b };
    b.clicked()
}

/// A character with its number, or only the number when no font has it.
fn drawable<'t>(ui: &Ui, text: &'t str) -> &'t str {
    let (Some(ch), Some((_, number))) = (text.chars().next(), text.split_once("  ")) else { return text };
    if ui.fonts_mut(|f| f.has_glyph(&FontId::monospace(12.0), ch)) { text } else { number }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_the_value_alone() {
        assert_eq!(Value::new("UTF-8", Some("M  U+004D".into())).copy, "M");
        assert_eq!(Value::new("UTF-8", Some("U+000A".into())).copy, "U+000A");
        assert_eq!(Value::new("Signed 8 bits", None).copy, "");
    }
}
