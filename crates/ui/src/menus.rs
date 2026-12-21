//! Menus drawn in the window: the context menus, and the menu bar where the system has none.

use egui::{Color32, Sense, Ui, pos2, vec2};
use notebrace_engine::Session;
use notebrace_engine::menu::{Entry, Menu};

use crate::draw;
use crate::editor::{Act, run};
use crate::theme::{Theme, c, ui_font};

const WIDTH: f32 = 250.0;

/// The entries of a menu. What is chosen goes to `acts`.
pub fn entries(ui: &mut Ui, s: &Session, list: &[Entry], t: &Theme, acts: &mut Vec<Act>) {
    ui.set_width(WIDTH);
    ui.spacing_mut().item_spacing.y = 0.0;
    for entry in list {
        match entry {
            Entry::Line => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                ui.painter().hline(r.x_range().shrink(6.0), r.center().y, egui::Stroke::new(1.0, c(t.chrome.popup_border)));
            }
            Entry::Sub(label, inner) => {
                ui.spacing_mut().button_padding = vec2(22.0, 5.0);
                egui::containers::menu::SubMenuButton::new(label.as_str()).ui(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| entries(ui, s, inner, t, acts));
                });
            }
            Entry::Item(item) => {
                let on = s.is_enabled(item.command);
                let keys = s.prefs.shortcut(item.command, &item.args).unwrap_or_default();
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width().max(WIDTH), 24.0), if on { Sense::click() } else { Sense::hover() });
                let p = ui.painter();
                if on && (response.hovered() || response.has_focus()) {
                    p.rect_filled(r, 5, c(t.chrome.popup_selected));
                }
                let ink = if on { c(t.chrome.popup_text) } else { c(t.chrome.text_faint) };
                if item.checked == Some(true) {
                    let at = pos2(r.left() + 12.0, r.center().y);
                    p.line(vec![at + vec2(-4.0, 0.0), at + vec2(-1.0, 3.0), at + vec2(4.0, -4.0)], egui::Stroke::new(1.5, c(t.chrome.accent)));
                }
                let hint = draw::line(p, &keys, ui_font(12.0), c(t.chrome.text_soft), 160.0);
                let hint_w = hint.size().x;
                draw::put(p, r.left() + 22.0, r.center().y, draw::line(p, &item.label, ui_font(13.0), ink, r.width() - hint_w - 44.0));
                draw::put(p, r.right() - 10.0 - hint_w, r.center().y, hint);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &item.label));
                if response.clicked() {
                    acts.push(run(item.command, item.args.clone()));
                    ui.close();
                }
            }
        }
    }
}

pub fn bar(ui: &mut Ui, s: &Session, list: &[Menu], t: &Theme, acts: &mut Vec<Act>) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.spacing_mut().button_padding = vec2(8.0, 4.0);
        for menu in list {
            ui.menu_button(menu.title, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(ui.ctx().content_rect().height() - 60.0)
                    .show(ui, |ui| entries(ui, s, &menu.entries, t, acts));
            });
        }
    });
}
