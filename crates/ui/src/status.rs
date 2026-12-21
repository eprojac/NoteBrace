//! The status bar.

use egui::{Id, Rect, Sense, Stroke, Ui, pos2};
use notebrace_engine::bytes::{BytesView, size};
use notebrace_engine::document::DocKind;
use notebrace_engine::menu::{self, Entry};
use notebrace_engine::{Session, View};
use serde_json::json;

use crate::editor::{Cx, run};
use crate::theme::{c, ui_font};
use crate::{draw, menus, vim};

#[derive(Default)]
pub struct Status {
    /// What is said, whether something went wrong, and when it goes, once it has been drawn.
    message: Option<(String, bool, Option<f64>)>,
}

impl Status {
    pub fn say(&mut self, text: String, bad: bool) {
        self.message = (!text.is_empty()).then_some((text, bad, None));
    }

    /// What is being said now.
    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|m| m.0.as_str())
    }

    pub fn show(&mut self, ui: &mut Ui, s: &Session, rect: Rect, cx: &mut Cx<'_>) {
        let h = cx.theme.chrome;
        let set = s.settings().clone();
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, c(h.status_bar));
        p.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, c(h.border)));
        let ink = c(h.status_text);
        let mid = rect.center().y + 0.5;

        // From the right: what the text is written in.
        let mut right = rect.right() - 8.0;
        if let Some((view, doc)) = s.active_view().and_then(|v| s.pair(v)) {
            let file = doc.kind == DocKind::File && view.bytes.is_none();
            let mut items: Vec<(&str, String, What)> = Vec::new();
            if let Some(bytes) = doc.bytes.as_ref().filter(|_| view.bytes.is_some()) {
                if rect.width() > 500.0 {
                    items.push(("read only", "Bytes are only shown, not changed".into(), What::Nothing));
                }
                items.push(("size", size(bytes.len()), What::Nothing));
                items.extend(bytes.known.map(|known| ("file type", known.name.into(), What::Nothing)));
            } else if set.status_language {
                items.push(("language", doc.language().name.clone(), What::Run("view.language")));
            }
            if file {
                if set.status_line_ending {
                    items.push(("line endings", doc.line_ending.label().into(), What::Menu(menu::line_endings(s))));
                }
                let odd = !doc.encoding.name().eq_ignore_ascii_case("utf-8");
                if set.status_encoding || odd {
                    items.push(("encoding", doc.encoding.name().into(), What::Run("view.encoding")));
                }
                if set.status_indent {
                    items.push(("indentation", doc.indent.label(), What::Menu(menu::indentation(s))));
                }
            }
            if set.git_colors
                && let Some(branch) = &s.bg.git.branch
            {
                let n = s.bg.git.changed();
                items.push(("branch", if n > 0 { format!("{branch}  \u{00b1}{n}") } else { branch.clone() }, What::Nothing));
            }
            for (name, text, what) in items {
                let g = draw::line(&p, &text, ui_font(12.0), ink, 260.0);
                let r = Rect::from_min_max(pos2(right - g.size().x - 16.0, rect.top() + 1.0), pos2(right, rect.bottom()));
                let sense = if matches!(what, What::Nothing) { Sense::hover() } else { Sense::click() };
                let b = ui.interact(r, Id::unique(("status", name)), sense);
                if b.hovered() && !matches!(what, What::Nothing) {
                    p.rect_filled(r, 0, c(h.side_bar_hover));
                }
                draw::put(&p, r.left() + 8.0, mid, g);
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
                match what {
                    What::Run(command) if b.clicked() => cx.acts.push(run(command, json!({}))),
                    What::Menu(list) => {
                        egui::Popup::menu(&b).show(|ui| menus::entries(ui, s, &list, cx.theme, cx.acts));
                    }
                    _ => {}
                }
                right = r.left();
            }
        }

        // From the left: the mode of Vim, where the caret is and what is going on.
        let (mut left, right) = vim::status(ui, s, rect, right, cx);
        if s.macros.recording {
            p.circle_filled(pos2(left + 4.0, mid), 4.0, c(h.error));
            left += 16.0;
        }
        if let Some((view, doc)) = s.active_view().and_then(|v| s.pair(v)).filter(|_| set.status_position) {
            let in_bytes = s.active_view().and_then(|v| s.bytes(v)).map(|(view, bytes)| place_in_bytes(view, bytes.len()));
            let tip = if in_bytes.is_some() {
                "Offset of the caret, or how many bytes are selected. Click to go to an offset."
            } else {
                "Line and column of the caret, or how much is selected. Click to go to a line."
            };
            let text = in_bytes.unwrap_or_else(|| place(view, doc, s.vim().is_some()));
            let r = draw::put(&p, left, mid, draw::line(&p, &text, ui_font(12.0), ink, (right - left) * 0.6));
            let b = ui.interact(r.expand(4.0), Id::unique("status place"), Sense::click());
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
            if b.on_hover_text(tip).clicked() {
                cx.acts.push(run("go.line", json!({})));
            }
            left = r.right() + 18.0;
        }
        let now = ui.input(|i| i.time);
        self.message = self.message.take().filter(|(_, _, until)| until.is_none_or(|until| now < until));
        let (text, color) = match &mut self.message {
            Some((text, bad, until)) => {
                let until = until.get_or_insert(now + if *bad { 9.0 } else { 5.0 });
                ui.ctx().request_repaint_after_secs((*until - now) as f32 + 0.02);
                (text.clone(), if *bad { c(h.error) } else { ink })
            }
            None => (going_on(s), c(h.text_soft)),
        };
        let g = draw::line(&p, &text, ui_font(12.0), color, right - left - 12.0);
        let r = draw::put(&p, left, mid, g);
        let b = ui.interact(r, Id::unique("status message"), Sense::hover());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        if b.hovered() && !text.is_empty() {
            b.on_hover_text(text);
        }
    }
}

