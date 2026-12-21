//! Rows of bytes: where each starts, its bytes as digits, and the same bytes as characters.

use std::ops::Range;

use egui::text::LayoutJob;
use egui::{Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use notebrace_engine::bytes::raw::Sort;
use notebrace_engine::bytes::{BytesView, Shown};
use notebrace_engine::view::ViewId;
use notebrace_engine::{Session, menu};

use super::{Inks, Scroll, format, grid};
use crate::clicks::Clicks;
use crate::editor::{self, BAR, Cx, keyboard_id};
use crate::menus;
use crate::theme::{Grid, Theme, c};

/// Left of the offsets.
const PAD: f32 = 14.0;
/// The most bytes in a row when as many are taken as fit.
const MOST: u64 = 64;

/// Where the parts of a row are, counted in columns of the font from where the row starts.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    /// Digits of an offset.
    offset: usize,
    /// Digits of a byte: two, or eight for its bits.
    digits: u64,
    block: u64,
    little: bool,
    /// Bytes in a row.
    row: u64,
}

impl Shape {
    /// The rows of a file of `len` bytes that has `room` columns.
    fn new(view: &BytesView, len: u64, room: f32) -> Self {
        let set = view.columns;
        let digits = if view.shown == Shown::Bits { 8 } else { 2 };
        let offset = format!("{:X}", len.saturating_sub(1)).len().max(8);
        let with = |row| Self { offset, digits, block: set.block, little: set.little, row };
        if set.row > 0 {
            return with(set.row);
        }
        // Halves, so that offsets stay round numbers.
        let least = set.block.max(if digits == 8 { 1 } else { 4 });
        let wider = std::iter::successors(Some(MOST), |row| Some(row / 2)).take_while(|row| *row > least);
        wider.map(with).find(|shape| shape.width() <= room).unwrap_or(with(least))
    }

    /// The place among the digits of the byte that is `i`th in its row, and the other way round.
    fn slot(&self, i: u64) -> u64 {
        if self.little { i / self.block * self.block + self.block - 1 - i % self.block } else { i }
    }

    /// Where the digits at a place start: there is a space after each block, and some more in the
    /// middle of long rows. Bits stay apart inside a block too.
    fn digits_at(&self, slot: u64) -> f32 {
        let inside = if self.digits == 8 { slot as f32 * 0.5 } else { 0.0 };
        let eights = if self.block < 8 { (slot / 8) as f32 * 0.5 } else { 0.0 };
        self.offset as f32 + 2.5 + (slot * self.digits + slot / self.block) as f32 + inside + eights
    }

    fn characters_at(&self, i: u64) -> f32 {
        self.digits_at(self.row) + 1.0 + i as f32
    }

    fn width(&self) -> f32 {
        self.characters_at(self.row) + 1.0
    }

    /// The part of a row a column is in.
    fn part_at(&self, column: f32) -> Part {
        if column < self.offset as f32 + 1.25 {
            Part::Offset
        } else if column < self.characters_at(0) - 0.75 {
            Part::Digits
        } else {
            Part::Characters
        }
    }

    /// Which byte of a row is at a column, or nearest to it in `part`.
    fn byte_at(&self, column: f32, part: Part) -> u64 {
        match part {
            Part::Offset => 0,
            Part::Digits => {
                let before = |slot: &u64| self.digits_at(*slot) - 0.5 <= column;
                self.slot((1..self.row).rev().find(before).unwrap_or(0))
            }
            Part::Characters => (column - self.characters_at(0)).max(0.0) as u64,
        }
        .min(self.row.saturating_sub(1))
    }

