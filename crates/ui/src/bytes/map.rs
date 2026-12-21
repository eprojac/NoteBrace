//! The whole file at a glance: a tile for each part of it, coloured by the bytes in it, and a band for
//! how random each part is.

use egui::{Color32, CursorIcon, Painter, Pos2, Rect, Rgba, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use notebrace_engine::Session;
use notebrace_engine::bytes::raw::overview::{Part, part_size};
use notebrace_engine::view::ViewId;

use super::{Inks, grouped, headline, label};
use crate::draw;
use crate::editor::{Cx, keyboard_id};
use crate::theme::{Theme, c, ui_font};

const PAD: f32 = 14.0;
const BAND: f32 = 44.0;
const LEGEND: f32 = 30.0;

/// The names of the sorts of bytes, in their order.
const NAMES: [&str; 5] = ["Zeros", "Readable", "Control", "High", "0xFF"];

pub fn show(ui: &Ui, s: &mut Session, id: ViewId, mut area: Rect, cx: &Cx<'_>) {
    let Some((view, data)) = s.bytes(id) else { return };
    let (len, size) = (data.len(), part_size(data.len()));
    let count = len.div_ceil(size);
    let reading = data.summed().map_or_else(String::new, |done| format!(". Reading: {:.0} %", done * 100.0));
    headline(ui, &mut area, cx.theme, &format!("Each tile is {} bytes of the file{reading}", grouped(size)));
    let (t, p) = (cx.theme, ui.painter_at(area));
    let inks = Inks::new(t);
    let inside = area.shrink2(vec2(PAD, 4.0));
    let tiles = Rect::from_min_max(inside.min, inside.max - vec2(0.0, BAND + LEGEND * 2.0));
    let (side, columns) = fit(count, tiles.size());
    let under = tiles.top() + count.div_ceil(columns) as f32 * side + LEGEND * 2.0;
    let band = Rect::from_min_size(pos2(inside.left(), under), vec2(inside.width(), BAND));
    let caret = view.head / size;
    let tile = |i: u64| Rect::from_min_size(tiles.min + vec2((i % columns) as f32 * side, (i / columns) as f32 * side), vec2(side, side));

    let response = ui.interact(area, keyboard_id(id), Sense::click());
    let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| response.hovered()).and_then(|pos| part_at(pos, tiles, side, columns, band, count));
    let gap = if side >= 6.0 { 1.0 } else { 0.0 };
    for i in 0..count {
        let r = tile(i);
        let ink = data.parts.get(i as usize).map_or(c(t.chrome.button), |part| mixed(part, &inks));
        p.rect_filled(Rect::from_min_size(r.min, r.size() - vec2(gap, gap)), 0, ink);
    }
    legend(&p, pos2(inside.left(), band.top() - LEGEND * 1.6), &inks, t);
    let says = "How random. The higher, the more: packed and encrypted parts are at the top";
    let says = draw::line(&p, says, ui_font(12.0), c(t.chrome.text_soft), inside.width());
    draw::put(&p, inside.left(), band.top() - LEGEND * 0.4, says);
    random(&p, band, &data.parts, count, t);
    for (i, ink) in [(Some(caret), c(t.scheme.caret)), (at, c(t.chrome.accent))] {
        let Some(i) = i else { continue };
        p.rect_stroke(tile(i).expand(1.0), 1, Stroke::new(1.5, ink), StrokeKind::Outside);
        p.vline(band.left() + (i as f32 + 0.5) / count as f32 * band.width(), band.y_range(), Stroke::new(1.0, ink));
    }
    let about = |i: u64| described(i * size..(i * size + size).min(len), data.parts.get(i as usize));
    let named = about(caret);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &named));
    let clicked = response.clicked();
    if let Some(i) = at {
        ui.set_cursor_icon(CursorIcon::PointingHand);
        response.on_hover_text_at_pointer(about(i));
    }
    let Some((view, _)) = s.bytes_mut(id) else { return };
    view.tiles = columns;
    let Some(v) = s.view_mut(id) else { return };
    v.reveal = None;
    if let Some(i) = at.filter(|_| clicked) {
        let _ = s.go_to_offset(id, &(i * size).to_string());
    }
}

/// The side of square tiles of which `count` fit into `room`, and how many are in a row.
fn fit(count: u64, room: egui::Vec2) -> (f32, u64) {
    let columns = |side: f32| ((room.x / side).floor() as u64).max(1);
    let fits = |side: &f32| count.div_ceil(columns(*side)) as f32 * side <= room.y;
    let side = (2..=32).rev().map(|n| n as f32).find(fits).unwrap_or(2.0);
    (side, columns(side))
}

