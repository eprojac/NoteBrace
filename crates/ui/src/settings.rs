//! The settings window: the pages on the left, rows with their controls on the right, a piece of
//! text that shows what they do, and a search that also finds what is meant.

pub mod controls;
mod find;
mod fonts;
mod keys;
pub mod looks;
mod rows;
mod types;

use std::collections::HashMap;

use egui::{Align2, CursorIcon, Id, Modifiers, Order, Rect, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};
use notebrace_config::Settings;
use notebrace_config::keys::{Chord, Key};
use notebrace_config::pages::{Page, Row, pages};
use notebrace_engine::Session;
use notebrace_engine::view::ViewId;
use notebrace_meaning::Fit;
use serde_json::{Value, json};

use crate::draw;
use crate::editor::{Cx, Editor, run};
use crate::theme::{Theme, c, strong_font, ui_font};
use rows::Among;

/// Width of the list of pages.
const SIDE: f32 = 236.0;
/// Space left and right of the rows.
const MARGIN: f32 = 30.0;
/// The page with everything that is not as it came.
const CHANGED: &str = "changed";
/// What the search shows when nothing fits.
const IDEAS: [&str; 4] = ["my eyes hurt at night", "bigger letters", "tabs or spaces", "save by itself"];

#[derive(Default)]
pub struct SettingsUi {
    finder: Option<find::Finder>,
    edits: controls::Edits,
    /// The row something went wrong in, and what.
    wrong: Option<(String, String)>,
    /// The row the pointer was over last, which the sample shows.
    pointed: String,
    samples: HashMap<ViewId, Editor>,
    themes: looks::Themes,
    fonts: fonts::Fonts,
    keys: keys::Cards,
    /// Also shows what fits less well.
    loose: bool,
    /// The page and the row to go to once everything is drawn.
    go_to: Option<(String, String)>,
    /// The row that was gone to, and when.
    flash: Option<(String, f64)>,
    /// The flashing row is not in sight yet.
    look: bool,
    /// Looked for once for each time the window is open.
    dictionaries: Option<Vec<(String, String)>>,
    /// An ending of file names that waits for its language.
    ending: String,
    /// Where the rows are.
    pub list: Option<Rect>,
    /// The command of a button, to run once everything is drawn.
    later: Option<String>,
    /// What the user's file and this window say, and what the editor came with.
    mine: Settings,
    usual: Settings,
}

fn search() -> Id {
    Id::unique("settings search")
}

impl SettingsUi {
    /// The keys of the window itself. True for one that does nothing else.
    pub fn press(&mut self, ctx: &egui::Context, s: &Session, chord: Chord) -> bool {
        let find = chord.key == Key::Char('f') && if cfg!(target_os = "macos") { chord.mods.super_key } else { chord.mods.ctrl };
        if s.settings_window.is_none() || !find {
            return false;
        }
        ctx.memory_mut(|m| m.request_focus(search()));
        true
    }

    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, window: Rect, cx: &mut Cx<'_>) {
        if s.settings_window.is_none() {
            if self.finder.is_some() {
                // The search is made again next time; the lists of fonts and themes are kept.
                let (fonts, themes) = (std::mem::take(&mut self.fonts), std::mem::take(&mut self.themes));
                *self = Self { fonts, themes, ..Self::default() };
            }
            return;
        }
        let platform = s.prefs.platform;
        let finder = self.finder.get_or_insert_with(|| find::Finder::new(platform));
        if let Some(open) = &s.settings_window
            && finder.look_for(&open.query)
        {
            self.loose = false;
        }
        self.mine = Settings::from_layers(&[&s.prefs.user, &Value::Object(s.prefs.window.clone())]).0;
        let closing = self.escape(ui, s);

