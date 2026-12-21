//! The list at the top of the window: commands, files, symbols and everything else to choose from.

use egui::{Align2, Id, Key, Modifiers, Rect, Sense, TextEdit, Ui, pos2, vec2};
use notebrace_engine::Session;
use notebrace_engine::palette::How;

use crate::draw;
use crate::theme::{Theme, c, ui_font};

const ROW: f32 = 31.0;
const FIELD: f32 = 34.0;

#[derive(Default)]
pub struct Overlay {
    scroll: f32,
    /// The entry last scrolled to.
    shown: usize,
    fresh: bool,
}

pub fn field_id() -> Id {
    Id::unique("palette field")
}

impl Overlay {
    pub fn opened(&mut self) {
        *self = Self { scroll: 0.0, shown: usize::MAX, fresh: true };
    }

    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, window: Rect, t: &Theme) {
        if s.palette.is_none() {
            return;
        }
        s.palette_refresh();
        self.keys(ui, s);
        let Some(palette) = &s.palette else { return };
        let h = &t.chrome;
        let width = 620.0f32.min(window.width() - 40.0);
        let two = palette.items.iter().any(|i| !i.detail.is_empty() && i.letter.is_none());
        let row = if two { ROW + 9.0 } else { ROW };
        let list = (palette.items.len().max(1) as f32 * row).min((window.height() - 140.0).clamp(ROW, 440.0));
        let rect = Rect::from_min_size(pos2(window.center().x - width / 2.0, window.top() + 44.0), vec2(width, FIELD + 16.0 + list + 6.0));
        let area = egui::Area::new(Id::unique("palette")).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false);
        let mut query = palette.query.clone();
        let hint = palette.placeholder().to_owned();
        let select = palette.select_query;
        let response = area.show(ui.ctx(), |ui| {
            ui.set_clip_rect(window);
            // What is under the pointer is told by the size of the area.
            ui.expand_to_include_rect(rect);
            let p = ui.painter().clone();
            p.add(egui::Shadow { offset: [0, 8], blur: 26, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 10));
            draw::frame(&p, rect, 10, c(h.popup), c(h.popup_border));
            ui.interact(rect, Id::unique("palette ground"), Sense::click());
            let field = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(width - 16.0, FIELD));
            draw::frame(&p, field, 6, c(h.input), c(h.input_border));
            let edit = TextEdit::singleline(&mut query)
                .id(field_id())
                .font(ui_font(14.0))
                .text_color(c(h.popup_text))
                .hint_text(egui::RichText::new(hint).color(c(h.text_faint)))
                .frame(egui::Frame::NONE)
                .desired_width(field.width() - 20.0)
                .event_filter(crate::ALL_KEYS);
            ui.put(field.shrink2(vec2(10.0, 7.0)), edit);
            if std::mem::take(&mut self.fresh) {
                ui.memory_mut(|m| m.request_focus(field_id()));
                let n = query.chars().count();
                select_all(ui, field_id(), if select { 0 } else { n }, n);
            }
            let Some(palette) = &s.palette else { return None };
            let view = Rect::from_min_max(pos2(rect.left() + 6.0, field.bottom() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 4.0));
            if palette.items.is_empty() {
                draw::label(
                    &p,
                    pos2(view.left() + 12.0, view.top() + ROW / 2.0),
                    Align2::LEFT_CENTER,
                    palette.empty_note(),
                    ui_font(13.0),
                    c(h.text_faint),
                );
                return None;
            }
            let full = palette.items.len() as f32 * row;
            if self.shown != palette.selected {
                let y = palette.selected as f32 * row;
                let (top, bottom) = (y + row - view.height(), y);
                self.scroll = if self.shown == usize::MAX { (y - view.height() / 2.0).max(0.0) } else { self.scroll.clamp(top.min(bottom), bottom) };
                self.shown = palette.selected;
            }
            if ui.rect_contains_pointer(rect) {
                self.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
            }
            self.scroll = self.scroll.clamp(0.0, (full - view.height()).max(0.0));
            let clip = p.with_clip_rect(view);
            let mut clicked = None;
            let first = (self.scroll / row) as usize;
            for (i, item) in palette.items.iter().enumerate().skip(first).take((view.height() / row) as usize + 2) {
                let r = Rect::from_min_size(pos2(view.left(), view.top() + i as f32 * row - self.scroll), vec2(view.width(), row));
                let b = ui.interact(r.intersect(view), Id::unique(("palette row", i)), Sense::click());
                if i == palette.selected {
                    clip.rect_filled(r, 6, c(h.popup_selected));
                } else if b.hovered() {
                    clip.rect_filled(r, 6, c(h.popup_selected).gamma_multiply(0.45));
                }
                let quiet = if i == palette.selected { h.popup_text.mix(h.popup_selected, 0.25) } else { h.text_faint };
                let hint = draw::line(&clip, &item.hint, ui_font(12.0), c(h.text_soft), 220.0);
                let hint_w = hint.size().x;
                draw::put(&clip, r.right() - 12.0 - hint_w, r.center().y, hint);
                let mut left = r.left() + 12.0 + item.depth as f32 * 14.0;
                if let Some(letter) = item.letter {
                    draw::label(&clip, pos2(left + 5.0, r.center().y), Align2::CENTER_CENTER, &letter.to_string(), ui_font(12.0), c(h.accent));
                    left += 22.0;
                }
                let room = r.right() - hint_w - 28.0 - left;
                let ink = c(h.popup_text);
                let name = draw::marked(&clip, &item.label, &item.positions, ui_font(13.5), ink, c(h.text_match), room);
                if two {
                    draw::put(&clip, left, r.center().y - if item.detail.is_empty() { 0.0 } else { 8.0 }, name);
                    let detail = draw::marked(&clip, &item.detail, &item.detail_positions, ui_font(11.5), c(quiet), c(h.text_match), room);
                    draw::put(&clip, left, r.center().y + 9.0, detail);
                } else {
                    let w = name.size().x;
                    draw::put(&clip, left, r.center().y, name);
                    let detail = draw::marked(&clip, &item.detail, &item.detail_positions, ui_font(12.0), c(quiet), c(h.text_match), room - w - 12.0);
                    if room - w > 40.0 {
                        draw::put(&clip, left + w + 12.0, r.center().y, detail);
                    }
                }
                b.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, i == palette.selected, &item.label));
                if b.clicked() {
                    clicked = Some(i);
                }
            }
            if full > view.height() {
                let size = (view.height() / full * view.height()).max(24.0);
                let y = view.top() + self.scroll / (full - view.height()) * (view.height() - size);
                p.rect_filled(Rect::from_min_size(pos2(view.right() - 4.0, y), vec2(4.0, size)), 2, c(h.scrollbar));
            }
            clicked
        });
        if s.palette.as_ref().is_some_and(|p| p.query != query) {
            s.palette_type(&query);
            self.shown = usize::MAX;
        }
        if let Some(i) = response.inner
            && let Some(p) = &mut s.palette
        {
            p.selected = i;
            let beside = ui.input(|i| crate::keys::adding(&i.modifiers));
            s.palette_accept(if beside { How::Beside } else { How::Here });
        } else if ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q))) {
            s.palette_cancel();
        }
    }

    fn keys(&mut self, ui: &Ui, s: &mut Session) {
        let take = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let mac = cfg!(target_os = "macos");
        let page = 10;
        let (at, n) = s.palette.as_ref().map_or((0, 0), |p| (p.selected, p.items.len()));
        if take(Modifiers::NONE, Key::ArrowDown) || (mac && take(Modifiers::CTRL, Key::N)) {
            s.palette_move(1);
        } else if take(Modifiers::NONE, Key::ArrowUp) || (mac && take(Modifiers::CTRL, Key::P)) {
            s.palette_move(-1);
        } else if take(Modifiers::NONE, Key::PageDown) {
            s.palette_select((at + page).min(n.saturating_sub(1)));
        } else if take(Modifiers::NONE, Key::PageUp) {
            s.palette_select(at.saturating_sub(page));
        }
        if take(Modifiers::NONE, Key::Escape) {
            s.palette_cancel();
        } else if take(Modifiers::COMMAND, Key::Enter) || take(Modifiers::SHIFT, Key::Enter) {
            s.palette_accept(How::Beside);
        } else if take(Modifiers::ALT, Key::Enter) {
            s.palette_accept(How::Instead);
        } else if take(Modifiers::NONE, Key::Enter) {
            s.palette_accept(How::Here);
        } else if s.palette.as_ref().is_some_and(|p| matches!(p.kind, notebrace_engine::request::PaletteKind::ByName(_)) && !p.query.is_empty())
            && at_end(ui, s)
            && take(Modifiers::NONE, Key::ArrowRight)
        {
            // Opens the file and leaves the list where it is, to open more.
            s.palette_accept(How::Keep);
        }
    }
}

/// The caret of the field is after the last character.
fn at_end(ui: &Ui, s: &Session) -> bool {
    let n = s.palette.as_ref().map_or(0, |p| p.query.chars().count());
    egui::text_edit::TextEditState::load(ui.ctx(), field_id())
        .and_then(|t| t.cursor.char_range())
        .is_none_or(|r| r.primary.index.0 >= n && r.secondary.index.0 >= n)
}

/// Selects the characters from `from` to `to` of a field.
pub fn select_all(ui: &Ui, id: Id, from: usize, to: usize) {
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(to))));
    state.store(ui.ctx(), id);
}
