//! The readable parts of a file as a list.

use egui::{Color32, CursorIcon, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use notebrace_engine::Session;
use notebrace_engine::bytes::Shown;
use notebrace_engine::bytes::raw::strings::Readable;
use notebrace_engine::view::ViewId;

use super::{Scroll, format, grid, grouped, headline, label};
use crate::draw;
use crate::editor::{BAR, Cx, keyboard_id};
use crate::theme::c;

const PAD: f32 = 14.0;

#[derive(Default)]
pub struct Strings {
    scroll: Scroll,
}

impl Strings {
    pub fn show(&mut self, ui: &Ui, s: &mut Session, id: ViewId, mut area: Rect, cx: &Cx<'_>) {
        let grid = grid(ui, s, id);
        let speed = s.settings().wheel_speed;
        let Some((view, data)) = s.bytes(id) else { return };
        headline(ui, &mut area, cx.theme, &summary(data));
        let high = grid.cell.y + 4.0;
        let count = data.strings.len() as u64;
        let current = data.string_at(view.head).filter(|i| data.strings.get(*i).is_some_and(|r| view.head < r.at + r.len));
        let response = ui.interact(area, keyboard_id(id), Sense::click_and_drag());
        let name = current.and_then(|i| data.strings.get(i)).map_or_else(|| "Readable parts".into(), named);
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
        let caret = data.string_at(view.head).unwrap_or(0) as u64;
        let Some(v) = s.view_mut(id) else { return };
        self.scroll.run(ui, v, area, count, high, speed, caret);
        let (Some((_, data)), Some(v)) = (s.bytes(id), s.view(id)) else { return };
        let (p, t) = (ui.painter_at(area), cx.theme);
        let digits = format!("{:X}", data.len().saturating_sub(1)).len().max(8);
        let left = area.left() + PAD + (digits as f32 + 2.5) * grid.cell.x;
        let mut chosen = None;
        let first = v.scroll_row.floor() as usize;
        for (i, part) in data.strings.iter().enumerate().skip(first).take(v.rows + 2) {
            let y = area.top() + ((i as f64 - v.scroll_row) * f64::from(high)) as f32;
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width() - BAR, high)).intersect(area);
            // Not one of those Tab stops at: the arrow keys go through the list.
            let b = ui.interact(r, keyboard_id(id).with(("part", i)), Sense::CLICK);
            b.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, current == Some(i), named(part)));
            if current == Some(i) {
                p.rect_filled(r, 0, c(if cx.focused { t.scheme.selection } else { t.scheme.inactive_selection }));
            } else if b.hovered() {
                p.rect_filled(r, 0, c(t.scheme.line_highlight));
            }
            if b.hovered() {
                ui.set_cursor_icon(CursorIcon::PointingHand);
            }
            let text = |x: f32, text: String, ink: Color32, width: f32| {
                let job = egui::text::LayoutJob::single_section(text, format(&grid.font, ink));
                let galley = p.layout_job(draw::cut(job, width));
                p.galley(pos2(x, y + 2.0 + grid.pad), galley, Color32::PLACEHOLDER);
            };
            text(area.left() + PAD, format!("{:0digits$X}", part.at), c(t.scheme.gutter_foreground), left - area.left());
            let end = area.right() - BAR - if part.wide { 64.0 } else { 8.0 };
            text(left, part.text.replace(char::is_control, " "), c(t.scheme.foreground), end - left);
            if part.wide {
                label(&p, pos2(end + 8.0, y + high / 2.0), "UTF-16", c(t.chrome.text_faint));
            }
            if b.clicked() {
                chosen = Some(part.at..part.at + part.len);
            }
        }
        self.scroll.draw(ui, &p, v, area, count, high, t);
        if let Some(range) = chosen {
            let _ = s.go_to_offset(id, &range.start.to_string());
            s.show_bytes_as(id, Shown::Hex);
            s.select_bytes(id, range.start, range.end.saturating_sub(1), false, Some(notebrace_engine::view::Reveal::Centre));
        }
    }
}

/// What a part is called for people who cannot see it.
fn named(part: &Readable) -> String {
    format!("{} at 0x{:X}", part.text, part.at)
}

fn summary(data: &notebrace_engine::bytes::Bytes) -> String {
    let n = data.strings.len();
    let parts = if n == 1 { "1 readable part".into() } else { format!("{} readable parts", grouped(n as u64)) };
    if data.is_cut() {
        format!("The first {parts} of at least four characters. The rest of the file is not listed")
    } else if data.is_listing() || data.has_more_strings() {
        format!("{parts} of at least four characters so far")
    } else {
        format!("{parts} of at least four characters")
    }
}
