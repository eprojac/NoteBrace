//! The controls of the settings window. Each draws itself into the place it is given and returns
//! what was done with it.

use std::collections::{HashMap, HashSet};

use egui::{Color32, CursorIcon, Id, Key, Modifiers, Painter, Pos2, Rect, Response, Role, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::draw;
use crate::theme::{Theme, c, ui_font};

/// The height of a control in a line.
pub const HIGH: f32 = 28.0;

/// Where a control belongs.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub t: &'a Theme,
    /// The row's id, which makes the ids of its controls.
    pub row: &'a str,
    /// What the control is called for people who cannot see it.
    pub title: &'a str,
    /// It does nothing now, because another setting is off.
    pub dim: bool,
}

/// Texts that are being typed. They count once Enter is pressed or the field is left.
#[derive(Default)]
pub struct Edits {
    texts: HashMap<Id, String>,
    fields: HashSet<Id>,
}

pub struct Item<'a> {
    pub label: &'a str,
    pub detail: &'a str,
    pub chosen: bool,
}

impl At<'_> {
    pub fn id(&self, part: impl std::hash::Hash + std::fmt::Debug) -> Id {
        Id::unique(("setting", self.row, part))
    }

    pub fn ink(&self) -> Color32 {
        c(self.t.chrome.popup_text).gamma_multiply(if self.dim { 0.5 } else { 1.0 })
    }

    /// What every control that can be clicked has in common.
    fn press(&self, ui: &Ui, rect: Rect, part: impl std::hash::Hash + std::fmt::Debug, radius: u8) -> Response {
        let b = ui.interact(rect, self.id(part), Sense::click());
        if b.hovered() {
            ui.set_cursor_icon(CursorIcon::PointingHand);
        }
        ring(ui, &b, rect, radius, self.t);
        b
    }
}

/// Shows where the keyboard is, and brings it into sight.
pub fn ring(ui: &Ui, b: &Response, rect: Rect, radius: u8, t: &Theme) {
    if b.has_focus() {
        let stroke = Stroke::new(1.5, c(t.chrome.input_focus));
        ui.painter().rect_stroke(rect.expand(2.5), radius + 2, stroke, egui::StrokeKind::Outside);
    }
    if b.gained_focus() {
        ui.scroll_to_rect(rect.expand(24.0), None);
    }
}

pub fn switch(ui: &Ui, rect: Rect, at: At<'_>, on: bool) -> bool {
    let rect = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(36.0, 21.0));
    let b = at.press(ui, rect, "switch", 10);
    let how = ui.ctx().animate_bool_with_time(b.id, on, ui.style().animation_time);
    let h = &at.t.chrome;
    let fade = if at.dim { 0.5 } else { 1.0 };
    let off = if b.hovered() { h.button_hover } else { h.button };
    let p = ui.painter();
    p.rect_filled(rect, 11, c(off.mix(h.accent, how)).gamma_multiply(fade));
    let knob = pos2(egui::lerp(rect.left() + 10.5..=rect.right() - 10.5, how), rect.center().y);
    p.circle_filled(knob + vec2(0.0, 0.5), 8.5, Color32::from_black_alpha(30));
    p.circle_filled(knob, 8.0, Color32::WHITE.gamma_multiply(fade.max(0.8)));
    b.widget_info(|| WidgetInfo::selected(Role::Switch, true, on, at.title));
    b.clicked()
}

pub fn button(ui: &Ui, rect: Rect, at: At<'_>, part: &str, text: &str, name: &str) -> bool {
    let h = &at.t.chrome;
    let b = at.press(ui, rect, part, 6);
    let p = ui.painter();
    p.rect_filled(rect, 6, c(if b.hovered() { h.button_hover } else { h.button }));
    let text = draw::line(p, text, ui_font(13.0), c(h.button_text), rect.width() - 12.0);
    draw::put(p, rect.center().x - text.size().x / 2.0, rect.center().y, text);
    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    b.clicked()
}

pub fn width_of(p: &Painter, text: &str) -> f32 {
    p.layout_no_wrap(text.to_owned(), ui_font(13.0), Color32::WHITE).size().x
}

/// The width of [`segments`] with these labels.
pub fn segments_width<'a>(p: &Painter, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    labels.into_iter().map(|l| width_of(p, l) + 24.0).sum::<f32>() + 4.0
}

