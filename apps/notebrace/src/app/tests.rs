//! The app without a screen: what the system says about the windows goes in as values, and what the
//! windows are told comes out. Files are real, in a folder of the test.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use craft_platform::clipboard::{ClipboardBackend, ClipboardError, ClipboardImage, Flavor, MemoryClipboard};
use craft_platform::open::{DroppedFile, IntakeSender};
use eframe::App as _;
use egui::{OutputCommand, Pos2, RawInput, Rect, ViewportEvent, ViewportInfo, pos2};

use super::*;
use crate::tests::Home;

type Told = Vec<(ViewportId, ViewportCommand)>;

/// What the windows look like on this desk, and what they were told.
#[derive(Default)]
struct Screen {
    hooks: Arc<Hooks>,
    infos: HashMap<ViewportId, ViewportInfo>,
    told: Told,
    copied: Vec<String>,
    /// egui draws a frame a second time when something did not fit.
    twice: bool,
}

/// Draws one frame of a window.
fn draw(screen: &RefCell<Screen>, ctx: &Context, id: ViewportId, mut ui: impl FnMut(&mut egui::Ui)) {
    let (input, twice) = (screen.borrow().input(ctx, id), screen.borrow().twice);
    let out = ctx.run_ui(input, |u| {
        if twice {
            u.ctx().request_discard("a test");
        }
        ui(u);
    });
    screen.borrow_mut().take(out);
}

