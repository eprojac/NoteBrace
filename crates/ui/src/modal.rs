//! Questions that have to be answered first, and lines to type.

use std::path::{Path, PathBuf};

use egui::{Align2, Id, Key, Modifiers, Rect, Sense, TextEdit, Ui, pos2, vec2};
use notebrace_engine::request::{AfterClose, Request};
use notebrace_engine::view::ViewId;
use notebrace_engine::{Session, words};
use serde_json::{Map, Value, json};

use crate::overlay::select_all;
use crate::theme::{Theme, c, strong_font, ui_font};
use crate::{draw, editor::Act, editor::run};

pub enum Ask {
    Question(Question),
    Line(Line),
}

/// Answered with a button.
pub enum Question {
    Close { views: Vec<ViewId>, then: AfterClose },
    Delete(PathBuf),
    Overwrite(ViewId),
    Lossy(ViewId),
    Replace { matches: usize, files: usize, more: bool },
    About,
}

/// One line of text. It becomes `param` of `command`, below `folder` when there is one.
pub struct Line {
    pub title: String,
    pub value: String,
    pub command: &'static str,
    pub param: &'static str,
    pub args: Map<String, Value>,
    pub folder: Option<PathBuf>,
}

pub struct Modal {
    pub ask: Ask,
    fresh: bool,
    /// The button the keyboard is on, counted from the one that says yes.
    chosen: usize,
    /// It was answered with Cancel.
    pub given_up: bool,
}

/// What a button of the question means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Yes,
    Other,
    Cancel,
}

/// What is to be closed once its text is saved.
pub struct Closing {
    pub views: Vec<ViewId>,
    pub then: AfterClose,
}