        let t = cx.theme;
        let h = &t.chrome;
        let size = vec2((window.width() - 48.0).min(1040.0), (window.height() - 56.0).min(760.0));
        let rect = Rect::from_center_size(window.center(), size).round();
        let area = egui::Area::new(Id::unique("settings window")).order(Order::Middle).fixed_pos(window.min).constrain(false);
        let shown = area.show(ui.ctx(), |ui| {
            ui.set_clip_rect(window);
            ui.expand_to_include_rect(window);
            let p = ui.painter().clone();
            let around = ui.interact(window, Id::unique("settings around"), Sense::click_and_drag());
            p.rect_filled(window, 0, egui::Color32::from_black_alpha(if t.scheme.dark { 120 } else { 80 }));
            draw::title_strip(ui, &around);
            ui.interact(rect, Id::unique("settings ground"), Sense::click_and_drag());
            p.add(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 12));
            draw::frame(&p, rect, 12, c(h.popup), c(h.popup_border));
            let side = rect.with_max_x(rect.left() + SIDE.min(rect.width() * 0.34));
            let corners = egui::CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 };
            p.rect_filled(side.shrink2(vec2(0.0, 1.0)).with_min_x(side.left() + 1.0), corners, c(h.side_bar));
            p.vline(side.right(), side.y_range().shrink(1.0), Stroke::new(1.0, c(h.popup_border)));
            self.side(&mut child(ui, side.shrink2(vec2(12.0, 14.0))), s, t);
            self.body(ui, s, Rect::from_min_max(pos2(side.right() + 1.0, rect.top()), rect.max), cx);
            let x = Rect::from_min_size(pos2(rect.right() - 42.0, rect.top() + 14.0), vec2(28.0, 28.0));
            let b = ui.interact(x, Id::unique("settings close"), Sense::click());
            if b.hovered() {
                p.rect_filled(x, 6, c(h.button));
                ui.set_cursor_icon(CursorIcon::PointingHand);
            }
            draw::cross(&p, x.center(), 5.0, Stroke::new(1.5, c(h.text_soft)));
            controls::ring(ui, &b, x, 6, t);
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close the settings"));
            // A click beside the window, but not the one that ends a drag begun in it.
            let outside = around.clicked() && around.interact_pointer_pos().is_some_and(|q| !rect.contains(q));
            b.clicked() || (outside && !egui::Popup::is_any_open(ui.ctx()))
        });
        ui.ctx().memory_mut(|m| m.set_modal_layer(shown.response.layer_id));

        if let Some((page, row)) = self.go_to.take()
            && let Some(open) = &mut s.settings_window
        {
            open.page = page;
            open.query.clear();
            (self.flash, self.look) = (Some((row, ui.input(|i| i.time))), true);
            ui.ctx().request_repaint();
        }
        if closing || shown.inner {
            s.close_settings();
        }
        if let Some(command) = self.later.take() {
            cx.acts.push(run(&command, json!({})));
        }
    }

    /// Escape empties the search first and closes the window then. A list or a field takes it for
    /// itself. True to close.
    fn escape(&self, ui: &Ui, s: &mut Session) -> bool {
        let taken = egui::Popup::is_any_open(ui.ctx()) || self.edits.has_keyboard(ui.ctx());
        if taken || !ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape)) {
            return false;
        }
        match &mut s.settings_window {
            Some(open) if !open.query.is_empty() => {
                open.query.clear();
                false
            }
            _ => true,
        }
    }

    // ---- The left side ----

    fn side(&mut self, ui: &mut Ui, s: &mut Session, t: &Theme) {
        let Some(open) = &mut s.settings_window else { return };
        let h = &t.chrome;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let p = ui.painter().clone();
        let focused = ui.memory(|m| m.has_focus(search()));
        draw::frame(&p, r, 7, c(h.input), c(if focused { h.input_focus } else { h.input_border }));
        let lens = pos2(r.left() + 15.0, r.center().y - 1.0);
        p.circle_stroke(lens, 4.2, Stroke::new(1.4, c(h.text_faint)));
        p.line_segment([lens + vec2(3.0, 3.0), lens + vec2(6.5, 6.5)], Stroke::new(1.4, c(h.text_faint)));
        let hint = egui::RichText::new("Say what to change").color(c(h.text_faint));
        let right = if open.query.is_empty() { 8.0 } else { 26.0 };
        let edit = TextEdit::singleline(&mut open.query).id(search()).font(ui_font(13.0)).text_color(c(h.popup_text));
        let room = Rect::from_min_max(r.min + vec2(28.0, 7.0), r.max - vec2(right, 6.0));
        let field = ui.put(room, edit.hint_text(hint).frame(egui::Frame::NONE));
        field.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::SearchInput, true, "Search the settings");
            info.current_text_value = Some(open.query.clone());
            info
        });
        if std::mem::take(&mut open.fresh) {
            field.request_focus();
            crate::overlay::select_all(ui, search(), 0, open.query.chars().count());
        }
        if !open.query.is_empty() {
            let x = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(20.0, 20.0));
            let b = ui.interact(x, Id::unique("settings search off"), Sense::click());
            draw::cross(&p, x.center(), 3.5, Stroke::new(1.4, c(if b.hovered() { h.popup_text } else { h.text_faint })));
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Empty the search"));
            if b.clicked() {
                open.query.clear();
                field.request_focus();
            }
        }
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        let searching = !searched(&open.query).is_empty();
        let Some(finder) = &self.finder else { return };
        let near = if searching { finder.found(Fit::Near) } else { Vec::new() };
        let is_changed = |row: &Row| !row.setting.is_empty() && self.mine.get(&row.setting) != self.usual.get(&row.setting);
        let changed = finder.rows.iter().filter(|(_, row)| is_changed(row)).count();
        let current = current(&open.page);
        let mut go = None;
        ScrollArea::vertical().id_salt("settings pages").show(ui, |ui| {
            let all = pages().iter().map(|p| (p.id.as_str(), p.title.as_str(), near.iter().filter(|(page, ..)| page.id == p.id).count()));
            for (id, title, found) in all.chain([(CHANGED, "Changed by you", changed)]) {
                if id == CHANGED {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
                    ui.painter().hline(r.x_range().shrink(8.0), r.center().y, Stroke::new(1.0, c(h.popup_border)));
                }
                let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 31.0), Sense::click());
                let here = !searching && current == id;
                let p = ui.painter();
                if here {
                    p.rect_filled(r, 7, c(h.side_bar_selected));
                } else if b.hovered() {
                    p.rect_filled(r, 7, c(h.side_bar_hover));
                    ui.set_cursor_icon(CursorIcon::PointingHand);
                }
                // While something is looked for, the pages without it step back.
                let fade = if searching && found == 0 { 0.4 } else { 1.0 };
                let ink = c(h.side_bar_text).gamma_multiply(fade);
                looks::sign(p, id, pos2(r.left() + 18.0, r.center().y), if here { c(h.accent) } else { ink.gamma_multiply(0.8) });
                // The title has the room that a count of what was found does not take.
                let mut room = r.width() - 46.0;
                if found > 0 {
                    let count = draw::line(p, &found.to_string(), ui_font(11.5), c(h.text_soft), 40.0);
                    let wide = count.size().x + 12.0;
                    p.rect_filled(Rect::from_min_size(pos2(r.right() - wide - 7.0, r.center().y - 9.0), vec2(wide, 18.0)), 9, c(h.button));
                    draw::put(p, r.right() - wide - 1.0, r.center().y, count);
                    room -= wide + 4.0;
                }
                draw::put(p, r.left() + 36.0, r.center().y, draw::line(p, title, ui_font(13.0), ink, room));
                controls::ring(ui, &b, r, 7, t);
                b.widget_info(|| WidgetInfo::selected(Role::Tab, true, here, title));
                if b.clicked() {
                    go = Some(id.to_owned());
                }
            }
        });
        if let Some(page) = go {
            (open.page, open.query) = (page, String::new());
            self.flash = None;
        }
    }

    // ---- The right side ----

    fn body(&mut self, ui: &mut Ui, s: &mut Session, rect: Rect, cx: &mut Cx<'_>) {
        let Some(open) = &s.settings_window else { return };
        let t = cx.theme;
        let h = &t.chrome;
        let query = searched(&open.query).to_owned();
        let page = current(&open.page).to_owned();
        let inner = rect.shrink2(vec2(MARGIN, 0.0));
        let (near, far) = match &self.finder {
            Some(finder) if !query.is_empty() => (finder.found(Fit::Near), finder.found(Fit::Far)),
            _ => Default::default(),
        };
        let known: Option<&'static Page> = pages().iter().find(|p| p.id == page);
        let count = |n: usize| if n == 1 { "One setting".to_owned() } else { format!("{n} settings") };
        let (title, detail) = match known {
            _ if !query.is_empty() && near.is_empty() => ("Nothing fits".into(), format!("No setting is close to \u{201c}{query}\u{201d}.")),
            _ if !query.is_empty() => (format!("\u{201c}{query}\u{201d}"), format!("{}, the closest first.", count(near.len()))),
            Some(page) => (page.title.clone(), page.detail.clone()),
            None => ("Changed by you".into(), "Everything that is not as it came.".into()),
        };
        let p = ui.painter().clone();
        let room = inner.width() - 30.0;
        draw::put(&p, inner.left(), rect.top() + 34.0, draw::line(&p, &title, strong_font(18.0), c(h.popup_text), room));
        draw::put(&p, inner.left(), rect.top() + 56.0, draw::line(&p, &detail, ui_font(12.5), c(h.text_soft), room));
        let mut top = rect.top() + 76.0;

        // The sample stays in sight while the rows go by.
        let sample = if query.is_empty() { known.is_some_and(|p| p.sample) } else { near.first().is_some_and(|(page, ..)| page.sample) };
        if sample && rect.height() > 470.0 {
            let high = (rect.height() * 0.27).clamp(130.0, 196.0);
            // While something is looked for, it shows what the pointer is on, or else the first that fits.
            let pointed = near.iter().map(|(_, row, _)| row.id()).find(|id| *id == self.pointed);
            let setting = pointed.or(near.first().map(|(_, row, _)| row.id())).unwrap_or(&self.pointed).to_owned();
            self.sample(ui, s, &setting, Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), high)), cx);
            top += high + 8.0;
        }
        p.hline(rect.x_range(), top, Stroke::new(1.0, c(h.popup_border).gamma_multiply(0.7)));

        let list = Rect::from_min_max(pos2(rect.left(), top + 1.0), pos2(rect.right() - 4.0, rect.bottom() - 8.0));
        self.list = Some(list);
        let key = if query.is_empty() { page } else { format!("? {query}") };
        let mut area = child(ui, list);
        ScrollArea::vertical().id_salt(("settings rows", key)).auto_shrink(false).show(&mut area, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: MARGIN as i8, right: MARGIN as i8 - 4, top: 4, bottom: 24 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if !query.is_empty() {
                    self.results(ui, s, t, &query, &near, &far);
                } else if let Some(page) = known {
                    self.page(ui, s, t, page);
                } else {
                    self.changed(ui, s, t);
                }
            });
        });
    }

    fn page(&mut self, ui: &mut Ui, s: &mut Session, t: &Theme, page: &'static Page) {
        let platform = s.prefs.platform;
        let mut kinds: &'static [types::Part] = &[];
        if page.id == types::PAGE {
            kinds = types::parts();
            if let Some(hint) = types::hint(s) {
                Self::hint(ui, t, &hint);
            }
        }
        let groups = kinds.iter().map(|p| (p.title, &p.rows)).chain(page.groups.iter().map(|g| (g.title.as_str(), &g.rows)));
        for (title, rows) in groups {
            if !title.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                let at = pos2(r.left(), r.bottom() - 9.0);
                draw::label(ui.painter(), at, Align2::LEFT_CENTER, title, strong_font(12.0), c(t.chrome.text_soft));
            }
            let rows: Vec<&'static Row> = rows.iter().filter(|r| r.is_for(platform)).collect();
            for (i, row) in rows.iter().enumerate() {
                let place = self.row(ui, s, t, row, None, i + 1 == rows.len());
                if self.look && self.flash.as_ref().is_some_and(|(id, _)| id == row.id()) {
                    ui.scroll_to_rect(place, Some(egui::Align::Center));
                    self.look = false;
                }
            }
        }
    }

    fn changed(&mut self, ui: &mut Ui, s: &mut Session, t: &Theme) {
        let rows = self.finder.as_ref().map(|f| f.rows.clone()).unwrap_or_default();
        let is_changed = |row: &Row| !row.setting.is_empty() && self.mine.get(&row.setting) != self.usual.get(&row.setting);
        let rows: Vec<_> = rows.into_iter().filter(|(_, row)| is_changed(row)).collect();
        if rows.is_empty() {
            Self::nothing(ui, t, "Nothing yet", "Every setting is as it came.");
        }
        for (i, (page, row)) in rows.iter().enumerate() {
            self.row(ui, s, t, row, Some(Among { page, hit: None, query: "" }), i + 1 == rows.len());
        }
    }

    fn results(&mut self, ui: &mut Ui, s: &mut Session, t: &Theme, query: &str, near: &[find::Found], far: &[find::Found]) {
        if near.is_empty() {
            Self::nothing(ui, t, "Say it in other words", "Describe what bothers you, or what you would like to see. Such as:");
            let at = controls::At { t, row: "ideas", title: "", dim: false };
            let widths: Vec<f32> = IDEAS.iter().map(|text| controls::width_of(ui.painter(), text) + 26.0).collect();
            let (places, high) = controls::flow(&widths, ui.available_width(), controls::HIGH);
            let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), high + 18.0), Sense::hover());
            for ((text, place), width) in IDEAS.iter().zip(places).zip(widths) {
                let r = Rect::from_min_size(all.min + place.to_vec2(), vec2(width, controls::HIGH));
                if controls::button(ui, r, at, text, text, text)
                    && let Some(open) = &mut s.settings_window
                {
                    (*text).clone_into(&mut open.query);
                }
            }
        }
        let shown: Vec<&find::Found> = near.iter().chain(far.iter().filter(|_| self.loose)).collect();
        for (i, (page, row, hit)) in shown.iter().enumerate() {
            self.row(ui, s, t, row, Some(Among { page, hit: Some(*hit), query }), i + 1 == shown.len());
        }
        if !far.is_empty() && !self.loose {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
            let text = if far.len() == 1 { "Show one that fits less well".into() } else { format!("Show {} that fit less well", far.len()) };
            let width = controls::width_of(ui.painter(), &text) + 28.0;
            let at = controls::At { t, row: "far", title: &text, dim: false };
            self.loose = controls::button(ui, Rect::from_center_size(r.center(), vec2(width, controls::HIGH)), at, "more", &text, &text);
        }
    }

    /// A short text that the settings act on, and `setting` in particular. It can be scrolled, but not
    /// changed.
    fn sample(&mut self, ui: &mut Ui, s: &mut Session, setting: &str, rect: Rect, cx: &mut Cx<'_>) {
        let Some(view) = s.sample_for(setting) else { return };
        let h = &cx.theme.chrome;
        let dimmed = setting == "dim_other_groups" && s.settings().dim_other_groups;
        let mut acts = Vec::new();
        let mut inside = Cx { theme: cx.theme, focused: true, dimmed, caret: cx.caret, preedit: "", acts: &mut acts };
        let mut area = child(ui, rect.shrink(1.0));
        self.samples.entry(view).or_default().show(&mut area, s, view, rect.shrink(1.0), &mut inside);
        let b = ui.interact(rect, Id::unique("settings sample"), Sense::click_and_drag());
        b.widget_info(|| WidgetInfo::labeled(Role::Image, true, "A sample of text with your settings"));
        let p = ui.painter();
        p.rect_stroke(rect, 8, Stroke::new(1.0, c(h.popup_border)), egui::StrokeKind::Inside);
        // Round corners over the square ones of the text.
        p.rect_stroke(rect, 8, Stroke::new(4.0, c(h.popup)), egui::StrokeKind::Outside);
    }

    /// Colours changed, so what is kept of them is old.
    pub fn forget_colours(&mut self) {
        self.samples.values_mut().for_each(Editor::forget_colours);
    }
}

/// The page that shows: the first one before any was chosen.
fn current(page: &str) -> &str {
    if page.is_empty() { pages().first().map_or("", |p| p.id.as_str()) } else { page }
}

/// What to look for. One letter says nothing yet.
fn searched(query: &str) -> &str {
    Some(query.trim()).filter(|q| q.chars().nth(1).is_some() || !q.is_ascii()).unwrap_or_default()
}

/// A part of the window that nothing is drawn beyond.
fn child(ui: &mut Ui, rect: Rect) -> Ui {
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    inside.set_clip_rect(rect.expand(3.0).intersect(ui.clip_rect()));
    inside
}