impl Screen {
    /// What eframe hands to a window for its next frame.
    fn input(&self, ctx: &Context, viewport_id: ViewportId) -> RawInput {
        let mut viewports: egui::ViewportIdMap<ViewportInfo> = self.infos.iter().map(|(id, info)| (*id, info.clone())).collect();
        viewports.entry(viewport_id).or_default();
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0)));
        let mut input = RawInput { viewport_id, viewports, screen_rect, ..RawInput::default() };
        eframe::ViewportHooks::raw_input(&*self.hooks, ctx, &mut input);
        input
    }

    fn take(&mut self, out: egui::FullOutput) {
        for (id, viewport) in &out.viewport_output {
            self.told.extend(viewport.commands.iter().map(|c| (*id, c.clone())));
        }
        self.copied.extend(out.platform_output.commands.iter().filter_map(|c| match c {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
        out.drop_without_applying_deltas();
    }
}

struct Desk {
    app: App,
    ctx: Context,
    screen: Rc<RefCell<Screen>>,
    asks: Sender<Ask>,
    /// What the system sends, such as files that were double-clicked.
    system: IntakeSender,
}

impl Desk {
    fn new(home: &Home) -> Desk {
        Self::of(home, |start| start)
    }

    fn with(home: &Home, args: Args, clipboard: Clipboard) -> Desk {
        Self::of(home, |start| Start { args, clipboard, ..start })
    }

    fn of(home: &Home, change: impl FnOnce(Start) -> Start) -> Desk {
        let (ctx, screen) = (Context::default(), Rc::new(RefCell::new(Screen::default())));
        ctx.set_embed_viewports(false);
        let windows = screen.clone();
        Context::set_immediate_viewport_renderer(move |ctx, mut viewport| draw(&windows, ctx, viewport.ids.this, |ui| (viewport.viewport_ui_cb)(ui)));
        let (intake, system) = FileIntake::new(craft_host::Wake::new(|| {}));
        let start = Start {
            args: Args::default(),
            hooks: screen.borrow().hooks.clone(),
            intake,
            look: Look::unknown(),
            clipboard: Clipboard::new(MemoryClipboard::default()),
            control: false,
            past: crate::state::read(),
            settings: home.path().to_path_buf(),
            background: false,
            wayland: false,
            end: || false,
        };
        let mut app = App::new(&ctx, change(start));
        let (asks, server) = Server::pretend();
        app.control = Some(server);
        Desk { app, ctx, screen, asks, system }
    }

    /// One frame. Returns what the windows were told in it.
    fn frame(&mut self) -> Told {
        let (mut frame, app) = (eframe::Frame::_new_kittest(), &mut self.app);
        draw(&self.screen, &self.ctx, ViewportId::ROOT, |ui| {
            app.logic(ui.ctx(), &mut frame);
            app.ui(ui, &mut frame);
        });
        let mut screen = self.screen.borrow_mut();
        screen.infos.values_mut().for_each(|info| info.events.clear());
        std::mem::take(&mut screen.told)
    }

    /// What the app does while nothing of it can be seen.
    fn hidden_frame(&mut self) {
        let (mut frame, app) = (eframe::Frame::_new_kittest(), &mut self.app);
        draw(&self.screen, &self.ctx, ViewportId::ROOT, |ui| app.logic(ui.ctx(), &mut frame));
    }

    /// Goes on for as long as something is done, and returns what the windows were told.
    fn frames(&mut self) -> Told {
        (0..6).flat_map(|_| self.frame()).collect()
    }

    fn send(&self, method: &str, params: Value) -> Receiver<Answer> {
        let (reply, wait) = mpsc::channel();
        self.asks.send(Ask { method: method.into(), params, reply }).unwrap();
        wait
    }

    fn call(&mut self, method: &str, params: Value) -> Answer {
        let wait = self.send(method, params);
        for _ in 0..200 {
            self.frame();
            if let Ok(answer) = wait.try_recv() {
                return answer;
            }
        }
        panic!("{method} has no answer");
    }

    fn run(&mut self, command: &str, args: Value) -> Value {
        self.call("command", json!({"id": command, "args": args})).unwrap()
    }

    fn state(&mut self, window: u64) -> Value {
        self.call("state", json!({"window": window})).unwrap()
    }

    fn text(&mut self, window: u64) -> String {
        self.call("text", json!({"window": window})).unwrap()["text"].as_str().unwrap().to_owned()
    }

    /// The titles of the tabs in a window.
    fn tabs(&mut self, window: u64) -> Vec<String> {
        self.state(window)["tabs"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_owned()).collect()
    }

    fn message(&mut self, window: u64) -> String {
        self.state(window)["message"].as_str().unwrap_or_default().to_owned()
    }

    fn keys(&self) -> Vec<u64> {
        self.app.windows.iter().map(|w| w.key).collect()
    }

    /// Changes what the system says about a window.
    fn info(&mut self, window: u64, change: impl FnOnce(&mut ViewportInfo)) {
        change(self.screen.borrow_mut().infos.entry(self.app.windows.viewport(window)).or_default());
    }

    /// Writes what there is to write, and waits until it is on the disk.
    fn keep(&mut self, seconds: u64) {
        let ctx = self.ctx.clone();
        self.app.keep(&ctx, Instant::now() + Duration::from_secs(seconds));
        if let Some(saver) = &self.app.saver {
            let _ = saver.write_now(Job { contents: vec![], list: self.app.list() });
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // The next test has another folder. Nothing may be on its way to this one by then.
        self.keep(0);
    }
}

fn to_root(told: &Told) -> Vec<ViewportCommand> {
    told.iter().filter(|(id, _)| *id == ViewportId::ROOT).map(|(_, c)| c.clone()).collect()
}

fn file(home: &Home, name: &str, text: &str) -> PathBuf {
    let path = notebrace_files::canonical(home.path()).unwrap().join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn folder(home: &Home, name: &str) -> PathBuf {
    let path = notebrace_files::canonical(home.path()).unwrap().join(name);
    std::fs::create_dir(&path).unwrap();
    path
}

fn settings(home: &Home, text: &str) {
    std::fs::write(home.path().join("User/settings.json"), text).unwrap();
}

// ---- Windows ----

#[test]
fn the_buttons_of_the_windows_close_them_and_the_last_one_ends_the_app() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.info(1, |info| info.outer_rect = Some(Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0))));
    desk.run("window.new", json!({}));
    desk.run("window.new", json!({}));
    assert_eq!(desk.keys(), [1, 2, 3]);
    let place = |w: &Window| w.place.and_then(|p| p.position());
    let places: Vec<_> = desk.app.windows.iter().map(place).collect();
    assert_eq!(places, [Some((100.0, 50.0)), Some((128.0, 78.0)), Some((156.0, 106.0))], "each one a little below the last");

    desk.info(2, |info| info.events.push(ViewportEvent::Close));
    desk.frames();
    assert_eq!(desk.keys(), [1, 3]);

    desk.info(1, |info| info.events.push(ViewportEvent::Close));
    let told = to_root(&desk.frames());
    assert_eq!(desk.keys(), [3]);
    assert!(told.contains(&ViewportCommand::CancelClose), "the native window stays for the third one");
    assert!(told.contains(&ViewportCommand::OuterPosition(pos2(156.0, 106.0))), "{told:?}");
    assert!(told.contains(&ViewportCommand::Title("untitled".into())), "it does not know the third one yet: {told:?}");
    assert!(!told.contains(&ViewportCommand::Close));

    desk.info(3, |info| info.events.push(ViewportEvent::Close));
    let told = to_root(&desk.frames());
    assert_eq!(told.iter().filter(|c| **c == ViewportCommand::Close).count(), 1, "{told:?}");
}

#[test]
fn closing_twice_at_once_closes_one_window() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    let (one, two) = (desk.send("command", json!({"id": "window.close"})), desk.send("command", json!({"id": "window.close"})));
    let typing = desk.send("type", json!({"text": "to a window that goes"}));
    assert!(!to_root(&desk.frames()).contains(&ViewportCommand::Close));
    assert_eq!(desk.keys(), [1]);
    assert!([one, two, typing].iter().all(|wait| wait.try_recv().unwrap().is_ok()), "whoever asked is told that it is done");
    assert_eq!(desk.text(1), "");
}

#[test]
fn a_window_that_moves_takes_its_look_along() {
    use ViewportCommand::{Fullscreen, Minimized};
    let (up, down, untold) = (Some(false), Some(true), None);
    for (full_screen, minimized, in_front, told) in [
        ([false, false], [up, up], false, vec![]),
        ([true, false], [up, up], true, vec![Fullscreen(true)]),
        ([false, true], [down, up], false, vec![Fullscreen(false), Minimized(true)]),
        ([false, false], [up, down], false, vec![Minimized(false)]),
        ([false, false], [untold, down], false, vec![Minimized(false)]),
        ([false, false], [down, up], true, vec![]),
    ] {
        assert_eq!(moves_in(full_screen, minimized, in_front), told, "{full_screen:?} {minimized:?} {in_front}");
    }
}