/// A row of choices side by side. Returns the one that was clicked.
pub fn segments(ui: &Ui, rect: Rect, at: At<'_>, labels: &[(&str, bool)]) -> Option<usize> {
    let h = &at.t.chrome;
    let p = ui.painter();
    let rect = Rect::from_min_max(pos2(rect.right() - segments_width(p, labels.iter().map(|l| l.0)), rect.top()), rect.max);
    p.rect_filled(rect, 7, c(h.button));
    let mut x = rect.left() + 2.0;
    let mut clicked = None;
    for (i, (label, on)) in labels.iter().enumerate() {
        let width = width_of(p, label) + 24.0;
        let part = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(width, rect.height() - 4.0));
        x += width;
        let b = at.press(ui, part, i, 5);
        if *on {
            p.rect_filled(part, 5, c(h.popup));
            p.rect_stroke(part, 5, Stroke::new(1.0, c(h.popup_border)), egui::StrokeKind::Inside);
        }
        let ink = if *on { at.ink() } else { c(h.button_text).gamma_multiply(if b.hovered() { 1.0 } else { 0.75 }) };
        let text = draw::line(p, label, ui_font(13.0), ink, width);
        draw::put(p, part.center().x - text.size().x / 2.0, part.center().y, text);
        b.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, *on, format!("{}: {label}", at.title)));
        if b.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The button of a list or a menu that opens under it.
pub fn opener(ui: &Ui, rect: Rect, at: At<'_>, shown: &str) -> Response {
    let h = &at.t.chrome;
    let b = at.press(ui, rect, "list", 6);
    let p = ui.painter();
    draw::frame(p, rect, 6, c(h.input), c(if b.hovered() { h.text_faint } else { h.input_border }));
    draw::put(p, rect.left() + 10.0, rect.center().y, draw::line(p, shown, ui_font(13.0), at.ink(), rect.width() - 34.0));
    draw::arrow(p, pos2(rect.right() - 14.0, rect.center().y), 4.0, true, Stroke::new(1.3, c(h.text_soft)));
    b.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{}: {shown}", at.title)));
    b
}

/// A button with a list under it. Returns the entry that was picked.
pub fn drop_down(ui: &Ui, rect: Rect, at: At<'_>, edits: &mut Edits, shown: &str, items: &[Item<'_>]) -> Option<usize> {
    drop_down_when(ui, rect, at, edits, (shown, items), true, &mut false)
}

/// A list whose entries come a moment later. Until they are `ready` it stays shut, so that it does not
/// change while it is open, and a click on it is kept in `clicked` and opens it once they are.
pub fn drop_down_when(
    ui: &Ui,
    rect: Rect,
    at: At<'_>,
    edits: &mut Edits,
    (shown, items): (&str, &[Item<'_>]),
    ready: bool,
    clicked: &mut bool,
) -> Option<usize> {
    let h = &at.t.chrome;
    let b = opener(ui, rect, at, shown);
    let search = at.id("filter");
    *clicked |= b.clicked();
    let toggle = ready && std::mem::take(clicked);
    let just = toggle && !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&b));
    if just {
        edits.texts.remove(&search);
    }
    let popup = egui::Popup::menu(&b)
        .open_memory(toggle.then_some(egui::SetOpenCommand::Toggle))
        .width(rect.width().max(220.0))
        .gap(4.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let picked = popup.show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let long = items.len() > 12;
        let query = edits.texts.entry(search).or_default();
        if long {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let r = r.shrink2(vec2(2.0, 1.0));
            draw::frame(ui.painter(), r, 6, c(h.input), c(h.input_border));
            let hint = egui::RichText::new("Find").color(c(h.text_faint));
            let field = TextEdit::singleline(query).id(search).font(ui_font(13.0)).hint_text(hint).frame(egui::Frame::NONE);
            let field = ui.put(r.shrink2(vec2(9.0, 5.0)), field);
            if just {
                field.request_focus();
            }
        }
        let wanted = query.trim().to_lowercase();
        let fits: Vec<(usize, &Item<'_>)> = items.iter().enumerate().filter(|(_, i)| !long || i.label.to_lowercase().contains(&wanted)).collect();
        // Enter in the field takes the first one.
        let mut picked = fits.first().filter(|_| long && !wanted.is_empty() && ui.input(|i| i.key_pressed(Key::Enter))).map(|(i, _)| *i);
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (i, item) in fits {
                let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
                if just && item.chosen {
                    ui.scroll_to_rect(r, Some(egui::Align::Center));
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter();
                if b.hovered() || b.has_focus() {
                    p.rect_filled(r, 5, c(h.popup_selected));
                }
                if item.chosen {
                    let at = pos2(r.left() + 12.0, r.center().y);
                    p.line(vec![at + vec2(-4.0, 0.0), at + vec2(-1.0, 3.0), at + vec2(4.0, -4.0)], Stroke::new(1.5, c(h.accent)));
                }
                let name = draw::line(p, item.label, ui_font(13.0), c(h.popup_text), r.width() - 30.0);
                let end = draw::put(p, r.left() + 22.0, r.center().y, name).right();
                draw::put(p, end + 10.0, r.center().y, draw::line(p, item.detail, ui_font(11.5), c(h.text_faint), r.right() - end - 16.0));
                b.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, item.chosen, item.label));
                if b.clicked() {
                    picked = Some(i);
                }
            }
        });
        if picked.is_some() {
            ui.close();
        }
        picked
    });
    picked.and_then(|shown| shown.inner)
}

