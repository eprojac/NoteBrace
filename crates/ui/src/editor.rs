//! One view of a text: where things are, the mouse, and drawing it all.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use egui::layers::ShapeIdx;
use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use notebrace_config::settings::{IndentLine, VisibleBlanks};
use notebrace_engine::brackets::Pair;
use notebrace_engine::display::{FOLD_COLUMNS, Row};
use notebrace_engine::holes::Stand;
use notebrace_engine::menu::Entry;
use notebrace_engine::request::Panel;
use notebrace_engine::session::After;
use notebrace_engine::tools::diff::{Hunk, HunkKind};
use notebrace_engine::view::Reveal;
use notebrace_engine::{DocKind, Document, Session, View, menu};
use notebrace_text::{Edit, EditKind, Sel, Selections, word_at};
use serde_json::{Value, json};

use crate::clicks::Clicks;
use crate::code::{Laid, Pen, lay};
use crate::draw;
use crate::minimap::{self, Minimap};
use crate::theme::{Grid, Theme, c, ui_font};
use crate::{keys, menus, primary, vim};

pub use notebrace_engine::view::ViewId;

pub const BAR: f32 = 11.0;

/// What a part of the window wants done once it is drawn.
pub enum Act {
    Run(String, Value),
    /// Give the keyboard to this view.
    Focus(ViewId),
    /// Give the keyboard back to the text.
    FocusText,
    /// Back to what had the keyboard before the question.
    FocusBack,
    Ask(crate::modal::Ask),
}

pub fn run(command: &str, args: Value) -> Act {
    Act::Run(command.into(), args)
}

pub struct Cx<'a> {
    pub theme: &'a Theme,
    /// This view has the keyboard.
    pub focused: bool,
    pub dimmed: bool,
    /// How much of the caret shows, from 0 to 1.
    pub caret: f32,
    /// Text an input method is still composing.
    pub preedit: &'a str,
    pub acts: &'a mut Vec<Act>,
}

#[derive(Clone)]
enum Kind {
    Characters,
    Words,
    Lines,
    /// A block between two corners: `(row, column)` of the first one.
    Block(usize, usize),
    /// Moving the selected text.
    Text {
        moved: bool,
    },
}

#[derive(Clone)]
struct Drag {
    kind: Kind,
    /// What the first press took.
    anchor: Range<usize>,
    /// Selections from before that stay.
    keep: Option<Selections>,
    /// Take the text out of the selection instead.
    minus: bool,
    button: PointerButton,
}

pub struct Editor {
    /// The rows on screen and where they are.
    rows: Vec<(usize, f32)>,
    text: Rect,
    pub cell: egui::Vec2,
    drag: Option<Drag>,
    /// A click with the middle button, where that pastes.
    middle: primary::Click,
    clicks: Clicks,
    widest: (u64, usize),
    minimap: Minimap,
    map_drag: Option<f64>,
    /// Where the bar under the text was taken hold of.
    across: Option<f32>,
    /// The right button is selecting, not opening a menu.
    no_menu: bool,
    brackets: Option<((u64, usize, usize, usize), Option<Pair>, Option<(Range<usize>, Range<usize>)>)>,
    spelling: Misspelt,
    known: HashMap<char, bool>,
    /// The misspelt word the menu was opened on, and what it may have been meant to be.
    wrong: Option<(Range<usize>, Vec<String>)>,
    /// Where the newest caret is, for what opens beside it.
    pub caret: Option<Rect>,
    /// What of the text is under the pointer, and where that is on screen.
    pub under: Option<(usize, Pos2)>,
}

impl Editor {
    /// Where the text is on screen.
    pub fn text_area(&self) -> Rect {
        self.text
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            text: Rect::NOTHING,
            cell: vec2(8.0, 18.0),
            drag: None,
            middle: primary::Click::default(),
            clicks: Clicks::default(),
            widest: (0, 0),
            minimap: Minimap::default(),
            map_drag: None,
            across: None,
            no_menu: false,
            brackets: None,
            spelling: HashMap::new(),
            known: HashMap::new(),
            wrong: None,
            caret: None,
            under: None,
        }
    }
}

