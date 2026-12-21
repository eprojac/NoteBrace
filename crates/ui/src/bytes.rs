//! A tab that shows the bytes of a file: the bar with the forms to choose from, and under it the one
//! that was chosen.

mod map;
mod picture;
mod rows;
mod strings;
mod values;

use egui::epaint::text::FontFeatures;
use egui::text::TextFormat;
use egui::{Align2, Color32, Context, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use notebrace_engine::bytes::raw::Sort;
use notebrace_engine::bytes::{BytesView, Shown};
use notebrace_engine::view::{Reveal, ViewId};
use notebrace_engine::{Session, View, menu};

use crate::editor::{self, Act, BAR, Cx, keyboard_id};
use crate::settings::controls::{self, At, Edits, HIGH, Item, segments_width};
use crate::theme::{Grid, Theme, c, ui_font};
use crate::{draw, menus};

/// Height of the bar over the bytes.
const TOP: f32 = 42.0;
/// Width of the panel with what bytes mean, and the least width of a tab that has one.
const PANEL: f32 = 268.0;
const WITH_PANEL: f32 = 700.0;

#[derive(Default)]
pub struct BytesUi {
    edits: Edits,
    rows: rows::Rows,
    strings: strings::Strings,
    picture: picture::Picture,
    values: values::Values,
    /// The controls Tab goes through, as they were drawn last.
    controls: Vec<Id>,
}

impl BytesUi {
    /// The first control, or the last one, for Tab and Shift+Tab.
    pub fn control(&self, last: bool) -> Option<Id> {
        if last { self.controls.last() } else { self.controls.first() }.copied()
    }

    /// Whether one of the controls has the keyboard.
    pub fn has_keyboard(&self, ctx: &Context) -> bool {
        ctx.memory(|m| m.focused()).is_some_and(|id| self.controls.contains(&id))
    }

    /// Where a byte is on screen, among the digits or among the characters.
    pub fn place_of(&self, at: u64, character: bool) -> Option<Pos2> {
        self.rows.place_of(at, character)
    }

    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, id: ViewId, rect: Rect, cx: &mut Cx<'_>) {
        s.sync_bytes(id);
        let hidden = s.hides_bytes(id);
        let Some((bytes, data)) = s.bytes(id) else { return };
        let (shown, empty) = (bytes.shown, data.is_empty());
        let t = cx.theme;
        ui.painter().rect_filled(rect, 0, c(t.scheme.background));
        if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(rect) {
            cx.acts.push(Act::Focus(id));
        }
        self.controls.clear();
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), TOP.min(rect.height())));
        let mut area = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
        self.bar(ui, s, id, bar, cx);
        ui.painter().hline(rect.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, c(t.chrome.border)));
        if hidden {
            sentence(ui, area, t, "This file may hold secrets. Its bytes are hidden while Hide Secrets is on.");
        } else if empty {
            sentence(ui, area, t, "This file is empty.");
        } else {
            if shown.has_rows() && rect.width() >= WITH_PANEL {
                let panel = Rect::from_min_max(pos2(area.right() - PANEL, area.top()), area.max);
                area.max.x = panel.left();
                self.values.show(ui, s, id, panel, cx, &mut self.controls);
            }
            match shown {
                Shown::Hex | Shown::Bits => self.rows.show(ui, s, id, area, cx),
                Shown::Text => self.strings.show(ui, s, id, area, cx),
                Shown::Picture => self.picture.show(ui, s, id, area, cx),
                Shown::Map => map::show(ui, s, id, area, cx),
            }
        }
        if cx.dimmed {
            ui.painter().rect_filled(rect, 0, c(t.scheme.background.with_opacity(0.28)));
        }
    }

    /// The forms to choose from on the left, and what belongs to the chosen one on the right.
    fn bar(&mut self, ui: &mut Ui, s: &mut Session, id: ViewId, bar: Rect, cx: &mut Cx<'_>) {
        let Some((view, data)) = s.bytes(id) else { return };
        let (view, t) = (*view, cx.theme);
        let picture = data.is_picture();
        let forms: Vec<Shown> = Shown::ALL.into_iter().filter(|f| picture || *f != Shown::Picture).collect();
        let labels: Vec<(&str, bool)> = forms.iter().map(|f| (f.label(), *f == view.shown)).collect();
        let line = bar.shrink2(vec2(12.0, (bar.height() - HIGH) / 2.0));
        let row = format!("bytes {}", id.0);
        let at = At { t, row: &row, title: "View", dim: false };
        let wide = segments_width(ui.painter(), labels.iter().map(|l| l.0));
        let picked = if wide <= line.width() {
            self.controls.extend((0..labels.len()).map(|i| at.id(i)));
            controls::segments(ui, Rect::from_min_size(line.min, vec2(wide, HIGH)), at, &labels)
        } else {
            self.controls.push(at.id("list"));
            let items: Vec<Item<'_>> = labels.iter().map(|(label, chosen)| Item { label, detail: "", chosen: *chosen }).collect();
            controls::drop_down(
                ui,
                Rect::from_min_size(line.min, vec2(line.width().min(110.0), HIGH)),
                at,
                &mut self.edits,
                view.shown.label(),
                &items,
            )
        };
        let right = Rect::from_min_max(pos2(line.left() + wide.min(line.width()) + 12.0, line.top()), line.max);
        match view.shown {
            Shown::Hex | Shown::Bits => self.columns(ui, s, &view, right, &row, cx),
            Shown::Picture => self.controls.extend(self.picture.controls(ui, right, &row, t)),
            _ => {}
        }
        if let Some(form) = picked.and_then(|i| forms.get(i)) {
            s.show_bytes_as(id, *form);
        }
    }

    /// The button for how many bytes are in a row and how they are put together.
    fn columns(&mut self, ui: &Ui, s: &Session, view: &BytesView, right: Rect, row: &str, cx: &mut Cx<'_>) {
        let wide = right.width().min(if view.columns.block > 1 { 236.0 } else { 160.0 });
        if wide < 60.0 {
            return;
        }
        let row = format!("{row} rows");
        let at = At { t: cx.theme, row: &row, title: "Rows", dim: false };
        let bytes = format!("{} bytes in a row", view.width);
        let text = if view.columns.block > 1 { format!("{bytes}, blocks of {}", view.columns.block) } else { bytes };
        self.controls.push(at.id("list"));
        let b = controls::opener(ui, Rect::from_min_max(pos2(right.right() - wide, right.top()), right.max), at, &text);
        let list = menu::byte_columns(s);
        egui::Popup::menu(&b).gap(4.0).show(|ui| menus::entries(ui, s, &list, cx.theme, cx.acts));
    }
}