#[test]
fn the_next_window_waits_for_its_place_until_full_screen_is_left() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    // Only a size, as on Wayland.
    desk.info(2, |info| info.inner_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 500.0))));
    desk.info(1, |info| info.fullscreen = Some(true));
    desk.frames();
    desk.call("command", json!({"id": "window.close", "window": 1})).unwrap();
    let size = ViewportCommand::InnerSize(vec2(700.0, 500.0));
    assert!(desk.app.settle.is_some() && !to_root(&desk.frames()).contains(&size));
    desk.info(2, |info| info.fullscreen = Some(false));
    let told = to_root(&desk.frames());
    assert!(told.contains(&size) && !told.iter().any(|c| matches!(c, ViewportCommand::OuterPosition(_))), "{told:?}");
}

#[test]
fn a_window_that_fills_the_screen_still_does_when_it_moves() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    desk.info(2, |info| info.fullscreen = Some(true));
    desk.frames();
    let _ = desk.send("command", json!({"id": "window.close", "window": 1}));
    let told = to_root(&desk.frames());
    assert_eq!(desk.keys(), [2]);
    assert!(told.contains(&ViewportCommand::Fullscreen(true)) && !told.iter().any(|c| matches!(c, ViewportCommand::InnerSize(_))), "{told:?}");
}

#[test]
fn a_window_made_as_large_as_the_screen_keeps_the_place_to_go_back_to() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    let at = |x, y, w, h| Some(Rect::from_min_size(pos2(x, y), vec2(w, h)));
    let mut see = |rect, maximized, full_screen| {
        desk.info(1, |i| (i.outer_rect, i.inner_rect, i.maximized, i.fullscreen) = (rect, rect, Some(maximized), Some(full_screen)));
        desk.frames();
        desk.app.windows.first().place.unwrap()
    };
    let place = see(at(40.0, 30.0, 800.0, 600.0), false, false);
    assert_eq!((place.position(), place.width, place.height), (Some((40.0, 30.0)), 800.0, 600.0));
    assert_eq!(see(at(0.0, 0.0, 1920.0, 1080.0), false, true), Place { full_screen: true, ..place });
    // A Mac has nothing between a size and full screen.
    if !cfg!(target_os = "macos") {
        assert_eq!(see(at(0.0, 0.0, 1920.0, 1040.0), true, false), Place { maximized: true, ..place });
    }
    assert_eq!(see(at(50.0, 30.0, 700.0, 600.0), false, false), Place { x: Some(50.0), width: 700.0, ..place });
}

#[test]
fn a_window_that_the_system_put_in_front_gets_what_scripts_type() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    for window in [2, 1, 2] {
        // The window that was brought forward last may still wait for the keyboard.
        desk.app.front.coming = None;
        desk.info(3 - window, |info| info.focused = Some(false));
        desk.info(window, |info| info.focused = Some(true));
        desk.frames();
        desk.call("type", json!({"text": "x"})).unwrap();
    }
    assert_eq!([desk.text(1), desk.text(2)], ["x", "xx"]);
}

#[test]
fn unsaved_text_of_a_closed_window_comes_back_at_the_next_start() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    for (window, text) in [(1, "stays"), (2, "goes"), (3, "")] {
        if window > 1 {
            desk.run("window.new", json!({}));
        }
        desk.run("text.insert", json!({"characters": text}));
    }
    // One that is not in front, with text, and one without.
    for (window, front) in [(2, 3), (3, 1)] {
        desk.call("command", json!({"id": "window.close", "window": window})).unwrap();
        assert_eq!(desk.app.front.key, front);
    }
    assert_eq!(desk.keys(), [1]);
    desk.call("quit", json!({})).unwrap();
    drop(desk);
    let mut desk = Desk::new(&home);
    assert_eq!(desk.keys(), [1, 2]);
    assert_eq!([desk.text(1), desk.text(2)], ["stays", "goes"]);
}

