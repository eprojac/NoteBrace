//! Lays a row of code out on the grid: text in its colours, folds and white space marks.

use std::ops::Range;

use egui::epaint::text::FontFeatures;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Stroke};
use notebrace_engine::display::{FOLD_COLUMNS, Piece, Row};
use notebrace_engine::holes::{STARS, Stand};
use notebrace_engine::{Document, View};
use notebrace_syntax::{Scope, Token};
use notebrace_text::{cluster_at, cluster_width, pass_columns};

use crate::theme::{Grid, Theme, c};

/// Text drawn in one go from a column on. Characters that do not fill their columns exactly have a
/// chunk of their own, so that nothing after them leaves the grid.
pub struct Chunk {
    pub column: usize,
    pub job: LayoutJob,
    /// The bold parts once more, the rest of them clear: the font has one weight, so bold is drawn
    /// twice.
    pub bold: Option<LayoutJob>,
}

#[derive(Default)]
pub struct Laid {
    pub chunks: Vec<Chunk>,
    /// Folded text and the column of its marker.
    pub folds: Vec<(Range<usize>, usize)>,
    /// Columns of what stands for a part of the text.
    pub holes: Vec<(usize, Stand)>,
    /// `(column, columns, offset, is a tab)`
    pub blanks: Vec<(usize, usize, usize, bool)>,
    /// Coloured grounds: from column, to column.
    pub grounds: Vec<(usize, usize, Color32)>,
    /// Columns in use.
    pub width: usize,
}

pub struct Pen<'a> {
    pub theme: &'a Theme,
    pub grid: &'a Grid,
    pub ligatures: bool,
    /// Columns on screen: text outside them is skipped.
    pub columns: Range<usize>,
    /// Colours for text at some places, such as what is selected or stands under a block.
    pub inks: Option<&'a dyn Fn(usize) -> Option<Color32>>,
    /// Whether the code font has this character.
    pub known: &'a dyn Fn(char) -> bool,
}

struct Line<'p> {
    pen: &'p Pen<'p>,
    out: Laid,
    /// The chunk still being made: its column, all of it, and only the bold parts.
    open: Option<(usize, LayoutJob, LayoutJob)>,
    has_bold: bool,
}

impl Line<'_> {
    fn flush(&mut self) {
        let has_bold = std::mem::take(&mut self.has_bold);
        self.out.chunks.extend(self.open.take().map(|(column, job, bold)| Chunk { column, job, bold: has_bold.then_some(bold) }));
    }

    fn add(&mut self, column: usize, text: &str, scope: Scope, color: Option<Color32>) {
        let style = self.pen.theme.style(scope);
        let ink = color.unwrap_or_else(|| c(style.color));
        let format = |ink: Color32, plain: bool| {
            let line = |on: bool| if on && !plain { Stroke::new(1.0, ink) } else { Stroke::NONE };
            TextFormat {
                font_id: self.pen.grid.font.clone(),
                color: ink,
                italics: style.italic,
                underline: line(style.underline),
                strikethrough: line(style.strike),
                font_features: if self.pen.ligatures { FontFeatures::default() } else { FontFeatures::new([(b"calt", 0), (b"liga", 0)]) },
                ..Default::default()
            }
        };
        let (_, all, bold) = self.open.get_or_insert_with(|| (column, job(), job()));
        append(all, text, format(ink, false));
        append(bold, text, format(if style.bold { ink } else { Color32::TRANSPARENT }, true));
        self.has_bold |= style.bold;
    }
}

fn job() -> LayoutJob {
    LayoutJob {
        break_on_newline: false,
        wrap: egui::text::TextWrapping::no_max_width(),
        direction: egui::epaint::text::TextDirection::LeftToRight,
        ..Default::default()
    }
}

/// Adds `text`, joined to the last section when it looks the same.
fn append(job: &mut LayoutJob, text: &str, format: TextFormat) {
    match job.sections.last_mut() {
        Some(last) if last.format == format => {
            job.text.push_str(text);
            last.byte_range.end = job.text.len().into();
        }
        _ => job.append(text, 0.0, format),
    }
}

