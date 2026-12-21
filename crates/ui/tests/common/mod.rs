//! The real window without a screen: keys and the mouse go in as events, pictures come out.
//! With `NOTEBRACE_SHOTS` set to a folder, the pictures are kept there; with `NOTEBRACE_LIGHT` set, they
//! show the window on a system in light mode.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RendererOptions, WgpuSetup, WgpuSetupExisting, wgpu};
use egui::{Color32, Event, Modifiers, PointerButton, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::{Chord, Key};
use notebrace_engine::{Document, Session, View, files};
use notebrace_ui::Ui;
use serde_json::{Value, json};

/// A folder of its own for the settings of this test program.
pub fn home() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("notebrace-ui-test-{}", std::process::id()));
        // An earlier program may have had the same number, and left its settings here.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        files::dirs::set_root(dir);
    });
}

/// On Windows one test after the other draws: the fonts and the graphics of Wine crash now and then
/// when several threads use them. The turn ends with the thread of the test.
pub fn wait_for_turn() {
    static ONE: Mutex<()> = Mutex::new(());
    thread_local!(static TURN: MutexGuard<'static, ()> = ONE.lock().unwrap_or_else(PoisonError::into_inner));
    if cfg!(windows) {
        TURN.with(|_| ());
    }
}

/// What draws the pictures of a window. All windows of this test program share one graphics device,
/// made before the first window draws, as the windows of the app do. With a device for each window,
/// devices were made and dropped while other windows drew, and the software graphics of Ubuntu 22.04
/// crashed now and then: its Vulkan loader, when one thread names a resource while another makes a
/// device, reads the half made device.
fn renderer() -> WgpuTestRenderer {
    static DEVICE: OnceLock<WgpuSetup> = OnceLock::new();
    let setup = DEVICE.get_or_init(|| {
        let mut setup = default_wgpu_setup();
        // Without OpenGL: every window looks at the adapters of the shared instance, and its one context
        // of OpenGL cannot be current on several threads at once.
        if let WgpuSetup::CreateNew(new) = &mut setup {
            new.instance_descriptor.backends &= wgpu::Backends::PRIMARY;
        }
        let made = create_render_state(setup, RendererOptions::PREDICTABLE);
        WgpuSetup::Existing(WgpuSetupExisting { instance: made.instance, adapter: made.adapter, device: made.device, queue: made.queue })
    });
    WgpuTestRenderer::from_setup(setup.clone())
}

pub struct Win {
    pub h: Harness<'static, Ui>,
    _dir: Option<tempfile::TempDir>,
    pub root: PathBuf,
}

/// A text on screen.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub rect: Rect,
    pub color: Color32,
    /// It is longer than what one sees.
    pub cut: bool,
}

pub const MAC: bool = cfg!(target_os = "macos");
/// Go to the start and the end of the line.
pub const HOME: &str = "home";
pub const END: &str = "end";

/// Command on a Mac, Control elsewhere.
pub fn main_key() -> Modifiers {
    if MAC { Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE } } else { Modifiers { ctrl: true, command: true, ..Modifiers::NONE } }
}

/// The wheel, turned by so many points to the right and down.
pub fn wheel(by: Vec2) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: -by,
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    }
}

/// `key` together with the [`main_key`], written as in a key file.
pub fn with_main(key: &str) -> String {
    format!("{}+{key}", if MAC { "super" } else { "ctrl" })
}

impl Win {
    pub fn empty() -> Self {
        Self::sized(vec2(1280.0, 800.0), 1.0)
    }