#[test]
fn text_that_would_not_come_back_is_asked_about() {
    let home = Home::new();
    settings(&home, r#"{"keep_unsaved_text": false}"#);
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    desk.call("type", json!({"text": "only here"})).unwrap();
    desk.run("window.close", json!({}));
    assert_eq!(desk.keys(), [1, 2]);
    assert!(!desk.app.front().ui.run("text.insert", &json!({"characters": "more"})), "the text waits for the answer");

    // Asked to quit from a window in front of it, the one with the text comes to the front.
    desk.info(1, |info| info.focused = Some(true));
    desk.app.front = Front::new(1);
    desk.call("quit", json!({"window": 1})).unwrap();
    let told = desk.frames();
    assert!(!desk.app.leaving && desk.app.front.key == 2, "{told:?}");
}

#[test]
fn text_that_comes_after_the_question_is_asked_about_too() {
    let insert = json!({"id": "text.insert", "args": {"characters": "late"}});
    for end in ["window.close", "app.quit"] {
        let home = Home::new();
        settings(&home, r#"{"keep_unsaved_text": false}"#);
        let mut desk = Desk::new(&home);
        desk.run("window.new", json!({}));
        // Both arrive at once: there is nothing to ask about when the first one is done.
        let _ = (desk.send("command", json!({"id": end})), desk.send("command", insert.clone()));
        desk.frames();
        assert!(desk.keys() == [1, 2] && !desk.app.leaving, "{end}");
        assert!(!desk.app.front().ui.run("text.insert", &json!({"characters": "more"})), "the text waits for the answer");
        assert_eq!(desk.text(2), "late");
    }
}

#[test]
fn the_app_comes_to_the_front_only_when_it_may() {
    let home = Home::new();
    let note = file(&home, "note.txt", "");
    for (background, comes) in [(false, true), (true, false)] {
        let mut desk = Desk::new(&home);
        desk.app.background = background;
        let wait = desk.send("open", json!({"paths": [note]}));
        let told = to_root(&desk.frames());
        assert!(wait.try_recv().unwrap().is_ok());
        assert_eq!(told.contains(&ViewportCommand::Focus), comes, "{told:?}");
    }
}

// ---- Keeping ----

#[test]
fn only_what_changed_is_written_after_a_pause() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    desk.frames();
    desk.keep(10);
    let contents = |n: u32| home.path().join(format!("Session/window-{n}.json"));
    assert!(contents(1).exists() && contents(2).exists());
    std::fs::remove_file(contents(1)).unwrap();
    desk.call("type", json!({"text": "fresh"})).unwrap();
    desk.keep(0);
    assert!(!std::fs::read_to_string(contents(2)).unwrap().contains("fresh"), "not while somebody types");
    desk.keep(10);
    assert!(std::fs::read_to_string(contents(2)).unwrap().contains("fresh"));
    assert!(!contents(1).exists(), "nothing happened there");
}

#[test]
fn a_disk_that_does_not_take_the_text_is_told_and_tried_again() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    let session = home.path().join("Session");
    desk.frames();
    std::fs::remove_dir_all(&session).unwrap();
    std::fs::write(&session, "in the way").unwrap();
    desk.call("type", json!({"text": "precious"})).unwrap();
    desk.keep(10);
    desk.keep(0);
    assert!(desk.message(1).starts_with("What is open could not be written down"));
    std::fs::remove_file(&session).unwrap();
    std::fs::create_dir(&session).unwrap();
    desk.keep(60);
    assert!(std::fs::read_to_string(session.join("window-1.json")).unwrap().contains("precious"));
}

#[test]
fn without_a_way_to_write_it_ends_only_when_there_is_nothing_to_lose() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.app.saver = None;
    desk.call("type", json!({"text": "precious"})).unwrap();
    desk.keep(10);
    let _ = desk.send("quit", json!({}));
    assert!(!to_root(&desk.frames()).contains(&ViewportCommand::Close));
    assert!(desk.message(1).contains("could not start the thread"));
    desk.call("keys", json!({"keys": ["escape"]})).unwrap();
    desk.run("edit.undo", json!({}));
    let _ = desk.send("quit", json!({}));
    assert!(to_root(&desk.frames()).contains(&ViewportCommand::Close));
}

#[test]
fn what_could_not_be_read_at_the_start_is_said_once() {
    let home = Home::new();
    let past = Past { windows: vec![], problems: vec!["It is gone.".into(), "It is gone.".into()] };
    let mut desk = Desk::of(&home, |start| Start { past, ..start });
    assert_eq!(desk.message(1), "It is gone.");
}

#[test]
fn only_the_first_start_without_settings_asks_for_the_keys_one_knows() {
    let asks = |desk: &mut Desk| desk.app.windows.first_mut().ui.session.asks_for_keys();
    let home = Home::new();
    let mut desk = Desk::new(&home);
    assert!(asks(&mut desk));
    desk.call("quit", json!({})).unwrap();
    drop(desk);
    assert!(!asks(&mut Desk::new(&home)), "the second start");
    drop(home);
    let home = Home::new();
    settings(&home, "{}");
    assert!(!asks(&mut Desk::new(&home)), "somebody has settings already");
}

// ---- The end ----

#[test]
fn everyone_who_waits_is_told_when_the_app_ends() {
    let home = Home::new();
    let note = file(&home, "note.txt", "");
    let mut desk = Desk::new(&home);
    let closed = desk.send("open", json!({"paths": [note], "wait": true}));
    desk.frames();
    assert!(closed.try_recv().is_err());
    let keys = desk.send("keys", json!({"keys": ["a", "b", "c"]}));
    let (end, late) = (desk.send("quit", json!({"force": true})), desk.send("state", json!({})));
    let told = to_root(&desk.frames());
    assert_eq!(told.iter().filter(|c| **c == ViewportCommand::Close).count(), 1);
    assert!([closed, keys, end].iter().all(|wait| wait.try_recv().unwrap().is_ok()));
    assert!(late.try_recv().is_err(), "the next start takes care of it");
}

#[test]
fn asked_twice_to_quit_the_app_ends_once() {
    let home = Home::new();
    // The window is closed only where the system does not do it.
    let ends: [(fn() -> bool, usize); 2] = [(|| false, 1), (|| true, 0)];
    for (end, closed) in ends {
        let mut desk = Desk::of(&home, |start| Start { end, ..start });
        // Not every computer lets the app listen to scripts.
        desk.app.control = None;
        desk.system.quit();
        desk.system.quit();
        let told = to_root(&desk.frames());
        assert!(desk.app.leaving);
        assert_eq!(told.iter().filter(|c| **c == ViewportCommand::Close).count(), closed);
    }
}