fn hash(parts: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// Widths of the parts of the gutter.
struct Gutter {
    marks: f32,
    numbers: f32,
    folds: f32,
}

impl Gutter {
    fn new(doc: &Document, grid: &Grid) -> Self {
        let s = &doc.settings;
        if !s.show_gutter {
            return Self { marks: 0.0, numbers: 0.0, folds: 0.0 };
        }
        let digits = doc.buffer.line_count().to_string().len().max(2) as f32;
        Self { marks: 14.0, numbers: if s.line_numbers { digits * grid.cell.x } else { 0.0 }, folds: 16.0 }
    }
    fn width(&self) -> f32 {
        self.marks + self.numbers + self.folds
    }
}

pub fn keyboard_id(view: ViewId) -> Id {
    Id::unique(("editor", view.0))
}

impl Editor {
    pub fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, id: ViewId, rect: Rect, cx: &mut Cx<'_>) {
        let Some((view, doc)) = s.pair(id) else { return };
        let settings = doc.settings.clone();
        let grid = Grid::new(ui.ctx(), &settings);
        let is_output = doc.kind == DocKind::Output;
        let gutter = if is_output { Gutter { marks: 0.0, numbers: 0.0, folds: 8.0 } } else { Gutter::new(doc, &grid) };
        let minimap = settings.minimap && !is_output && !s.focus_mode && rect.width() > 260.0;
        let map_w = if minimap { (settings.minimap_width as f32).min(rect.width() / 4.0) } else { 0.0 };
        let bar = Rect::from_min_max(pos2(rect.right() - BAR, rect.top()), rect.max);
        let map = Rect::from_min_max(pos2(bar.left() - map_w, rect.top()), pos2(bar.left(), rect.bottom()));
        let gutter_rect = Rect::from_min_max(rect.min, pos2(rect.left() + gutter.width(), rect.bottom()));
        let text = Rect::from_min_max(pos2(gutter_rect.right() + settings.text_margin, rect.top()), pos2(map.left(), rect.bottom()));
        (self.text, self.cell) = (text, grid.cell);
        let columns = ((text.width() / grid.cell.x) - 1.0).floor().max(1.0) as usize;
        let shown = f64::from(rect.height() / grid.cell.y);

        // What fits decides where lines wrap, so it comes first.
        let (mut top, resized) = (view.scroll_row, view.columns != columns);
        let anchor = resized.then(|| view.display.row(&doc.buffer, top as usize).start);
        let Some(v) = s.view_mut(id) else { return };
        v.columns = columns;
        v.rows = shown.floor().max(1.0) as usize;
        s.sync_view(id);
        if let (Some(at), Some((view, doc))) = (anchor, s.pair(id))
            && view.display.wrap().is_some()
        {
            top = view.display.row_of(&doc.buffer, at) as f64 + top.fract();
        }

        // The wheel, over any part of the view.
        let response = ui.interact(rect, keyboard_id(id), Sense::click_and_drag());
        let wheel = if ui.rect_contains_pointer(rect) && !s.popup { ui.input(|i| i.smooth_scroll_delta()) } else { egui::Vec2::ZERO };
        let cursor = s.vim_cursor(id);
        let Some((v, doc)) = s.pair_mut(id) else { return };
        v.scroll_row = top;
        reveal(v, doc, &grid, text.width(), shown, &mut self.widest, cursor);
        let speed = settings.wheel_speed;
        v.scroll_row = (v.scroll_row - f64::from(wheel.y * speed / grid.cell.y)).clamp(0.0, v.max_scroll(settings.scroll_beyond_end && !is_output));
        let across = ((self.widest.1 + 4) as f32 * grid.cell.x - text.width()).max(0.0);
        v.scroll_x = if v.display.wrap().is_some() { 0.0 } else { (v.scroll_x - wheel.x * speed).clamp(0.0, across) };
        self.place_rows(s, id, &grid, rect);

        self.map_mouse(ui, s, id, map, bar, shown);
        self.across_mouse(ui, s, id, &grid);
        self.mouse(ui, s, id, &response, &grid, &gutter, gutter_rect, cx);
        s.sync_view(id);

        // Colours down to the last line anyone can see.
        let last = self.rows.last().map_or(0, |r| r.0);
        let Some((v, doc)) = s.pair_mut(id) else { return };
        let mut line = v.display.row(&doc.buffer, last).line + 1;
        if minimap {
            line = line.max(v.display.row(&doc.buffer, (minimap::place(v, map, shown).top + f64::from(map.height() / 2.0)) as usize).line);
        }
        if !doc.highlight_to(line) {
            ui.ctx().request_repaint();
        }
        s.refresh_found(id);

        let Some((view, doc)) = s.pair(id) else { return };
        let t = cx.theme;
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, c(t.scheme.background));
        self.code(ui, &p, s, view, doc, &grid, &gutter, gutter_rect, cx);
        if minimap {
            self.show_minimap(ui, &p, doc, view, t, map, shown);
        }
        bars(ui, &p, view, doc, t, &grid, text, bar, self.widest.1, shown, s.find.highlight);
        if view.scroll_row > 0.05 {
            draw::shade(&p, rect.x_range(), rect.top(), 5.0, c(t.scheme.shadow.with_opacity(0.35)));
        }
        if cx.dimmed {
            p.rect_filled(rect, 0, c(t.scheme.background.with_opacity(0.28)));
        }
        if cx.focused && s.settings_window.is_none() && s.types_text() {
            self.tell_input_method(ui, id, rect);
        }
    }

    /// Finds the place of every row on screen. The old text of an open change takes rows of its own.
    fn place_rows(&mut self, s: &Session, id: ViewId, grid: &Grid, rect: Rect) {
        self.rows.clear();
        let Some((view, doc)) = s.pair(id) else { return };
        let first = view.scroll_row.floor() as usize;
        let mut y = rect.top() - view.scroll_row.fract() as f32 * grid.cell.y;
        for index in first..view.display.row_count() {
            if y >= rect.bottom() {
                break;
            }
            let row = view.display.row(&doc.buffer, index);
            if row.first
                && let Some(hunk) = open_hunk(view, doc, row.line)
            {
                y += hunk.old.len() as f32 * grid.cell.y;
            }
            self.rows.push((index, y));
            y += grid.cell.y;
        }
    }

    pub fn place_of(&self, view: &View, row: usize, column: f32) -> Option<Pos2> {
        let (_, y) = self.rows.iter().find(|(i, _)| *i == row)?;
        Some(pos2(self.text.left() - view.scroll_x + column * self.cell.x, y + self.cell.y / 2.0))
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        let i = self.rows.partition_point(|(_, top)| *top <= y);
        self.rows.get(i.saturating_sub(1)).map(|r| r.0)
    }

    /// The row and the column at `pos`, the column with its fraction.
    fn spot(&self, view: &View, grid: &Grid, pos: Pos2) -> Option<(usize, f32)> {
        Some((self.row_at(pos.y)?, ((pos.x - self.text.left() + view.scroll_x) / grid.cell.x).max(0.0)))
    }

    fn mouse(
        &mut self,
        ui: &egui::Ui,
        s: &mut Session,
        id: ViewId,
        response: &egui::Response,
        grid: &Grid,
        gutter: &Gutter,
        gutter_rect: Rect,
        cx: &mut Cx<'_>,
    ) {
        let mac = cfg!(target_os = "macos");
        let (pos, mods, pressed) = ui.input(|i| {
            let press = i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton { button, pressed: true, pos, modifiers } => Some((*button, *pos, *modifiers)),
                _ => None,
            });
            (i.pointer.latest_pos(), i.modifiers, press)
        });
        let Some((view, doc)) = s.pair(id) else { return };
        let over = response.hovered() && pos.is_some_and(|p| p.x < self.text.right());
        self.under = None;
        if over && let Some(pos) = pos {
            let on_text = pos.x >= gutter_rect.right();
            let spot = self.spot(view, grid, pos);
            let marker = spot.is_some_and(|(row, col)| fold_at(view, doc, row, col).is_some() || dots_at(view, doc, row, col).is_some());
            ui.set_cursor_icon(if !on_text || marker { CursorIcon::Default } else { CursorIcon::Text });
            self.under = spot.filter(|_| on_text).map(|(row, col)| {
                let row = view.display.row(&doc.buffer, row);
                (view.display.offset_at(&doc.buffer, &row, col as usize), pos)
            });
        }

        if pressed.is_some() {
            // Text that has not come for an earlier click is not for this one.
            self.middle = primary::Click::default();
        }
        let on_bar = self.across.is_some();
        if let Some((button, pos, held)) = pressed.filter(|(_, pos, _)| !on_bar && response.contains_pointer() && pos.x < self.text.right()) {
            cx.acts.push(Act::Focus(id));
            // Outside macOS, dragging with Shift and the right button selects a column too.
            let column = !mac && held.shift && button == PointerButton::Secondary;
            self.no_menu = column;
            let menu = button == PointerButton::Secondary || (mac && button == PointerButton::Primary && held.ctrl);
            if pos.x < gutter_rect.right() {
                if button == PointerButton::Primary {
                    self.press_gutter(s, id, pos, gutter, gutter_rect, &held, cx);
                }
            } else if menu && !column {
                self.press_menu(s, id, grid, pos);
            } else if column || matches!(button, PointerButton::Primary | PointerButton::Middle) {
                self.press(ui, s, id, grid, pos, button, &held, cx);
            }
        } else if let Some(drag) = self.drag.clone() {
            let down = ui.input(|i| i.pointer.button_down(drag.button));
            if down && let Some(pos) = pos {
                let still = match drag.kind {
                    Kind::Text { .. } => ui.input(|i| !i.pointer.is_decidedly_dragging()),
                    _ => self.middle.waits(pos),
                };
                if !still {
                    self.drag_to(ui, s, id, grid, pos, drag);
                }
            } else if !down {
                self.release(s, id, grid, pos, drag, mods.alt || (!mac && mods.ctrl));
            }
        }
        if let Some((pos, text)) = self.middle.take(ui) {
            self.paste_at(s, id, grid, pos, text);
        }
        if let Some(Kind::Text { moved: true }) = self.drag.as_ref().map(|d| d.kind.clone()) {
            ui.set_cursor_icon(CursorIcon::Grabbing);
        }
        let entries = if response.context_menu_opened() || response.secondary_clicked() { self.menu(s, id) } else { Vec::new() };
        if !self.no_menu {
            response.context_menu(|ui| menus::entries(ui, s, &entries, cx.theme, cx.acts));
        }
    }

    /// The menu of the text, with what can be done about a misspelt word at its top.
    fn menu(&self, s: &Session, id: ViewId) -> Vec<Entry> {
        let mut out = Vec::new();
        if let Some((range, meant)) = &self.wrong
            && let Some(doc) = s.doc_of(id).filter(|d| range.end <= d.buffer.len())
        {
            let item = |label: String, command: &'static str, args: Value| Entry::Item(menu::Item { label, command, args, checked: None });
            let word = doc.buffer.slice(range.clone());
            out.extend(
                meant.iter().take(6).map(|m| item(m.clone(), "text.replaceRange", json!({"start": range.start, "end": range.end, "text": m}))),
            );
            if !out.is_empty() {
                out.push(Entry::Line);
            }
            out.push(item(format!("Add \u{201c}{word}\u{201d} to Dictionary"), "spelling.add", json!({"word": word})));
            out.push(item("Ignore in This Window".into(), "spelling.add", json!({"word": word, "window": true})));
            out.push(Entry::Line);
        }
        out.extend(menu::text(s));
        out
    }

    fn press_gutter(&mut self, s: &mut Session, id: ViewId, pos: Pos2, gutter: &Gutter, rect: Rect, held: &egui::Modifiers, cx: &mut Cx<'_>) {
        let Some((view, doc)) = s.pair(id) else { return };
        let Some(index) = self.row_at(pos.y) else { return };
        let row = view.display.row(&doc.buffer, index);
        if pos.x > rect.right() - gutter.folds {
            let near_edge = pos.x > rect.right() - 5.0;
            if near_edge && doc.hunks.iter().any(|h| touches(h, row.line)) {
                cx.acts.push(run("diff.toggleHunk", json!({"line": row.line})));
            } else {
                cx.acts.push(run("fold.toggleLine", json!({"line": row.line})));
            }
        } else if pos.x < rect.left() + gutter.marks {
            cx.acts.push(run("bookmark.toggle", json!({"line": row.line})));
        } else {
            let line = line_range(doc, row.start);
            let keep = keys::adding(held).then(|| view.sels.clone());
            let anchor = if held.shift { view.sels.newest().anchor } else { line.start };
            let anchor = if held.shift { line_range(doc, anchor) } else { line };
            let drag = Drag { kind: Kind::Lines, anchor, keep, minus: false, button: PointerButton::Primary };
            let sels = reach(view, doc, &drag, row.start, index, 0);
            s.select_by_mouse(id, sels, true);
            self.drag = Some(drag);
        }
    }

    fn press_menu(&mut self, s: &mut Session, id: ViewId, grid: &Grid, pos: Pos2) {
        let Some((view, doc)) = s.pair(id) else { return };
        let Some((row, col)) = self.spot(view, grid, pos) else { return };
        let at = offset(view, doc, row, col);
        self.wrong = None;
        if doc.settings.check_spelling && !doc.is_large() {
            let word = misspelt(&self.spelling, &mut HashMap::new(), s, view, doc, doc.buffer.line_of(at))
                .into_iter()
                .find(|r| r.start <= at && at <= r.end);
            self.wrong = word.map(|r| (r.clone(), notebrace_engine::spell::suggest(&doc.buffer.slice(r), &doc.settings.spelling_language)));
        }
        if !view.sels.iter().any(|x| !x.is_empty() && x.contains(at)) {
            s.select_by_mouse(id, Selections::caret(at), true);
        }
    }

    fn press(
        &mut self,
        ui: &egui::Ui,
        s: &mut Session,
        id: ViewId,
        grid: &Grid,
        pos: Pos2,
        button: PointerButton,
        held: &egui::Modifiers,
        cx: &mut Cx<'_>,
    ) {
        let Some((view, doc)) = s.pair(id) else { return };
        let Some((row, col)) = self.spot(view, grid, pos) else { return };
        if let Some(line) = fold_at(view, doc, row, col) {
            cx.acts.push(run("fold.toggleLine", json!({"line": line})));
            return;
        }
        // The dots of a long word: a caret among what they stand for shows all of it.
        if button == PointerButton::Primary
            && !held.any()
            && let Some(range) = dots_at(view, doc, row, col)
        {
            s.select_by_mouse(id, Selections::caret(doc.buffer.next_grapheme(range.start)), true);
            self.clicks = Clicks::default();
            return;
        }
        let count = self.clicks.press(ui, pos);
        if count == 2 && doc.kind == DocKind::FindResults {
            cx.acts.push(run("find.openResult", json!({"beside": keys::adding(held)})));
            return;
        }
        if count == 2 && doc.kind == DocKind::Output {
            cx.acts.push(run("go.problemAt", json!({"line": doc.buffer.line_of(offset(view, doc, row, col))})));
            return;
        }
        let at = offset(view, doc, row, col);
        let mac = cfg!(target_os = "macos");
        let block =
            button == PointerButton::Middle || (held.alt && (mac || held.shift)) || (!mac && held.shift && button == PointerButton::Secondary);
        let add = keys::adding(held);
        let minus = add && if mac { held.shift } else { held.alt };
        let newest = view.sels.newest();
        let inside = view.sels.iter().any(|x| !x.is_empty() && x.start() <= at && at < x.end());
        let (kind, anchor) = if block {
            (Kind::Block(row, col.round() as usize), at..at)
        } else if count == 2 {
            (Kind::Words, word(doc, view, row, col))
        } else if count == 3 {
            (Kind::Lines, line_range(doc, at))
        } else if inside && !add && !held.shift && doc.settings.drag_selection && !doc.read_only {
            self.drag = Some(Drag { kind: Kind::Text { moved: false }, anchor: at..at, keep: None, minus: false, button });
            return;
        } else if held.shift && !add {
            (Kind::Characters, newest.anchor..newest.anchor)
        } else {
            (Kind::Characters, at..at)
        };
        // A second click of a double click belongs to the caret the first one made.
        let keep = add.then(|| if count > 1 { without(&view.sels, &anchor) } else { Some(view.sels.clone()) }).flatten();
        // On a caret it takes that one away, but not the only one.
        let over = add && !minus && count == 1 && view.sels.iter().any(|x| x.is_empty() && x.head == at);
        if over && let Some(left) = without(&view.sels, &(at..at)) {
            s.select_by_mouse(id, left, true);
            return;
        }
        let drag = Drag { kind, anchor, keep, minus, button };
        if primary::KEPT && button == PointerButton::Middle {
            // It selects once it is dragged: a click pastes.
            self.middle.press(pos);
        } else {
            let sels = reach(view, doc, &drag, at, row, col.round() as usize);
            s.select_by_mouse(id, sels, count == 1);
        }
        self.drag = Some(drag);
    }

    /// Puts `text` where the middle button was clicked. It was never on the clipboard, so the history
    /// of that does not get it.
    fn paste_at(&self, s: &mut Session, id: ViewId, grid: &Grid, pos: Pos2, text: String) {
        let Some((view, doc)) = s.pair(id).filter(|(_, doc)| !doc.read_only) else { return };
        let Some((row, col)) = self.spot(view, grid, pos) else { return };
        let at = offset(view, doc, row, col);
        let after = After::To(Selections::caret(at + text.len()));
        s.edit(id, vec![Edit::insert(at, text)], after, EditKind::Other);
    }

    fn drag_to(&mut self, ui: &egui::Ui, s: &mut Session, id: ViewId, grid: &Grid, pos: Pos2, drag: Drag) {
        // Past an edge the text scrolls along, faster further out.
        let beyond = if pos.y < self.text.top() { pos.y - self.text.top() } else { (pos.y - self.text.bottom()).max(0.0) };
        if beyond != 0.0 {
            let step = f64::from(beyond / grid.cell.y).clamp(-20.0, 20.0) * ui.input(|i| f64::from(i.stable_dt.min(0.05))) * 12.0;
            let Some((v, doc)) = s.pair_mut(id) else { return };
            v.scroll_row = (v.scroll_row + step).clamp(0.0, v.max_scroll(doc.settings.scroll_beyond_end));
            ui.ctx().request_repaint();
        }
        if matches!(drag.kind, Kind::Text { .. }) {
            self.drag = Some(Drag { kind: Kind::Text { moved: true }, ..drag });
            return;
        }
        let Some((view, doc)) = s.pair(id) else { return };
        let inside = pos2(pos.x, pos.y.clamp(self.text.top(), self.text.bottom() - 1.0));
        let Some((row, col)) = self.spot(view, grid, inside) else { return };
        let sels = reach(view, doc, &drag, offset(view, doc, row, col), row, col.round() as usize);
        if sels != view.sels {
            s.select_by_mouse(id, sels, false);
        }
    }

    fn release(&mut self, s: &mut Session, id: ViewId, grid: &Grid, pos: Option<Pos2>, drag: Drag, copy: bool) {
        self.drag = None;
        let Kind::Text { moved } = drag.kind else { return };
        let Some((view, doc)) = s.pair(id) else { return };
        let Some((row, col)) = pos.and_then(|p| self.spot(view, grid, p)) else { return };
        let at = offset(view, doc, row, col);
        if !moved {
            s.select_by_mouse(id, Selections::caret(at), true);
            return;
        }
        // Drops the selected text here, taking it away from where it was.
        let picked: Vec<Sel> = view.sels.iter().filter(|x| !x.is_empty()).copied().collect();
        if picked.iter().any(|x| x.start() <= at && at <= x.end()) {
            return;
        }
        let text = picked.iter().map(|x| doc.buffer.slice(x.range())).collect::<Vec<_>>().join("\n");
        let before: usize = if copy { 0 } else { picked.iter().filter(|x| x.end() <= at).map(|x| x.end() - x.start()).sum() };
        let start = at - before;
        let mut edits = vec![Edit::insert(at, text.clone())];
        if !copy {
            edits.extend(picked.iter().map(|x| Edit::delete(x.range())));
        }
        s.edit(id, edits, After::To(Selections::one(Sel::new(start, start + text.len()))), EditKind::Other);
    }

    /// The colours are different now.
    pub fn forget_colours(&mut self) {
        self.minimap = Minimap::default();
        self.known.clear();
    }

    /// Escape or typing stops moving text. True when there was something to stop.
    pub fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some_and(|d| matches!(d.kind, Kind::Text { moved: true }))
    }

    /// Dragging the bar under the text.
    fn across_mouse(&mut self, ui: &egui::Ui, s: &mut Session, id: ViewId, grid: &Grid) {
        let Some((view, _)) = s.pair_mut(id) else { return };
        let Some((thumb, scale)) = text_thumb(view, self.text, grid, self.widest.1) else {
            self.across = None;
            return;
        };
        let r = ui.interact(thumb.expand(3.0), keyboard_id(id).with("across"), Sense::click_and_drag());
        let Some(pos) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) else {
            self.across = None;
            return;
        };
        let hold = *self.across.get_or_insert(pos.x - thumb.left());
        view.scroll_x = ((pos.x - hold - self.text.left()) * scale).max(0.0);
        ui.ctx().request_repaint();
    }

    fn map_mouse(&mut self, ui: &egui::Ui, s: &mut Session, id: ViewId, map: Rect, bar: Rect, shown: f64) {
        for (rect, part) in [(map, "map"), (bar, "bar")] {
            if rect.width() < 1.0 {
                continue;
            }
            let r = ui.interact(rect, keyboard_id(id).with(part), Sense::click_and_drag());
            let Some(pos) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) else {
                if self.map_drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
                    self.map_drag = None;
                }
                continue;
            };
            let Some((v, doc)) = s.pair_mut(id) else { return };
            let max = v.max_scroll(doc.settings.scroll_beyond_end);
            if part == "map" {
                let place = minimap::place(v, rect, shown);
                if self.map_drag.is_none() && !place.view.contains(pos) {
                    // A press beside the part on screen brings that place to the middle.
                    v.scroll_row = (minimap::row_at(v, rect, pos.y, shown) - shown / 2.0).clamp(0.0, max);
                }
                // From then on that part goes along with the pointer.
                let y = f64::from(pos.y);
                let hold = *self.map_drag.get_or_insert(y - v.scroll_row * place.pace);
                v.scroll_row = ((y - hold) / place.pace).clamp(0.0, max);
            } else {
                let (thumb, range) = thumb(rect, v.scroll_row, shown, max);
                let hold = *self.map_drag.get_or_insert_with(|| {
                    if thumb.y_range().contains(pos.y) { f64::from(pos.y - thumb.top()) } else { f64::from(thumb.height() / 2.0) }
                });
                v.scroll_row = ((f64::from(pos.y - rect.top()) - hold) / range.max(1.0) * max).clamp(0.0, max);
            }
            ui.ctx().request_repaint();
        }
    }

    fn show_minimap(&mut self, ui: &egui::Ui, p: &Painter, doc: &Document, view: &View, t: &Theme, map: Rect, shown: f64) {
        if doc.settings.minimap_outline {
            p.vline(map.left(), map.y_range(), Stroke::new(1.0, c(t.chrome.border)));
        }
        self.minimap.show(p, doc, view, t, map, shown);
        let window = minimap::place(view, map, shown).view.intersect(map);
        let on = ui.rect_contains_pointer(map) || self.map_drag.is_some();
        p.rect_filled(window, 0, c(t.scheme.minimap_viewport).gamma_multiply(if on { 1.0 } else { 0.55 }));
    }

    fn tell_input_method(&self, ui: &egui::Ui, id: ViewId, rect: Rect) {
        let Some(caret) = self.caret else { return };
        let ime = egui::output::IMEOutput::new(keyboard_id(id), id.0, egui::IMEPurpose::Normal, rect, caret);
        ui.output_mut(|o| o.ime = Some(ime));
    }

    fn pair(&mut self, view: &View, doc: &Document, head: usize) -> (Option<Pair>, Option<(Range<usize>, Range<usize>)>) {
        // Other settings are another value behind the pointer.
        let key = (doc.buffer.rev(), head, doc.highlighter.valid_to(), std::sync::Arc::as_ptr(&doc.settings) as usize);
        if self.brackets.as_ref().is_none_or(|(k, ..)| *k != key) {
            let finder = doc.brackets_at(head);
            let pair = if doc.settings.mark_brackets && !doc.is_large() { finder.touching(head).or_else(|| finder.around(head..head)) } else { None };
            let markup = matches!(doc.language_at(head).key.as_str(), "html" | "xml" | "jsx" | "tsx" | "vue" | "svelte" | "php");
            let tags = if doc.settings.mark_tags && markup && doc.buffer.len() < 1_000_000 {
                notebrace_tools::tag::matching_tag(&doc.buffer.text(), head)
            } else {
                None
            };
            // A line under a bracket outside of the stars would tell that there is another in them.
            let shows = |at: usize| view.display.shows(&doc.buffer, &(at..at + 1));
            self.brackets = Some((key, pair.filter(|p| shows(p.open) && shows(p.close)), tags));
        }
        self.brackets.as_ref().map(|(_, p, t)| (*p, t.clone())).unwrap_or_default()
    }

    #[allow(clippy::too_many_lines)]
    fn code(
        &mut self,
        ui: &egui::Ui,
        p: &Painter,
        s: &Session,
        view: &View,
        doc: &Document,
        grid: &Grid,
        gutter: &Gutter,
        gutter_rect: Rect,
        cx: &Cx<'_>,
    ) {
        let (t, b, set) = (cx.theme, &doc.buffer, &doc.settings);
        let sch = &t.scheme;
        let (cw, rh) = (grid.cell.x, grid.cell.y);
        let left = self.text.left() - view.scroll_x;
        let x = |column: usize| left + column as f32 * cw;
        let inner = p.with_clip_rect(self.text.expand2(vec2(set.text_margin.min(2.0), 0.0)));
        let sels = view.sels.all();
        let newest = view.sels.newest();
        let rows: Vec<(Row, f32)> = self.rows.iter().map(|(i, y)| (view.display.row(b, *i), *y)).collect();
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
        let on_screen = first.0.start..last.0.end;
        let columns = ((view.scroll_x / cw) as usize)..(((view.scroll_x + self.text.width()) / cw) as usize + 2);
        let seen: Vec<Seen> = rows.iter().map(|(row, _)| seen(view, doc, row, &columns)).collect();
        let cursor = s.vim_cursor(view.id);
        let head = cursor.unwrap_or(newest.head);
        let (pair, tags) = self.pair(view, doc, head);
        let has = |line: usize, sels: &[Sel]| {
            let i = sels.partition_point(|x| b.line_of(x.end()) < line);
            sels.get(i).is_some_and(|x| b.line_of(x.head) == line) || sels.get(i + 1).is_some_and(|x| b.line_of(x.head) == line)
        };
        let full = |y: f32| Rect::from_min_max(pos2(gutter_rect.right(), y), pos2(self.text.right(), y + rh));

        // The caret's line.
        let many = sels.len() > 2000;
        if set.tint_caret_line && doc.kind != DocKind::Output && !many {
            for (row, y) in &rows {
                if view.sels.iter().any(|x| x.is_empty() && x.head >= row.start && b.line_of(x.head) == row.line && (x.head <= row.end || row.first))
                    && cx.focused
                {
                    p.rect_filled(full(*y), 0, c(sch.line_highlight));
                    if set.strong_caret_number {
                        p.rect_filled(Rect::from_min_max(pos2(gutter_rect.left(), *y), pos2(gutter_rect.right(), *y + rh)), 0, c(sch.line_highlight));
                    }
                }
            }
        }
        // Column guides.
        for guide in &set.column_guides {
            inner.vline(x(*guide).round() + 0.5, self.text.y_range(), Stroke::new(1.0, c(sch.ruler)));
        }
        self.guides(&inner, b.line_of(head), doc, &rows, grid, t, &x);

        let mut known = std::mem::take(&mut self.known);
        // Only what shows is remembered for the next pass.
        let (before, mut spelling) = (std::mem::take(&mut self.spelling), HashMap::new());
        let font = grid.font.clone();
        for (row, _) in &rows {
            for ch in b.slice_cow(row.start..row.end.min(row.start + 4000)).chars().filter(|ch| !ch.is_ascii()) {
                known.entry(ch).or_insert_with(|| ui.fonts_mut(|f| f.has_glyph(&font, ch) && (f.glyph_width(&font, ch) - cw).abs() < 0.2));
            }
        }
        let knows = |ch: char| known.get(&ch).copied().unwrap_or(false);
        let is_selected = |at: usize| sels.get(sels.partition_point(|x| x.end() <= at)).is_some_and(|x| x.start() <= at);
        // The block of Vim lies under a character, which has to stand out from it whatever its colour is.
        let under = (cx.focused && vim::caret(s) == Some(vim::Caret::Block)).then_some(head);
        let ink = |at: usize| {
            if under == Some(at) { Some(c(sch.foreground)) } else { sch.selection_foreground.filter(|_| is_selected(at)).map(c) }
        };
        let inks = under.is_some() || sch.selection_foreground.is_some();
        let pen = Pen { theme: t, grid, ligatures: set.ligatures, columns, inks: inks.then_some(&ink), known: &knows };
        let laid: Vec<Laid> = rows.iter().map(|(row, _)| lay(doc, view, row, &pen)).collect();
        let widest = laid.iter().map(|l| l.width).max().unwrap_or(0);
        self.widest = if self.widest.0 == doc.buffer.rev() {
            (self.widest.0, self.widest.1.max(widest))
        } else {
            (doc.buffer.rev(), widest.max(self.widest.1.min(widest + 40)))
        };

        // A stretch of text on the rows it covers: `f(rect, goes on to the next row)`.
        let stretch = |range: &Range<usize>, f: &mut dyn FnMut(Rect, bool)| {
            let from = rows.partition_point(|(r, _)| r.end < range.start);
            for ((row, y), seen) in rows.iter().zip(&seen).skip(from) {
                if row.start > range.end || (row.start == range.end && range.start < range.end) {
                    break;
                }
                if range.start > seen.end || range.end < seen.start {
                    continue;
                }
                let start = range.start.max(seen.start);
                let a = if start > row.start {
                    view.display.column_after(b, row, (seen.start, seen.column), start)
                } else if row.first {
                    0
                } else {
                    row.indent
                };
                let z = view.display.column_after(b, row, (start.max(row.start), a), range.end.min(seen.end));
                f(Rect::from_min_max(pos2(x(a), *y), pos2(x(z), *y + rh)), range.end > row.end);
            }
        };
        let visible = |ranges: &[Range<usize>]| {
            let from = ranges.partition_point(|r| r.end < on_screen.start);
            let to = ranges.partition_point(|r| r.start <= on_screen.end);
            from..to.max(from)
        };

        for ((_, y), laid) in rows.iter().zip(&laid) {
            for (from, to, color) in &laid.grounds {
                inner.rect_filled(Rect::from_min_max(pos2(x(*from), *y), pos2(x(*to), y + rh)), 0, *color);
            }
        }
        // Same text as what is selected.
        let lines = if first.0.start == last.0.start { seen.first().map_or(0..0, |s| s.start..s.end) } else { on_screen.clone() };
        for range in same_text(view, doc, set.mark_same_text && sels.len() < 2000, &lines) {
            stretch(&range, &mut |r, _| {
                inner.rect_stroke(r.shrink2(vec2(0.0, 1.0)), 3, Stroke::new(1.0, c(sch.occurrence)), StrokeKind::Inside);
            });
        }
        for range in doc.match_spans.get(visible(&doc.match_spans)).unwrap_or_default() {
            stretch(range, &mut |r, _| {
                inner.rect(
                    r.shrink2(vec2(0.0, 1.0)),
                    3,
                    c(sch.find_match.with_opacity(0.2)),
                    Stroke::new(1.0, c(sch.find_match.with_opacity(0.8))),
                    StrokeKind::Inside,
                );
            });
        }
        // The part of the text Find is limited to.
        if s.find.in_selection && s.panel.is_some_and(|p| p != Panel::Output && p != Panel::Files) {
            for range in view.find_area.get(visible(&view.find_area)).unwrap_or_default() {
                stretch(range, &mut |r, _| {
                    inner.rect_filled(r, 0, c(sch.find_match.with_opacity(0.08)));
                });
            }
        }
        let marked = s.marks(view.id, on_screen.clone());
        for range in &marked {
            let current = *range == newest.range();
            stretch(range, &mut |r, _| {
                let r = r.shrink2(vec2(0.0, 1.0));
                let r = if r.width() < 2.0 { r.expand2(vec2(1.0, 0.0)) } else { r };
                if !current {
                    inner.rect(r, 3, c(sch.find_match.with_opacity(0.25)), Stroke::new(1.0, c(sch.find_match)), StrokeKind::Inside);
                }
            });
        }
        // Selections.
        let ground = if cx.focused { sch.selection } else { sch.inactive_selection };
        let from = sels.partition_point(|x| x.end() < on_screen.start);
        for sel in sels.iter().skip(from).take_while(|x| x.start() <= on_screen.end).filter(|x| !x.is_empty()) {
            stretch(&sel.range(), &mut |r, more| {
                let r = if more { r.with_max_x(r.right() + cw * 0.6) } else { r };
                inner.rect_filled(r, CornerRadius::same(3), c(ground));
            });
        }
        // The match find is at stands in a frame, over the selection that marks it.
        for range in marked.iter().filter(|r| **r == newest.range() && !r.is_empty()) {
            stretch(range, &mut |r, _| {
                inner.rect_stroke(r.shrink2(vec2(0.0, 1.0)), 3, Stroke::new(1.5, c(sch.find_current)), StrokeKind::Inside);
            });
        }
        // White space marks.
        if set.visible_blanks != VisibleBlanks::Never {
            let ink = c(sch.whitespace);
            for ((_, y), laid) in rows.iter().zip(&laid) {
                for (column, wide, offset, tab) in &laid.blanks {
                    if set.visible_blanks == VisibleBlanks::Selected && !is_selected(*offset) {
                        continue;
                    }
                    let mid = y + rh / 2.0;
                    if *tab {
                        let (a, z) = (x(*column) + cw * 0.25, x(column + wide) - cw * 0.25);
                        inner.line_segment([pos2(a, mid), pos2(z, mid)], Stroke::new(1.0, ink));
                        inner.line_segment([pos2(z - 2.5, mid - 2.5), pos2(z, mid)], Stroke::new(1.0, ink));
                        inner.line_segment([pos2(z - 2.5, mid + 2.5), pos2(z, mid)], Stroke::new(1.0, ink));
                    } else {
                        inner.circle_filled(pos2(x(*column) + cw / 2.0, mid), (cw * 0.1).max(0.8), ink);
                    }
                }
            }
        }
        // The text, and under it the block of Vim.
        let below = under.map(|_| inner.add(Shape::Noop));
        for (((row, y), laid), i) in rows.iter().zip(laid).zip(0usize..) {
            for (column, stand) in &laid.holes {
                let r = Rect::from_min_max(pos2(x(*column), y + rh * 0.14), pos2(x(column + stand.columns()), y + rh * 0.86));
                match stand {
                    Stand::Dots => {
                        let r = r.shrink2(vec2(cw * 0.25, rh * 0.08));
                        inner.rect_filled(r, 4, c(sch.fold_marker.with_opacity(0.35)));
                        for d in [-1.0, 0.0, 1.0] {
                            inner.circle_filled(r.center() + vec2(d * cw * 0.55, 0.0), 1.2, c(sch.foreground));
                        }
                    }
                    Stand::Stars => {
                        inner.rect_filled(r, 4, c(sch.fold_marker.with_opacity(0.18)));
                    }
                }
            }
            for chunk in laid.chunks {
                let at = pos2(x(chunk.column), y + grid.pad);
                inner.galley(at, inner.layout_job(chunk.job), Color32::PLACEHOLDER);
                if let Some(bold) = chunk.bold {
                    inner.galley(at + vec2(0.45, 0.0), inner.layout_job(bold), Color32::PLACEHOLDER);
                }
            }
            for (_, column) in &laid.folds {
                let r = Rect::from_min_max(pos2(x(*column) + 2.0, y + rh * 0.22), pos2(x(column + FOLD_COLUMNS) - 2.0, y + rh * 0.8));
                inner.rect_filled(r, 4, c(sch.fold_marker.with_opacity(0.35)));
                for d in [-1.0, 0.0, 1.0] {
                    inner.circle_filled(r.center() + vec2(d * cw * 0.55, 0.0), 1.2, c(sch.foreground));
                }
            }
            let end = rows.get(i + 1).is_none_or(|(next, _)| next.first);
            if end
                && set.errors_beside_lines
                && let Some(problem) = doc.problems.iter().find(|q| q.line == row.line + 1)
            {
                let room = self.text.right() - x(laid.width + 3);
                if room > 60.0 {
                    let g = draw::line(&inner, &s.veiled(&problem.message), ui_font(12.0), c(sch.error), room);
                    draw::put(&inner, x(laid.width + 3), y + rh / 2.0, g);
                }
            }
        }
        // Marks under the text.
        let bracket = Stroke::new(1.0, c(sch.bracket_match));
        let under = |range: Range<usize>| {
            stretch(&range, &mut |r, _| {
                inner.hline(r.x_range(), r.bottom() - 2.0, bracket);
            })
        };
        if let Some(Pair { open, close }) = pair {
            under(open..b.next_grapheme(open));
            under(close..b.next_grapheme(close));
        }
        if let Some((open, close)) = tags {
            under(open);
            under(close);
        }
        for (row, _) in rows.iter().filter(|(r, _)| r.first) {
            let start = b.line_start(row.line);
            let bad = doc.problems.iter().filter(|q| q.line == row.line + 1).map(|q| {
                let at = b.clamp(start + q.column.saturating_sub(1).min(b.line_len(row.line)));
                let end = word_at(b, at, &set.word_breaks).end.max(b.next_grapheme(at)).min(b.line_end(row.line));
                (at..end, sch.error)
            });
            let wrong = misspelt(&before, &mut spelling, s, view, doc, row.line).into_iter().map(|r| (r, sch.misspelling));
            for (range, color) in bad.chain(wrong) {
                stretch(&range, &mut |r, _| {
                    draw::wave(&inner, r.left(), r.right().max(r.left() + cw * 0.8), r.bottom() - 1.0, Stroke::new(1.0, c(color)))
                });
            }
        }
        // Old text of open changes.
        for (row, y) in rows.iter().filter(|(r, _)| r.first) {
            let Some(hunk) = open_hunk(view, doc, row.line) else { continue };
            let base = doc.baseline_text();
            for (i, line) in s.look(doc).lines(&base, hunk.old.clone()).iter().enumerate() {
                let top = y - (hunk.old.len() - i) as f32 * rh;
                let r = full(top).with_min_x(gutter_rect.left());
                p.rect_filled(r, 0, c(sch.diff_deleted.with_opacity(0.14)));
                let text = line.replace('\t', &" ".repeat(doc.indent.width));
                let g = inner.layout_no_wrap(text, grid.font.clone(), c(sch.foreground).gamma_multiply(0.65));
                inner.galley(pos2(x(0), top + grid.pad), g, Color32::PLACEHOLDER);
            }
        }
        self.carets(&inner, below, s, view, doc, &rows, &seen, grid, cx, &x);
        // Where dragged text would land.
        if let Some(Drag { kind: Kind::Text { moved: true }, .. }) = &self.drag
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
            && let Some((index, column)) = self.spot(view, grid, pos)
            && let Some((_, y)) = self.rows.iter().find(|(i, _)| *i == index)
        {
            let at = offset(view, doc, index, column);
            let row = view.display.row(b, index);
            inner.vline(x(view.display.column(b, &row, at)), *y..=*y + rh, Stroke::new(2.0, c(sch.accent)));
        }
        let head = b.line_of(head);
        let active = |line| if cursor.is_some() { line == head } else { has(line, sels) };
        self.gutter(ui, p, view, doc, &rows, grid, gutter, gutter_rect, t, (head, &active));
        self.known = known;
        self.spelling = spelling;
    }

    fn guides(&self, p: &Painter, head: usize, doc: &Document, rows: &[(Row, f32)], grid: &Grid, t: &Theme, x: &dyn Fn(usize) -> f32) {
        let (b, tab) = (&doc.buffer, doc.indent.width.max(1));
        let wanted = &doc.settings.indent_lines;
        if wanted.is_empty() || doc.kind != DocKind::File {
            return;
        }
        let depth = |line: usize| b.indent(line, tab);
        // A blank line is as deep as the shallower of its neighbours.
        let around = |line: usize| -> usize {
            depth(line).unwrap_or_else(|| {
                let up = (line.saturating_sub(60)..line).rev().find_map(depth).unwrap_or(0);
                let down = (line + 1..b.line_count().min(line + 60)).find_map(depth).unwrap_or(0);
                up.min(down)
            })
        };
        let next = if head + 1 < b.line_count() { around(head + 1) } else { 0 };
        let own = around(head);
        // On the line that opens a block the guide of that block is the active one.
        let active = if next > own { own } else { own.saturating_sub(1) / tab * tab };
        let block = |line: usize| -> bool {
            let (a, z) = (line.min(head), line.max(head));
            z - a < 400 && (a..=z).all(|l| l == head || around(l) > active)
        };
        let shows_active = wanted.contains(&IndentLine::Current) && own.max(next) > 0;
        for (row, y) in rows {
            let deep = around(row.line);
            let mut column = 0;
            while column < deep {
                let strong = shows_active && column == active && block(row.line);
                if strong || wanted.contains(&IndentLine::Every) {
                    let color = if strong { t.scheme.guide_active } else { t.scheme.guide };
                    p.vline(x(column).round() + 0.5, *y..=*y + grid.cell.y, Stroke::new(1.0, c(color)));
                }
                column += tab;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn carets(
        &mut self,
        p: &Painter,
        below: Option<ShapeIdx>,
        s: &Session,
        view: &View,
        doc: &Document,
        rows: &[(Row, f32)],
        seen: &[Seen],
        grid: &Grid,
        cx: &Cx<'_>,
        x: &dyn Fn(usize) -> f32,
    ) {
        let (b, set, sch) = (&doc.buffer, &doc.settings, &cx.theme.scheme);
        let rh = grid.cell.y;
        let newest = view.sels.newest_index();
        self.caret = None;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
        let sels = view.sels.all();
        let cursor = s.vim_cursor(view.id);
        let shape = vim::caret(s).unwrap_or(if set.caret_block || view.overwrite { vim::Caret::Block } else { vim::Caret::Line });
        let from = sels.partition_point(|s| s.end() < first.0.start);
        for (i, sel) in sels.iter().enumerate().skip(from).take_while(|(_, s)| s.start() <= last.0.end) {
            // In visual mode the other pieces of a block have no cursor.
            let Some(head) = cursor.map_or(Some(sel.head), |at| (i == newest).then_some(at)) else { continue };
            // At a wrapped line's break the caret stands on the row it starts.
            let at = rows.partition_point(|(r, _)| r.start <= head).saturating_sub(1);
            let Some((row, y)) = rows.get(at).filter(|(r, _)| r.start <= head && (head <= r.end || view.folds.iter().any(|f| f.contains(&head))))
            else {
                continue;
            };
            if i != newest && seen.get(at).is_some_and(|s| head < s.start || head > s.end) {
                continue;
            }
            let column = match seen.get(at) {
                Some(s) if head >= s.start => view.display.column_after(b, row, (s.start, s.column), head),
                _ => view.display.column(b, row, head),
            };
            let wide = if set.caret_thick { 3.0 } else { 2.0 };
            // Vim stands on a whole character: some take two columns. A tab takes many, and is blank.
            let on = s.vim().and_then(|_| b.char_at(head)).filter(|ch| *ch != '\t').map(|_| b.next_grapheme(head).min(row.end));
            let columns = on.map_or(1, |next| view.display.column_after(b, row, (head, column), next).saturating_sub(column).clamp(1, 2));
            let cell = vec2(grid.cell.x * columns as f32, rh);
            let rect = match shape {
                vim::Caret::Line | vim::Caret::Away => Rect::from_min_size(pos2((x(column) - wide / 2.0).round(), *y + 1.0), vec2(wide, rh - 2.0)),
                vim::Caret::Block => Rect::from_min_size(pos2(x(column), *y), cell),
                vim::Caret::Under => Rect::from_min_size(pos2(x(column), *y + rh - 3.0), vec2(cell.x, 3.0)),
            };
            if i == newest {
                self.caret = Some(rect);
                if !cx.preedit.is_empty() && shape != vim::Caret::Away {
                    let g = p.layout_no_wrap(cx.preedit.to_owned(), grid.font.clone(), c(sch.foreground));
                    let r = Rect::from_min_size(rect.min, vec2(g.size().x, rh));
                    p.rect_filled(r, 0, c(sch.background));
                    p.hline(r.x_range(), r.bottom() - 2.0, Stroke::new(1.0, c(sch.foreground)));
                    p.galley(pos2(r.left(), y + grid.pad), g, Color32::PLACEHOLDER);
                }
            }
            if shape == vim::Caret::Away {
                continue;
            }
            if cx.focused {
                let color = c(sch.caret).gamma_multiply(if shape == vim::Caret::Block { 0.5 * cx.caret } else { cx.caret });
                match below.filter(|_| i == newest) {
                    Some(place) => p.set(place, Shape::rect_filled(rect, 0, color)),
                    None => _ = p.rect_filled(rect, 0, color),
                }
            } else if i == newest && sel.is_empty() && doc.kind != DocKind::Output {
                p.rect_filled(rect, 0, c(sch.caret).gamma_multiply(0.3));
            }
        }
    }

    fn gutter(
        &self,
        ui: &egui::Ui,
        p: &Painter,
        view: &View,
        doc: &Document,
        rows: &[(Row, f32)],
        grid: &Grid,
        g: &Gutter,
        rect: Rect,
        t: &Theme,
        (head, active): (usize, &dyn Fn(usize) -> bool),
    ) {
        let (b, set, sch) = (&doc.buffer, &doc.settings, &t.scheme);
        let rh = grid.cell.y;
        if g.width() < 1.0 || doc.kind == DocKind::Output {
            return;
        }
        if sch.gutter_background != sch.background {
            p.rect_filled(rect, 0, c(sch.gutter_background));
        }
        let hovered = ui.rect_contains_pointer(rect);
        let right = rect.right() - g.folds;
        for (row, y) in rows.iter().filter(|(r, _)| r.first) {
            let mid = y + rh / 2.0;
            if set.line_numbers {
                let on = active(row.line) && set.strong_caret_number;
                let n = if set.count_from_caret && row.line != head { row.line.abs_diff(head) } else { row.line + 1 };
                let color = if on { sch.gutter_active } else { sch.gutter_foreground };
                p.text(pos2(right, y + grid.pad), Align2::RIGHT_TOP, n.to_string(), grid.font.clone(), c(color));
            }
            let end = b.line_end(row.line);
            let start = b.line_start(row.line);
            if view.bookmarks.iter().any(|m| start <= *m && *m <= end) {
                let m = pos2(rect.left() + 7.0, mid);
                p.add(egui::Shape::convex_polygon(
                    vec![m + vec2(-3.5, -4.5), m + vec2(3.5, -4.5), m + vec2(3.5, 4.5), m + vec2(0.0, 1.5), m + vec2(-3.5, 4.5)],
                    c(sch.accent),
                    Stroke::NONE,
                ));
            } else if doc.problems.iter().any(|q| q.line == row.line + 1) {
                p.circle_filled(pos2(rect.left() + 7.0, mid), 3.5, c(sch.error));
            }
            let folded = view.folds.iter().any(|f| start <= f.start && f.start <= end);
            if set.fold_arrows
                && (folded
                    || ((hovered || !set.fold_arrows_on_hover)
                        && notebrace_engine::folding::can_fold(b, row.line, doc.language().fold, doc.indent.width)))
            {
                draw::arrow(p, pos2(right + 7.0, mid), 3.5, !folded, Stroke::new(1.3, c(sch.gutter_active)));
            }
        }
        // Changes since the last commit.
        for h in &doc.hunks {
            let color = c(match h.kind {
                HunkKind::Added => sch.diff_added,
                HunkKind::Modified => sch.diff_modified,
                HunkKind::Deleted => sch.diff_deleted,
            });
            let x = rect.right() - 4.0;
            for (_, y) in rows.iter().filter(|(r, _)| h.new.contains(&r.line)) {
                p.rect_filled(Rect::from_min_size(pos2(x, *y), vec2(2.5, rh)), 0, color);
            }
            // Where lines are gone, the mark stands between the others.
            for (_, y) in rows.iter().filter(|(r, _)| h.new.is_empty() && r.first && r.line == h.new.start) {
                p.add(Shape::convex_polygon(vec![pos2(x, y - 3.5), pos2(x + 4.0, *y), pos2(x, y + 3.5)], color, Stroke::NONE));
            }
        }
    }
}

/// Scrolls so that the newest caret shows, when something asked for it.
fn reveal(v: &mut View, doc: &Document, grid: &Grid, width: f32, shown: f64, widest: &mut (u64, usize), cursor: Option<usize>) {
    let max = v.max_scroll(doc.settings.scroll_beyond_end && doc.kind != DocKind::Output);
    let Some(how) = v.reveal.take() else {
        v.scroll_row = v.scroll_row.clamp(0.0, max);
        return;
    };
    let head = cursor.unwrap_or(v.sels.newest().head);
    let row = v.display.row_of(&doc.buffer, head);
    let at = row as f64;
    // Off screen for a jump means scrolling further than a step, so that there is text around it.
    let (above, below) = (v.scroll_row + 1.0, v.scroll_row + shown - 2.0);
    let inside = (above <= at || v.scroll_row <= at && at < 1.0) && at <= below;
    if how == Reveal::Edge {
        v.scroll_to_edge(row, shown);
    }
    v.scroll_row = match how {
        Reveal::ForceCentre => at - shown / 2.0,
        Reveal::Centre if !inside => at - shown / 2.0,
        Reveal::Nearest if at < above => at - 1.0,
        Reveal::Nearest if at > below => at - shown + 2.0,
        _ => v.scroll_row,
    }
    .clamp(0.0, max);
    let place = v.display.row(&doc.buffer, row);
    let column = v.display.column(&doc.buffer, &place, head);
    widest.1 = widest.1.max(column);
    if v.display.wrap().is_none() {
        let x = column as f32 * grid.cell.x;
        let edge = (grid.cell.x * 6.0).min(width / 3.0);
        if x < v.scroll_x + edge {
            v.scroll_x = (x - edge).max(0.0);
        } else if x > v.scroll_x + width - edge {
            v.scroll_x = x - width + edge;
        }
    }
}

fn open_hunk<'d>(view: &View, doc: &'d Document, line: usize) -> Option<&'d Hunk> {
    if view.open_hunks.is_empty() || !view.open_hunks.contains(&line) {
        return None;
    }
    doc.hunks.iter().find(|h| h.new.start == line && !h.old.is_empty())
}

