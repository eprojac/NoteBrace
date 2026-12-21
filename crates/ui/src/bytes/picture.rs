//! A picture file as the picture it is, read in the background.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Color32, ColorImage, CursorIcon, Id, Painter, Rect, Role, Sense, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use notebrace_engine::Session;
use notebrace_engine::bytes::raw::{Source, Wake};
use notebrace_engine::view::ViewId;

use super::{grouped, headline, sentence};
use crate::editor::{Cx, keyboard_id};
use crate::settings::controls::{self, At, segments_width};
use crate::theme::{Theme, c};

/// Larger files, and pictures that take more memory, are not read.
const LARGEST: u64 = 512 << 20;
/// Small pictures grow this much at most to fill the tab.
const GROWN: f32 = 8.0;

#[derive(Default)]
pub struct Picture {
    /// What was read, and the version of the file it was read from.
    read: Option<(Arc<Source>, State)>,
    /// One point of the picture for each point of the screen.
    whole: bool,
    /// How far it was moved from the middle.
    moved: Vec2,
    ground: Option<(bool, TextureHandle)>,
}

enum State {
    Reading(Receiver<Result<Read, String>>),
    Shown(TextureHandle, [u32; 2]),
    Failed(String),
}

/// The points of a picture, fewer than it has when there were too many, and its size.
struct Read {
    points: ColorImage,
    size: [u32; 2],
}

impl Picture {
    /// Fitted or at its own size. Returns the controls it drew.
    pub fn controls(&mut self, ui: &Ui, right: Rect, row: &str, t: &Theme) -> Vec<Id> {
        let labels = [("Fitted", !self.whole), ("1:1", self.whole)];
        let row = format!("{row} size");
        let at = At { t, row: &row, title: "Size", dim: false };
        if segments_width(ui.painter(), labels.map(|l| l.0)) > right.width() {
            return Vec::new();
        }
        if let Some(picked) = controls::segments(ui, right, at, &labels) {
            (self.whole, self.moved) = (picked == 1, Vec2::ZERO);
        }
        vec![at.id(0), at.id(1)]
    }

