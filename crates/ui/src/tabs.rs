//! The tab strip of a group.

use std::collections::HashMap;
use std::path::Path;

use egui::{CursorIcon, Id, PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use notebrace_engine::view::ViewId;
use notebrace_engine::{Session, menu};
use serde_json::json;

use crate::draw;
use crate::editor::{Act, Cx, run};
use crate::theme::{c, strong_font, ui_font};
use crate::{keys, menus};

#[derive(Default)]
pub struct Tabs {
    scroll: HashMap<usize, f32>,
    /// The tab being dragged, and where in it the pointer holds it.
    drag: Option<(ViewId, f32, Pos2, bool)>,
    /// Where dropping it would put it: `(group, index)`.
    target: Option<(usize, usize)>,
    /// The active tab last drawn, its place and the width of the strip: when one of them is another,
    /// the tab is brought into view.
    shown: HashMap<usize, (ViewId, f32, f32)>,
}

const SIDE: f32 = 30.0;
/// A tab gets no narrower than this, so that its name can be read; then the strip scrolls.
const LEAST: f32 = 140.0;

impl Tabs {
    /// Draws the tabs of group `index` into `rect`. `inset` is left free at the left.
    pub fn show(&mut self, ui: &mut Ui, s: &Session, index: usize, rect: Rect, inset: f32, cx: &mut Cx<'_>) {
        let Some(group) = s.groups.get(index) else { return };
        let (h, set) = (&cx.theme.chrome, s.settings());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, c(h.tab_bar));
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, c(h.tab_border)));
        let peek = s.palette.as_ref().and_then(|x| x.peek);
        let tabs: Vec<ViewId> = group.tabs.iter().copied().filter(|v| Some(*v) != peek).collect();
        let strip = Rect::from_min_max(pos2(rect.left() + inset, rect.top()), pos2(rect.right() - SIDE * 2.0, rect.bottom()));
        // Empty room starts a new text, or moves the window.
        let empty = ui.interact(rect, Id::unique(("tab strip", index)), Sense::click_and_drag());
        if empty.double_clicked() {
            cx.acts.push(run("pane.focus", json!({"index": index})));
            cx.acts.push(run("file.new", json!({})));
        } else if empty.drag_started_by(PointerButton::Primary) && rect.top() < 2.0 {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if tabs.is_empty() {
            // A dragged tab can be the first.
            if self.drag.is_some_and(|d| d.3) && ui.input(|i| i.pointer.latest_pos()).is_some_and(|q| rect.contains(q)) {
                p.vline(strip.left() + 1.0, rect.y_range(), Stroke::new(2.0, c(h.accent)));
                self.target = Some((index, 0));
            }
            self.side_buttons(ui, s, index, rect, &tabs, cx);
            return;
        }
        let most = set.tab_width as f32;
        let width = (strip.width() / tabs.len() as f32).clamp(most.min(LEAST), most);
        let room = (width * tabs.len() as f32 - strip.width()).max(0.0);
        let scroll = self.scroll.entry(index).or_insert(0.0);
        if ui.rect_contains_pointer(rect) {
            let d = ui.input(|i| i.smooth_scroll_delta());
            *scroll -= d.x + d.y;
        }
        if let Some(active) = group.active
            && let Some(i) = tabs.iter().position(|v| *v == active)
        {
            let left = i as f32 * width;
            let now = (active, left, strip.width());
            let before = self.shown.insert(index, now);
            // Someone who turned the wheel to other tabs and closes one of them stays there.
            let turned = before.is_some_and(|(id, was, room)| {
                id == active && room == strip.width() && (was < *scroll - 1.0 || was + width.min(strip.width()) > *scroll + strip.width() + 1.0)
            });
            if before != Some(now) && !turned {
                // The front of a tab counts when the group is narrower than one.
                *scroll = scroll.max(left + width - strip.width()).min(left);
            }
        }
        *scroll = scroll.clamp(0.0, room);
        let scroll = *scroll;
        let clip = p.with_clip_rect(strip);
        for (i, id) in tabs.iter().enumerate() {
            let Some((view, doc)) = s.pair(*id) else { continue };
            let r = Rect::from_min_size(pos2(strip.left() + i as f32 * width - scroll, rect.top()), vec2(width, rect.height()));
            let seen = r.intersect(strip);
            if seen.width() < 2.0 {
                continue;
            }
            let active = group.active == Some(*id);
            let shown = group.shown.contains(id);
            let response = ui.interact(seen, Id::unique(("tab", id.0)), Sense::click_and_drag());
            let moving = self.drag.is_some_and(|(d, _, _, on)| d == *id && on);
            let fill = if active || shown {
                h.tab_active
            } else if response.hovered() {
                h.tab_hover
            } else {
                h.tab_inactive
            };
            clip.rect_filled(r, 0, c(fill).gamma_multiply(if moving { 0.5 } else { 1.0 }));
            clip.vline(r.right() - 0.5, r.y_range().shrink(if active { 0.0 } else { 8.0 }), Stroke::new(1.0, c(h.tab_border)));
            if active || shown {
                let line = if active && s.focused == index { h.tab_accent } else { h.border };
                clip.rect_filled(Rect::from_min_size(r.min, vec2(width, 2.0)), 0, c(line));
            }
            let dirty = doc.is_dirty();
            let ink = if doc.missing {
                h.error
            } else if dirty && set.tint_unsaved_tabs {
                h.git_modified
            } else if active || shown {
                h.tab_text
            } else {
                h.tab_text_inactive
            };
            let mut job = egui::text::LayoutJob::default();
            let font = if active { strong_font(12.5) } else { ui_font(12.5) };
            let mut format = egui::TextFormat::simple(font, c(ink));
            format.italics = view.preview;
            job.append(&title(s, *id), 0.0, format);
            let g = clip.layout_job(draw::cut(job, width - 42.0));
            draw::put(&clip, r.left() + 13.0, r.center().y + 0.5, g);
            let close = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), vec2(18.0, 18.0));
            let button = ui.interact(close.intersect(strip), Id::unique(("close tab", id.0)), Sense::click());
            let near = response.contains_pointer() || button.hovered();
            if near && set.tab_close_buttons && (!dirty || button.hovered()) {
                if button.hovered() {
                    clip.rect_filled(close, 4, c(h.tab_hover.mix(h.text, 0.12)));
                }
                draw::cross(&clip, close.center(), 3.5, Stroke::new(1.3, c(ink)));
            } else if dirty {
                clip.circle_filled(close.center(), 3.5, c(ink));
            }
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, active, title(s, *id)));
            let n = json!({"view": id.0});
            if button.clicked() || response.middle_clicked() {
                cx.acts.push(run("file.close", n));
                continue;
            }
            if response.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) && !button.contains_pointer() {
                let m = ui.input(|i| i.modifiers);
                if keys::adding(&m) {
                    cx.acts.push(run("tab.toggleShown", n.clone()));
                } else {
                    cx.acts.push(run("tab.activate", n.clone()));
                    let pos = ui.input(|i| i.pointer.latest_pos()).unwrap_or(r.min);
                    self.drag = Some((*id, pos.x - r.left(), pos, false));
                }
                cx.acts.push(Act::Focus(*id));
            } else if response.clicked() && !response.clicked_by(egui::PointerButton::Primary) {
                // A screen reader has no pointer to press with.
                cx.acts.push(run("tab.activate", n.clone()));
                cx.acts.push(Act::Focus(*id));
            }
            if response.double_clicked() {
                cx.acts.push(run("tab.keep", n));
            }
            if response.context_menu_opened() || response.secondary_clicked() {
                let list = menu::tab(s);
                if response.secondary_clicked() {
                    cx.acts.push(run("tab.activate", json!({"view": id.0})));
                }
                response.context_menu(|ui| menus::entries(ui, s, &list, cx.theme, cx.acts));
            }
            if let Some(path) = doc.path.as_ref().filter(|_| self.drag.is_none()) {
                response.on_hover_text(notebrace_engine::palette::home(path));
            }
        }
        // Where a dragged tab would go.
        if let Some((id, _, from, moving)) = self.drag
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            if !moving && pos.distance(from) > 6.0 {
                self.drag = self.drag.map(|(a, b, c, _)| (a, b, c, true));
            }
            if rect.contains(pos) && moving {
                let i = (((pos.x - strip.left() + scroll) / width).round() as usize).min(tabs.len());
                clip.vline(strip.left() + i as f32 * width - scroll, rect.y_range(), Stroke::new(2.0, c(h.accent)));
                self.target = Some((index, i));
            }
            if moving {
                ui.set_cursor_icon(CursorIcon::Grabbing);
                let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("dragged tab"));
                let top = ui.ctx().layer_painter(layer);
                let g = draw::line(&top, &title(s, id), ui_font(12.5), c(h.popup_text), 180.0);
                let r = Rect::from_min_size(pos + vec2(10.0, 8.0), g.size() + vec2(16.0, 10.0));
                draw::frame(&top, r, 6, c(h.popup), c(h.popup_border));
                draw::put(&top, r.left() + 8.0, r.center().y, g);
            }
        }
        self.side_buttons(ui, s, index, rect, &tabs, cx);
    }

    fn side_buttons(&mut self, ui: &mut Ui, s: &Session, index: usize, rect: Rect, tabs: &[ViewId], cx: &mut Cx<'_>) {
        let h = &cx.theme.chrome;
        let p = ui.painter_at(rect);
        for (slot, name) in [(1.0, "Open files"), (2.0, "New file")] {
            let r = Rect::from_center_size(pos2(rect.right() - SIDE * slot + SIDE / 2.0, rect.center().y), vec2(24.0, 24.0));
            let b = ui.interact(r, Id::unique((name, index)), Sense::click());
            if b.hovered() {
                p.rect_filled(r, 5, c(h.tab_hover));
            }
            let pen = Stroke::new(1.4, c(h.text_soft));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if slot > 1.5 {
                draw::plus(&p, r.center(), 5.0, pen);
                if b.clicked() {
                    cx.acts.push(run("pane.focus", json!({"index": index})));
                    cx.acts.push(run("file.new", json!({})));
                }
            } else {
                draw::arrow(&p, r.center(), 4.5, true, pen);
                egui::Popup::menu(&b).show(|ui| {
                    ui.set_min_width(240.0);
                    egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                        for id in tabs {
                            let dot = if s.doc_of(*id).is_some_and(|d| d.is_dirty()) { "  \u{2022}" } else { "" };
                            let label = egui::Button::selectable(cx.active_tab(s, index, *id), format!("{}{dot}", title(s, *id)));
                            if ui.add(label).clicked() {
                                cx.acts.push(run("tab.activate", json!({"view": id.0})));
                                cx.acts.push(Act::Focus(*id));
                            }
                        }
                    });
                });
            }
        }
    }

    /// Before the groups are drawn. A dragged tab that is back over its own group, or over nothing,
    /// does not go to the other one any more.
    pub fn begin(&mut self, s: &Session) {
        let home = self.drag.and_then(|d| s.group_of(d.0));
        self.target = self.target.filter(|(group, _)| Some(*group) == home);
    }

    /// A tab dragged over the text of a group goes to that group's end.
    pub fn over_body(&mut self, ui: &Ui, index: usize, s: &Session, rect: Rect, cx: &Cx<'_>) {
        let home = self.drag.and_then(|d| s.group_of(d.0));
        if let Some((_, _, _, true)) = self.drag
            && home != Some(index)
            && ui.input(|i| i.pointer.latest_pos()).is_some_and(|q| rect.contains(q))
        {
            self.target = Some((index, s.groups.get(index).map_or(0, |g| g.tabs.len())));
            let top = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("tab target")));
            top.rect_filled(rect, 0, c(cx.theme.chrome.accent.with_opacity(0.08)));
        }
    }

    /// Ends a drag once the button is up.
    pub fn finish(&mut self, ui: &Ui, acts: &mut Vec<Act>) {
        if self.drag.is_none() || ui.input(|i| i.pointer.any_down()) {
            return;
        }
        let window = ui.ctx().content_rect();
        let outside = ui.input(|i| i.pointer.latest_pos()).is_some_and(|q| !window.expand(8.0).contains(q));
        match (self.drag.take(), self.target.take()) {
            (Some((id, _, _, true)), _) if outside => acts.push(run("tab.toNewWindow", json!({"view": id.0}))),
            (Some((id, _, _, true)), Some((group, index))) => {
                acts.push(run("tab.move", json!({"view": id.0, "group": group, "index": index})));
            }
            _ => {}
        }
    }

    /// Gives a drag up. False when there was none.
    pub fn cancel_drag(&mut self) -> bool {
        self.target = None;
        self.drag.take().is_some_and(|d| d.3)
    }
}

impl Cx<'_> {
    fn active_tab(&self, s: &Session, group: usize, id: ViewId) -> bool {
        s.groups.get(group).is_some_and(|g| g.active == Some(id))
    }
}

/// The tab's name, with as many of its folders as tell it from other open files called the same.
pub fn title(s: &Session, id: ViewId) -> String {
    let Some(doc) = s.doc_of(id) else { return String::new() };
    let name = s.title_of(doc);
    let Some(path) = &doc.path else { return name };
    let parts = |path: &Path| -> Vec<String> { path.iter().rev().map(|p| p.to_string_lossy().into_owned()).collect() };
    let own = parts(path);
    let twins = s.docs.values().filter(|d| d.id != doc.id && d.title() == name && s.tab_of(d.id).is_some());
    let same = |twin: Vec<String>| own.iter().zip(&twin).take_while(|(a, b)| a == b).count();
    let Some(common) = twins.filter_map(|d| d.path.as_deref()).map(|p| same(parts(p))).max() else { return name };
    // The folders first: a narrow tab cuts the end off.
    own.get(1..=common).or_else(|| own.get(1..)).unwrap_or_default().iter().fold(name, |name, folder| format!("{folder}/{name}"))
}