fn touches(h: &Hunk, line: usize) -> bool {
    h.new.contains(&line) || (h.new.is_empty() && h.new.start == line)
}

fn offset(view: &View, doc: &Document, row: usize, column: f32) -> usize {
    view.display.offset_at(&doc.buffer, &view.display.row(&doc.buffer, row), column.round() as usize)
}

/// The first line of the fold whose marker is at `column` of `row`.
fn fold_at(view: &View, doc: &Document, row: usize, column: f32) -> Option<usize> {
    let r = view.display.row(&doc.buffer, row);
    view.folds.iter().filter(|f| r.start <= f.start && f.end <= r.end).find_map(|f| {
        let at = view.display.column(&doc.buffer, &r, f.start) as f32;
        (at <= column && column < at + FOLD_COLUMNS as f32).then(|| doc.buffer.line_of(f.start))
    })
}

/// What the dots at `column` of `row` stand for.
fn dots_at(view: &View, doc: &Document, row: usize, column: f32) -> Option<Range<usize>> {
    let place = view.display.row(&doc.buffer, row);
    view.display.hole_at(&doc.buffer, &place, column as usize).filter(|(_, stand)| *stand == Stand::Dots).map(|(range, _)| range)
}

fn line_range(doc: &Document, at: usize) -> Range<usize> {
    let line = doc.buffer.line_of(at);
    doc.buffer.line_start(line)..doc.buffer.line_end_full(line)
}