    /// The stretches of a row that bytes cover in both columns. Neighbours are one stretch.
    fn stretches(&self, covered: impl Fn(u64) -> bool) -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        let mut join = |from: f32, to: f32, goes_on: &mut bool, next: bool| {
            match out.last_mut() {
                Some((_, end)) if *goes_on => *end = to,
                _ => out.push((from, to)),
            }
            *goes_on = next;
        };
        let mut goes_on = false;
        for slot in (0..self.row).filter(|s| covered(self.slot(*s))) {
            let next = slot + 1 < self.row && covered(self.slot(slot + 1));
            let from = self.digits_at(slot);
            join(from, if next { self.digits_at(slot + 1) } else { from + self.digits as f32 }, &mut goes_on, next);
        }
        goes_on = false;
        for i in (0..self.row).filter(|i| covered(*i)) {
            join(self.characters_at(i), self.characters_at(i + 1), &mut goes_on, i + 1 < self.row && covered(i + 1));
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Offset,
    Digits,
    Characters,
}

#[derive(Clone)]
struct Drag {
    part: Part,
    /// Bytes that are taken together: one, a block or a row.
    unit: u64,
    /// What the press took.
    anchor: Range<u64>,
    rect: bool,
    button: PointerButton,
}

/// What was drawn last, for the mouse.
#[derive(Clone, Copy)]
struct Place {
    shape: Shape,
    /// The place of the rows, under the line with the numbers of the columns.
    body: Rect,
    /// The left edge of a row.
    left: f32,
    cell: egui::Vec2,
    top: f64,
    len: u64,
}

impl Place {
    fn x(&self, column: f32) -> f32 {
        self.left + column * self.cell.x
    }

    fn y(&self, row: u64) -> f32 {
        self.body.top() + ((row as f64 - self.top) * f64::from(self.cell.y)) as f32
    }

    /// The row and the column at `pos`, the column with its fraction.
    fn spot(&self, pos: Pos2) -> (u64, f32) {
        let row = self.top + f64::from((pos.y - self.body.top()) / self.cell.y);
        ((row.max(0.0) as u64).min(self.len.saturating_sub(1) / self.shape.row), (pos.x - self.left) / self.cell.x)
    }

    /// The bytes at `pos` that are taken together.
    fn unit_at(&self, pos: Pos2, part: Part, unit: u64) -> Range<u64> {
        let (row, column) = self.spot(pos);
        let at = (row * self.shape.row + self.shape.byte_at(column, part)).min(self.len.saturating_sub(1));
        let start = at / unit * unit;
        start..(start + unit).min(self.len)
    }
}

#[derive(Default)]
pub struct Rows {
    scroll: Scroll,
    place: Option<Place>,
    drag: Option<Drag>,
    clicks: Clicks,
    /// Where the bar under the rows was taken hold of.
    across: Option<f32>,
    /// The right button is selecting, not opening a menu.
    no_menu: bool,
}

impl Rows {
    pub fn place_of(&self, at: u64, character: bool) -> Option<Pos2> {
        let place = self.place.filter(|p| at < p.len)?;
        let (row, i) = (at / place.shape.row, at % place.shape.row);
        let shape = place.shape;
        let column = if character { shape.characters_at(i) + 0.5 } else { shape.digits_at(shape.slot(i)) + shape.digits as f32 / 2.0 };
        let pos = pos2(place.x(column), place.y(row) + place.cell.y / 2.0);
        place.body.contains(pos).then_some(pos)
    }

