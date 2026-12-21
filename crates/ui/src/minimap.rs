//! The whole text in small, at the right of the code.

use std::sync::Arc;

use egui::{Color32, Mesh, Painter, Rect, Shape, pos2, vec2};
use notebrace_engine::display::Piece;
use notebrace_engine::{Document, View};
use notebrace_syntax::Scope;

use crate::theme::{Theme, c};

/// Height of a line and width of a column, in points.
const LINE: f32 = 2.0;
const COLUMN: f32 = 1.0;

/// What the mesh was made for, so that it is made again only when something differs.
#[derive(Clone, PartialEq)]
struct Key {
    rev: u64,
    first: usize,
    known: usize,
    rect: Rect,
    scheme: String,
    folds: usize,
    rows: usize,
}

#[derive(Default)]
pub struct Minimap {
    made: Option<(Key, Arc<Mesh>)>,
}

/// Where the lines of the minimap are: the first row it shows and the height of all rows.
pub struct Place {
    /// The row at the top of the minimap, with its fraction.
    pub top: f64,
    /// The part on screen in the text.
    pub view: Rect,
    /// How far that part moves for each row the text scrolls.
    pub pace: f64,
}

pub fn place(view: &View, rect: Rect, shown: f64) -> Place {
    let rows = view.display.row_count() as f64;
    let fits = f64::from(rect.height() / LINE);
    // Longer texts scroll in proportion, so that their end comes into view with the text's end.
    let hidden = (rows - fits).max(0.0);
    let range = (rows - shown).max(1.0);
    let top = hidden * (view.scroll_row / range).clamp(0.0, 1.0);
    let y = rect.top() + (view.scroll_row - top) as f32 * LINE;
    let view = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), shown as f32 * LINE));
    Place { top, view, pace: (f64::from(LINE) * (1.0 - hidden / range)).max(0.001) }
}

/// The scroll position that puts the row at `y` in the middle of the text.
pub fn row_at(view: &View, rect: Rect, y: f32, shown: f64) -> f64 {
    place(view, rect, shown).top + f64::from((y - rect.top()) / LINE)
}

impl Minimap {
    pub fn show(&mut self, p: &Painter, doc: &Document, view: &View, theme: &Theme, rect: Rect, shown: f64) {
        let place = place(view, rect, shown);
        let first = place.top.floor() as usize;
        let count = (rect.height() / LINE).ceil() as usize + 1;
        let last_line = view.display.row(&doc.buffer, first + count).line;
        let key = Key {
            rev: doc.buffer.rev(),
            first,
            known: doc.highlighter.valid_to().min(last_line + 1),
            rect,
            scheme: theme.scheme.id.clone(),
            folds: view.folds.len(),
            rows: view.display.row_count(),
        };
        let same = self.made.take().filter(|(made_for, _)| *made_for == key);
        let (_, mesh) = self.made.insert(same.unwrap_or_else(|| (key, Arc::new(draw(doc, view, theme, rect, first, count)))));
        p.with_clip_rect(rect).add(Shape::mesh(mesh.clone()));
    }
}

fn draw(doc: &Document, view: &View, theme: &Theme, rect: Rect, first: usize, count: usize) -> Mesh {
    let mut mesh = Mesh::default();
    let (b, tab) = (&doc.buffer, doc.indent.width.max(1));
    let columns = (rect.width() / COLUMN) as usize;
    let faint = |scope: Scope| c(theme.style(scope).color).gamma_multiply(0.62);
    let mut bar = |from: usize, to: usize, y: f32, color: Color32| {
        let x = rect.left() + 4.0;
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(x + from as f32 * COLUMN, y), pos2(x + to.min(columns) as f32 * COLUMN, y + LINE * 0.7)),
            color,
        );
    };
    for i in first..(first + count).min(view.display.row_count()) {
        let row = view.display.row(b, i);
        let y = rect.top() + (i - first) as f32 * LINE;
        let tokens = doc.highlighter.tokens(row.line);
        let mut column = row.indent;
        for piece in view.display.pieces(b, &row) {
            let range = match piece {
                Piece::Text(range) if range.start <= b.line_end(row.line) && column < columns => range,
                // What stands for a part of the text.
                Piece::Hole(_, stand) if column < columns => {
                    bar(column, column + stand.columns(), y, faint(Scope::Text));
                    column += stand.columns();
                    continue;
                }
                _ => break,
            };
            let text = b.slice_cow(range.start..range.end.min(b.line_end(row.line)).min(range.start + columns * 2));
            let skip = range.start - b.line_start(row.line);
            let mut t = tokens.partition_point(|t| (t.end as usize) <= skip);
            // One bar for each run of characters in one colour.
            let mut run: Option<(usize, Scope)> = None;
            for (at, ch) in text.bytes().enumerate() {
                if column >= columns {
                    break;
                }
                let here = (skip + at) as u32;
                while tokens.get(t).is_some_and(|x| x.end <= here) {
                    t += 1;
                }
                let scope = tokens.get(t).filter(|x| x.start <= here).map_or(Scope::Text, |x| x.scope);
                let blank = ch == b' ' || ch == b'\t';
                if let Some((from, was)) = run
                    && (blank || was != scope)
                {
                    bar(from, column, y, faint(was));
                    run = None;
                }
                if !blank && run.is_none() {
                    run = Some((column, scope));
                }
                // Bytes after the first of a character take no room.
                column += if ch == b'\t' { tab - column % tab } else { usize::from(ch & 0xc0 != 0x80) };
            }
            if let Some((from, scope)) = run {
                bar(from, column, y, faint(scope));
            }
        }
    }
    mesh
}