/// The word under the pointer, which is the one the character under it belongs to.
fn word(doc: &Document, view: &View, row: usize, column: f32) -> Range<usize> {
    let at = view.display.offset_at(&doc.buffer, &view.display.row(&doc.buffer, row), column.floor() as usize);
    word_at(&doc.buffer, at, &doc.settings.word_breaks)
}

/// `sels` without the ones that touch `range`.
fn without(sels: &Selections, range: &Range<usize>) -> Option<Selections> {
    Selections::from_vec(sels.iter().filter(|x| x.end() < range.start || x.start() > range.end).copied().collect())
}

/// What is selected when a drag has come to `at`, on `row` at `column`.
fn reach(view: &View, doc: &Document, drag: &Drag, at: usize, row: usize, column: usize) -> Selections {
    let b = &doc.buffer;
    let grown = |unit: Range<usize>| {
        if unit.start < drag.anchor.start {
            Sel::new(drag.anchor.end, unit.start)
        } else {
            Sel::new(drag.anchor.start, unit.end.max(drag.anchor.end))
        }
    };
    let new: Vec<Sel> = match drag.kind {
        Kind::Characters | Kind::Text { .. } => vec![Sel::new(drag.anchor.start, at)],
        Kind::Words => {
            let unit = word_at(b, at, &doc.settings.word_breaks);
            vec![grown(if drag.anchor.start <= at && at <= drag.anchor.end { drag.anchor.clone() } else { unit })]
        }
        Kind::Lines => vec![grown(line_range(doc, at))],
        Kind::Block(from, start) => {
            let rows = from.min(row)..=from.max(row);
            let (a, z) = (start.min(column), start.max(column));
            let mut out = Vec::new();
            for i in rows {
                let r = view.display.row(b, i);
                // Rows that end before the block are left out, unless the block has no width.
                if a < z && view.display.column(b, &r, r.end) <= a && from != row {
                    continue;
                }
                let (one, two) = (view.display.offset_at(b, &r, start), view.display.offset_at(b, &r, column));
                out.push(Sel::new(one, two));
            }
            if row < from {
                out.reverse();
            }
            out
        }
    };
    let new = if new.is_empty() { vec![Sel::caret(at)] } else { new };
    let Some(keep) = &drag.keep else { return Selections::with_newest(new.clone(), new.len() - 1) };
    if drag.minus {
        let left: Vec<Sel> = keep.iter().flat_map(|k| cut(k, &new)).collect();
        return Selections::from_vec(left).unwrap_or_else(|| keep.clone());
    }
    let mut all: Vec<Sel> =
        keep.iter().filter(|k| !new.iter().any(|n| !n.is_empty() && k.start() < n.end() && n.start() < k.end())).copied().collect();
    all.extend(new);
    let last = all.len() - 1;
    Selections::with_newest(all, last)
}

