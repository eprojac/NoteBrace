//! One window: what is in it, where it is, and what the system shows around it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use egui::viewport::SystemTheme;
use egui::{Context, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use notebrace_cli::args::{Target, path_to_json};
use notebrace_engine::Session;
use notebrace_engine::document::Document;
use notebrace_engine::unsaved::Saved;
use notebrace_engine::view::ViewId;
use notebrace_ui::Ui;
use serde_json::{Value, json};

use crate::menu::Picked;
use crate::state::{Entry, Place};

pub const SIZE: egui::Vec2 = vec2(1100.0, 760.0);
const LEAST: egui::Vec2 = vec2(480.0, 320.0);

pub struct Window {
    pub key: u64,
    /// The name of the file its contents are kept in.
    pub slot: String,
    pub ui: Ui,
    /// Where it is now, and where it was when it was opened.
    pub place: Option<Place>,
    start: Option<Place>,
    /// [`Window::revision`] when the contents were last written. `None` when they never were.
    pub written: Option<(u64, usize)>,
    pub full_screen: bool,
    /// Whether the place it was opened at was compared with the screens there are.
    pub checked: bool,
    title: String,
    theme: Option<SystemTheme>,
}

/// What every window is made with. `place` is where it was the last time.
pub fn builder(place: Option<Place>, title: &str) -> ViewportBuilder {
    let mut b = ViewportBuilder::default()
        .with_title(title)
        .with_app_id("com.eprojac.notebrace")
        .with_min_inner_size(LEAST)
        .with_drag_and_drop(true)
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    match place {
        Some(p) => {
            if let Some((x, y)) = p.position() {
                b = b.with_position(pos2(x, y));
            }
            b = b.with_inner_size(vec2(p.width, p.height).max(LEAST));
            b = b.with_maximized(p.maximized).with_fullscreen(p.full_screen);
        }
        None => b = b.with_inner_size(SIZE),
    }
    b
}

/// Opens a new tab, with `text` in it.
pub fn new_tab(session: &mut Session, text: Option<&str>) {
    let args = text.map_or_else(|| json!({}), |text| json!({"text": text}));
    // It refuses only arguments of another kind.
    let _ = session.run("file.new", &args);
}

impl Window {
    pub fn new(key: u64, slot: String, session: Session, place: Option<Place>) -> Window {
        let mut ui = Ui::new(session);
        ui.in_window_menu = !cfg!(target_os = "macos");
        Window { key, slot, ui, place, start: place, written: None, full_screen: false, checked: false, title: String::new(), theme: None }
    }

    pub fn session(&self) -> &Session {
        &self.ui.session
    }

    pub fn entry(&self) -> Entry {
        Entry { slot: self.slot.clone(), place: self.place }
    }

    /// The window as one beside the first.
    pub fn child(&self) -> ViewportBuilder {
        builder(self.start, &self.ui.session.title())
    }

    /// Differs when there is something new to write down. A file that another program deletes makes
    /// its text unsaved without counting as a change of the session.
    pub fn revision(&self) -> (u64, usize) {
        (self.ui.session.changes, self.ui.session.dirty_docs().len())
    }

    /// Every tab with unsaved text.
    pub fn unsaved(&self) -> Vec<ViewId> {
        let s = &self.ui.session;
        s.tabs().filter(|v| s.doc_of(*v).is_some_and(Document::is_dirty)).collect()
    }

    /// The window as the last run left it.
    pub fn back(key: u64, entry: Entry, session: Session, saved: Saved) -> Window {
        let mut w = Window::new(key, entry.slot, session, entry.place);
        let lost = w.restore(saved, Session::restore_saved);
        w.came_back(lost);
        w
    }

    /// Puts back what `saved` holds with `put`, which is how the engine does it. Text that did not find
    /// its way, because the engine failed, comes into a new tab. Returns how many texts that were.
    pub fn restore(&mut self, saved: Saved, put: impl FnOnce(&mut Session, Saved)) -> usize {
        let texts: Vec<(String, String)> = saved
            .docs
            .iter()
            .filter_map(|d| {
                let name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                Some((name.or_else(|| d.name.clone()).unwrap_or_default(), d.unsaved.clone()?))
            })
            .collect();
        let session = &mut self.ui.session;
        if catch_unwind(AssertUnwindSafe(|| put(session, saved))).is_err() {
            log::error!("a window could not be put back as it was");
        }
        // Line ends are the one thing a text may take on from its file.
        let same = |a: &str, b: &str| a == b || a.chars().filter(|c| *c != '\r').eq(b.chars().filter(|c| *c != '\r'));
        let is_open = |s: &Session, text: &str| s.views.keys().any(|v| s.doc_of(*v).is_some_and(|d| same(&d.buffer.text(), text)));
        let mut lost = 0;
        for (name, text) in texts {
            if !is_open(session, &text) {
                lost += 1;
                new_tab(session, Some(&text));
                let doc = session.active_view().and_then(|v| session.doc_of_mut(v));
                if let Some(doc) = doc.filter(|_| !name.is_empty()) {
                    doc.name = Some(name);
                }
            }
        }
        lost
    }

    /// Notes that the window is on the disk as it is, or says how many of its texts are not where they
    /// were.
    fn came_back(&mut self, lost: usize) {
        let texts = match lost {
            0 => return self.written = Some(self.revision()),
            1 => "An unsaved text".into(),
            _ => format!("{lost} unsaved texts"),
        };
        self.ui.say(format!("{texts} could not go back to where it was, and is in a new tab."), true);
    }

    /// Everything before drawing: keys, background work, and what came from the menu bar.
    pub fn logic(&mut self, ctx: &Context, picked: Vec<Picked>) {
        self.measure(ctx);
        self.ui.logic(ctx);
        for p in picked {
            self.pick(p);
        }
    }

    pub fn pick(&mut self, picked: Picked) {
        match picked {
            Picked::Press(chord) => self.ui.press(chord),
            Picked::Run { command, args } => {
                self.ui.run(&command, &args);
            }
        }
    }

    /// Draws the window into `ui`, which belongs to the viewport `id`.
    pub fn show(&mut self, ui: &mut egui::Ui, id: ViewportId) {
        let ctx = ui.ctx().clone();
        let all = ctx.content_rect();
        ui.painter().rect_filled(all, 0.0, self.ui.ground());
        self.ui.title_inset =
            if cfg!(target_os = "macos") && !self.full_screen { craft_window::mac::os_default().leading / ctx.zoom_factor() } else { 0.0 };
        self.ui.show(ui);

        let title = self.ui.session.title();
        if title != self.title {
            if id == ViewportId::ROOT {
                ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            }
            self.title = title;
        }
        let theme = self.system_theme();
        if self.theme != Some(theme) {
            if theme == SystemTheme::SystemDefault {
                // A native window with a look of its own is not told of the system's, and later it is
                // told of a change only. So it starts from the look it still believes in.
                let believed = if ctx.system_theme() == Some(egui::Theme::Light) { SystemTheme::Light } else { SystemTheme::Dark };
                ctx.send_viewport_cmd(ViewportCommand::SetTheme(believed));
            }
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(theme));
            self.theme = Some(theme);
        }
    }

    /// The window goes on in another native window, which knows nothing of it yet.
    pub fn moved(&mut self) {
        (self.theme, self.title) = (None, String::new());
    }

    /// The look of the system's parts. One that follows the system stays free: a window with a look
    /// of its own is not told when the system's changes.
    fn system_theme(&self) -> SystemTheme {
        let prefs = &self.ui.session.prefs;
        match (prefs.scheme(true).name != prefs.scheme(false).name, self.ui.is_dark()) {
            // On Linux nobody would tell the title bar.
            (true, _) if !cfg!(target_os = "linux") => SystemTheme::SystemDefault,
            (_, true) => SystemTheme::Dark,
            (_, false) => SystemTheme::Light,
        }
    }

    /// Notes where the window is. Full screen and maximised keep the place to go back to.
    fn measure(&mut self, ctx: &Context) {
        let seen = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.minimized == Some(true), v.maximized == Some(true), v.fullscreen == Some(true))
        });
        let (outer, inner, minimized, maximized, full_screen) = seen;
        self.full_screen = full_screen;
        // Wayland does not tell where a window is, only how large.
        let size = inner.map_or_else(|| ctx.content_rect().size(), |r| r.size());
        if minimized || size.x < 1.0 || !size.is_finite() {
            return;
        }
        // A Mac zooms to a size like any other.
        let maximized = maximized && !cfg!(target_os = "macos") && !full_screen;
        let zoom = ctx.zoom_factor();
        let last = self.place.and_then(|p| p.position()).unzip();
        let now = Place {
            x: outer.map(|r| (r.min.x * zoom).round()).or(last.0),
            y: outer.map(|r| (r.min.y * zoom).round()).or(last.1),
            width: (size.x * zoom).round(),
            height: (size.y * zoom).round(),
            maximized,
            full_screen,
        };
        self.place = Some(match self.place {
            Some(before) if maximized || full_screen => Place { maximized, full_screen, ..before },
            _ => now,
        });
    }

    /// Opens a file or folder, and goes to the line asked for.
    pub fn open(&mut self, target: &Target) -> Result<(), String> {
        let path = target.path.to_str().map(str::to_owned);
        let result = match path {
            Some(path) => {
                let mut args = json!({"path": path});
                for (name, value) in [("line", target.line), ("column", target.column)] {
                    if let (Some(value), Some(args)) = (value, args.as_object_mut()) {
                        args.insert(name.into(), value.into());
                    }
                }
                self.ui.session.run("file.open", &args).map(drop).map_err(|e| e.to_string())
            }
            // Command arguments are text, which this name is not.
            None => self.ui.session.open_any(&target.path, false),
        };
        if let Err(e) = &result {
            self.ui.say(e.clone(), true);
        }
        result
    }

    pub fn has_open(&self, path: &Path) -> bool {
        self.ui.session.doc_with_path(path).is_some()
    }

    /// What the control channel tells about the window.
    pub fn state(&self) -> Value {
        let s = &self.ui.session;
        let tabs = s.groups.iter().enumerate().flat_map(|(group, g)| {
            g.tabs.iter().filter_map(move |view| {
                let (doc, active) = (s.doc_of(*view)?, g.active == Some(*view));
                let path = doc.path.as_deref().map(path_to_json);
                Some(json!({"title": s.title_of(doc), "path": path, "dirty": doc.is_dirty(), "active": active, "group": group}))
            })
        });
        let place = |doc: &Document, at: usize| {
            let line = doc.buffer.line_of(at);
            let column = doc.buffer.count_chars(doc.buffer.line_start(line)..at);
            json!({"line": line + 1, "column": column + 1})
        };
        let active = s.active_view();
        let doc = active.and_then(|v| s.doc_of(v));
        let selections = doc
            .zip(active.and_then(|v| s.view(v)))
            .map(|(doc, view)| view.sels.iter().map(|sel| json!({"from": place(doc, sel.anchor), "to": place(doc, sel.head)})).collect::<Vec<_>>());
        let palette = s.palette.as_ref().map(|p| {
            let items: Vec<&str> = p.items.iter().take(50).map(|i| i.label.as_str()).collect();
            json!({"query": p.query, "items": items, "count": p.items.len(), "selected": p.selected})
        });
        json!({
            "window": self.key,
            "title": s.title(),
            "tabs": tabs.collect::<Vec<_>>(),
            "focused_group": s.focused,
            "folders": s.project.folders.iter().map(|f| path_to_json(&f.path)).collect::<Vec<_>>(),
            "panel": s.panel.map(|p| p.name()),
            "palette": palette,
            "message": self.ui.message(),
            "offer": active.and_then(|v| s.offer(v)).map(|o| o.dialect.name()),
            "beautifying": s.bg.beautifying,
            "selections": selections.unwrap_or_default(),
            "language": doc.map(|d| d.language().name.as_str()),
            "changes": s.changes,
            "place": self.place,
            "full_screen": self.full_screen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notebrace_engine::unsaved::SavedDoc;

    fn window() -> Window {
        Window::new(1, "window-1".into(), Session::new(std::sync::Arc::new(|| {})), None)
    }

    fn saved() -> Saved {
        let doc =
            |path: Option<&str>, text: Option<&str>| SavedDoc { path: path.map(Into::into), unsaved: text.map(Into::into), ..SavedDoc::default() };
        let docs = vec![doc(None, Some("a note")), doc(Some("/no/such/folder/draft.txt"), Some("a draft")), doc(Some("/no/such/file"), None)];
        Saved { docs, ..Saved::default() }
    }

    fn texts(w: &Window) -> Vec<(String, String)> {
        let s = w.session();
        s.tabs().filter_map(|v| s.doc_of(v)).map(|d| (d.title(), d.buffer.text().to_string())).collect()
    }

    #[test]
    fn unsaved_text_comes_back_even_when_its_tab_does_not() {
        let expected = [("a note", "a note"), ("draft.txt", "a draft")].map(|(name, text)| (name.to_owned(), text.to_owned()));
        let puts: [(fn(&mut Session, Saved), usize); 3] =
            [(Session::restore_saved, 0), (|_, _| {}, 2), (|_, _| std::panic::resume_unwind(Box::new("a fault of the engine")), 2)];
        for (put, lost) in puts {
            let mut w = window();
            assert_eq!(w.restore(saved(), put), lost);
            assert_eq!(texts(&w), expected);
        }
    }

    #[test]
    fn a_window_that_came_back_whole_needs_no_writing_and_others_say_what_is_where() {
        for (lost, message) in [
            (0, None),
            (1, Some("An unsaved text could not go back to where it was, and is in a new tab.")),
            (3, Some("3 unsaved texts could not go back to where it was, and is in a new tab.")),
        ] {
            let mut w = window();
            w.came_back(lost);
            assert_eq!((w.ui.message(), w.written.is_some()), (message, lost == 0));
        }
    }

    #[test]
    fn a_window_opens_where_it_was_but_never_too_small_to_use() {
        let place = |x| Place { x, y: Some(20.0), width: 10.0, height: 700.0, maximized: true, full_screen: false };
        let made = |place| {
            let b = builder(place, "a title");
            (b.position, b.inner_size, b.maximized)
        };
        assert_eq!(made(None), (None, Some(SIZE), None));
        assert_eq!(made(Some(place(Some(-5.0)))), (Some(pos2(-5.0, 20.0)), Some(vec2(LEAST.x, 700.0)), Some(true)));
        assert_eq!(made(Some(place(None))), (None, Some(vec2(LEAST.x, 700.0)), Some(true)), "Wayland does not tell where a window is");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_file_whose_name_is_not_text_opens_like_any_other() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        std::fs::write(&path, "coffee").unwrap();
        let mut w = window();
        w.open(&Target { path, ..Target::default() }).unwrap();
        assert_eq!(texts(&w), [("caf\u{fffd}.txt".to_owned(), "coffee".to_owned())]);
    }
}