fn field() -> Id {
    Id::unique("prompt field")
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl Modal {
    pub fn new(ask: Ask) -> Self {
        Self { ask, fresh: true, chosen: 0, given_up: false }
    }

    pub fn from_request(request: Request) -> Option<Self> {
        let question = match request {
            Request::ConfirmClose { views, then } => Question::Close { views, then },
            Request::ConfirmDelete(path) => Question::Delete(path),
            Request::ConfirmOverwrite(view) => Question::Overwrite(view),
            Request::ConfirmLossy(view) => Question::Lossy(view),
            Request::ConfirmReplace { matches, files, more } => Question::Replace { matches, files, more },
            Request::About => Question::About,
            Request::Prompt { title, value, command, param, file } => {
                let args = file.map(|path| ("path".into(), json!(path.to_string_lossy()))).into_iter().collect();
                return Some(Self::new(Ask::Line(Line { title, value, command, param, args, folder: None })));
            }
            _ => return None,
        };
        Some(Self::new(Ask::Question(question)))
    }

    /// It asks for a text and has a field for it. The others take the keys themselves.
    pub fn has_field(&self) -> bool {
        matches!(self.ask, Ask::Line(_))
    }

    /// Whether to save before something closes.
    pub fn is_closing(&self) -> bool {
        matches!(self.ask, Ask::Question(Question::Close { .. }))
    }

    /// Both ask about closing the same.
    pub fn repeats(&self, other: &Self) -> bool {
        match (&self.ask, &other.ask) {
            (Ask::Question(Question::Close { views: a, then: x }), Ask::Question(Question::Close { views: b, then: y })) => a == b && x == y,
            _ => false,
        }
    }

    /// What it asks about is still there.
    pub fn counts(&self, s: &Session) -> bool {
        match &self.ask {
            Ask::Question(Question::Overwrite(view) | Question::Lossy(view)) => s.doc_of(*view).is_some(),
            _ => true,
        }
    }

    /// True once it is answered.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, window: Rect, t: &Theme, acts: &mut Vec<Act>, closing: &mut Option<Closing>) -> bool {
        let ask = match &mut self.ask {
            Ask::Line(line) => return line.show(ui, window, t, acts, std::mem::take(&mut self.fresh)),
            Ask::Question(question) => &*question,
        };
        let (title, text, yes, other): (String, String, &str, Option<&str>) = match ask {
            Question::Close { views, .. } => {
                let names: Vec<String> = dirty(s, views).iter().filter_map(|v| s.doc_of(*v)).map(|d| s.title_of(d)).collect();
                let title = match names.as_slice() {
                    [one] => format!("Save changes to {one}?"),
                    many => format!("Save changes to {} files?", many.len()),
                };
                let text = if names.len() > 1 {
                    names.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                } else {
                    "They are lost if you do not save them.".into()
                };
                (title, text, if names.len() > 1 { "Save All" } else { "Save" }, Some("Don't Save"))
            }
            Question::Delete(path) => {
                let what = if notebrace_files::fs::is_dir(path) { "The folder and everything in it go" } else { "The file goes" };
                (format!("Delete {}?", name(path)), format!("{what} to the {}.", words::TRASH), words::MOVE_TO_TRASH, None)
            }
            Question::Overwrite(view) => {
                let file = s.doc_of(*view).map(|d| s.title_of(d)).unwrap_or_default();
                (
                    format!("Write over {file}?"),
                    "Another program has changed the file since you opened it. Saving replaces its changes with your text.".into(),
                    "Save Anyway",
                    Some("Load From Disk"),
                )
            }
            Question::Lossy(view) => {
                let (file, encoding, is_text) =
                    s.doc_of(*view).map(|d| (s.title_of(d), d.encoding.name().to_owned(), !d.as_text)).unwrap_or_default();
                let (title, text) = if is_text {
                    (
                        format!("Save {file} without the unreadable parts?"),
                        format!(
                            "Some bytes in the file do not fit {encoding}. They show as \u{fffd}, and saving writes that sign in their place. File > Reopen with Encoding may read them."
                        ),
                    )
                } else {
                    (
                        format!("Save {file}, which is not a text file?"),
                        format!(
                            "It shows as {encoding} text. Saving gives every line the same ending and writes \u{fffd} for bytes that do not fit {encoding}, so more can change than what you typed."
                        ),
                    )
                };
                (title, text, "Save Anyway", None)
            }
            Question::Replace { matches, files, more } => {
                let n = |n: usize, one: &str| {
                    format!(
                        "{n} {one}{}",
                        if n == 1 {
                            ""
                        } else if one == "match" {
                            "es"
                        } else {
                            "s"
                        }
                    )
                };
                // The search ended there, but in the files it found every match is replaced.
                let (least, after) = if *more { ("at least ", " Other files may have more: do the same again for them.") } else { ("", "") };
                (
                    format!("Replace {least}{} in {}?", n(*matches, "match"), n(*files, "file")),
                    format!("Files that are open change in their tabs and stay unsaved. The others are written at once.{after}"),
                    "Replace",
                    None,
                )
            }
            Question::About => (
                "NoteBrace".into(),
                format!(
                    "Version {}\nA text editor for code, built on the WordCraft code base.\nFree software under the MIT and Apache 2.0 licences. The licences of everything in it come with the app.",
                    env!("CARGO_PKG_VERSION")
                ),
                "OK",
                None,
            ),
        };
        let only_yes = matches!(ask, Question::About);
        let answer = question(ui, window, t, &title, &text, yes, other, only_yes, &mut self.chosen);
        let Some(answer) = answer else { return false };
        match (ask, answer) {
            (_, Answer::Cancel) | (Question::About, _) => {}
            (Question::Close { views, then }, Answer::Yes) => {
                let failed: Vec<String> = dirty(s, views).into_iter().filter_map(|v| s.save(v, false).err()).collect();
                if failed.is_empty() {
                    *closing = Some(Closing { views: views.clone(), then: *then });
                } else {
                    s.complain(failed.join("; "));
                }
            }
            (Question::Close { views, then }, Answer::Other) => s.close(&views.clone(), true, *then),
            (Question::Delete(path), _) => acts.push(run("file.trash", json!({"path": path.to_string_lossy(), "confirmed": true}))),
            (Question::Overwrite(view), Answer::Yes) => save(s, *view, true),
            (Question::Lossy(view), _) => {
                let Some(doc) = s.doc_of_mut(*view) else { return true };
                doc.lossy = false;
                save(s, *view, false);
            }
            (Question::Overwrite(view), Answer::Other) => {
                // Its text goes, but that was not asked for closing.
                *closing = None;
                s.activate(*view);
                acts.push(run("file.revert", json!({})));
            }
            (Question::Replace { .. }, _) => acts.push(run("find.replaceInFiles", json!({"confirmed": true}))),
        }
        self.given_up = answer == Answer::Cancel;
        // Given up, or done from the side bar: one goes on where one was.
        let stays = self.given_up || matches!(ask, Question::Delete(_) | Question::About);
        s.ask(if stays { Request::FocusBack } else { Request::FocusEditor });
        true
    }
}