/// What is left of `sel` without the text of `holes`.
fn cut(sel: &Sel, holes: &[Sel]) -> Vec<Sel> {
    if sel.is_empty() {
        let hit = holes.iter().any(|h| h.start() <= sel.head && sel.head <= h.end());
        return if hit { Vec::new() } else { vec![*sel] };
    }
    let mut parts = vec![sel.range()];
    for h in holes {
        parts = parts.into_iter().flat_map(|p| [p.start..p.end.min(h.start()), p.start.max(h.end())..p.end]).filter(|p| p.start < p.end).collect();
    }
    parts.into_iter().map(|p| sel.with_range(p)).collect()
}

/// The part of a row that can be seen.
struct Seen {
    start: usize,
    end: usize,
    /// The display column of `start`.
    column: usize,
}

/// What can be seen of `row`. A line of megabytes has thousands of matches and carets, and finding
/// the column of each one costs a walk along the line, so that starts where the window does.
fn seen(view: &View, doc: &Document, row: &Row, columns: &Range<usize>) -> Seen {
    if row.end - row.start < 500 {
        return Seen { start: row.start, end: row.end, column: row.indent };
    }
    let at = |column: usize| view.display.offset_at(&doc.buffer, row, column);
    // Behind the end of a wrapped row there is its last character.
    let end = Some(at(columns.end + 4)).filter(|end| doc.buffer.next_grapheme(*end) < row.end).unwrap_or(row.end);
    if columns.start <= 4 {
        return Seen { start: row.start, end, column: row.indent };
    }
    let start = at(columns.start - 4);
    Seen { start, end, column: view.display.column(&doc.buffer, row, start) }
}

