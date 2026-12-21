//! One row of the settings window: what the setting is called and does, its control, and what else
//! is to be known about it.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Painter, Rect, Role, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};
use notebrace_config::pages::{Look, Page, Row};
use notebrace_config::settings::CaretMotion;
use notebrace_config::{Settings, scheme};
use notebrace_engine::Session;
use notebrace_engine::settings_window::Voices;
use notebrace_meaning::{Hit, marks};
use notebrace_syntax::registry;
use serde_json::{Value, json};
use std::sync::Arc;

use super::controls::{self, At, HIGH, Item, flow};
use super::{SettingsUi, looks, types};
use crate::draw;
use crate::theme::{Theme, c, strong_font, ui_font};

/// Space over and under a row.
const PAD: f32 = 13.0;
/// The narrowest column of text beside a control.
const TEXT: f32 = 260.0;

/// How a row shows where pages are mixed.
#[derive(Clone, Copy)]
pub struct Among<'a> {
    pub page: &'a Page,
    pub hit: Option<Hit>,
    /// What was typed into the search.
    pub query: &'a str,
}

/// What the row says under its sentence.
pub(super) struct Note {
    pub text: String,
    pub bad: bool,
}

/// `text` in lines of `width`, with the words that were looked for on a ground of their own.
fn lines(p: &Painter, text: &str, query: &str, font: FontId, color: Color32, t: &Theme, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(width.max(40.0)), ..LayoutJob::default() };
    let mut at = 0;
    let mut push = |from: usize, to: usize, marked: bool| {
        if let Some(part) = text.get(from..to).filter(|t| !t.is_empty()) {
            let mut format = TextFormat::simple(font.clone(), color);
            if marked {
                format.background = c(t.chrome.accent.with_opacity(0.24));
            }
            job.append(part, 0.0, format);
        }
    };
    for mark in if query.is_empty() { Vec::new() } else { marks(text, query) } {
        push(at, mark.start, false);
        push(mark.start, mark.end, true);
        at = mark.end;
    }
    push(at, text.len(), false);
    p.layout_job(job)
}

/// A number as people write it: 13, 1.25.
fn number(n: f64) -> String {
    let text = format!("{n:.2}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    text.to_owned()
}

/// What a row calls the value.
fn in_words(row: &Row, value: &Value) -> String {
    if let Some((_, name)) = row.choices.iter().find(|(v, _)| v == value) {
        return format!("\u{201c}{name}\u{201d}");
    }
    match value {
        Value::Bool(on) => (if *on { "on" } else { "off" }).into(),
        Value::Number(n) => {
            let unit = if row.unit.is_empty() { String::new() } else { format!(" {}", row.unit) };
            format!("{}{unit}", number(n.as_f64().unwrap_or_default() / row.scale))
        }
        Value::String(text) => format!("\u{201c}{text}\u{201d}"),
        // A list, or pairs of names and values.
        _ => match value.as_array().map(Vec::len).or(value.as_object().map(serde_json::Map::len)) {
            None | Some(0) => "an empty list".into(),
            Some(n) => format!("a list of {n}"),
        },
    }
}

/// Names with commas and an "and".
pub(super) fn names(list: &[String]) -> String {
    match list.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => list.concat(),
    }
}