/// The scope at `at`, walking on from token `i`.
fn scope_at(tokens: &[Token], i: &mut usize, at: u32) -> Scope {
    while tokens.get(*i).is_some_and(|t| t.end <= at) {
        *i += 1;
    }
    tokens.get(*i).filter(|t| t.start <= at).map_or(Scope::Text, |t| t.scope)
}

/// About how many columns `text` takes: the start is measured, and the rest goes by its characters.
fn rest(text: &str, column: usize, tab: usize) -> usize {
    const MEASURED: usize = 4000;
    const COUNTED: usize = 200_000;
    let part = |most: usize| &text[..text.floor_char_boundary(most)];
    let exact = part(MEASURED);
    let columns = pass_columns(exact, column, usize::MAX, tab).1 - column;
    if exact.len() == text.len() {
        return columns;
    }
    let chars = |t: &str| t.chars().count().max(1) as f64;
    let counted = part(COUNTED);
    let all = chars(counted) * text.len() as f64 / counted.len() as f64;
    (all * columns as f64 / chars(exact)) as usize
}

pub fn lay(doc: &Document, view: &View, row: &Row, pen: &Pen<'_>) -> Laid {
    let b = &doc.buffer;
    let tab = doc.indent.width;
    let mut line = Line { pen, out: Laid::default(), open: None, has_bold: false };
    let mut column = row.indent;
    // Text right of the window is only counted.
    let mut beyond = 0;
    for piece in view.display.pieces(b, row) {
        let range = match piece {
            Piece::Fold(range) => {
                line.flush();
                line.out.folds.push((range, column));
                column += FOLD_COLUMNS;
                continue;
            }
            Piece::Hole(_, stand) => {
                line.flush();
                line.out.holes.push((column, stand));
                if stand == Stand::Stars {
                    // In one colour: that of the text would tell a number from a word.
                    line.add(column, STARS, Scope::Text, None);
                    line.flush();
                }
                column += stand.columns();
                continue;
            }
            Piece::Text(range) => range,
        };
        let number = b.line_of(range.start);
        let start = b.line_start(number);
        let tokens = doc.highlighter.tokens(number);
        let text = b.slice_cow(range.clone());
        let first = (range.start - start) as u32;
        // What is left of the window on a long line.
        let skipped = pen.columns.start.checked_sub(1).map_or(0, |limit| {
            let (bytes, reached) = pass_columns(&text, column, limit, tab);
            column = reached;
            bytes
        });
        let mut i = tokens.partition_point(|t| t.end <= first + skipped as u32);
        let mut at = skipped;
        while at < text.len() && column < pen.columns.end {
            // A character with its accents, a flag or a family is drawn, and steps on, as one.
            let cluster = cluster_at(&text, at);
            let ch = cluster.chars().next().unwrap_or(' ');
            let wide = cluster_width(cluster, column, tab);
            let offset = range.start + at;
            let scope = scope_at(tokens, &mut i, first + at as u32);
            if let Some(ground) = pen.theme.style(scope).background {
                match line.out.grounds.last_mut() {
                    Some(last) if last.1 == column && last.2 == c(ground) => last.1 += wide,
                    _ => line.out.grounds.push((column, column + wide, c(ground))),
                }
            }
            let color = pen.inks.and_then(|ink| ink(offset));
            match ch {
                ' ' => {
                    line.out.blanks.push((column, 1, offset, false));
                    line.add(column, cluster, scope, color);
                }
                '\t' => {
                    line.out.blanks.push((column, wide, offset, true));
                    // No tab is wider than this, whatever the settings say.
                    const SPACES: &str = "                                ";
                    line.add(column, SPACES.get(..wide).unwrap_or(SPACES), scope, color);
                }
                ch if ch.is_control() => line.add(column, "\u{b7}", Scope::Invalid, color),
                ch if wide < 2 && (ch.is_ascii() || wide == 0 || (pen.known)(ch)) => line.add(column, cluster, scope, color),
                _ => {
                    line.flush();
                    line.add(column, cluster, scope, color);
                    line.flush();
                }
            }
            column += wide;
            at += cluster.len();
        }
        beyond += rest(&text[at..], column + beyond, tab);
    }
    line.flush();
    line.out.width = column + beyond;
    line.out
}