/// Places on screen that read like the selected word or phrase.
fn same_text(view: &View, doc: &Document, on: bool, visible: &Range<usize>) -> Vec<Range<usize>> {
    let sel = view.sels.newest();
    if !on || sel.is_empty() || sel.end() - sel.start() > 200 || doc.kind == DocKind::Output {
        return Vec::new();
    }
    let b = &doc.buffer;
    let text = b.slice(sel.range());
    let word = word_at(b, sel.start(), &doc.settings.word_breaks) == sel.range();
    // What stands behind stars is not told by marking it elsewhere, nor the other way round.
    let shows = |range: &Range<usize>| view.display.shows(b, range);
    if !word || !shows(&sel.range()) || text.trim().is_empty() || text.contains('\n') || visible.end - visible.start > 400_000 {
        return Vec::new();
    }
    // A little more, for a place that is cut by the edge.
    let visible = b.clamp(visible.start.saturating_sub(text.len()))..visible.end + text.len();
    let shown = b.slice_cow(visible.clone());
    shown
        .match_indices(text.as_str())
        .map(|(i, m)| visible.start + i..visible.start + i + m.len())
        .filter(|r| *r != sel.range() && word_at(b, r.start, &doc.settings.word_breaks) == *r && shows(r))
        .collect()
}