/// Something said in the middle of the place where bytes would be.
fn sentence(ui: &Ui, area: Rect, t: &Theme, text: &str) {
    let job = egui::text::LayoutJob::simple(text.to_owned(), ui_font(14.0), c(t.chrome.text_soft), (area.width() - 40.0).clamp(40.0, 420.0));
    let p = ui.painter_at(area);
    let galley = p.layout_job(job);
    let at = area.center() - galley.size() / 2.0;
    p.galley(at, galley, Color32::PLACEHOLDER);
    ui.interact(area, Id::unique(("bytes sentence", area.left() as i32, area.top() as i32)), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// The colour of each sort of byte, in the order of [`Sort::ALL`].
#[derive(Clone, Copy)]
struct Inks([Color32; 5]);

impl Inks {
    fn new(t: &Theme) -> Self {
        let of = |scope: &str| c(t.scheme.style(scope).color);
        Self(Sort::ALL.map(|sort| match sort {
            Sort::Zero => c(t.scheme.foreground.mix(t.scheme.background, 0.72)),
            Sort::Readable => c(t.scheme.foreground),
            Sort::Control => of("keyword"),
            Sort::High => of("number"),
            Sort::Full => of("string"),
        }))
    }

    fn of(&self, sort: Sort) -> Color32 {
        self.0[sort as usize]
    }
}

/// Text in the font of the code, in which characters never join into one.
fn format(font: &FontId, ink: Color32) -> TextFormat {
    TextFormat { font_features: FontFeatures::new([(b"calt", 0), (b"liga", 0)]), ..TextFormat::simple(font.clone(), ink) }
}

/// Whole numbers with a comma after each three digits.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// What scrolls rows: the wheel, the bar beside them, and places that have to come into sight.
#[derive(Default)]
struct Scroll {
    /// Where the bar was taken hold of.
    hold: Option<f64>,
}

impl Scroll {
    /// `rows` there are, each `high`, seen through `area`. `caret` is the row to show when the view asks
    /// for it.
    fn run(&mut self, ui: &Ui, v: &mut View, area: Rect, rows: u64, high: f32, speed: f32, caret: u64) {
        let shown = f64::from(area.height() / high);
        v.rows = shown.floor().max(1.0) as usize;
        let max = most(v, rows);
        if let Some(how) = v.reveal.take() {
            let (row, top) = (caret as f64, v.scroll_row);
            let inside = top <= row && row + 1.0 <= top + shown;
            v.scroll_row = match how {
                Reveal::ForceCentre => row - shown / 2.0,
                Reveal::Centre if !inside => row - shown / 2.0,
                Reveal::Nearest if row < top => row,
                Reveal::Nearest if row + 1.0 > top + shown => row + 1.0 - shown.floor(),
                _ => top,
            };
        }
        if ui.rect_contains_pointer(area) {
            v.scroll_row -= f64::from(ui.input(|i| i.smooth_scroll_delta()).y * speed / high);
        }
        v.scroll_row = v.scroll_row.clamp(0.0, max);
        if max <= 0.0 {
            return;
        }
        let bar = Self::bar(area);
        let r = ui.interact(bar, keyboard_id(v.id).with("bar"), Sense::DRAG);
        let Some(pos) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) else {
            self.hold = None;
            return;
        };
        let (thumb, range) = editor::thumb(bar, v.scroll_row, shown, max);
        let held = if thumb.y_range().contains(pos.y) { pos.y - thumb.top() } else { thumb.height() / 2.0 };
        let hold = *self.hold.get_or_insert(f64::from(held));
        v.scroll_row = ((f64::from(pos.y - bar.top()) - hold) / range.max(1.0) * max).clamp(0.0, max);
        ui.ctx().request_repaint();
    }

    fn bar(area: Rect) -> Rect {
        Rect::from_min_max(pos2(area.right() - BAR, area.top()), area.max)
    }

    fn draw(&self, ui: &Ui, p: &Painter, v: &View, area: Rect, rows: u64, high: f32, t: &Theme) {
        let (bar, max) = (Self::bar(area), most(v, rows));
        if max > 0.0 {
            let thumb = editor::thumb(bar, v.scroll_row, f64::from(area.height() / high), max).0;
            editor::draw_thumb(p, t, thumb, self.hold.is_some() || ui.rect_contains_pointer(bar));
        }
    }
}

/// The last row that can be at the top.
fn most(v: &View, rows: u64) -> f64 {
    rows.saturating_sub(v.rows as u64) as f64
}

/// The grid of the code of a view.
fn grid(ui: &Ui, s: &Session, id: ViewId) -> Grid {
    Grid::new(ui.ctx(), s.doc_of(id).map_or_else(|| s.settings(), |d| &d.settings))
}

/// One line under the bar that says what is below it.
fn headline(ui: &Ui, area: &mut Rect, t: &Theme, text: &str) {
    let line = Rect::from_min_size(area.min, vec2(area.width(), 30.0));
    area.min.y = line.bottom();
    let p = ui.painter_at(line);
    let galley = draw::line(&p, text, ui_font(12.5), c(t.chrome.text_soft), line.width() - 28.0);
    draw::put(&p, line.left() + 14.0, line.center().y, galley);
    ui.interact(line, Id::unique(("bytes headline", line.left() as i32, line.top() as i32)), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

fn label(p: &Painter, at: Pos2, text: &str, ink: Color32) -> Rect {
    draw::label(p, at, Align2::LEFT_CENTER, text, ui_font(12.0), ink)
}