impl Edits {
    /// A field of the window has the keyboard.
    pub fn has_keyboard(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused()).is_some_and(|id| self.fields.contains(&id))
    }

    /// A field for one line. Returns the new text once it is finished.
    pub fn field(&mut self, ui: &mut Ui, rect: Rect, at: At<'_>, part: &str, value: &str, hint: &str) -> Option<String> {
        let h = &at.t.chrome;
        let id = at.id(part);
        self.fields.insert(id);
        let mut text = self.texts.remove(&id).unwrap_or_else(|| value.to_owned());
        let line = if ui.memory(|m| m.has_focus(id)) { h.input_focus } else { h.input_border };
        draw::frame(ui.painter(), rect, 6, c(h.input), c(line));
        let hint = egui::RichText::new(hint).color(c(h.text_faint));
        let edit = TextEdit::singleline(&mut text).id(id).font(ui_font(13.0)).text_color(at.ink()).hint_text(hint).frame(egui::Frame::NONE);
        let b = ui.put(rect.shrink2(vec2(9.0, 5.0)), edit);
        ring(ui, &b, rect, 6, at.t);
        b.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::TextInput, true, at.title);
            info.current_text_value = Some(text.clone());
            info
        });
        if b.lost_focus() {
            return Some(text).filter(|t| t != value && !ui.input(|i| i.key_pressed(Key::Escape)));
        }
        if b.has_focus() {
            self.texts.insert(id, text);
        }
        None
    }

    /// What is typed into a field now.
    pub fn typed(&self, id: Id) -> Option<&str> {
        self.texts.get(&id).map(String::as_str)
    }

    /// A number with a button on each side. `Err` is the text of a new number, `Ok` the way to go.
    pub fn stepper(&mut self, ui: &mut Ui, rect: Rect, at: At<'_>, value: &str) -> Option<Result<f64, String>> {
        let h = &at.t.chrome;
        let side = vec2(HIGH, rect.height());
        let mut way = None;
        for (part, sign, name, min) in [("less", -1.0, "Less", rect.min), ("more", 1.0, "More", pos2(rect.right() - side.x, rect.top()))] {
            let r = Rect::from_min_size(min, side);
            let b = at.press(ui, r, part, 6);
            let p = ui.painter();
            p.rect_filled(r, 6, c(if b.hovered() { h.button_hover } else { h.button }));
            let stroke = Stroke::new(1.5, c(h.button_text));
            p.hline(r.center().x - 4.5..=r.center().x + 4.5, r.center().y, stroke);
            if sign > 0.0 {
                p.vline(r.center().x, r.center().y - 4.5..=r.center().y + 4.5, stroke);
            }
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}: {}", at.title)));
            if b.clicked() {
                way = Some(sign);
            }
        }
        let middle = Rect::from_min_max(rect.min + vec2(side.x + 4.0, 0.0), rect.max - vec2(side.x + 4.0, 0.0));
        if ui.memory(|m| m.has_focus(at.id("number"))) {
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    way = Some(1.0);
                } else if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    way = Some(-1.0);
                }
            });
            if way.is_some() {
                self.texts.remove(&at.id("number"));
            }
        }
        let typed = self.field(ui, middle, at, "number", value, "");
        way.map(Ok).or(typed.map(Err))
    }
}

/// Places for things of these widths in lines of `room`, and the height of it all.
pub fn flow(widths: &[f32], room: f32, high: f32) -> (Vec<Pos2>, f32) {
    let gap = 6.0;
    let (mut x, mut y) = (0.0, 0.0);
    let mut places = Vec::with_capacity(widths.len());
    for width in widths {
        if x > 0.0 && x + width > room {
            (x, y) = (0.0, y + high + gap);
        }
        places.push(pos2(x, y));
        x += width + gap;
    }
    (places, y + high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_flow_into_lines() {
        let (places, high) = flow(&[40.0, 40.0, 40.0, 300.0, 10.0], 100.0, 20.0);
        assert_eq!(places, [pos2(0.0, 0.0), pos2(46.0, 0.0), pos2(0.0, 26.0), pos2(0.0, 52.0), pos2(0.0, 78.0)]);
        assert_eq!(high, 98.0);
        assert_eq!(flow(&[], 100.0, 20.0).1, 20.0);
    }
}