impl SettingsUi {
    /// Draws a row as wide as `ui`. Returns the place it takes.
    pub(super) fn row(&mut self, ui: &mut Ui, s: &mut Session, t: &Theme, row: &'static Row, among: Option<Among<'_>>, last: bool) -> Rect {
        let h = &t.chrome;
        let full = ui.available_width();
        let value = self.mine.get(&row.setting).unwrap_or_default();
        let voices = s.voices(&row.setting);
        let changed = !row.setting.is_empty() && self.usual.get(&row.setting).as_ref() != Some(&value);
        let off = row.needed().filter(|(name, value)| s.settings().get(name).as_ref() != Some(value));
        let at = At { t, row: row.id(), title: &row.title, dim: off.is_some() };

        let p = ui.painter().clone();
        let ground = p.add(Shape::Noop);
        let beside = if row.look == Look::Types { types::width(s, &p, row) } else { self.width_beside(&p, row, &value) };
        let wide = beside > 0.0 && full - beside - 60.0 >= TEXT.min(full * 0.5);
        let room = if wide { full - beside - 60.0 } else { full - 40.0 };

        // The texts, from the top down.
        let query = among.map_or("", |a| a.query);
        let mut texts: Vec<(Arc<Galley>, f32)> = Vec::new();
        if let Some(among) = among {
            texts.push((draw::line(&p, &among.page.title, ui_font(11.5), c(h.text_faint), room), 4.0));
        }
        texts.push((lines(&p, &row.title, query, strong_font(13.5), at.ink(), t, room), 3.0));
        texts.push((lines(&p, &row.detail, query, ui_font(12.5), c(h.text_soft), t, room), 0.0));
        let by = among.and_then(|a| a.hit).and_then(|hit| hit.word).and_then(|i| row.words.split(", ").nth(i));
        if let Some(word) = by {
            let text = format!("Also known as: {word}");
            texts.push((lines(&p, &text, query, ui_font(11.5), c(h.text_faint), t, room), 0.0));
        }
        let mut notes = self.notes(s, row, &voices, off);
        if row.look == Look::Types {
            notes.extend(types::notes(s, row));
        }
        for note in notes {
            let color = if note.bad { h.error } else { h.text_faint };
            texts.push((lines(&p, &note.text, "", ui_font(11.5), c(color), t, room), 0.0));
        }
        let high: f32 = texts.iter().map(|(g, gap)| g.size().y + gap).sum::<f32>() + 3.0 * (texts.len() as f32 - 2.0);
        let head = high.max(if wide { HIGH } else { 0.0 }) + PAD * 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(full, head), Sense::hover());
        let mut y = if wide { rect.center().y - high / 2.0 } else { rect.top() + PAD };
        for (i, (galley, gap)) in texts.into_iter().enumerate() {
            let size = galley.size();
            p.galley(pos2(rect.left(), y.round()), galley, Color32::PLACEHOLDER);
            if i == 0
                && let Some(Among { page, hit, .. }) = among
            {
                self.caption(ui, t, page, row, hit, Rect::from_min_size(pos2(rect.left(), y), size));
            }
            if i == usize::from(among.is_some()) && changed {
                p.circle_filled(pos2(rect.left() - 11.0, y + 8.0), 2.5, c(h.accent));
            }
            y += size.y + gap + if i == 0 && among.is_some() { 0.0 } else { 3.0 };
        }
        let reset = Rect::from_center_size(pos2(rect.right() - if wide { beside + 20.0 } else { 14.0 }, rect.top() + head / 2.0), vec2(24.0, 24.0));
        if changed && self.reset(ui, reset, at) {
            let result = s.run("settings.reset", &json!({"name": row.setting}));
            self.told(row, result.err().map(|e| e.to_string()));
        }
        let place = Rect::from_min_size(pos2(rect.right() - beside, rect.center().y - HIGH / 2.0), vec2(beside, HIGH));
        if wide {
            // On a ground of its own: what is put there does not say where the next row begins.
            self.beside(&mut ui.new_child(egui::UiBuilder::new().max_rect(place)), s, at, row, &value, place);
        } else if beside > 0.0 {
            let (r, _) = ui.allocate_exact_size(vec2(full, HIGH + PAD), Sense::hover());
            self.beside(ui, s, at, row, &value, Rect::from_min_size(r.min, vec2(beside.min(full), HIGH)));
        }
        self.below(ui, s, at, row, &value);