impl Line {
    /// Draws it; the first time, `fresh`, its field gets the keyboard. True once it is done with.
    fn show(&mut self, ui: &mut Ui, window: Rect, t: &Theme, acts: &mut Vec<Act>, fresh: bool) -> bool {
        let Self { title, value, command, param, args, folder } = self;
        let h = &t.chrome;
        let rect = Rect::from_min_size(pos2(window.center().x - 230.0, window.top() + 44.0), vec2(460.0, 76.0));
        let area = egui::Area::new(Id::unique("prompt")).order(egui::Order::Foreground).fixed_pos(rect.min);
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            p.add(egui::Shadow { offset: [0, 8], blur: 26, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 10));
            draw::frame(&p, rect, 10, c(h.popup), c(h.popup_border));
            draw::label(&p, rect.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, title, strong_font(12.5), c(h.popup_text));
            let at = Rect::from_min_size(rect.min + vec2(10.0, 32.0), vec2(440.0, 32.0));
            draw::frame(&p, at, 6, c(h.input), c(h.input_focus));
            ui.put(
                at.shrink2(vec2(10.0, 6.0)),
                TextEdit::singleline(value).id(field()).font(ui_font(14.0)).frame(egui::Frame::NONE).return_key(None).event_filter(crate::ALL_KEYS),
            );
            if fresh {
                ui.memory_mut(|m| m.request_focus(field()));
                // The name without its ending is what people change.
                let end =
                    value.rfind('.').filter(|i| *i > 0 && *command == "file.rename").map_or(value.chars().count(), |i| value[..i].chars().count());
                select_all(ui, field(), 0, end);
            }
        });
        let outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)));
        if outside || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            acts.push(Act::FocusBack);
            return true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && !value.trim().is_empty() {
            let text = match folder {
                Some(f) => f.join(value.trim()).to_string_lossy().into_owned(),
                None => value.trim().to_owned(),
            };
            let mut args = args.clone();
            args.insert((*param).into(), json!(text));
            acts.push(Act::FocusText);
            acts.push(run(command, Value::Object(args)));
            return true;
        }
        false
    }
}

fn save(s: &mut Session, view: ViewId, force: bool) {
    if let Err(e) = s.save(view, force) {
        s.complain(e);
    }
}