#[test]
fn an_app_whose_window_is_lost_keeps_the_text() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.call("type", json!({"text": "kept"})).unwrap();
    let waiting = desk.send("keys", json!({"keys": ["a"]}));
    desk.frame();
    desk.app.on_exit();
    assert!(waiting.try_recv().unwrap().is_ok());
    desk.app.on_exit();
    drop(desk);
    assert!(Desk::new(&home).text(1).starts_with("kept"));
}

// ---- Opening ----

#[test]
fn files_and_folders_find_their_window() {
    let home = Home::new();
    let (note, other) = (file(&home, "note.txt", "note\n"), file(&home, "other.txt", "other\n"));
    let (one, two) = (folder(&home, "one"), folder(&home, "two"));
    let mut desk = Desk::new(&home);
    let mut open = |params: Value| desk.call("open", params).unwrap()["window"].as_u64().unwrap();
    assert_eq!(open(json!({"paths": [note]})), 1);
    assert_eq!(open(json!({"paths": [one]})), 1, "a window without a folder takes it");
    assert_eq!(open(json!({"paths": [two]})), 2, "one with a folder keeps that");
    assert_eq!(open(json!({"paths": [{"path": note, "line": 1, "column": 3}]})), 1, "it is open there");
    assert_eq!(open(json!({"paths": [two], "add": true})), 1);
    assert_eq!(open(json!({"paths": [note, other], "new_window": true})), 3);
    assert_eq!(open(json!({"text": "from a pipe"})), 3);
    assert_eq!(desk.state(1)["folders"], json!([one, two]));
    assert_eq!(desk.state(1)["selections"][0]["to"], json!({"line": 1, "column": 3}));
    assert_eq!(desk.tabs(3).len(), 3);
    assert_eq!(desk.text(3), "from a pipe");
}

#[test]
fn a_file_that_cannot_be_opened_is_told_to_whoever_asked() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    let project = file(&home, "broken.notebrace-project", "{");
    let error = desk.call("open", json!({"paths": [project]})).unwrap_err();
    assert_eq!(desk.message(1), error);
}

#[test]
fn the_files_of_the_command_line_open_in_the_window_that_was_there() {
    let home = Home::new();
    let note = file(&home, "note.txt", "");
    let args = |new_window| Args { targets: vec![Target { path: note.clone(), ..Target::default() }], new_window, ..Args::default() };
    for (new_window, windows) in [(false, vec![1]), (true, vec![1, 2])] {
        let desk = Desk::with(&home, args(new_window), Clipboard::new(MemoryClipboard::default()));
        assert_eq!(desk.keys(), windows);
    }
}

#[test]
fn files_from_the_system_open_in_the_window_in_front() {
    let home = Home::new();
    let note = file(&home, "note.txt", "");
    let mut desk = Desk::new(&home);
    desk.system.open(vec![note.clone()]);
    // A drop arrives in the window as well, which opens it.
    desk.system.dropped(vec![DroppedFile { path: Some(note), name: "note.txt".into(), bytes: None, handle: None }]);
    assert!(to_root(&desk.frames()).contains(&ViewportCommand::Focus));
    assert_eq!(desk.tabs(1).last().map(String::as_str), Some("note.txt"));
}

#[test]
fn waiting_for_a_file_ends_with_its_tab_and_for_a_folder_with_its_window() {
    let home = Home::new();
    let (note, work) = (file(&home, "note.txt", ""), folder(&home, "work"));
    let mut desk = Desk::new(&home);
    let for_file = desk.send("open", json!({"paths": [note], "wait": true}));
    desk.frames();
    let for_folder = desk.send("open", json!({"paths": [work], "wait": true, "new_window": true}));
    desk.frames();
    assert!(for_file.try_recv().is_err() && for_folder.try_recv().is_err());
    desk.call("command", json!({"id": "file.close", "window": 1})).unwrap();
    assert!(for_file.try_recv().unwrap().is_ok() && for_folder.try_recv().is_err());
    desk.call("command", json!({"id": "window.close", "window": 2})).unwrap();
    assert!(for_folder.try_recv().unwrap().is_ok());
}

// ---- Dialogs ----

