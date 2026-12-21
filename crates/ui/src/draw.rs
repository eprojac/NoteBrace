//! Small things drawn in many places.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// What the strip of a title bar does: dragging moves the window, a double click zooms it.
pub fn title_strip(ui: &egui::Ui, strip: &egui::Response) {
    if strip.double_clicked() {
        let large = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!large));
    } else if strip.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// One line of text, cut with an ellipsis when it is wider than `width`.
pub fn line(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    p.layout_job(cut(LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color)), width))
}

pub fn cut(mut job: LayoutJob, width: f32) -> LayoutJob {
    job.break_on_newline = false;
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    job
}

/// `galley` with its middle at `y`. Returns the place it takes.
pub fn put(p: &Painter, x: f32, y: f32, galley: Arc<Galley>) -> Rect {
    let size = galley.size();
    let at = pos2(x, (y - size.y / 2.0).round());
    p.galley(at, galley, Color32::PLACEHOLDER);
    Rect::from_min_size(at, size)
}

/// `text` with the bytes in `positions` in another colour.
pub fn marked(p: &Painter, text: &str, positions: &[usize], font: FontId, color: Color32, mark: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let mut at = 0;
    let mut push = |from: usize, to: usize, color: Color32| {
        if let Some(part) = text.get(from..to).filter(|t| !t.is_empty()) {
            job.append(part, 0.0, TextFormat::simple(font.clone(), color));
        }
    };
    for (i, ch) in text.char_indices() {
        if positions.contains(&i) {
            push(at, i, color);
            at = i + ch.len_utf8();
            push(i, at, mark);
        }
    }
    push(at, text.len(), color);
    p.layout_job(cut(job, width))
}

pub fn label(p: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    p.text(pos, align, text, font, color)
}

pub fn cross(p: &Painter, center: Pos2, r: f32, stroke: Stroke) {
    p.line_segment([center + vec2(-r, -r), center + vec2(r, r)], stroke);
    p.line_segment([center + vec2(r, -r), center + vec2(-r, r)], stroke);
}

pub fn plus(p: &Painter, center: Pos2, r: f32, stroke: Stroke) {
    p.line_segment([center + vec2(-r, 0.0), center + vec2(r, 0.0)], stroke);
    p.line_segment([center + vec2(0.0, -r), center + vec2(0.0, r)], stroke);
}

/// A corner pointing right, or down when `open`.
pub fn arrow(p: &Painter, center: Pos2, r: f32, open: bool, stroke: Stroke) {
    let (a, b, c) =
        if open { (vec2(-r, -r * 0.5), vec2(0.0, r * 0.5), vec2(r, -r * 0.5)) } else { (vec2(-r * 0.5, -r), vec2(r * 0.5, 0.0), vec2(-r * 0.5, r)) };
    p.line(vec![center + a, center + b, center + c], stroke);
}

/// A wave under text.
pub fn wave(p: &Painter, from: f32, to: f32, y: f32, stroke: Stroke) {
    let mut points = Vec::new();
    let (mut x, mut up) = (from, false);
    while x < to + 1.0 {
        points.push(pos2(x.min(to), if up { y - 1.5 } else { y }));
        (x, up) = (x + 2.0, !up);
    }
    p.add(Shape::line(points, stroke));
}

pub fn frame(p: &Painter, rect: Rect, radius: u8, fill: Color32, line: Color32) {
    p.rect(rect, radius, fill, Stroke::new(1.0, line), StrokeKind::Inside);
}

/// A shadow that falls from the line `from..to` at `y`, downwards.
pub fn shade(p: &Painter, x: egui::Rangef, y: f32, height: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        (pos2(x.min, y), color),
        (pos2(x.max, y), color),
        (pos2(x.max, y + height), Color32::TRANSPARENT),
        (pos2(x.min, y + height), Color32::TRANSPARENT),
    ] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}