/// The views of `views` with text that closing would lose, each text once.
pub fn dirty(s: &Session, views: &[ViewId]) -> Vec<ViewId> {
    let mut seen = Vec::new();
    views
        .iter()
        .copied()
        .filter(|v| {
            let Some(doc) = s.doc_of(*v).filter(|d| d.is_dirty()) else { return false };
            let elsewhere = s.views.values().any(|o| o.doc == doc.id && !views.contains(&o.id));
            !elsewhere && !seen.contains(&doc.id) && {
                seen.push(doc.id);
                true
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn question(
    ui: &mut Ui,
    window: Rect,
    t: &Theme,
    title: &str,
    text: &str,
    yes: &str,
    other: Option<&str>,
    only_yes: bool,
    chosen: &mut usize,
) -> Option<Answer> {
    let h = &t.chrome;
    let mut answer = None;
    let mut buttons = vec![(yes, Answer::Yes)];
    if !only_yes {
        buttons.push(("Cancel", Answer::Cancel));
    }
    buttons.extend(other.map(|text| (text, Answer::Other)));
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::SHIFT, Key::Tab) || i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            *chosen += buttons.len() - 1;
        } else if i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            *chosen += 1;
        }
        *chosen %= buttons.len();
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            answer = Some(Answer::Cancel);
        } else if i.consume_key(Modifiers::COMMAND, Key::D) && other.is_some() {
            answer = Some(Answer::Other);
        } else if i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space) {
            answer = buttons.get(*chosen).map(|b| b.1);
        }
    });
    let area = egui::Area::new(Id::unique("question")).order(egui::Order::Foreground).fixed_pos(window.min).constrain(false);
    area.show(ui.ctx(), |ui| {
        let p = ui.painter().clone();
        ui.expand_to_include_rect(window);
        ui.interact(window, Id::unique("question ground"), Sense::click_and_drag());
        p.rect_filled(window, 0, egui::Color32::from_black_alpha(90));
        let width = 430.0f32.min(window.width() - 30.0);
        let body = p.layout(text.to_owned(), ui_font(13.0), c(h.text_soft), width - 44.0);
        let head = p.layout(title.to_owned(), strong_font(15.0), c(h.popup_text), width - 44.0);
        let (bh, hh) = (body.size().y, head.size().y);
        let rect = Rect::from_min_size(
            pos2(window.center().x - width / 2.0, window.top() + (window.height() * 0.24).max(20.0)),
            vec2(width, hh + bh + 92.0),
        );
        p.add(egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: c(h.popup_shadow) }.as_shape(rect, 12));
        draw::frame(&p, rect, 12, c(h.popup), c(h.popup_border));
        p.galley(rect.min + vec2(22.0, 20.0), head, egui::Color32::PLACEHOLDER);
        p.galley(rect.min + vec2(22.0, 28.0 + hh), body, egui::Color32::PLACEHOLDER);
        let mut right = rect.right() - 18.0;
        let y = rect.bottom() - 30.0;
        for (i, (text, value)) in buttons.iter().copied().enumerate() {
            let (main, at_left) = (value == Answer::Yes, value == Answer::Other);
            let ink = if main { c(h.on_accent) } else { c(h.button_text) };
            let g = draw::line(&p, text, if main { strong_font(13.0) } else { ui_font(13.0) }, ink, 200.0);
            let w = (g.size().x + 28.0).max(76.0);
            let r = if at_left {
                Rect::from_min_size(pos2(rect.left() + 18.0, y - 14.0), vec2(w, 28.0))
            } else {
                Rect::from_min_size(pos2(right - w, y - 14.0), vec2(w, 28.0))
            };
            let b = ui.interact(r, Id::unique(("answer", text)), Sense::click());
            let fill = if main {
                c(h.accent)
            } else if b.hovered() {
                c(h.button_hover)
            } else {
                c(h.button)
            };
            p.rect_filled(r, 6, if main && b.hovered() { fill.gamma_multiply(0.88) } else { fill });
            if i == *chosen && buttons.len() > 1 {
                p.rect_stroke(r.expand(2.5), 8, egui::Stroke::new(1.5, c(h.input_focus)), egui::StrokeKind::Outside);
            }
            draw::put(&p, r.center().x - g.size().x / 2.0, r.center().y, g);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
            if !at_left {
                right = r.left() - 8.0;
            }
            if b.clicked() {
                answer = Some(value);
            }
        }
    });
    answer
}