    pub fn sized(size: Vec2, scale: f32) -> Self {
        home();
        wait_for_turn();
        let mut session = Session::new(Arc::new(|| {}));
        session.servers.look_in(Vec::new());
        // What other tests of this program saved is not for this one. All have the same keys.
        session.run("settings.set", &json!({"name": "smooth_motion", "value": false, "window": true})).unwrap();
        session.run("settings.set", &json!({"name": "key_scheme", "value": "sublime", "window": true})).unwrap();
        let mut ui = Ui::new(session);
        ui.in_window_menu = false;
        // Not every computer has a font for every letter.
        let h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(size)
            .with_pixels_per_point(scale)
            .with_max_steps(40)
            .renderer(renderer())
            .with_context_setup(Ui::install)
            .build_ui_state(
                |ui, win: &mut Ui| {
                    win.logic(ui.ctx());
                    let window = ui.ctx().content_rect();
                    ui.scope_builder(egui::UiBuilder::new().max_rect(window), |ui| win.show(ui));
                },
                ui,
            );
        let mut win = Self { h, _dir: None, root: PathBuf::new() };
        if std::env::var_os("NOTEBRACE_LIGHT").is_some() {
            win.h.input_mut().system_theme = Some(egui::Theme::Light);
        }
        win.steps(2);
        win
    }

    /// A window on a folder with these files.
    pub fn project(list: &[(&str, &str)]) -> Self {
        Self::empty().with_files(list)
    }