#[test]
fn a_dialog_starts_where_the_work_is() {
    use notebrace_engine::request::AfterClose::Nothing;
    let home = Home::new();
    let (work, note) = (folder(&home, "work"), file(&home, "note.txt", ""));
    let mut desk = Desk::new(&home);
    let ask = |desk: &Desk, request: &Request| {
        let (dialog, act) = dialog_for(desk.app.windows.first().session(), request)?;
        Some((dialog.title?, dialog.directory, dialog.file_name, act))
    };
    let view = |desk: &Desk| desk.app.windows.first().session().active_view().unwrap();
    let asked = |title: &str, folder: Option<&Path>, name: Option<&str>, act| Some((title.into(), folder.map(Into::into), name.map(Into::into), act));
    let save = Request::SaveAs(view(&desk));
    assert_eq!(ask(&desk, &Request::OpenFiles), asked("Open", None, None, Act::Open));
    assert_eq!(ask(&desk, &save), asked("Save As", None, Some("untitled.txt"), Act::SaveAs(view(&desk))));
    assert_eq!(ask(&desk, &Request::SaveProjectAs), asked("Save as Project File", None, Some("Project.notebrace-project"), Act::SaveProject));
    desk.call("open", json!({"paths": [work]})).unwrap();
    for (add, title) in [(false, "Open Folder"), (true, "Add Folder")] {
        assert_eq!(ask(&desk, &Request::OpenFolder { add }), asked(title, Some(&work), None, Act::OpenFolder { add }));
    }
    let name = Some("work.notebrace-project");
    assert_eq!(ask(&desk, &Request::SaveProjectAs), asked("Save as Project File", Some(&work), name, Act::SaveProject));
    desk.call("open", json!({"paths": [note]})).unwrap();
    let save = Request::SaveAs(view(&desk));
    assert_eq!(ask(&desk, &Request::OpenProject), asked("Open Project File", note.parent(), None, Act::OpenProject));
    assert_eq!(ask(&desk, &save), asked("Save As", note.parent(), Some("note.txt"), Act::SaveAs(view(&desk))));
    assert_eq!(ask(&desk, &Request::ConfirmClose { views: vec![], then: Nothing }), None);

    let gone = folder(&home, "gone");
    std::fs::write(gone.join("a.txt"), "").unwrap();
    desk.call("open", json!({"paths": [gone.join("a.txt")]})).unwrap();
    std::fs::remove_dir_all(gone).unwrap();
    assert_eq!(ask(&desk, &Request::OpenFiles), asked("Open", None, None, Act::Open), "the system knows a better one");
}

#[test]
fn what_is_chosen_in_a_dialog_is_done_in_the_window_that_asked() {
    let home = Home::new();
    let (note, other, work, more) = (file(&home, "a.txt", "a"), file(&home, "b.txt", "b"), folder(&home, "work"), folder(&home, "more"));
    let (saved, project) = (work.join("new.txt"), work.join("mine.notebrace-project"));
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    let mut choose = |act: Act, chosen: Chosen| {
        desk.app.chosen(&Then { window: 1, act }, chosen);
        desk.message(1)
    };
    choose(Act::Open, Chosen::Paths(vec![note, other]));
    choose(Act::OpenFolder { add: false }, Chosen::Paths(vec![work.clone()]));
    choose(Act::OpenFolder { add: true }, Chosen::Paths(vec![more.clone()]));
    let as_saved = |path: &PathBuf| Chosen::Saved { path: path.clone(), filter: None };
    assert_eq!(choose(Act::SaveProject, as_saved(&project)), "Saved mine.notebrace-project");
    assert!(choose(Act::SaveProject, as_saved(&home.path().join("no/such/folder/x"))).contains("x"));
    let before = choose(Act::OpenProject, Chosen::Cancelled);
    assert_eq!(choose(Act::OpenProject, Chosen::Paths(vec![project])), before);
    assert_eq!(choose(Act::Open, Chosen::Unavailable("no portal".into())), "The dialog could not be shown: no portal");
    assert_eq!((desk.tabs(1), desk.tabs(2).len()), (vec!["a.txt".to_owned(), "b.txt".to_owned()], 1));
    assert_eq!(desk.state(1)["folders"], json!([work, more]));

    let view = desk.app.windows.first().session().active_view().unwrap();
    desk.app.chosen(&Then { window: 1, act: Act::SaveAs(view) }, as_saved(&saved));
    assert_eq!((desk.message(1).as_str(), std::fs::read_to_string(&saved).unwrap().as_str()), ("Saved new.txt", "b"));
    // The window was closed while the dialog was open.
    desk.app.chosen(&Then { window: 7, act: Act::Open }, Chosen::Paths(vec![saved]));
    assert_eq!((desk.keys(), desk.tabs(2).len()), (vec![1, 2], 1));
}

#[test]
fn what_went_wrong_is_said_where_it_was_asked_for_or_in_the_first_window_when_that_is_gone() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    for (asked, said) in [(2, 2), (7, 1)] {
        let why = format!("no portal for {asked}");
        desk.app.chosen(&Then { window: asked, act: Act::Open }, Chosen::Unavailable(why.clone()));
        let says = [1, 2].map(|window| desk.message(window).ends_with(&why));
        assert_eq!(says, [said == 1, said == 2], "{asked}");
    }
}

#[test]
fn a_new_text_is_saved_with_the_ending_of_its_language() {
    let home = Home::new();
    for (text, language, name) in [
        ("", "Plain Text", "untitled.txt"),
        ("fn main() {}", "Rust", "fn main() {}.rs"),
        ("notes.md", "Markdown", "notes.md"),
        ("what is a/b?", "Plain Text", "what is a-b-.txt"),
    ] {
        let mut desk = Desk::new(&home);
        desk.run("file.new", json!({"text": text, "language": language}));
        let session = desk.app.windows.first().session();
        assert_eq!(save_name(session, session.active_view().unwrap()), name);
        desk.call("quit", json!({"force": true})).unwrap();
    }
}

// ---- What the windows ask for ----

/// A clipboard another program does not let go of.
struct Stuck;

impl ClipboardBackend for Stuck {
    fn write(&mut self, _: &[Flavor]) -> Result<usize, ClipboardError> {
        Err(ClipboardError::Busy)
    }
    fn read(&mut self, _: &[&str], _: u64) -> Result<Option<Flavor>, ClipboardError> {
        Err(ClipboardError::Busy)
    }
    fn read_image(&mut self, _: u64) -> Result<Option<ClipboardImage>, ClipboardError> {
        Err(ClipboardError::Busy)
    }
    fn read_files(&mut self, _: usize) -> Result<Option<Vec<PathBuf>>, ClipboardError> {
        Err(ClipboardError::Busy)
    }
    fn has(&mut self, _: &[&str]) -> bool {
        false
    }
}