    pub fn show(&mut self, ui: &Ui, s: &Session, id: ViewId, mut area: Rect, cx: &Cx<'_>) {
        let Some((_, data)) = s.bytes(id) else { return };
        let kind = data.known.map_or("Picture", |k| k.name);
        self.read(ui, &s.wake, &data.source);
        let (texture, size) = match &self.read {
            Some((_, State::Shown(texture, size))) => (texture.clone(), *size),
            Some((_, State::Failed(why))) => return sentence(ui, area, cx.theme, why),
            _ => return sentence(ui, area, cx.theme, "Reading the picture"),
        };
        let [w, h] = size;
        let name = format!("{kind}, {} \u{d7} {} pixels", grouped(w.into()), grouped(h.into()));
        headline(ui, &mut area, cx.theme, &name);
        let response = ui.interact(area, keyboard_id(id), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
        let full = vec2(w as f32, h as f32) / ui.ctx().pixels_per_point();
        let room = area.size() - vec2(32.0, 24.0);
        let shown = if self.whole { full } else { full * (room / full).min_elem().clamp(0.0, GROWN) };
        self.drag(ui, &response, area, shown);
        let place = Rect::from_center_size(area.center() + self.moved, shown);
        let p = ui.painter_at(area);
        self.checks(ui, &p, place, cx.theme);
        p.image(texture.id(), place, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }

    /// Starts reading another file, and takes what was read.
    fn read(&mut self, ui: &Ui, wake: &Wake, source: &Arc<Source>) {
        if self.read.as_ref().is_none_or(|(of, _)| !Arc::ptr_eq(of, source)) {
            let (send, receive) = channel();
            let (of, wake, most) = (source.clone(), wake.clone(), ui.input(|i| i.max_texture_side).min(8192));
            let work = move || {
                let _ = send.send(read(&of, most));
                wake();
            };
            // A web page has one thread.
            #[cfg(target_family = "wasm")]
            work();
            #[cfg(not(target_family = "wasm"))]
            let _ = std::thread::Builder::new().name("picture".into()).spawn(work);
            self.read = Some((source.clone(), State::Reading(receive)));
            self.moved = Vec2::ZERO;
        }
        let Some((_, state)) = &mut self.read else { return };
        let State::Reading(receive) = state else { return };
        *state = match receive.try_recv() {
            Ok(Ok(read)) => {
                let options = TextureOptions { minification: egui::TextureFilter::Linear, ..TextureOptions::NEAREST };
                State::Shown(ui.ctx().load_texture("picture", read.points, options), read.size)
            }
            Ok(Err(why)) => State::Failed(why),
            Err(TryRecvError::Empty) => return,
            // The thread ended without an answer: the file is so broken that reading it went wrong.
            Err(TryRecvError::Disconnected) => State::Failed("This picture is damaged and cannot be shown.".into()),
        };
    }

    /// A picture larger than the tab can be moved, with the wheel too.
    fn drag(&mut self, ui: &Ui, response: &egui::Response, area: Rect, shown: Vec2) {
        let most = ((shown - area.size()) / 2.0 + vec2(16.0, 12.0)).max(Vec2::ZERO);
        if most != Vec2::ZERO && self.whole {
            if response.dragged() {
                self.moved += response.drag_delta();
            }
            if response.hovered() {
                self.moved += ui.input(|i| i.smooth_scroll_delta());
                ui.set_cursor_icon(if response.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
            }
        }
        self.moved = self.moved.clamp(-most, most);
    }

    /// A checked ground, on which clear parts show.
    fn checks(&mut self, ui: &Ui, p: &Painter, place: Rect, t: &Theme) {
        let dark = t.scheme.dark;
        let same = self.ground.take().filter(|(of, _)| *of == dark);
        let (_, ground) = self.ground.insert(same.unwrap_or_else(|| {
            let (a, b) = if dark { (Color32::from_gray(58), Color32::from_gray(74)) } else { (Color32::from_gray(255), Color32::from_gray(226)) };
            let options = TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::NEAREST };
            (dark, ui.ctx().load_texture("checks", ColorImage::new([2, 2], vec![a, b, b, a]), options))
        }));
        p.image(ground.id(), place, Rect::from_min_size(pos2(0.0, 0.0), place.size() / 16.0), Color32::WHITE);
        p.rect_stroke(place, 0, egui::Stroke::new(1.0, c(t.chrome.border)), egui::StrokeKind::Outside);
    }
}

fn read(source: &Source, most: usize) -> Result<Read, String> {
    if source.len() > LARGEST {
        return Err("This file is too large to be shown as a picture.".into());
    }
    let mut bytes = Vec::new();
    source.read(0, source.len() as usize, &mut bytes);
    let broken = |e: image::ImageError| format!("This picture cannot be shown: {e}");
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("This picture cannot be read: {e}"))?;
    let mut decoder = reader.into_decoder().map_err(broken)?;
    if decoder.total_bytes() > LARGEST {
        return Err("This picture is too large to be shown.".into());
    }
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(broken)?;
    picture.apply_orientation(turned);
    let size = [picture.width(), picture.height()];
    if size.iter().any(|side| *side as usize > most) {
        let most = u32::try_from(most).unwrap_or(u32::MAX);
        picture = picture.thumbnail(most, most);
    }
    let points = picture.into_rgba8();
    let side = [points.width() as usize, points.height() as usize];
    Ok(Read { points: ColorImage::from_rgba_unmultiplied(side, points.as_raw()), size })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader can fail in a way no one thought of. Then nobody waits for it for ever.
    #[test]
    fn a_reader_that_ends_without_an_answer_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, b"\x89PNG").unwrap();
        let source = Arc::new(Source::open(&path).unwrap());
        let (send, receive) = channel();
        let mut picture = Picture { read: Some((source.clone(), State::Reading(receive))), ..Picture::default() };
        let wake: Wake = Arc::new(|| {});
        let look = |picture: &mut Picture| egui::__run_test_ui(|ui| picture.read(ui, &wake, &source));
        look(&mut picture);
        assert!(matches!(&picture.read, Some((_, State::Reading(_)))), "there is still hope");
        drop(send);
        look(&mut picture);
        assert!(matches!(&picture.read, Some((_, State::Failed(why))) if why == "This picture is damaged and cannot be shown."));
    }

    #[test]
    fn a_file_that_is_too_large_is_not_read_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::File::create(&path).unwrap().set_len(LARGEST + 1).unwrap();
        let why = read(&Source::open(&path).unwrap(), 8192).err();
        assert_eq!(why.as_deref(), Some("This file is too large to be shown as a picture."));
    }
}