    pub fn with_files(mut self, list: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = files::canonical(dir.path()).unwrap().join("sample");
        for (name, text) in list {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        self.s().open_folder(&root, false).unwrap();
        self.root = root;
        self._dir = Some(dir);
        self.until("the folder is read", |s| s.bg.index.as_ref().is_some_and(notebrace_engine::search::index::FileIndex::is_done));
        self
    }

    /// A window with one file open.
    pub fn on(name: &str, text: &str) -> Self {
        let mut w = Self::project(&[(name, text)]);
        w.open(name);
        w
    }
    /// Where a character of the text in front is: the left edge of `column` on `row`, both from 0.
    pub fn at(&mut self, row: usize, column: f32) -> Pos2 {
        self.ui().place_of(row, column).expect("the text shows")
    }

    pub fn s(&mut self) -> &mut Session {
        &mut self.h.state_mut().session
    }
    pub fn ui(&mut self) -> &mut Ui {
        self.h.state_mut()
    }
    pub fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.h.step();
        }
    }
    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Session) -> bool) {
        let start = Instant::now();
        loop {
            self.steps(1);
            if done(self.s()) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "waited for: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.steps(2);
    }

    /// For pictures that are compared: the caret does not blink, and the status bar has no more to say
    /// about files that are being read.
    pub fn calm(&mut self) {
        self.set("caret_motion", json!("steady"));
        self.until("the names are read", |s| s.bg.symbols.progress().0 == s.bg.symbols.progress().1);
    }

    pub fn run(&mut self, command: &str, args: Value) {
        if let Err(e) = self.s().run(command, &args) {
            panic!("{command} {args}: {e}");
        }
        self.steps(2);
    }
    pub fn set(&mut self, name: &str, value: Value) {
        self.run("settings.set", json!({"name": name, "value": value, "window": true}));
    }
    pub fn open(&mut self, name: &str) {
        let path = self.root.join(name);
        self.run("file.open", json!({"path": path}));
    }

    /// Gives the window one event and draws it once.
    pub fn send(&mut self, event: Event) {
        self.h.input_mut().events.push(event);
        self.steps(1);
    }
    /// Turns the wheel with the pointer at `pos`, by so many points to the right and down.
    pub fn wheel(&mut self, pos: Pos2, by: Vec2) {
        self.hover(pos);
        self.send(wheel(by));
        self.steps(30);
    }

    /// Presses keys written as in a key file, the way a keyboard sends them.
    pub fn press(&mut self, keys: &str) {
        for step in keys.split(' ') {
            let chord = Chord::parse_for(step, if MAC { Platform::Mac } else { Platform::Linux }).unwrap();
            let m = Modifiers {
                alt: chord.mods.alt,
                shift: chord.mods.shift,
                ctrl: chord.mods.ctrl,
                mac_cmd: MAC && chord.mods.super_key,
                command: if MAC { chord.mods.super_key } else { chord.mods.ctrl },
            };
            let name = match chord.key {
                Key::Char(c) => c.to_uppercase().to_string(),
                Key::F(n) => format!("F{n}"),
                other => format!("{other:?}"),
            };
            let key = match name.as_str() {
                "Up" => egui::Key::ArrowUp,
                "Down" => egui::Key::ArrowDown,
                "Left" => egui::Key::ArrowLeft,
                "Right" => egui::Key::ArrowRight,
                n => egui::Key::from_name(n).unwrap_or_else(|| panic!("no key {n}")),
            };
            let plain_main = m == main_key();
            self.held(m);
            let event = match key {
                egui::Key::C if plain_main => Event::Copy,
                egui::Key::X if plain_main => Event::Cut,
                egui::Key::V if plain_main => Event::Paste(String::new()),
                _ => Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m },
            };
            self.h.input_mut().events.push(event);
            self.steps(1);
            self.held(Modifiers::NONE);
            self.steps(1);
        }
    }

    /// Types text a character at a time.
    pub fn type_(&mut self, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                self.press("enter");
                continue;
            }
            if let Some(key) = egui::Key::from_name(&c.to_uppercase().to_string()) {
                self.h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            self.h.input_mut().events.push(Event::Text(c.to_string()));
            self.steps(1);
        }
        self.steps(1);
    }

    /// Which of Shift, Control and the others are down from now on.
    pub fn held(&mut self, modifiers: Modifiers) {
        self.h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    }

    pub fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) {
        self.held(modifiers);
        self.h.input_mut().events.push(Event::PointerMoved(pos));
        self.h.input_mut().events.push(Event::PointerButton { pos, button, pressed, modifiers });
        self.steps(1);
    }
    pub fn click_with(&mut self, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        // Widgets are found by what was drawn under the pointer a pass before.
        self.hover(pos);
        self.button(pos, button, true, modifiers);
        self.button(pos, button, false, modifiers);
        self.held(Modifiers::NONE);
        self.steps(2);
    }
    pub fn click(&mut self, pos: Pos2) {
        self.click_with(pos, PointerButton::Primary, Modifiers::NONE);
    }
    /// So many clicks in quick succession. By the clock of the window a pass is a quarter of a second,
    /// and other clicks are too slow for it.
    pub fn clicks(&mut self, pos: Pos2, n: usize) {
        self.clicks_with(pos, n, Modifiers::NONE);
    }
    pub fn clicks_with(&mut self, pos: Pos2, n: usize, modifiers: Modifiers) {
        self.hover(pos);
        self.held(modifiers);
        for _ in 0..n {
            for pressed in [true, false] {
                self.h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
            }
            self.steps(1);
        }
        self.held(Modifiers::NONE);
    }
    pub fn hover(&mut self, pos: Pos2) {
        self.h.input_mut().events.push(Event::PointerMoved(pos));
        self.steps(2);
    }
    pub fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.hover(from);
        self.button(from, PointerButton::Primary, true, modifiers);
        for i in 1..=4 {
            self.h.input_mut().events.push(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
            self.steps(1);
        }
        self.button(to, PointerButton::Primary, false, modifiers);
        self.held(Modifiers::NONE);
        self.steps(2);
    }

    /// The middle of the first thing on screen called `label`.
    pub fn find(&self, label: &str) -> Option<Pos2> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let _ = self.h.root().accesskit_node();
        self.h.query_all_by_label(label).next().map(|n| n.rect().center())
    }
    /// What has the keyboard, by its name for screen readers.
    pub fn focused(&self) -> Option<String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        self.h.query_all_by(|node| node.is_focused()).next().and_then(|node| node.accesskit_node().label())
    }
    /// Everything that is written on screen, in the order it is drawn.
    pub fn written(&self) -> Vec<Written> {
        fn look(shape: &egui::Shape, clip: Rect, out: &mut Vec<Written>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| look(s, clip, out)),
                egui::Shape::Text(t) => {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    let color = t.galley.job.sections.first().map_or(t.fallback_color, |s| s.format.color);
                    if clip.intersects(rect) {
                        out.push(Written { text: t.galley.text().to_owned(), rect, color, cut: t.galley.elided });
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        self.h.output().shapes.iter().for_each(|s| look(&s.shape, s.clip_rect, &mut out));
        out
    }
    /// The first place where exactly `text` is written, for what has no name for screen readers.
    pub fn sign(&self, text: &str) -> Written {
        let all = self.written();
        let found = all.iter().find(|w| w.text == text).cloned();
        found.unwrap_or_else(|| panic!("`{text}` is not on screen, but {:?}", all.iter().map(|w| w.text.as_str()).collect::<Vec<_>>()))
    }
    /// Everything the last pass drew, to tell whether something looks different now.
    pub fn drawn(&self) -> Vec<egui::epaint::ClippedShape> {
        self.h.output().shapes.clone()
    }
    /// The colour and the place of every filled rectangle of the last pass.
    pub fn filled(&self) -> Vec<(Color32, Rect)> {
        fn look(shape: &egui::Shape, out: &mut Vec<(Color32, Rect)>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| look(s, out)),
                egui::Shape::Rect(r) => out.push((r.fill, r.rect)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        self.h.output().shapes.iter().for_each(|s| look(&s.shape, &mut out));
        out
    }
    /// How many grounds are painted under the place `at`, to tell whether one was put there or taken away.
    pub fn grounds(&self, at: Pos2) -> usize {
        self.filled().iter().filter(|(color, rect)| *color != Color32::TRANSPARENT && rect.contains(at)).count()
    }
    /// What the last pass asked of the window itself.
    pub fn window_commands(&self) -> Vec<egui::ViewportCommand> {
        self.h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    }
    pub fn shows(&self, text: &str) -> bool {
        self.written().iter().any(|w| w.text == text)
    }
    /// Draws until `text` is on screen, for what comes from the background.
    pub fn until_shown(&mut self, text: &str) {
        let start = Instant::now();
        while !self.shows(text) {
            assert!(start.elapsed() < Duration::from_secs(20), "waited for `{text}`");
            std::thread::sleep(Duration::from_millis(5));
            self.steps(1);
        }
    }
    /// Opens the menu of the place `at` and takes the entry called `label`.
    pub fn choose(&mut self, at: Pos2, label: &str) {
        self.click_with(at, PointerButton::Secondary, Modifiers::NONE);
        self.pick(label);
    }
    /// Clicks what is written last: menus and lists are drawn over everything else.
    pub fn pick(&mut self, label: &str) {
        let entry = self.written().into_iter().rfind(|w| w.text == label);
        self.click(entry.unwrap_or_else(|| panic!("there is no `{label}`")).rect.center());
    }

    pub fn click_on(&mut self, label: &str) {
        let at = self.find(label).unwrap_or_else(|| panic!("there is no `{label}` on screen"));
        self.click(at);
    }

    pub fn current(&mut self) -> (&View, &Document) {
        let id = self.s().active_view().expect("a tab");
        self.s().pair(id).expect("a text")
    }
    pub fn text(&mut self) -> String {
        self.current().1.buffer.text().to_string()
    }
    /// The text with carets as `|` and selections as `[…]`.
    pub fn marked(&mut self) -> String {
        let (v, d) = self.current();
        let mut out = d.buffer.text().to_string();
        for s in v.sels.iter().rev() {
            if s.is_empty() {
                out.insert(s.head, '|');
            } else {
                out.insert(s.end(), ']');
                out.insert(s.start(), '[');
            }
        }
        out
    }

    /// Draws the window, and keeps the picture when asked to.
    pub fn shot(&mut self, name: &str) {
        let image = self.h.render().expect("a picture");
        if let Some(dir) = std::env::var_os("NOTEBRACE_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            image.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}