#[test]
fn the_windows_share_the_clipboard_of_the_system() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("text.insert", json!({"characters": "word"}));
    desk.run("select.all", json!({}));
    desk.run("edit.copy", json!({}));
    desk.frames();
    desk.run("window.new", json!({}));
    desk.run("edit.paste", json!({}));
    assert_eq!(desk.text(2), "word");
    assert!(desk.screen.borrow().copied.is_empty());
}

#[test]
fn a_clipboard_that_takes_nothing_is_told_or_worked_around() {
    let home = Home::new();
    for (wayland, copied) in [(false, vec![]), (true, vec!["word"])] {
        let mut desk = Desk::with(&home, Args::default(), Clipboard::new(Stuck));
        desk.app.wayland = wayland;
        desk.run("file.new", json!({"text": "word"}));
        desk.run("select.all", json!({}));
        desk.run("edit.copy", json!({}));
        desk.frames();
        assert_eq!(desk.screen.borrow().copied, copied);
        assert_eq!(desk.message(1).contains("The clipboard did not take the text"), !wayland);
        assert!(desk.app.windows.first().session().system_clipboard.as_ref().unwrap()().is_none());
    }
}

#[test]
fn full_screen_is_turned_on_and_off() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    for full in [false, true] {
        desk.info(1, |info| info.fullscreen = Some(full));
        desk.frames();
        desk.app.front().ui.run("view.fullScreen", &json!({}));
        assert!(to_root(&desk.frames()).contains(&ViewportCommand::Fullscreen(!full)));
    }
}

#[test]
fn the_title_bar_looks_like_the_text() {
    use egui::viewport::SystemTheme::{Dark, Light, SystemDefault};
    let home = Home::new();
    // A window without a look of its own hears of the system's. On Linux nobody would tell the title bar.
    let follows = if cfg!(target_os = "linux") { vec![Light] } else { vec![Dark, SystemDefault] };
    for (theme, told) in [("Clay Dark", vec![Dark]), ("Clay Light", vec![Light]), ("auto", follows)] {
        settings(&home, &json!({"theme": theme}).to_string());
        let mut desk = Desk::new(&home);
        let commands = to_root(&desk.frames());
        let looks: Vec<_> = commands.iter().filter_map(|c| if let ViewportCommand::SetTheme(look) = c { Some(*look) } else { None }).collect();
        assert_eq!(looks, told, "{theme}");
    }
}

#[test]
fn a_tab_moves_to_a_window_of_its_own() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("file.new", json!({"text": "on its way"}));
    desk.run("tab.toNewWindow", json!({}));
    desk.frames();
    assert_eq!((desk.keys(), desk.app.front.key), (vec![1, 2], 2));
    assert_eq!((desk.tabs(1).len(), desk.text(2)), (1, "on its way".to_owned()));
}

#[test]
fn a_file_that_is_gone_cannot_be_shown_in_its_folder() {
    let home = Home::new();
    let note = file(&home, "note.txt", "");
    let mut desk = Desk::new(&home);
    desk.call("open", json!({"paths": [note]})).unwrap();
    std::fs::remove_file(&note).unwrap();
    desk.run("file.reveal", json!({}));
    let end = Instant::now() + Duration::from_secs(20);
    while !desk.message(1).contains("note.txt cannot be shown") {
        assert!(Instant::now() < end, "{}", desk.message(1));
    }
}

#[test]
fn what_a_window_does_itself_is_not_the_apps_business() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.frames();
    let before = desk.state(1);
    let ctx = desk.ctx.clone();
    desk.app.answer(&ctx, 1, Request::FocusEditor);
    assert_eq!((desk.state(1), desk.keys()), (before, vec![1]));
}

// ---- The menu bar ----

#[test]
fn the_menu_bar_works_for_the_window_in_front() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    let (menu, choose) = MenuBar::pretend(desk.app.windows.first().session());
    desk.app.menu = menu;
    desk.run("window.new", json!({}));
    desk.run("window.new", json!({}));
    // What is chosen is done once all the same.
    desk.screen.borrow_mut().twice = true;
    choose("file.new");
    desk.frames();
    assert_eq!((desk.tabs(1).len(), desk.tabs(2).len(), desk.tabs(3).len()), (1, 1, 2));
    desk.app.front = Front::new(1);
    choose("file.new");
    desk.frames();
    assert_eq!(desk.tabs(1).len(), 2);

    // Undo is for whatever has the keyboard, so it comes as its key.
    desk.call("type", json!({"text": "a"})).unwrap();
    choose("edit.undo");
    desk.frames();
    assert_eq!(desk.text(1), "");

    // Every window is in the Dock, so that none of them is drawn.
    for window in [1, 2, 3] {
        desk.info(window, |info| info.minimized = Some(true));
    }
    desk.app.front = Front::new(2);
    choose("file.new");
    desk.hidden_frame();
    assert_eq!(desk.app.windows.get_mut(2).unwrap().session().tabs().count(), 2);
}