/// The part of the file at `pos`, in the tiles or in the band.
fn part_at(pos: Pos2, tiles: Rect, side: f32, columns: u64, band: Rect, count: u64) -> Option<u64> {
    if band.contains(pos) {
        return Some((((pos.x - band.left()) / band.width() * count as f32) as u64).min(count.saturating_sub(1)));
    }
    let from = pos - tiles.min;
    let (column, row) = ((from.x / side) as u64, (from.y / side) as u64);
    let at = row * columns + column;
    (from.x >= 0.0 && from.y >= 0.0 && column < columns && at < count).then_some(at)
}

/// The colours of the bytes in a part, as much of each as there is.
fn mixed(part: &Part, inks: &Inks) -> Color32 {
    let sum = part.shares.iter().zip(inks.0).fold(Rgba::TRANSPARENT, |sum, (share, ink)| sum + Rgba::from(ink) * *share);
    sum.into()
}

fn legend(p: &Painter, mut at: Pos2, inks: &Inks, t: &Theme) {
    for (name, ink) in NAMES.into_iter().zip(inks.0) {
        p.rect_filled(Rect::from_center_size(at + vec2(6.0, 0.0), vec2(11.0, 11.0)), 2, ink);
        at.x = label(p, at + vec2(17.0, 0.0), name, c(t.chrome.text_soft)).right() + 16.0;
    }
}

fn random(p: &Painter, band: Rect, parts: &[Part], count: u64, t: &Theme) {
    p.rect_filled(band, 0, c(t.chrome.button).gamma_multiply(0.5));
    let columns = band.width().floor().max(1.0) as u64;
    for x in 0..columns {
        let from = (x * count / columns) as usize;
        let to = ((x + 1) * count).div_ceil(columns) as usize;
        let Some(list) = parts.get(from..to.min(parts.len())).filter(|l| !l.is_empty()) else { break };
        let how = list.iter().map(|part| part.random).sum::<f32>() / list.len() as f32;
        let bar =
            Rect::from_min_max(pos2(band.left() + x as f32, band.bottom() - how * band.height()), pos2(band.left() + x as f32 + 1.0, band.bottom()));
        p.rect_filled(bar, 0, c(t.chrome.text_faint.mix(t.chrome.accent, how)));
    }
}

/// A part in words: where it is and what is in it.
fn described(range: std::ops::Range<u64>, part: Option<&Part>) -> String {
    let place = format!("0x{:X} to 0x{:X}", range.start, range.end.saturating_sub(1));
    let Some(part) = part else { return format!("{place}: not read yet") };
    let mut shares: Vec<(f32, &str)> = part.shares.into_iter().zip(NAMES).filter(|s| s.0 >= 0.005).collect();
    shares.sort_by(|a, b| b.0.total_cmp(&a.0));
    let list: Vec<String> = shares.iter().map(|(share, name)| format!("{name} {:.0} %", share * 100.0)).collect();
    format!("{place}\n{}\nRandom {:.0} %", list.join(", "), part.random * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_their_place_and_are_found_in_it() {
        assert_eq!(fit(1, vec2(500.0, 300.0)), (32.0, 15));
        let (side, columns) = fit(4096, vec2(800.0, 400.0));
        assert!(4096_u64.div_ceil(columns) as f32 * side <= 400.0 && side >= 8.0, "{side}");
        let tiles = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 60.0));
        let band = Rect::from_min_size(pos2(10.0, 100.0), vec2(100.0, 20.0));
        let at = |x, y| part_at(pos2(x, y), tiles, 20.0, 5, band, 12);
        assert_eq!((at(11.0, 11.0), at(35.0, 35.0), at(9.0, 11.0), at(111.0, 11.0), at(55.0, 55.0)), (Some(0), Some(6), None, None, None));
        assert_eq!((at(10.0, 110.0), at(109.9, 110.0)), (Some(0), Some(11)));
    }

    #[test]
    fn a_part_is_told_in_words() {
        let part = Part { shares: [0.25, 0.75, 0.0, 0.0, 0.001], random: 0.5 };
        assert_eq!(described(0..256, Some(&part)), "0x0 to 0xFF\nReadable 75 %, Zeros 25 %\nRandom 50 %");
        assert_eq!(described(256..300, None), "0x100 to 0x12B: not read yet");
    }
}