    pub fn show(&mut self, ui: &Ui, s: &mut Session, id: ViewId, area: Rect, cx: &mut Cx<'_>) {
        let grid = grid(ui, s, id);
        let speed = s.settings().wheel_speed;
        let Some((view, data)) = s.bytes(id) else { return };
        let len = data.len();
        let room = area.width() - PAD - BAR;
        let shape = Shape::new(view, len, room / grid.cell.x);
        let head = Rect::from_min_size(area.min, vec2(area.width(), grid.cell.y + 6.0));
        let body = Rect::from_min_max(pos2(area.left(), head.bottom()), area.max);
        let response = ui.interact(area, keyboard_id(id), Sense::click_and_drag());

        let before = view.width;
        let Some((view, _)) = s.bytes_mut(id) else { return };
        view.set_width(shape.row);
        let (rows, caret) = (view.rows(len), view.head);
        let full = shape.width() * grid.cell.x;
        let Some(v) = s.view_mut(id) else { return };
        if before != shape.row {
            // The bytes at the top stay there.
            v.scroll_row = (v.scroll_row.floor() * before as f64 / shape.row as f64).floor();
        }
        if v.reveal.is_some() {
            let from = shape.digits_at(shape.slot(caret % shape.row)) * grid.cell.x;
            let to = from + shape.digits as f32 * grid.cell.x;
            v.scroll_x = v.scroll_x.clamp((to - room).clamp(0.0, from), from);
        }
        self.scroll.run(ui, v, body, rows, grid.cell.y, speed, caret / shape.row);
        if ui.rect_contains_pointer(area) {
            v.scroll_x -= ui.input(|i| i.smooth_scroll_delta()).x * speed;
        }
        self.drag_across(ui, v, full, body);
        v.scroll_x = v.scroll_x.clamp(0.0, (full - room).max(0.0));
        let left = area.left() + PAD - v.scroll_x;
        self.place = Some(Place { shape, body, left, cell: grid.cell, top: v.scroll_row, len });
        self.mouse(ui, s, id, &response, cx);
        self.draw(ui, s, id, area, head, &grid, cx);
        let Some((view, data)) = s.bytes(id) else { return };
        response.widget_info(|| {
            let byte = data.source.byte(view.head).unwrap_or(0);
            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Byte {byte:02x} at 0x{:X}", view.head))
        });
    }

    /// Dragging the bar under rows that are wider than the tab.
    fn drag_across(&mut self, ui: &Ui, v: &mut notebrace_engine::View, full: f32, body: Rect) {
        let text = across(body);
        if full <= text.width() {
            return;
        }
        let (thumb, scale) = editor::across_thumb(v.scroll_x, full, text);
        let r = ui.interact(thumb.expand(3.0), keyboard_id(v.id).with("across"), Sense::DRAG);
        let Some(pos) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) else {
            self.across = None;
            return;
        };
        let hold = *self.across.get_or_insert(pos.x - thumb.left());
        v.scroll_x = (pos.x - hold - text.left()) * scale;
        ui.ctx().request_repaint();
    }

