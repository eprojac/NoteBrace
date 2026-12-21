//! The panel at the bottom: Find, Replace, Find in Files, quick find, and the output of builds.

use egui::{Align2, Id, Key, Modifiers, Rect, Sense, Stroke, TextEdit, Ui, Vec2, pos2, vec2};
use notebrace_engine::Session;
use notebrace_engine::find::MARKED;
use notebrace_engine::request::Panel;
use serde_json::json;

use crate::draw;
use crate::editor::{Cx, Editor, run};
use crate::overlay::select_all;
use crate::theme::{c, ui_font};

const LINE: f32 = 34.0;
const FIELD: f32 = 26.0;

#[derive(Default)]
pub struct PanelUi {
    /// Put the keyboard in the first field, its text selected.
    pub focus: bool,
    /// The field that had the keyboard last.
    last: usize,
    /// The field and where in its earlier entries the arrow keys are.
    earlier: Option<(usize, usize)>,
    pub output: Editor,
    /// Height of the output panel.
    pub height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Field {
    Pattern,
    Replacement,
    Filter,
}

pub fn field(name: usize) -> Id {
    Id::unique(("panel field", name))
}

/// Which of the panel's fields has the keyboard.
fn focused(ctx: &egui::Context) -> Option<usize> {
    let now = ctx.memory(|m| m.focused())?;
    (0..3).find(|i| field(*i) == now)
}

pub fn has_keyboard(ctx: &egui::Context) -> bool {
    focused(ctx).is_some()
}

/// How many rows of fields a panel has, and how many for its buttons when they have rows of their own:
/// beside the fields of a narrow window there is no room for them.
fn rows(panel: Panel, width: f32) -> (f32, f32) {
    let (fields, buttons) = match panel {
        Panel::Find => (1.0, 1.0),
        Panel::Replace => (2.0, 2.0),
        Panel::Files => (3.0, 1.0),
        Panel::Live | Panel::Output => return (1.0, 0.0),
    };
    (fields, if width < 700.0 { buttons } else { 0.0 })
}

impl PanelUi {
    /// How high the panel is in a window of this size.
    pub fn needs(&mut self, s: &Session, window: Vec2) -> f32 {
        if self.height < 1.0 {
            self.height = 240.0;
        }
        match s.panel {
            None => 0.0,
            Some(Panel::Output) => self.height.clamp(60.0, (window.y - 120.0).max(60.0)),
            Some(panel) => {
                let (fields, buttons) = rows(panel, window.x);
                LINE * (fields + buttons) + 8.0
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, rect: Rect, cx: &mut Cx<'_>) {
        let Some(panel) = s.panel else { return };
        let h = cx.theme.chrome;
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, c(h.panel));
        p.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, c(h.border)));
        ui.interact(rect, Id::unique("panel ground"), Sense::click());
        if panel == Panel::Output {
            self.show_output(ui, s, rect, cx);
            return;
        }
        let row = |i: f32| Rect::from_min_size(pos2(rect.left() + 10.0, rect.top() + 4.0 + LINE * i), vec2(rect.width() - 20.0, LINE));
        let first = row(0.0);
        let (fields, own_rows) = rows(panel, rect.width());
        let narrow = own_rows > 0.0;
        // The row of the first buttons.
        let tools = if narrow { fields } else { 0.0 };
        let mut left = first.left();
        let options: &[(&str, &str, &str, bool)] = &[
            (".*", "regex", "Regular expression", s.find.options.regex),
            ("Aa", "case", "Match case", s.find.options.case_sensitive),
            ("\u{201c}\u{201d}", "word", "Whole words", s.find.options.whole_word),
            ("\u{21bb}", "wrap", "Go on at the other end", s.find.wrap),
            ("\u{2263}", "selection", "Only in the selection", s.find.in_selection),
            ("\u{25ad}", "highlight", "Mark every match", s.find.highlight),
        ];
        let files: &[(&str, &str, &str, bool)] = &[
            (".*", "regex", "Regular expression", s.find.options.regex),
            ("Aa", "case", "Match case", s.find.options.case_sensitive),
            ("\u{201c}\u{201d}", "word", "Whole words", s.find.options.whole_word),
            ("\u{2261}", "context", "Show the lines around", s.find.context),
        ];
        let bytes: &[(&str, &str, &str, bool)] = &[
            ("01", "bytes", "Look for bytes, such as de ad be ef", s.find.means_bytes()),
            ("Aa", "case", "Match case", s.find.options.case_sensitive),
            ("\u{21bb}", "wrap", "Go on at the other end", s.find.wrap),
            ("\u{25ad}", "highlight", "Mark every match", s.find.highlight),
        ];
        let shown = match panel {
            Panel::Files => files,
            Panel::Live | Panel::Find | Panel::Replace if in_bytes(s) => bytes,
            Panel::Live => &options[..3],
            _ => options,
        };
        let mut switched = None;
        for (sign, option, tip, on) in shown {
            let r = Rect::from_center_size(pos2(left + 14.0, row(tools).center().y), vec2(28.0, FIELD));
            if toggle(ui, &p, r, sign, tip, *on, cx) {
                switched = Some(*option);
            }
            left += 31.0;
        }
        if panel == Panel::Replace {
            let r = Rect::from_center_size(pos2(first.left() + 14.0, row(tools + 1.0).center().y), vec2(28.0, FIELD));
            if toggle(ui, &p, r, "Ab", "Keep the case of what is replaced", s.find.options.preserve_case, cx) {
                switched = Some("preserveCase");
            }
        }
        if let Some(option) = switched {
            cx.acts.push(run("find.toggle", json!({"option": option})));
        }
        left = if narrow { first.left() } else { left + 6.0 };
        let label = |r: Rect, text: &str| {
            draw::label(&p, pos2(left + 54.0, r.center().y), Align2::RIGHT_CENTER, text, ui_font(12.5), c(h.text_soft));
        };
        let from = left + 62.0;
        let buttons: &[&[(&str, &str)]] = match panel {
            Panel::Find => &[&[("Find", "find.next"), ("Previous", "find.previous"), ("All", "find.selectAll")]],
            Panel::Replace => &[
                &[("Find", "find.next"), ("Previous", "find.previous"), ("All", "find.selectAll")],
                &[("Replace", "find.replaceNext"), ("Replace All", "find.replaceAll")],
            ],
            Panel::Files if narrow => &[&[("Find", "find.inFiles"), ("Replace", "find.replaceInFiles")]],
            Panel::Files => &[&[("Find", "find.inFiles")], &[], &[("Replace", "find.replaceInFiles")]],
            _ => &[],
        };
        let edge_of_fields = rect.right() - 36.0;
        let mut edge = edge_of_fields;
        for (i, list) in buttons.iter().enumerate() {
            let y = row(tools + i as f32).center().y;
            let mut right = if narrow { first.right() } else { edge_of_fields };
            for (text, command) in list.iter().rev() {
                let on = s.is_enabled(command);
                let g = draw::line(&p, text, ui_font(12.5), c(if on { h.button_text } else { h.text_faint }), 200.0);
                let r = Rect::from_min_max(pos2(right - g.size().x - 22.0, y - FIELD / 2.0), pos2(right, y + FIELD / 2.0));
                let b = ui.interact(r, Id::unique(("panel button", *command)), Sense::click());
                p.rect_filled(r, 5, c(if b.hovered() && on { h.button_hover } else { h.button }));
                draw::put(&p, r.center().x - g.size().x / 2.0, r.center().y, g);
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, *text));
                if b.clicked() {
                    cx.acts.push(run(command, json!({})));
                }
                right = r.left() - 6.0;
            }
            if !narrow {
                edge = edge.min(right);
            }
        }
        let place = |i: f32| Rect::from_min_max(pos2(from, row(i).center().y - FIELD / 2.0), pos2(edge - 4.0, row(i).center().y + FIELD / 2.0));
        let close = Rect::from_center_size(pos2(rect.right() - 18.0, first.center().y), vec2(22.0, 22.0));
        let b = ui.interact(close, Id::unique("close panel"), Sense::click());
        if b.hovered() {
            p.rect_filled(close, 5, c(h.button_hover));
        }
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close panel"));
        draw::cross(&p, close.center(), 4.0, Stroke::new(1.4, c(h.text_soft)));
        if b.clicked() {
            cx.acts.push(run("view.closePanel", json!({})));
        }

        self.keys(ui, s, panel, cx);
        label(first, "Find");
        let before = s.find.pattern.clone();
        self.edit(ui, s, Field::Pattern, place(0.0), cx);
        if s.find.pattern != before {
            let go = panel == Panel::Live || (panel != Panel::Files && s.find.highlight);
            s.find_changed(go);
        }
        match panel {
            Panel::Replace => {
                label(row(1.0), "Replace");
                self.edit(ui, s, Field::Replacement, place(1.0), cx);
            }
            Panel::Files => {
                label(row(1.0), "Look in");
                self.edit(ui, s, Field::Filter, place(1.0), cx);
                label(row(2.0), "Replace");
                self.edit(ui, s, Field::Replacement, place(2.0), cx);
            }
            _ => {}
        }
        if std::mem::take(&mut self.focus) {
            ui.memory_mut(|m| m.request_focus(field(0)));
            select_all(ui, field(0), 0, s.find.pattern.chars().count());
            self.last = 0;
        } else if switched.is_some() {
            // The click took the keyboard from the field. What is typed next would replace the match.
            ui.memory_mut(|m| m.request_focus(field(self.last)));
        }
        let focused = focused(ui.ctx());
        self.last = focused.unwrap_or(self.last);
        s.panel_focused = focused.is_some();
    }

    fn edit(&mut self, ui: &mut Ui, s: &mut Session, what: Field, r: Rect, cx: &Cx<'_>) {
        let h = &cx.theme.chrome;
        let id = field(what as usize);
        let on = ui.memory(|m| m.has_focus(id));
        let problem = s.find.error.clone().or_else(|| s.find.slow.clone());
        let wrong = what == Field::Pattern && problem.is_some() && !s.find.pattern.is_empty();
        let none = what == Field::Pattern
            && s.panel != Some(Panel::Files)
            && !s.find.pattern.is_empty()
            && s.active_view().is_some_and(|v| s.match_position(v).1 == 0 && !is_counting(s));
        let line = if wrong {
            h.error
        } else if on {
            h.input_focus
        } else {
            h.input_border
        };
        draw::frame(ui.painter(), r, 5, c(h.input), c(line));
        // Position and number of matches stand at the end of the field, and behind the place to look in
        // what was not looked at.
        let mut room = r;
        let mut note = |text: &str, color| {
            let g = draw::line(ui.painter(), text, ui_font(11.5), c(color), r.width() * 0.5);
            let at = draw::put(ui.painter(), r.right() - g.size().x - 9.0, r.center().y, g);
            room.max.x -= at.width() + 14.0;
            at
        };
        if what == Field::Filter
            && let Some(left_out) = s.bg.search.as_ref().and_then(|search| search.left_out())
        {
            let at = note(&left_out, h.text_faint);
            ui.interact(at, Id::unique("left out"), Sense::hover()).on_hover_text(left_out);
        }
        if what == Field::Pattern && s.panel != Some(Panel::Files) && !s.find.pattern.is_empty() {
            let (at, n) = s.active_view().map_or((None, 0), |v| s.match_position(v));
            let text = match (&problem, at) {
                (Some(e), _) => e.lines().next().unwrap_or_default().to_owned(),
                (None, Some(at)) => format!("{at} of {}", if n < MARKED { n.to_string() } else { format!("{n}+") }),
                (None, None) if n == 0 && is_counting(s) => "Searching".into(),
                (None, None) if n == 0 => "No match".into(),
                (None, None) if n == 1 => "1 match".into(),
                (None, None) => format!("{n}{} matches", if n < MARKED { "" } else { "+" }),
            };
            note(&text, if wrong || none { h.error } else { h.text_faint });
        }
        let (text, hint) = match what {
            Field::Pattern => (&mut s.find.pattern, ""),
            Field::Replacement => (&mut s.find.replacement, ""),
            Field::Filter => (&mut s.find.filter, "all folders; or src/, *.rs, -*.min.js"),
        };
        let edit = TextEdit::singleline(text)
            .id(id)
            .font(egui::FontId::monospace(12.5))
            .text_color(c(h.text))
            .hint_text(egui::RichText::new(hint).color(c(h.text_faint)).font(ui_font(12.5)))
            .frame(egui::Frame::NONE)
            .return_key(None)
            // Escape closes the panel; on its own the field would only give the keyboard away.
            .event_filter(crate::ALL_KEYS)
            .desired_width(room.width() - 16.0);
        let response = ui.put(Rect::from_min_max(pos2(room.left() + 8.0, room.top() + 4.0), pos2(room.right() - 4.0, room.bottom() - 3.0)), edit);
        if response.changed() {
            self.earlier = None;
        }
    }

    fn keys(&mut self, ui: &Ui, s: &mut Session, panel: Panel, cx: &mut Cx<'_>) {
        let Some(at) = focused(ui.ctx()) else { return };
        let take = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let go = |cx: &mut Cx<'_>, command: &str| cx.acts.push(run(command, json!({})));
        if take(Modifiers::NONE, Key::Escape) {
            go(cx, "view.closePanel");
            return;
        }
        let files = panel == Panel::Files;
        let turn = if take(Modifiers::SHIFT, Key::Tab) {
            -1
        } else if take(Modifiers::NONE, Key::Tab) {
            1
        } else {
            0isize
        };
        if turn != 0 {
            let shown: &[Field] = match panel {
                Panel::Replace => &[Field::Pattern, Field::Replacement],
                Panel::Files => &[Field::Pattern, Field::Filter, Field::Replacement],
                _ => &[Field::Pattern],
            };
            let now = shown.iter().position(|f| *f as usize == at).unwrap_or(0) as isize;
            let next = shown[(now + turn).rem_euclid(shown.len() as isize) as usize] as usize;
            ui.memory_mut(|m| m.request_focus(field(next)));
            return;
        }
        if take(Modifiers::SHIFT, Key::Enter) {
            go(cx, if files { "find.inFiles" } else { "find.previous" });
        } else if take(Modifiers::NONE, Key::Enter) {
            if panel == Panel::Live {
                cx.acts.push(run("find.next", json!({"stay": true})));
            } else {
                go(
                    cx,
                    if files {
                        "find.inFiles"
                    } else if panel == Panel::Replace && at == Field::Replacement as usize {
                        "find.replaceNext"
                    } else {
                        "find.next"
                    },
                );
            }
        }
        let step = if take(Modifiers::NONE, Key::ArrowUp) {
            1
        } else if take(Modifiers::NONE, Key::ArrowDown) {
            -1
        } else {
            0isize
        };
        if step != 0 {
            let list = s.earlier(at);
            let f = &mut s.find;
            let text = match at {
                0 => &mut f.pattern,
                1 => &mut f.replacement,
                _ => &mut f.filter,
            };
            let now = self.earlier.filter(|e| e.0 == at).map_or(if list.first() == Some(text) { 0 } else { -1 }, |e| e.1 as isize);
            let next = usize::try_from(now + step).ok();
            let new = next.map_or(Some(String::new()), |i| list.get(i).cloned());
            if let Some(new) = new {
                *text = new;
                let n = text.chars().count();
                select_all(ui, field(at), n, n);
                self.earlier = next.map(|i| (at, i));
                s.find_changed(false);
            }
        }
    }

    fn show_output(&mut self, ui: &mut Ui, s: &mut Session, rect: Rect, cx: &mut Cx<'_>) {
        let h = cx.theme.chrome;
        let grip = Rect::from_min_size(rect.min - vec2(0.0, 3.0), vec2(rect.width(), 7.0));
        let drag = ui.interact(grip, Id::unique("output height"), Sense::drag());
        if drag.hovered() || drag.dragged() {
            ui.set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if drag.dragged() {
            self.height -= drag.drag_delta().y;
        }
        let p = ui.painter_at(rect);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), 26.0));
        let title = s.bg.build.as_ref().map_or_else(|| "Output".to_owned(), |b| format!("Building: {}", b.system.name));
        draw::label(&p, pos2(head.left() + 14.0, head.center().y), Align2::LEFT_CENTER, &title, crate::theme::strong_font(11.5), c(h.text_soft));
        let close = Rect::from_center_size(pos2(head.right() - 18.0, head.center().y), vec2(20.0, 20.0));
        let b = ui.interact(close, Id::unique("close output"), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close output"));
        draw::cross(&p, close.center(), 4.0, Stroke::new(1.4, c(if b.hovered() { h.text } else { h.text_soft })));
        if b.clicked() {
            cx.acts.push(run("view.closePanel", json!({})));
        }
        if s.bg.build.is_some() {
            let r = Rect::from_min_size(pos2(close.left() - 70.0, head.top() + 3.0), vec2(60.0, 20.0));
            let b = ui.interact(r, Id::unique("stop build"), Sense::click());
            p.rect_filled(r, 4, c(if b.hovered() { h.button_hover } else { h.button }));
            draw::label(&p, r.center(), Align2::CENTER_CENTER, "Stop", ui_font(12.0), c(h.button_text));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Stop the build"));
            if b.clicked() {
                cx.acts.push(run("tools.stopBuild", json!({})));
            }
        }
        let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
        let view = s.output_view();
        self.output.show(ui, s, view, body, cx);
    }
}