enum What {
    Nothing,
    Run(&'static str),
    Menu(Vec<Entry>),
}

fn count(n: usize, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    format!("{out} {}", if n == 1 { one } else { many })
}

/// Line and column, or how much is selected. In Vim a line is selected with its end, and the next one is not.
fn place(view: &View, doc: &notebrace_engine::Document, whole_lines: bool) -> String {
    let b = &doc.buffer;
    let n = view.sels.len();
    let picked: usize = view.sels.iter().map(|s| s.end() - s.start()).sum();
    // How many stand behind stars is not told.
    let all = view.sels.iter().all(|s| view.display.may_count(b, &s.range()));
    let characters = all.then(|| count(view.sels.iter().map(|s| b.count_chars(s.range())).sum(), "character", "characters"));
    let sel = view.sels.newest();
    if n > 1 {
        let places = count(n, "selection", "selections");
        return characters.filter(|_| picked > 0).map_or_else(|| places.clone(), |chars| format!("{places}, {chars}"));
    }
    if picked > 0 {
        let end = if whole_lines { b.prev_grapheme(sel.end()) } else { sel.end() };
        let lines = b.line_of(end) - b.line_of(sel.start()) + 1;
        let rows = count(lines, "line", "lines");
        return match characters {
            Some(chars) if lines > 1 => format!("{chars} in {rows}"),
            Some(chars) => chars,
            None => format!("Selected in {rows}"),
        };
    }
    let line = b.line_of(sel.head) + 1;
    view.display.column_of_line(b, sel.head).map_or_else(|| line.to_string(), |column| format!("{line} : {}", column + 1))
}

/// The offset, or how many bytes are selected.
fn place_in_bytes(view: &BytesView, len: u64) -> String {
    let selected = view.selected(len);
    if view.is_caret() {
        return format!("0x{0:X} : {0}", view.head);
    }
    format!("{} selected at 0x{:X}", count(selected.len() as usize, "byte", "bytes"), selected.start)
}

/// Work in the background, when there is some.
fn going_on(s: &Session) -> String {
    if let Some(done) = s.active_view().and_then(|v| s.bytes(v)?.1.sought()) {
        return format!("Searching: {:.0} %. Escape stops it", done * 100.0);
    }
    if let Some(waiting) = s.servers.waiting() {
        return waiting;
    }
    if s.bg.beautifying {
        return "Beautifying".into();
    }
    if let Some(search) = s.bg.search.as_ref().filter(|_| s.bg.is_searching()) {
        return format!("Searching: {} so far", count(search.matches(), "match", "matches"));
    }
    if let Some(b) = &s.bg.build {
        return format!("Building with {}", b.system.name);
    }
    let (done, total) = s.bg.symbols.progress();
    if done < total {
        return format!("Reading symbols: {done} of {total} files");
    }
    String::new()
}