    fn mouse(&mut self, ui: &Ui, s: &mut Session, id: ViewId, response: &egui::Response, cx: &mut Cx<'_>) {
        let Some(place) = self.place else { return };
        let mac = cfg!(target_os = "macos");
        let (pos, pressed) = ui.input(|i| {
            let press = i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton { button, pressed: true, pos, modifiers } => Some((*button, *pos, *modifiers)),
                _ => None,
            });
            (i.pointer.latest_pos(), press)
        });
        let in_rows = |pos: Pos2| place.body.contains(pos) && pos.x < place.body.right() - BAR;
        if let Some(pos) = pos.filter(|p| response.hovered() && in_rows(*p)) {
            let part = place.shape.part_at(place.spot(pos).1);
            ui.set_cursor_icon(if part == Part::Offset { CursorIcon::Default } else { CursorIcon::Text });
        }
        if let Some((button, pos, held)) = pressed.filter(|(_, pos, _)| response.contains_pointer() && in_rows(*pos) && self.across.is_none()) {
            let column = !mac && held.shift && button == PointerButton::Secondary;
            self.no_menu = column;
            if (button == PointerButton::Secondary || (mac && button == PointerButton::Primary && held.ctrl)) && !column {
                // The menu is about what is selected, or else about the byte it was opened on.
                let at = place.unit_at(pos, place.shape.part_at(place.spot(pos).1), 1).start;
                if s.bytes(id).is_some_and(|(view, _)| !view.selected(place.len).contains(at)) {
                    s.select_bytes(id, at, at, false, None);
                }
            } else {
                self.press(ui, s, id, place, pos, button, &held, column);
            }
        } else if let Some(drag) = self.drag.clone() {
            if !ui.input(|i| i.pointer.button_down(drag.button)) {
                self.drag = None;
            } else if let Some(pos) = pos {
                follow(ui, s, id, place, pos);
                reach(s, id, &place, pos, &drag);
            }
        }
        if !self.no_menu {
            response.context_menu(|ui| menus::entries(ui, s, &menu::bytes(s), cx.theme, cx.acts));
        }
    }

    fn press(&mut self, ui: &Ui, s: &mut Session, id: ViewId, place: Place, pos: Pos2, button: PointerButton, held: &egui::Modifiers, column: bool) {
        let Some((view, _)) = s.bytes(id) else { return };
        let count = self.clicks.press(ui, pos);
        let part = place.shape.part_at(place.spot(pos).1);
        // The same keys that select columns in a text.
        let mac = cfg!(target_os = "macos");
        let rect = part != Part::Offset && (column || button == PointerButton::Middle || (held.alt && (mac || held.shift)));
        let unit = match count {
            _ if part == Part::Offset => place.shape.row,
            _ if rect => 1,
            2 => place.shape.block,
            3 => place.shape.row,
            _ => 1,
        };
        let anchor = if held.shift && !rect { view.anchor..view.anchor + 1 } else { place.unit_at(pos, part, unit) };
        let drag = Drag { part, unit, anchor, rect, button };
        reach(s, id, &place, pos, &drag);
        self.drag = Some(drag);
    }

    fn draw(&self, ui: &Ui, s: &Session, id: ViewId, area: Rect, head: Rect, grid: &Grid, cx: &Cx<'_>) {
        let (Some((view, data)), Some(place)) = (s.bytes(id), self.place) else { return };
        let (Some(v), t, shape) = (s.view(id), cx.theme, place.shape) else { return };
        let (p, rh) = (ui.painter_at(area), grid.cell.y);
        let inner = p.with_clip_rect(place.body.intersect(p.clip_rect()));
        let (selected, inks) = (view.selected(place.len), Inks::new(t));
        let first = place.top.floor() as u64;
        let last = (first + (place.body.height() / rh).ceil() as u64 + 1).min(view.rows(place.len));
        let bytes = data.source.bytes(first * shape.row..last * shape.row);
        let found = data.found_in(first * shape.row..last * shape.row);
        let ground = c(if cx.focused { t.scheme.selection } else { t.scheme.inactive_selection });
        columns(&p, &place, head, view.head % shape.row, grid, t);
        for (row, line) in (first..last).zip(bytes.chunks(shape.row as usize)) {
            let (y, start) = (place.y(row), row * shape.row);
            let band = |from: f32, to: f32| Rect::from_min_max(pos2(place.x(from), y), pos2(place.x(to), y + rh));
            let here = view.head / shape.row == row;
            if here && cx.focused {
                inner.rect_filled(Rect::from_x_y_ranges(area.left()..=area.right() - BAR, y..=y + rh), 0, c(t.scheme.line_highlight));
            }
            let covers = |range: &Range<u64>| range.start < start + shape.row && range.end > start;
            for (from, to) in found.iter().filter(|m| covers(m)).flat_map(|m| shape.stretches(|i| m.contains(&(start + i)))) {
                inner.rect_filled(band(from, to), 2, c(t.scheme.find_match));
            }
            if !view.is_caret() {
                for (from, to) in shape.stretches(|i| selected.contains(start + i)) {
                    inner.rect_filled(band(from, to), 2, ground);
                }
            }
            let ink = c(if here { t.scheme.gutter_active } else { t.scheme.gutter_foreground });
            let offset = LayoutJob::single_section(format!("{start:0width$X}", width = shape.offset), format(&grid.font, ink));
            for (column, job) in
                [(0.0, offset), (shape.digits_at(0), digits(&shape, line, grid, &inks)), (shape.characters_at(0), characters(line, grid, &inks))]
            {
                let galley = inner.layout_job(job);
                inner.galley(pos2(place.x(column), y + grid.pad), galley, Color32::PLACEHOLDER);
            }
            if here {
                let ink = c(t.scheme.caret).gamma_multiply(if cx.focused { cx.caret.max(0.35) } else { 0.5 });
                for (from, to) in shape.stretches(|i| start + i == view.head) {
                    inner.rect_stroke(band(from, to).expand2(vec2(1.5, 0.0)), 3, Stroke::new(1.5, ink), StrokeKind::Inside);
                }
            }
        }
        self.scroll.draw(ui, &p, v, place.body, view.rows(place.len), rh, t);
        let full = shape.width() * grid.cell.x;
        if full > across(place.body).width() {
            editor::draw_across(ui, &p, t, editor::across_thumb(v.scroll_x, full, across(place.body)).0);
        }
    }
}

