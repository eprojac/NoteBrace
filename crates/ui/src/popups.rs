//! What opens beside the caret or the pointer: completions, and where a name is defined.

use egui::{Align2, Event, Id, Pos2, Rect, Sense, Ui, pos2, vec2};
use notebrace_engine::symbols::Place;
use notebrace_engine::view::ViewId;
use notebrace_engine::{DocKind, Session};
use notebrace_text::{column_of, word_at};
use serde_json::json;

use crate::draw;
use crate::editor::{Act, Cx, run};
use crate::theme::{c, strong_font, ui_font};

const ROW: f32 = 24.0;
/// How long the pointer rests on a name before it is told where that is defined.
const REST: f64 = 0.45;

#[derive(Default)]
pub struct Popups {
    /// First row of the list of completions, and the entry last scrolled to with what was typed then.
    first: usize,
    shown: (usize, String),
    hover: Option<Hover>,
    /// Since when the pointer has been still. Nothing after a key or a click, until it moves again.
    still: Option<f64>,
}

struct Hover {
    view: ViewId,
    word: std::ops::Range<usize>,
    name: String,
    places: Vec<Place>,
    at: Pos2,
    rect: Rect,
}

impl Popups {
    pub fn completion(&mut self, ui: &mut Ui, s: &mut Session, caret: Option<Rect>, cell: f32, bounds: Rect, cx: &mut Cx<'_>) {
        let Some(list) = &s.completion else {
            self.first = 0;
            return;
        };
        let Some(caret) = caret else { return };
        let h = &cx.theme.chrome;
        let most = 10;
        let n = list.shown.len();
        let rows = n.min(most);
        if self.shown.0 != list.selected || self.shown.1 != list.typed {
            self.shown = (list.selected, list.typed.clone());
            self.first = self.first.clamp((list.selected + 1).saturating_sub(most), list.selected);
        }
        self.first = self.first.min(n - rows);
        let p = ui.painter();
        let font = egui::FontId::monospace(12.5);
        let wide = list
            .shown
            .iter()
            .skip(self.first)
            .take(rows)
            .map(|i| {
                draw::line(p, &i.item.label, font.clone(), c(h.text), 420.0).size().x
                    + draw::line(p, &i.item.detail, ui_font(11.5), c(h.text), 200.0).size().x
            })
            .fold(0.0f32, f32::max);
        let size = vec2((wide + 66.0).clamp(200.0, 560.0), rows as f32 * ROW + 8.0);
        let typed = column_of(&list.typed, list.typed.len(), 1) as f32 * cell;
        let x = (caret.left() - typed - 32.0).clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left()));
        let below = caret.bottom() + size.y + 6.0 < bounds.bottom();
        let y = if below { caret.bottom() + 4.0 } else { caret.top() - size.y - 4.0 };
        let rect = Rect::from_min_size(pos2(x, y), size);
        let mut chosen = None;
        egui::Area::new(Id::unique("completions")).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(rect);
            let p = ui.painter().clone();
            let ground = ui.interact(rect, Id::unique("completions ground"), Sense::hover());
            p.add(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 8));
            draw::frame(&p, rect, 8, c(h.popup), c(h.popup_border));
            for (i, item) in list.shown.iter().enumerate().skip(self.first).take(rows) {
                let r = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 4.0 + (i - self.first) as f32 * ROW), vec2(rect.width() - 8.0, ROW));
                let b = ui.interact(r, Id::unique(("completion", i)), Sense::click());
                if i == list.selected {
                    p.rect_filled(r, 5, c(h.popup_selected));
                } else if b.hovered() {
                    p.rect_filled(r, 5, c(h.popup_selected).gamma_multiply(0.45));
                }
                draw::label(
                    &p,
                    pos2(r.left() + 14.0, r.center().y),
                    Align2::CENTER_CENTER,
                    &item.item.kind.letter().to_string(),
                    ui_font(11.5),
                    c(h.accent),
                );
                let quiet = if i == list.selected { h.popup_text.mix(h.popup_selected, 0.25) } else { h.text_faint };
                let detail = draw::line(&p, &item.item.detail, ui_font(11.5), c(quiet), 200.0);
                let detail_w = detail.size().x;
                draw::put(&p, r.right() - 8.0 - detail_w, r.center().y, detail);
                let name =
                    draw::marked(&p, &item.item.label, &item.positions, font.clone(), c(h.popup_text), c(h.text_match), r.width() - 46.0 - detail_w);
                draw::put(&p, r.left() + 28.0, r.center().y, name);
                b.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, i == list.selected, &item.item.label));
                if b.clicked() {
                    chosen = Some(i);
                }
            }
            if ground.contains_pointer() {
                let d = ui.input(|i| i.smooth_scroll_delta().y);
                if d.abs() > 1.0 {
                    self.first = if d > 0.0 { self.first.saturating_sub(1) } else { (self.first + 1).min(n - rows) };
                }
            }
        });
        if let Some(i) = chosen
            && let Some(list) = &mut s.completion
        {
            list.selected = i;
            cx.acts.push(run("suggestion.accept", json!({})));
        }
    }

    /// Whether the pointer has been still for a moment.
    fn rests(&mut self, ui: &Ui) -> bool {
        let (now, moved, used) = ui.input(|i| {
            let any = |is: fn(&Event) -> bool| i.events.iter().any(is);
            (i.time, any(|e| matches!(e, Event::PointerMoved(_))), any(|e| matches!(e, Event::PointerButton { .. } | Event::MouseWheel { .. })))
        });
        if moved || used {
            self.still = (!used).then_some(now);
        }
        let Some(since) = self.still else { return false };
        let left = since + REST - now;
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32);
        }
        left <= 0.0
    }

    /// Where the name is defined that the pointer rests on. `under` is what it is on now.
    pub fn definitions(&mut self, ui: &mut Ui, s: &mut Session, view: ViewId, under: Option<(usize, Pos2)>, bounds: Rect, cx: &mut Cx<'_>) {
        let wanted = s.settings().hover_shows_definitions && s.completion.is_none() && s.palette.is_none();
        if let Some((at, pos)) = under.filter(|_| wanted && self.rests(ui)) {
            let found = s.pair(view).filter(|(_, d)| d.kind == DocKind::File && !d.is_large()).map(|(_, d)| {
                let w = word_at(&d.buffer, at, &d.settings.word_breaks);
                let name = d.buffer.slice(w.clone());
                let code = !matches!(d.scope_at(at).name().split('.').next(), Some("comment" | "string"));
                (w, name, code)
            });
            if let Some((word, name, true)) =
                found.filter(|(w, n, _)| w.contains(&at) && !s.is_hidden(view, w) && n.starts_with(|c: char| c.is_alphabetic() || c == '_'))
                && self.hover.as_ref().is_none_or(|h| h.word != word || h.view != view)
            {
                let places = s.definitions(&name);
                self.hover = (!places.is_empty()).then_some(Hover { view, word, name, places, at: pos, rect: Rect::NOTHING });
            }
        }
        let Some(hover) = &mut self.hover else {
            s.popup = false;
            return;
        };
        let h = &cx.theme.chrome;
        let rows = hover.places.len().min(8);
        let size = vec2(440.0f32.min(bounds.width() - 10.0), 30.0 + rows as f32 * ROW + 6.0);
        let x = hover.at.x.clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left()));
        let below = hover.at.y + 16.0 + size.y < bounds.bottom();
        let rect = Rect::from_min_size(pos2(x, if below { hover.at.y + 16.0 } else { hover.at.y - size.y - 12.0 }), size);
        hover.rect = rect;
        let mut go = None;
        egui::Area::new(Id::unique("definitions")).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(rect);
            let p = ui.painter().clone();
            ui.interact(rect, Id::unique("definitions ground"), Sense::click());
            p.add(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 8));
            draw::frame(&p, rect, 8, c(h.popup), c(h.popup_border));
            let title = format!(
                "{} is defined in {}",
                hover.name,
                if hover.places.len() == 1 { "1 place".into() } else { format!("{} places", hover.places.len()) }
            );
            draw::put(&p, rect.left() + 12.0, rect.top() + 17.0, draw::line(&p, &title, strong_font(12.0), c(h.popup_text), size.x - 24.0));
            for (i, place) in hover.places.iter().take(rows).enumerate() {
                let r = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 30.0 + i as f32 * ROW), vec2(size.x - 8.0, ROW));
                let b = ui.interact(r, Id::unique(("definition", i)), Sense::click());
                if b.hovered() {
                    p.rect_filled(r, 5, c(h.popup_selected));
                    ui.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                draw::put(&p, r.left() + 8.0, r.center().y, draw::line(&p, &place.detail, ui_font(12.5), c(h.accent), r.width() - 16.0));
                if b.clicked() {
                    go = Some(place.clone());
                }
            }
        });
        s.popup = true;
        if let Some(place) = go {
            self.close();
            cx.acts.push(run("go.place", json!({"path": place.path.to_string_lossy(), "line": place.line + 1, "column": place.column + 1})));
            cx.acts.push(Act::FocusText);
            return;
        }
        // It goes once the pointer leaves both the word and the list, or with a click or the wheel.
        let away = ui
            .input(|i| i.pointer.latest_pos())
            .is_none_or(|q| !rect.union(Rect::from_center_size(hover.at, vec2(30.0, 34.0))).expand(8.0).contains(q));
        let press = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q))
                || i.events.iter().any(|e| matches!(e, Event::MouseWheel { .. }))
        });
        if away || press {
            self.close();
            s.popup = false;
            ui.ctx().request_repaint();
        }
    }

    /// Asks whether to lay out data that came on one line, in the corner of its text.
    pub fn offer(&self, ui: &Ui, s: &mut Session, view: ViewId, text: Rect, cx: &mut Cx<'_>) {
        let Some(offer) = s.offer(view) else { return };
        let h = &cx.theme.chrome;
        let p = ui.painter();
        let say = draw::line(p, &format!("{} on one line", offer.dialect.name()), ui_font(12.5), c(h.popup_text), 260.0);
        let yes = draw::line(p, "Beautify", strong_font(12.5), c(h.on_accent), 120.0);
        let size = vec2(say.size().x + yes.size().x + 84.0, 38.0);
        if size.x + 24.0 > text.width() || size.y + 24.0 > text.height() {
            return;
        }
        // Below the text: data on one line rarely fills the view.
        let rect = Rect::from_min_size(pos2((text.right() - size.x - 14.0).round(), (text.bottom() - size.y - 14.0).round()), size);
        egui::Area::new(Id::unique("offer")).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(rect);
            let p = ui.painter().clone();
            ui.interact(rect, Id::unique("offer ground"), Sense::click());
            p.add(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 8));
            draw::frame(&p, rect, 8, c(h.popup), c(h.popup_border));
            let mid = rect.center().y;
            let no = Rect::from_center_size(pos2(rect.right() - 19.0, mid), vec2(26.0, 26.0));
            let button = Rect::from_min_max(pos2(no.left() - yes.size().x - 26.0, rect.top() + 6.0), pos2(no.left() - 2.0, rect.bottom() - 6.0));
            draw::put(&p, rect.left() + 14.0, mid, say);
            let b = ui.interact(button, Id::unique("offer yes"), Sense::click());
            p.rect_filled(button, 6, c(if b.hovered() { h.accent.mix(h.popup_text, 0.12) } else { h.accent }));
            draw::put(&p, button.center().x - yes.size().x / 2.0, mid, yes);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Beautify"));
            if b.clicked() {
                cx.acts.push(run("text.beautify", json!({})));
                cx.acts.push(Act::FocusText);
            }
            let b = ui.interact(no, Id::unique("offer no"), Sense::click());
            if b.hovered() {
                p.rect_filled(no, 6, c(h.popup_selected));
            }
            draw::cross(&p, no.center(), 4.0, egui::Stroke::new(1.4, c(h.text_soft)));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Leave it on one line"));
            if b.clicked() {
                s.offered = None;
                cx.acts.push(Act::FocusText);
            }
        });
    }

    /// Closes the list of places. It opens again when the pointer has moved and rests.
    pub fn close(&mut self) {
        (self.hover, self.still) = (None, None);
    }
}