        let whole = Rect::from_min_max(rect.min, pos2(rect.right(), ui.cursor().top()));
        if !last {
            p.hline(whole.x_range(), whole.bottom(), Stroke::new(1.0, c(h.popup_border).gamma_multiply(0.7)));
        }
        if let Some((id, since)) = &self.flash
            && id == row.id()
        {
            let left = 1.0 - (ui.input(|i| i.time) - since) as f32 / 1.6;
            if left > 0.0 {
                let color = c(h.accent.with_opacity(0.18)).gamma_multiply(left.min(0.5) * 2.0);
                p.set(ground, Shape::rect_filled(whole.expand2(vec2(14.0, 0.0)), 8, color));
                ui.ctx().request_repaint();
            }
        }
        if ui.rect_contains_pointer(whole) && !egui::Popup::is_any_open(ui.ctx()) {
            row.id().clone_into(&mut self.pointed);
        }
        whole
    }

    /// The name of the page over a row that was found, and how well the row fits.
    fn caption(&mut self, ui: &Ui, t: &Theme, page: &Page, row: &Row, hit: Option<Hit>, rect: Rect) {
        let h = &t.chrome;
        let p = ui.painter();
        let b = ui.interact(rect.expand(3.0), egui::Id::unique(("setting", row.id(), "page")), Sense::click());
        if b.hovered() || b.has_focus() {
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, c(h.text_faint)));
        }
        b.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("{} on its page {}", row.title, page.title)));
        if b.clicked() {
            self.go_to = Some((page.id.clone(), row.id().to_owned()));
        }
        let Some(hit) = hit else { return };
        let full = 5;
        let on = (hit.closeness * full as f32).round().clamp(1.0, full as f32) as usize;
        let meter = Rect::from_min_size(pos2(rect.right() + 10.0, rect.center().y - 3.0), vec2(full as f32 * 9.0 - 2.0, 6.0));
        for i in 0..full {
            let part = Rect::from_min_size(meter.min + vec2(i as f32 * 9.0, 0.0), vec2(7.0, 5.0));
            p.rect_filled(part, 2, c(if i < on { h.accent } else { h.button }));
        }
        let percent = (hit.closeness * 100.0).round();
        let b = ui.interact(meter.expand(4.0), egui::Id::unique(("setting", row.id(), "meter")), Sense::hover());
        b.widget_info(|| WidgetInfo::labeled(Role::Meter, true, format!("fits {percent} %")));
        b.on_hover_text(format!("Fits what you typed to {percent} %, by its words and by what it means"));
    }

    fn reset(&self, ui: &Ui, rect: Rect, at: At<'_>) -> bool {
        let h = &at.t.chrome;
        let b = ui.interact(rect, at.id("reset"), Sense::click());
        let p = ui.painter();
        if b.hovered() {
            p.rect_filled(rect, 6, c(h.button));
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // An arrow that turns back.
        let (m, r, stroke) = (rect.center(), 5.0, Stroke::new(1.4, c(if b.hovered() { h.popup_text } else { h.text_faint })));
        let turn = |part: f32| m + egui::Vec2::angled(std::f32::consts::TAU * part) * r;
        p.line((0..=14).map(|i| turn(-0.42 + i as f32 / 14.0 * 0.78)).collect(), stroke);
        let tip = turn(-0.42);
        p.line(vec![tip + vec2(-0.5, -4.0), tip, tip + vec2(4.0, 0.2)], stroke);
        controls::ring(ui, &b, rect, 6, at.t);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Set back: {}", at.title)));
        let usual = self.usual.get(at.row).unwrap_or_default();
        let clicked = b.clicked();
        let usual = notebrace_config::pages::find(at.row).map(|(_, row)| in_words(row, &usual)).unwrap_or_default();
        b.on_hover_text(format!("Back to the default, {usual}"));
        clicked
    }

    fn notes(&self, s: &Session, row: &Row, voices: &Voices, off: Option<(&str, Value)>) -> Vec<Note> {
        let mut notes = Vec::new();
        let mut say = |text: String| notes.push(Note { text, bad: false });
        if let Some(((_, other), value)) = off.and_then(|(name, value)| Some((notebrace_config::pages::find(name)?, value))) {
            say(match other.choices.iter().find(|(choice, _)| *choice == value) {
                Some((_, name)) => format!("Counts only while \u{201c}{}\u{201d} is {name}.", other.title),
                None => format!("Does nothing while \u{201c}{}\u{201d} is off.", other.title),
            });
        }
        if let Some(value) = &voices.project {
            say(format!("The open project says {}, and that counts here.", in_words(row, value)));
        }
        if voices.window.is_some() {
            say("Changed for this window only, from a menu.".into());
        }
        if !voices.languages.is_empty() {
            let have = if voices.languages.len() == 1 { "has a value of its own" } else { "each have a value of their own" };
            say(format!("{} {have}.", names(&voices.languages)));
        }
        if row.run == "settings.keys" {
            say(match s.prefs.own_keys() {
                0 => "You have no bindings of your own yet.".into(),
                1 => "One binding of your own comes on top of the scheme.".into(),
                n => format!("{n} bindings of your own come on top of the scheme."),
            });
        }
        let missing = s.servers.missing();
        if row.look == Look::Commands && !missing.is_empty() {
            let languages: Vec<String> = missing.keys().filter_map(|key| registry().by_key(key)).map(|id| registry().get(id).name.clone()).collect();
            say(format!("The program for {} was not found, so no language server is used there.", names(&languages)));
        }
        if let Some((_, text)) = self.wrong.as_ref().filter(|(id, _)| id == row.id()) {
            notes.push(Note { text: text.clone(), bad: true });
        }
        notes
    }

    /// Keeps what went wrong with a row, to say it there.
    pub(super) fn told(&mut self, row: &Row, wrong: Option<String>) {
        self.wrong = wrong.map(|text| (row.id().to_owned(), text));
    }

    pub(super) fn change(&mut self, s: &mut Session, row: &Row, value: Value) {
        let result = s.run("settings.set", &json!({"name": row.setting, "value": value}));
        self.told(row, result.err().map(|e| e.to_string()));
    }

    /// How wide the control beside the text is. Nothing for one that stands below it.
    fn width_beside(&self, p: &Painter, row: &Row, value: &Value) -> f32 {
        let labels = || row.choices.iter().map(|(_, name)| name.as_str());
        match (row.look, value) {
            (Look::Theme | Look::Schemes | Look::Caret | Look::Languages | Look::Commands | Look::Keys, _) => 0.0,
            (Look::Font | Look::Encoding | Look::Dictionary, _) => 230.0,
            _ if !row.run.is_empty() => 76.0,
            _ if !row.choices.is_empty() => {
                let all = controls::segments_width(p, labels());
                if all <= 330.0 || value.is_array() { all } else { 200.0 }
            }
            (_, Value::Bool(_)) => 36.0,
            (_, Value::Number(n)) => {
                // Room between the two buttons for the number now or one of four digits, with its unit.
                let now = number(n.as_f64().unwrap_or_default() / row.scale);
                let text = [now.as_str(), "0000"].map(|v| controls::width_of(p, [v, row.unit.as_str()].join(" ").trim()));
                (text.into_iter().fold(0.0, f32::max) + 2.0 * (controls::HIGH + 4.0) + 18.0).max(150.0)
            }
            (_, Value::String(_)) => 230.0,
            _ => 0.0,
        }
    }

    fn beside(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, value: &Value, rect: Rect) {
        match (row.look, value) {
            (Look::Types, _) => types::draw(ui, s, at, row, rect),
            _ if !row.run.is_empty() => {
                if controls::button(ui, rect, at, "run", &row.button, &format!("{}: {}", row.button, row.title)) {
                    self.later = Some(row.run.clone());
                }
            }
            (Look::Font, _) => self.font(ui, s, at, row, value, rect),
            (Look::Encoding, _) => {
                let now = value.as_str().unwrap_or_default();
                let all = notebrace_files::Encoding::all();
                let items: Vec<Item<'_>> = all.iter().map(|e| Item { label: e.name(), detail: "", chosen: e.name() == now }).collect();
                if let Some(picked) = controls::drop_down(ui, rect, at, &mut self.edits, now, &items).and_then(|i| all.get(i)) {
                    self.change(s, row, json!(picked.name()));
                }
            }
            (Look::Dictionary, _) => {
                let now = value.as_str().unwrap_or_default();
                let all = self.dictionaries.get_or_insert_with(|| notebrace_engine::spell::dictionaries(now)).clone();
                let items: Vec<Item<'_>> = all.iter().map(|(tag, name)| Item { label: name, detail: tag, chosen: tag == now }).collect();
                let shown = all.iter().find(|(tag, _)| tag == now).map_or(now, |(_, name)| name);
                if let Some((tag, _)) = controls::drop_down(ui, rect, at, &mut self.edits, shown, &items).and_then(|i| all.get(i)) {
                    self.change(s, row, json!(tag));
                }
            }
            (_, Value::Array(list)) => {
                // Each of the choices is in the list or not.
                let labels: Vec<(&str, bool)> = row.choices.iter().map(|(v, name)| (name.as_str(), list.contains(v))).collect();
                if let Some((picked, _)) = controls::segments(ui, rect, at, &labels).and_then(|i| row.choices.get(i)) {
                    let keeps = |v: &&(Value, String)| list.contains(&v.0) != (v.0 == *picked);
                    self.change(s, row, row.choices.iter().filter(keeps).map(|(v, _)| v.clone()).collect());
                }
            }
            _ if !row.choices.is_empty() => {
                let names = || row.choices.iter().map(|(v, name)| (name.as_str(), v == value));
                let picked = if controls::segments_width(ui.painter(), names().map(|n| n.0)) <= rect.width() + 1.0 {
                    controls::segments(ui, rect, at, &names().collect::<Vec<_>>())
                } else {
                    let items: Vec<Item<'_>> = names().map(|(label, chosen)| Item { label, detail: "", chosen }).collect();
                    let shown = items.iter().find(|i| i.chosen).map_or("", |i| i.label).to_owned();
                    controls::drop_down(ui, rect, at, &mut self.edits, &shown, &items)
                };
                if let Some((picked, _)) = picked.and_then(|i| row.choices.get(i)) {
                    self.change(s, row, picked.clone());
                }
            }
            (_, Value::Bool(on)) => {
                if controls::switch(ui, rect, at, *on) {
                    self.change(s, row, json!(!on));
                }
            }
            (_, Value::Number(n)) => {
                let now = n.as_f64().unwrap_or_default() / row.scale;
                let whole = self.usual.get(&row.setting).is_some_and(|v| v.is_u64());
                match self.edits.stepper(ui, rect, at, [number(now).as_str(), row.unit.as_str()].join(" ").trim()) {
                    Some(Ok(way)) => {
                        let steps = now / row.step;
                        let next = if way > 0.0 { (steps + 1e-6).floor() + 1.0 } else { (steps - 1e-6).ceil() - 1.0 };
                        self.number(s, row, next * row.step, whole, true);
                    }
                    Some(Err(text)) => {
                        let typed = text.trim().trim_end_matches(row.unit.as_str()).trim().replace(',', ".");
                        match typed.parse::<f64>().ok().filter(|n| n.is_finite()) {
                            Some(n) => self.number(s, row, n, whole, false),
                            None => self.told(row, Some(format!("\u{201c}{}\u{201d} is not a number.", text.trim()))),
                        }
                    }
                    None => {}
                }
            }
            _ => {
                if let Some(new) = self.edits.field(ui, rect, at, "text", value.as_str().unwrap_or_default(), "") {
                    self.change(s, row, json!(new));
                }
            }
        }
    }

    /// Sets a number, given as it is shown. A step stops at the end of the range; a number that was
    /// typed has to be in it.
    fn number(&mut self, s: &mut Session, row: &Row, shown: f64, whole: bool, step: bool) {
        let (low, high) = Settings::range(&row.setting).map_or((0.0, f64::MAX), |(low, high)| (low / row.scale, high / row.scale));
        if !step && !(low..=high).contains(&shown) {
            let range = if high < f64::MAX { format!("from {} to {}", number(low), number(high)) } else { format!("of {} or more", number(low)) };
            return self.told(row, Some(format!("It takes a number {range}.")));
        }
        let value = shown.clamp(low, high) * row.scale;
        self.change(s, row, if whole { json!(value.round() as u64) } else { json!((value * 10_000.0).round() / 10_000.0) });
    }

    fn font(&mut self, ui: &Ui, s: &mut Session, at: At<'_>, row: &Row, value: &Value, rect: Rect) {
        const OWN: &str = "JetBrains Mono";
        let now = value.as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(OWN).to_owned();
        let fonts = self.fonts.get(ui.ctx()).map(<[_]>::to_vec);
        let ready = fonts.is_some();
        let fonts = fonts.unwrap_or_default();
        let (even, other): (Vec<_>, Vec<_>) = fonts.iter().filter(|f| !f.name.eq_ignore_ascii_case(OWN)).partition(|f| f.even);
        let mut items = vec![Item { label: OWN, detail: "comes with the editor", chosen: now.eq_ignore_ascii_case(OWN) }];
        items.extend(even.iter().map(|f| Item { label: &f.name, detail: "", chosen: f.name.eq_ignore_ascii_case(&now) }));
        items.extend(other.iter().map(|f| Item { label: &f.name, detail: "not made for code", chosen: f.name.eq_ignore_ascii_case(&now) }));
        let list = (now.as_str(), items.as_slice());
        let picked = controls::drop_down_when(ui, rect, at, &mut self.edits, list, ready, &mut self.fonts.clicked);
        if let Some(picked) = picked.and_then(|i| items.get(i)) {
            self.change(s, row, json!(if picked.label == OWN { "" } else { picked.label }));
        }
    }

    /// The controls that need the whole width.
    fn below(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, value: &Value) {
        match (row.look, value) {
            (Look::Theme, _) => self.themes_for_modes(ui, s, at, row),
            (Look::Schemes, _) => self.schemes(ui, s, at, row, value),
            (Look::Caret, _) => self.carets(ui, s, at, row, value),
            (Look::Keys, _) => self.key_schemes(ui, s, at, row),
            (Look::Languages, Value::Object(map)) => self.endings(ui, s, at, row, map),
            (Look::Types, Value::Array(list)) => self.own_types(ui, s, at, row, list),
            (Look::Commands, Value::Object(map)) => self.commands(ui, s, at, row, map),
            (_, Value::Array(list)) if row.choices.is_empty() => self.list(ui, s, at, row, list),
            _ => {}
        }
    }

    /// Cards of one size with a name under each. Returns the one that was clicked.
    pub(super) fn cards(
        ui: &mut Ui,
        at: At<'_>,
        size: egui::Vec2,
        names: &[(&str, bool)],
        mut paint: impl FnMut(&Painter, usize, Rect),
    ) -> Option<usize> {
        let h = &at.t.chrome;
        let room = ui.available_width();
        let name = 24.0;
        let each = ((room + 14.0) / (size.x + 14.0)).floor().max(1.0) as usize;
        let high = names.len().div_ceil(each) as f32 * (size.y + name + 8.0);
        let (all, _) = ui.allocate_exact_size(vec2(room, high + PAD - 4.0), Sense::hover());
        let mut clicked = None;
        for (i, (text, on)) in names.iter().enumerate() {
            let place = vec2((i % each) as f32 * (size.x + 14.0), (i / each) as f32 * (size.y + name + 8.0));
            let card = Rect::from_min_size(all.min + place, size);
            let b = ui.interact(Rect::from_min_size(card.min, size + vec2(0.0, name)), at.id(("card", i)), Sense::click());
            let p = ui.painter();
            paint(p, i, card);
            looks::picked(p, card, at.t, *on, b.hovered());
            controls::ring(ui, &b, card, 7, at.t);
            if b.hovered() {
                ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let ink = if *on { c(h.popup_text) } else { c(h.text_soft) };
            let label = draw::line(p, text, if *on { strong_font(12.0) } else { ui_font(12.0) }, ink, size.x);
            draw::put(p, card.center().x - label.size().x / 2.0, card.bottom() + 12.0, label);
            b.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, *on, format!("{}: {text}", at.title)));
            if b.clicked() {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// Light, dark, or the same as the system.
    fn themes_for_modes(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row) {
        let named = |name: &str| s.prefs.scheme_called(name).cloned();
        let usual = |dark: bool| scheme::builtin().iter().find(|b| b.dark == dark).cloned();
        let light = named(&self.mine.theme_light).or_else(|| usual(false));
        let dark = named(&self.mine.theme_dark).or_else(|| usual(true));
        let (Some(light), Some(dark)) = (light, dark) else { return };
        let fixed = named(&self.mine.theme).map(|s| s.dark);
        let system = self.mine.follows_system();
        let names = [("Like the system", system), ("Light", !system && fixed == Some(false)), ("Dark", !system && fixed == Some(true))];
        let themes = &mut self.themes;
        let picked = Self::cards(ui, at, vec2(150.0, 96.0), &names, |p, i, card| {
            let left = card.with_max_x(card.center().x);
            let halves = [(&light, left), (&dark, card.with_min_x(card.center().x))];
            let parts: &[(&scheme::Scheme, Rect)] = match i {
                0 => &halves,
                1 => &[(&light, card)],
                _ => &[(&dark, card)],
            };
            for (scheme, clip) in parts {
                looks::window(&p.with_clip_rect(clip.intersect(p.clip_rect())), card, themes.of(scheme));
            }
        });
        match picked {
            Some(0) => self.change(s, row, json!("auto")),
            Some(1) => self.change(s, row, json!(light.name)),
            Some(_) => self.change(s, row, json!(dark.name)),
            None => {}
        }
    }

    /// The schemes for light or for dark mode.
    fn schemes(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, value: &Value) {
        let dark = row.setting == "theme_dark";
        let all: Vec<scheme::Scheme> = s.prefs.schemes.iter().filter(|s| s.dark == dark).cloned().collect();
        let now = value.as_str().and_then(|name| s.prefs.scheme_called(name)).map(|s| s.name.clone());
        let names: Vec<(&str, bool)> = all.iter().map(|s| (s.name.as_str(), Some(&s.name) == now.as_ref())).collect();
        let themes = &mut self.themes;
        let picked = Self::cards(ui, at, vec2(150.0, 58.0), &names, |p, i, card| {
            let Some(scheme) = all.get(i) else { return };
            looks::code(p, card, themes.of(scheme));
        });
        let Some(picked) = picked.and_then(|i| all.get(i)) else { return };
        // Where one theme is always used, it is this one from now on.
        let fixed = !self.mine.follows_system() && s.prefs.scheme_called(&self.mine.theme).is_some_and(|s| s.dark == dark);
        self.change(s, row, json!(picked.name));
        if fixed && let Some((_, theme)) = notebrace_config::pages::find("theme") {
            self.change(s, theme, json!(picked.name));
        }
    }

    fn carets(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, value: &Value) {
        let names: Vec<(&str, bool)> = row.choices.iter().map(|(v, name)| (name.as_str(), v == value)).collect();
        let (thick, block) = (self.mine.caret_thick, self.mine.caret_block);
        let time = ui.input(|i| i.time) % 2.12;
        let mut soonest: f64 = 1.0;
        let picked = Self::cards(ui, at, vec2(108.0, 58.0), &names, |p, i, card| {
            let Some(style) = CaretMotion::ALL.get(i) else { return };
            let (shows, wait) = looks::caret_shows(*style, time);
            soonest = soonest.min(wait);
            looks::caret(p, card, at.t, shows, thick, block);
        });
        ui.ctx().request_repaint_after_secs(soonest.max(0.016) as f32);
        if let Some((picked, _)) = picked.and_then(|i| row.choices.get(i)) {
            self.change(s, row, picked.clone());
        }
    }

    /// What is in a list, each with a cross, and a field for more. Returns the entry to take out, and
    /// the text of a new one.
    pub(super) fn chips(
        &mut self,
        ui: &mut Ui,
        at: At<'_>,
        names: &[String],
        hint: &str,
        field: f32,
        after: f32,
    ) -> (Option<usize>, Option<String>, Rect) {
        let h = &at.t.chrome;
        let p = ui.painter().clone();
        let mut widths: Vec<f32> = names.iter().map(|n| controls::width_of(&p, n).min(300.0) + 32.0).collect();
        widths.push(field + after);
        let room = ui.available_width();
        let (places, high) = flow(&widths, room, HIGH - 2.0);
        let (all, _) = ui.allocate_exact_size(vec2(room, high + PAD), Sense::hover());
        let mut gone = None;
        for (i, ((name, place), width)) in names.iter().zip(&places).zip(&widths).enumerate() {
            let r = Rect::from_min_size(all.min + place.to_vec2(), vec2(*width, HIGH - 2.0));
            p.rect_filled(r, 13, c(h.button));
            draw::put(&p, r.left() + 11.0, r.center().y, draw::line(&p, name, ui_font(12.5), c(h.button_text), 300.0));
            let cross = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(18.0, 18.0));
            let b = ui.interact(cross, at.id(("out", name)), Sense::click());
            if b.hovered() {
                p.circle_filled(cross.center(), 8.5, c(h.button_hover));
                ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            draw::cross(&p, cross.center(), 3.0, Stroke::new(1.3, c(if b.hovered() { h.popup_text } else { h.text_faint })));
            controls::ring(ui, &b, cross, 9, at.t);
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Take out {name}")));
            if b.clicked() {
                gone = Some(i);
            }
        }
        let place = places.last().copied().unwrap_or_default();
        let r = Rect::from_min_size(all.min + place.to_vec2(), vec2(field, HIGH - 2.0));
        let new = self.edits.field(ui, r, at, "new", "", hint).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        (gone, new, r)
    }

    fn list(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, list: &[Value]) {
        let numbers = row.setting == "column_guides";
        let names: Vec<String> = list.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect();
        let (gone, new, _) = self.chips(ui, at, &names, if numbers { "Add a column" } else { "Add" }, 130.0, 0.0);
        let mut list = list.to_vec();
        if let Some(i) = gone.filter(|i| *i < list.len()) {
            list.remove(i);
            self.change(s, row, Value::Array(list));
        } else if let Some(new) = new {
            let value = if numbers { new.parse::<usize>().map(|n| json!(n)).ok() } else { Some(json!(new)) };
            match value {
                Some(value) if list.contains(&value) => self.told(row, Some(format!("\u{201c}{new}\u{201d} is there already."))),
                Some(value) => {
                    list.push(value);
                    if numbers {
                        list.sort_by_key(Value::as_u64);
                    }
                    self.change(s, row, Value::Array(list));
                }
                None => self.told(row, Some(format!("\u{201c}{new}\u{201d} is not the number of a column."))),
            }
        }
    }

    /// Endings of file names and the language each means.
    fn endings(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, map: &serde_json::Map<String, Value>) {
        let names: Vec<String> = map.iter().map(|(end, lang)| format!(".{end} \u{2192} {}", lang.as_str().unwrap_or_default())).collect();
        let ending = at.id("new");
        let (gone, new, field) = self.chips(ui, at, &names, "Ending, such as tpl", 130.0, 190.0);
        if let Some(new) = new {
            // It waits for its language.
            self.ending = new;
        } else if let Some(typed) = self.edits.typed(ending) {
            typed.clone_into(&mut self.ending);
        }
        let mut map = map.clone();
        if let Some(name) = gone.and_then(|i| map.keys().nth(i).cloned()) {
            map.remove(&name);
            return self.change(s, row, Value::Object(map));
        }
        let place = Rect::from_min_size(pos2(field.right() + 6.0, field.top()), vec2(180.0, field.height()));
        let all: Vec<&str> = registry().languages().iter().map(|l| l.name.as_str()).collect();
        let items: Vec<Item<'_>> = all.iter().map(|l| Item { label: l, detail: "", chosen: false }).collect();
        let waiting = self.ending.trim().trim_start_matches('*').trim_start_matches('.').to_lowercase();
        let shown = if waiting.is_empty() { "Language".to_owned() } else { format!(".{waiting} is\u{2026}") };
        if let Some(language) = controls::drop_down(ui, place, at, &mut self.edits, &shown, &items).and_then(|i| all.get(i)) {
            if waiting.is_empty() {
                return self.told(row, Some("Type an ending first, such as tpl.".into()));
            }
            map.insert(waiting, json!(language));
            self.ending.clear();
            self.change(s, row, Value::Object(map));
        }
    }

    /// A sentence on a ground of its own, above the rows it is about.
    pub(super) fn hint(ui: &mut Ui, t: &Theme, text: &str) {
        let h = &t.chrome;
        let galley = lines(ui.painter(), text, "", ui_font(12.5), c(h.popup_text), t, ui.available_width() - 28.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y + 32.0), Sense::hover());
        let ground = r.with_min_y(r.top() + 10.0);
        ui.painter().rect_filled(ground, 8, c(h.accent.with_opacity(0.14)));
        ui.painter().galley(ground.min + vec2(14.0, 11.0), galley, Color32::PLACEHOLDER);
    }

    /// Languages and the command each has.
    fn commands(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, map: &serde_json::Map<String, Value>) {
        let names: Vec<String> = map.iter().map(|(lang, command)| format!("{lang} = {}", command.as_str().unwrap_or_default())).collect();
        let (gone, new, _) = self.chips(ui, at, &names, "Such as python = pylsp", 260.0, 0.0);
        let mut map = map.clone();
        if let Some(name) = gone.and_then(|i| map.keys().nth(i).cloned()) {
            map.remove(&name);
        } else if let Some(new) = new {
            let Some((name, command)) = new.split_once('=').map(|(name, command)| (name.trim(), command.trim())).filter(|(_, c)| !c.is_empty())
            else {
                return self.told(row, Some("Write a language, an equals sign and a command, such as python = pylsp.".into()));
            };
            if registry().by_name(name).is_none() {
                return self.told(row, Some(format!("There is no language called \u{201c}{name}\u{201d}.")));
            }
            map.insert(name.to_owned(), json!(command));
        } else {
            return;
        }
        self.change(s, row, Value::Object(map));
    }

    /// Shown where a page or a search has no rows.
    pub(super) fn nothing(ui: &mut Ui, t: &Theme, title: &str, text: &str) {
        let h = &t.chrome;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
        draw::label(ui.painter(), r.center() + vec2(0.0, 6.0), Align2::CENTER_CENTER, title, strong_font(14.0), c(h.popup_text));
        draw::label(ui.painter(), r.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, text, ui_font(12.5), c(h.text_soft));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notebrace_config::pages::find;

    #[test]
    fn values_are_told_in_words() {
        let told = |id: &str, value: Value| in_words(find(id).unwrap().1, &value);
        assert_eq!(told("text_size", json!(13.0)), "13 pt");
        assert_eq!(told("interface_scale", json!(1.25)), "125 %");
        assert_eq!(told("large_file_limit", json!(33_554_432)), "32 MB");
        assert_eq!(told("minimap", json!(true)), "on");
        assert_eq!(told("caret_motion", json!("blink")), "\u{201c}Blink\u{201d}");
        assert_eq!(told("hidden_files", json!(["a", "b"])), "a list of 2");
        assert_eq!((number(0.1 + 0.2), number(100.0), number(1.256)), ("0.3".into(), "100".into(), "1.26".into()));
    }

    #[test]
    fn names_read_as_a_sentence() {
        let list = |n: usize| ["Go", "Python", "Rust"].iter().take(n).map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!((names(&list(1)), names(&list(2)), names(&list(3))), ("Go".into(), "Go and Python".into(), "Go, Python and Rust".into()));
    }
}