/// What the bar under the rows stands for.
fn across(body: Rect) -> Rect {
    Rect::from_min_max(body.min, pos2(body.right() - BAR, body.bottom()))
}

/// Past an edge the rows scroll along, faster further out.
fn follow(ui: &Ui, s: &mut Session, id: ViewId, place: Place, pos: Pos2) {
    let body = place.body;
    let beyond = if pos.y < body.top() { pos.y - body.top() } else { (pos.y - body.bottom()).max(0.0) };
    if beyond == 0.0 {
        return;
    }
    let step = f64::from(beyond / place.cell.y).clamp(-20.0, 20.0) * ui.input(|i| f64::from(i.stable_dt.min(0.05))) * 12.0;
    let rows = s.rows_of_bytes(id);
    let Some(v) = s.view_mut(id) else { return };
    v.scroll_row = (v.scroll_row + step).clamp(0.0, super::most(v, rows));
    ui.ctx().request_repaint();
}

/// Selects from what the press took to what is at `pos`.
fn reach(s: &mut Session, id: ViewId, place: &Place, pos: Pos2, drag: &Drag) {
    let pos = pos2(pos.x, pos.y.clamp(place.body.top(), place.body.bottom() - 1.0));
    let to = place.unit_at(pos, drag.part, drag.unit);
    let (anchor, head) = if drag.rect {
        // Right of the end of the file the row above still has bytes.
        let (row, column) = place.spot(pos);
        let at = row * place.shape.row + place.shape.byte_at(column, drag.part);
        let up = if at < place.len { at } else { at.checked_sub(place.shape.row).unwrap_or(to.start) };
        (drag.anchor.start, up)
    } else if to.start >= drag.anchor.start {
        (drag.anchor.start, to.end.max(drag.anchor.end).saturating_sub(1))
    } else {
        (drag.anchor.end.saturating_sub(1), to.start)
    };
    if s.bytes(id).is_some_and(|(v, _)| (v.anchor, v.head, v.rect) != (anchor, head, drag.rect)) {
        s.select_bytes(id, anchor, head, drag.rect, None);
    }
}

/// The line over the rows: which byte of a row each column is.
fn columns(p: &Painter, place: &Place, head: Rect, caret: u64, grid: &Grid, t: &Theme) {
    let shape = place.shape;
    let y = head.center().y - grid.cell.y / 2.0 + grid.pad;
    // Blocks of several bytes are named by their first one.
    for i in (0..shape.row).filter(|i| i.is_multiple_of(shape.block)) {
        let here = caret / shape.block == i / shape.block;
        let ink = c(if here { t.scheme.gutter_active } else { t.scheme.gutter_foreground });
        let galley = p.layout_job(LayoutJob::single_section(format!("{i:02X}"), format(&grid.font, ink)));
        p.galley(pos2(place.x(shape.digits_at(i)), y), galley, Color32::PLACEHOLDER);
    }
    p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, c(t.chrome.border.with_opacity(0.6))));
}