/// Whether find looks through bytes.
fn in_bytes(s: &Session) -> bool {
    s.active_view().is_some_and(|v| s.shows_bytes(v))
}

/// Whether matches among bytes are still being counted.
fn is_counting(s: &Session) -> bool {
    s.active_view().and_then(|v| s.bytes(v)).is_some_and(|(_, bytes)| bytes.is_counting())
}

/// One of the small switches in front of the fields.
fn toggle(ui: &Ui, p: &egui::Painter, r: Rect, sign: &str, tip: &str, on: bool, cx: &Cx<'_>) -> bool {
    let h = &cx.theme.chrome;
    let b = ui.interact(r, Id::unique(("switch", tip)), Sense::click());
    if on {
        p.rect_filled(r, 5, c(h.accent.with_opacity(0.28)));
        p.rect_stroke(r, 5, Stroke::new(1.0, c(h.accent.with_opacity(0.7))), egui::StrokeKind::Inside);
    } else if b.hovered() {
        p.rect_filled(r, 5, c(h.button));
    }
    let ink = c(if on { h.text } else { h.text_soft });
    let mid = r.center();
    let pen = Stroke::new(1.3, ink);
    match tip {
        // Drawn, because fonts differ in which signs they have.
        "Go on at the other end" => {
            let points: Vec<_> = (0..=14).map(|i| mid + egui::Vec2::angled(-0.9 + i as f32 / 14.0 * 5.0) * 5.0).collect();
            let end = points.first().copied().unwrap_or(mid);
            p.line(points, pen);
            p.line(vec![end + vec2(-4.0, -0.5), end, end + vec2(0.5, -4.5)], pen);
        }
        "Only in the selection" => {
            for (y, w) in [(-4.0, 10.0), (0.0, 6.0), (4.0, 10.0)] {
                p.line_segment([mid + vec2(-5.0, y), mid + vec2(w - 5.0, y)], pen);
            }
            p.line_segment([mid + vec2(5.0, -2.0), mid + vec2(5.0, 2.0)], pen);
        }
        "Mark every match" => {
            p.rect_stroke(Rect::from_center_size(mid, vec2(13.0, 9.0)), 2, pen, egui::StrokeKind::Middle);
        }
        "Show the lines around" => {
            for y in [-4.0, 0.0, 4.0] {
                p.line_segment([mid + vec2(-5.0, y), mid + vec2(5.0, y)], Stroke::new(if y == 0.0 { 2.2 } else { 1.0 }, ink));
            }
        }
        _ => {
            draw::label(p, mid, Align2::CENTER_CENTER, sign, egui::FontId::monospace(12.0), ink);
        }
    }
    b.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tip));
    b.on_hover_text(tip).clicked()
}