/// The other systems have dialogs that a test cannot stand in for.
#[test]
#[cfg(target_os = "linux")]
fn the_menu_bar_leaves_the_window_alone_that_has_a_dialog_over_it() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    let (menu, choose) = MenuBar::pretend(desk.app.windows.first().session());
    let (answer, dialogs) = Dialogs::pretend(Then { window: 1, act: Act::Open });
    (desk.app.menu, desk.app.dialogs, desk.app.asked) = (menu, dialogs, 1);
    let mut new_tab = |front| {
        desk.app.front = Front::new(front);
        choose("file.new");
        desk.frames();
        [1, 2].map(|window| desk.tabs(window).len())
    };
    assert_eq!([new_tab(1), new_tab(2)], [[1, 1], [1, 2]]);
    answer.send(Chosen::Cancelled).unwrap();
    assert_eq!([new_tab(1), new_tab(1)], [[2, 2], [3, 2]]);
}

// ---- Scripts ----

#[test]
fn a_request_that_makes_no_sense_gets_a_reason() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.run("window.new", json!({}));
    for (method, params, reason) in [
        ("dance", json!({}), "there is no method dance"),
        ("state", json!({"window": 9}), "there is no window 9"),
        ("command", json!({}), "the id of the command is missing"),
        ("keys", json!({"keys": "a"}), "keys has to be a list of names"),
        ("keys", json!({"keys": [1]}), "keys has to be a list of names"),
        ("type", json!({}), "the text is missing"),
        ("open", json!({"paths": "/a"}), "paths has to be a list"),
        ("screenshot", json!({}), "the path is missing"),
        ("screenshot", json!({"path": "x.png", "window": 2}), "only the first window can be pictured"),
    ] {
        assert_eq!(desk.call(method, params), Err(reason.into()), "{method}");
    }
}

#[test]
fn the_state_tells_what_is_in_the_open_list() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    assert_eq!(desk.state(1)["palette"], Value::Null);
    desk.run("tools.commands", json!({}));
    desk.call("type", json!({"text": "upper case"})).unwrap();
    let palette = desk.state(1)["palette"].take();
    assert_eq!((&palette["query"], &palette["selected"]), (&json!("upper case"), &json!(0)));
    assert!(palette["items"][0].as_str().unwrap().contains("Upper Case") && palette["count"].as_u64().unwrap() > 0, "{palette}");
}

#[test]
fn typing_goes_into_the_text_like_from_a_keyboard() {
    let home = Home::new();
    let mut desk = Desk::new(&home);
    desk.call("keys", json!({"keys": ["a", "shift+b", "space", "c", "enter"]})).unwrap();
    desk.call("type", json!({"text": "\td"})).unwrap();
    assert_eq!(desk.text(1), "aB c\n\td");
}

#[test]
fn a_picture_that_cannot_be_written_names_its_file() {
    let image = egui::ColorImage::filled([2, 1], egui::Color32::RED);
    let error = write_png(Path::new("/no/such/folder/a.png"), &image).unwrap_err();
    assert!(error.starts_with("/no/such/folder/a.png: "), "{error}");
}

#[test]
fn paths_come_with_or_without_a_place() {
    let target = |path: &str, line, column| Target { path: path.into(), line, column };
    assert_eq!(targets(&json!(["/a", {"path": "/b", "line": 4, "column": 2}])), Ok(vec![target("/a", None, None), target("/b", Some(4), Some(2))]));
    assert_eq!(targets(&Value::Null), Ok(vec![]));
    assert!(targets(&json!("/a")).is_err());
    assert!(targets(&json!([{"line": 1}])).is_err());
}

#[test]
fn a_text_without_a_file_gets_a_name_that_can_be_one() {
    assert_eq!(plain_name("a/b: c?\n"), "a-b- c--");
    assert_eq!(plain_name("..hidden"), "hidden");
    assert_eq!(plain_name("Über uns"), "Über uns");
}

#[test]
fn a_window_brought_forward_stays_there_until_it_has_the_keyboard() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut front = Front::new(1);
    front.has_keys(1, at(0));
    front.bring(2, at(10));
    front.has_keys(1, at(20));
    assert_eq!(front.key, 2);
    front.has_keys(2, at(30));
    front.has_keys(1, at(40));
    assert_eq!(front.key, 1);
    // It never got it, and the user goes on where the keyboard is.
    front.bring(3, at(50));
    front.has_keys(1, at(2000));
    assert_eq!(front.key, 1);
    // A click on another window counts at once.
    front.bring(3, at(2100));
    front.has_keys(2, at(2110));
    assert_eq!(front.key, 2);
}

#[test]
fn typing_becomes_text_and_enter() {
    let of = events("ab\nc");
    assert_eq!(of.len(), 5);
    assert_eq!(of.first(), Some(&egui::Event::Text("a".into())));
    assert!(matches!(of.get(2), Some(egui::Event::Key { key: egui::Key::Enter, pressed: true, .. })));
    assert_eq!(typed(Chord::parse("a").unwrap()), Some('a'));
    assert_eq!(typed(Chord::parse("space").unwrap()), Some(' '));
    assert_eq!(typed(Chord::parse("super+a").unwrap()), None);
    assert_eq!(typed(Chord::parse("enter").unwrap()), None);
}