/// Misspelt words of each line that was drawn, by what the line says.
type Misspelt = HashMap<u64, Vec<Range<usize>>>;

/// Misspelt words of a line that show, which were often known `before`.
fn misspelt(before: &Misspelt, now: &mut Misspelt, s: &Session, view: &View, doc: &Document, line: usize) -> Vec<Range<usize>> {
    if !doc.settings.check_spelling || doc.is_large() || doc.buffer.is_long(line) {
        return Vec::new();
    }
    let key = hash((
        doc.buffer.line(line).as_ref(),
        doc.lang().0,
        doc.settings.spelling_additions.len(),
        doc.settings.spelling_passes.len(),
        &doc.settings.spelling_language,
        doc.highlighter.tokens(line).len(),
    ));
    let start = doc.buffer.line_start(line);
    let words = now.entry(key).or_insert_with(|| before.get(&key).cloned().unwrap_or_else(|| s.misspelt(doc, line)));
    words.iter().map(|r| start + r.start..start + r.end).filter(|r| view.display.shows(&doc.buffer, r)).collect()
}

/// The handle of the bar beside rows, and the way it can go.
pub fn thumb(bar: Rect, scroll: f64, shown: f64, max: f64) -> (Rect, f64) {
    let part = (shown / (shown + max)).clamp(0.02, 1.0);
    let height = (bar.height() * part as f32).max(28.0).min(bar.height());
    let range = f64::from(bar.height() - height);
    let top = if max > 0.0 { (scroll / max * range) as f32 } else { 0.0 };
    (Rect::from_min_size(pos2(bar.left(), bar.top() + top), vec2(bar.width(), height)), range)
}