/// Adds text that starts `gap` columns after what is there.
fn add(job: &mut LayoutJob, text: &str, gap: f32, ink: Color32, grid: &Grid) {
    let format = format(&grid.font, ink);
    match job.sections.last_mut() {
        Some(last) if gap == 0.0 && last.format == format => {
            job.text.push_str(text);
            last.byte_range.end = job.text.len().into();
        }
        _ => job.append(text, gap * grid.cell.x, format),
    }
}

fn digits(shape: &Shape, line: &[u8], grid: &Grid, inks: &Inks) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut end = shape.digits_at(0);
    for slot in 0..shape.row {
        let Some(byte) = line.get(shape.slot(slot) as usize) else { continue };
        let at = shape.digits_at(slot);
        let text = if shape.digits == 8 { format!("{byte:08b}") } else { format!("{byte:02x}") };
        add(&mut job, &text, at - end, inks.of(Sort::of(*byte)), grid);
        end = at + shape.digits as f32;
    }
    job
}

fn characters(line: &[u8], grid: &Grid, inks: &Inks) -> LayoutJob {
    let mut job = LayoutJob::default();
    for byte in line {
        let text = if (0x20..0x7F).contains(byte) { char::from(*byte) } else { '\u{b7}' };
        add(&mut job, text.encode_utf8(&mut [0; 4]), 0.0, inks.of(Sort::of(*byte)), grid);
    }
    job
}

#[cfg(test)]
mod tests {
    use notebrace_engine::bytes::Columns;

    use super::*;

    fn shape(shown: Shown, row: u64, block: u64, little: bool, room: f32) -> Shape {
        Shape::new(&BytesView { shown, columns: Columns { row, block, little }, ..BytesView::default() }, 1000, room)
    }

    #[test]
    fn as_many_bytes_as_fit_are_in_a_row() {
        let rows = |shown, block| [400.0, 90.0, 50.0, 10.0].map(|room| shape(shown, 0, block, false, room).row);
        assert_eq!(rows(Shown::Hex, 1), [64, 16, 8, 4]);
        assert_eq!(rows(Shown::Hex, 8), [64, 16, 8, 8]);
        assert_eq!(rows(Shown::Bits, 1), [32, 4, 2, 1]);
        assert_eq!(shape(Shown::Hex, 32, 1, false, 10.0).row, 32);
    }

    #[test]
    fn every_byte_is_found_where_it_is_drawn() {
        for shown in [Shown::Hex, Shown::Bits] {
            for (block, little) in [(1, false), (2, true), (4, false), (4, true), (8, true)] {
                let s = shape(shown, 16, block, little, 0.0);
                for i in 0..16 {
                    let middle = s.digits_at(s.slot(i)) + s.digits as f32 / 2.0;
                    assert_eq!((s.part_at(middle), s.byte_at(middle, Part::Digits)), (Part::Digits, i), "{s:?}");
                    let middle = s.characters_at(i) + 0.5;
                    assert_eq!((s.part_at(middle), s.byte_at(middle, Part::Characters)), (Part::Characters, i), "{s:?}");
                }
                assert_eq!((s.part_at(1.0), s.byte_at(900.0, Part::Characters), s.byte_at(-5.0, Part::Digits)), (Part::Offset, 15, s.slot(0)));
            }
        }
    }

    #[test]
    fn neighbours_are_one_stretch_in_each_column() {
        let s = shape(Shown::Hex, 8, 1, false, 0.0);
        let at = |i| s.digits_at(i);
        assert_eq!(s.stretches(|i| i == 1 || i == 2), [(at(1), at(2) + 2.0), (s.characters_at(1), s.characters_at(3))]);
        assert_eq!(s.stretches(|i| i != 3).len(), 4);
        assert!(s.stretches(|_| false).is_empty());
    }
}