pub fn draw_thumb(p: &Painter, t: &Theme, r: Rect, over: bool) {
    let color = if over { t.chrome.scrollbar_hover } else { t.chrome.scrollbar };
    p.rect_filled(r.shrink2(vec2(if over { 2.0 } else { 3.0 }, 1.0)), 4, c(color));
}

/// The handle of the bar under the text. Nothing when all of the text fits.
fn text_thumb(view: &View, text: Rect, grid: &Grid, widest: usize) -> Option<(Rect, f32)> {
    let full = (widest + 4) as f32 * grid.cell.x;
    let fits = view.display.wrap().is_some() || full <= text.width() + grid.cell.x * 4.0;
    if fits { None } else { Some(across_thumb(view.scroll_x, full, text)) }
}

/// The handle of the bar under something `full` wide, and how many points one point of it stands for.
pub fn across_thumb(scroll_x: f32, full: f32, text: Rect) -> (Rect, f32) {
    let wide = (text.width() * text.width() / full).max(28.0).min(text.width());
    let scale = (full - text.width()) / (text.width() - wide).max(1.0);
    let x = text.left() + (scroll_x / scale).min(text.width() - wide);
    (Rect::from_min_size(pos2(x, text.bottom() - 8.0), vec2(wide, 5.0)), scale)
}

pub fn draw_across(ui: &egui::Ui, p: &Painter, t: &Theme, r: Rect) {
    let over = ui.rect_contains_pointer(r.expand(3.0));
    p.rect_filled(if over { r.expand(1.0) } else { r }, 4, c(if over { t.chrome.scrollbar_hover } else { t.chrome.scrollbar }));
}

fn bars(
    ui: &egui::Ui,
    p: &Painter,
    view: &View,
    doc: &Document,
    t: &Theme,
    grid: &Grid,
    text: Rect,
    bar: Rect,
    widest: usize,
    shown: f64,
    highlight: bool,
) {
    let max = view.max_scroll(doc.settings.scroll_beyond_end && doc.kind != DocKind::Output);
    if max > 0.0 {
        let over = ui.rect_contains_pointer(bar);
        draw_thumb(p, t, thumb(bar, view.scroll_row, shown, max).0, over);
        // Where the matches of find are in the whole text.
        let rows = shown + max;
        let marks = if view.found.len() > 4000 || !highlight { &[][..] } else { &view.found[..] };
        for m in marks {
            let y = bar.top() + (view.display.row_of(&doc.buffer, m.start) as f64 / rows) as f32 * bar.height();
            p.rect_filled(Rect::from_min_size(pos2(bar.left() + 3.0, y), vec2(bar.width() - 6.0, 2.0)), 0, c(t.scheme.find_match));
        }
    }
    if let Some((r, _)) = text_thumb(view, text, grid, widest) {
        draw_across(ui, p, t, r);
    }
}
