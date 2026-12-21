//! The app around the windows: it owns them, answers what they ask of the system, and keeps what
//! they hold between runs.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[cfg(not(target_os = "linux"))]
use craft_dialogs::Dialogs;
use craft_dialogs::{Answer as Chosen, FileDialog};
use craft_platform::clipboard::Clipboard;
use craft_platform::open::{FileIntake, Intake};
use egui::{Context, ScreenshotCallback, ViewportCommand, ViewportId, vec2};
use notebrace_cli::args::{Args, Target, path_from_json, path_to_json};
use notebrace_config::keys::{Chord, Key};
use notebrace_engine::document::DocId;
use notebrace_engine::prefs::settings_file;
use notebrace_engine::request::AfterClose;
use notebrace_engine::view::ViewId;
use notebrace_engine::{Request, Session};
use serde_json::{Value, json};

use crate::control::{Answer, Ask, Server};
#[cfg(target_os = "linux")]
use crate::dialogs::Dialogs;
use crate::hooks::Hooks;
use crate::look::Look;
use crate::menu::{MenuBar, Picked};
use crate::state::{Entry, Job, List, Past, Place, Saver, Timer, free_slot};
use crate::window::{Window, new_tab};
use crate::windows::{Windows, beside};

/// What to do with the answer of a file dialog, and the window that asked.
struct Then {
    window: u64,
    act: Act,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Open,
    OpenFolder { add: bool },
    SaveAs(ViewId),
    SaveProject,
    OpenProject,
}

/// One thing a script does with the keyboard. Each gets a pass of its own, as keys do.
enum Step {
    Press(Chord),
    Type(String),
    Reply(Sender<Answer>, Value),
    /// Typing takes one more pass to arrive.
    Wait,
}

/// Someone who wants to know when files are closed.
struct Waiting {
    /// The window and the text, or the whole window for a folder.
    files: Vec<(u64, Option<DocId>)>,
    reply: Sender<Answer>,
}

/// What the app starts with.
pub struct Start {
    pub args: Args,
    pub hooks: Arc<Hooks>,
    pub intake: FileIntake,
    pub look: Look,
    pub clipboard: Clipboard,
    pub control: bool,
    pub past: Past,
    pub settings: PathBuf,
    /// The windows stay behind those of other apps.
    pub background: bool,
    /// The desktop is one of Wayland.
    pub wayland: bool,
    /// Asks the system to end the app. False when its window has to be closed for that.
    pub end: fn() -> bool,
}

pub struct App {
    wake: Arc<dyn Fn() + Send + Sync>,
    hooks: Arc<Hooks>,
    windows: Windows,
    /// Windows that were closed with unsaved text, which come back at the next start.
    kept: Vec<Entry>,
    /// The window that has the keyboard, or had it last.
    front: Front,
    /// The viewport AppKit was told about, see [`App::follow_front`].
    told: Option<ViewportId>,
    intake: FileIntake,
    look: Look,
    dialogs: Dialogs<Then>,
    /// The window that asked for a dialog last.
    asked: u64,
    clipboard: Arc<Mutex<Clipboard>>,
    menu: MenuBar,
    picked: Vec<(u64, Picked)>,
    /// What went wrong on other threads, with the window to say it in.
    notes: (Sender<(u64, String)>, Receiver<(u64, String)>),
    control: Option<Server>,
    steps: VecDeque<(u64, Step)>,
    /// Pictures of the window that are not written yet.
    pictures: Arc<()>,
    waiting: Vec<Waiting>,
    saver: Option<Saver>,
    timer: Timer,
    /// What was there at the last look for changes.
    seen: Vec<(u64, (u64, usize), Option<Place>)>,
    /// Where the first window goes once it has left full screen.
    settle: Option<Place>,
    background: bool,
    wayland: bool,
    end: fn() -> bool,
    /// Everything is written down and only the end is missing.
    leaving: bool,
    /// Whether the windows were drawn after the last [`eframe::App::logic`].
    drawn: bool,
}

/// How long the keyboard may take to reach a window that was just brought to the front.
const COMING: Duration = Duration::from_secs(1);

/// The window that menus, scripts and opened files go to.
struct Front {
    key: u64,
    /// The window that had the keyboard when last seen.
    had: Option<u64>,
    /// Since when `key` waits for the keyboard.
    coming: Option<Instant>,
}

impl Front {
    fn new(key: u64) -> Front {
        Front { key, had: None, coming: None }
    }

    fn bring(&mut self, key: u64, now: Instant) {
        (self.key, self.coming) = (key, Some(now));
    }

    /// A window that still has the keyboard from before does not take the front back from the one
    /// that is about to get it.
    fn has_keys(&mut self, key: u64, now: Instant) {
        let coming = self.coming.is_some_and(|since| now.duration_since(since) < COMING);
        if coming && key != self.key && self.had == Some(key) {
            return;
        }
        *self = Front { key, had: Some(key), coming: None };
    }
}

/// A session that wakes the app, and reads the clipboard all its windows share.
fn session(wake: &Arc<dyn Fn() + Send + Sync>, clipboard: &Arc<Mutex<Clipboard>>) -> Session {
    let mut session = Session::new(wake.clone());
    let clipboard = clipboard.clone();
    session.system_clipboard = Some(Arc::new(move || {
        let mut clipboard = clipboard.lock().unwrap_or_else(PoisonError::into_inner);
        clipboard.read_text().map_err(|e| log::warn!("the clipboard could not be read: {e}")).ok().flatten()
    }));
    session
}

/// What the native window of the first one is told when another window moves in: how that one looked
/// in its own. Each pair is how that was and how it is here.
fn moves_in(full_screen: [bool; 2], minimized: [Option<bool>; 2], in_front: bool) -> Vec<ViewportCommand> {
    let mut told = Vec::new();
    if full_screen[0] != full_screen[1] {
        told.push(ViewportCommand::Fullscreen(full_screen[0]));
    }
    // The one in front is shown in any case.
    if minimized[0] != minimized[1] && !in_front {
        told.push(ViewportCommand::Minimized(minimized[0] == Some(true)));
    }
    told
}

impl App {
    pub fn new(ctx: &Context, start: Start) -> App {
        notebrace_ui::Ui::install(ctx);
        ctx.options_mut(|o| {
            // Both belong to the settings here: see `Window::system_theme` and the font size.
            o.sync_window_theme = false;
            o.zoom_with_keyboard = false;
        });
        let wake: Arc<dyn Fn() + Send + Sync> = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint_of(ViewportId::ROOT))
        };
        let control = start.control.then(|| Server::start(&start.settings, wake.clone()));
        let control = control.and_then(|c| c.map_err(|e| log::error!("no control channel: {e}")).ok());
        start.look.wait();
        let clipboard = Arc::new(Mutex::new(start.clipboard));
        let back = |key, (entry, saved)| Window::back(key, entry, session(&wake, &clipboard), saved);
        let mut past = start.past.windows.into_iter();
        let mut windows = Windows::new(|key| match past.next() {
            Some(window) => back(key, window),
            None => {
                let mut session = session(&wake, &clipboard);
                session.first_start = !settings_file().exists();
                new_tab(&mut session, None);
                Window::new(key, free_slot([].into_iter()), session, None)
            }
        });
        for window in past {
            windows.add(|key| back(key, window));
        }
        let mut problems = start.past.problems;
        problems.dedup();
        if !problems.is_empty() {
            windows.first_mut().ui.say(problems.join("\n"), true);
        }
        let mut app = App {
            hooks: start.hooks,
            kept: Vec::new(),
            front: Front::new(windows.first().key),
            told: None,
            intake: start.intake,
            look: start.look,
            dialogs: Dialogs::new(craft_dialogs::Wake::new({
                let wake = wake.clone();
                move || wake()
            })),
            asked: 0,
            clipboard,
            menu: MenuBar::install(windows.first().session(), wake.clone()),
            picked: Vec::new(),
            notes: mpsc::channel(),
            control,
            steps: VecDeque::new(),
            pictures: Arc::default(),
            waiting: Vec::new(),
            saver: Saver::start(wake.clone()).map_err(|e| log::error!("nothing will be kept for the next start: {e}")).ok(),
            timer: Timer::default(),
            seen: Vec::new(),
            settle: None,
            background: start.background,
            wayland: start.wayland,
            end: start.end,
            leaving: false,
            drawn: true,
            windows,
            wake,
        };
        app.seen = app.look();
        if app.windows.iter().any(|w| w.written.is_none()) {
            app.timer.changed(Instant::now());
        }
        app.open_args(&start.args);
        app
    }

    // ---- Windows ----

    /// One more window with a new text.
    fn add_empty(&mut self, beside: u64) -> u64 {
        self.add_with(beside, |w| new_tab(&mut w.ui.session, None))
    }

    /// One more window, a little below and to the right of `beside`.
    fn add_with(&mut self, beside: u64, fill: impl FnOnce(&mut Window)) -> u64 {
        let used = self.windows.iter().map(|w| w.slot.as_str()).chain(self.kept.iter().map(|e| e.slot.as_str()));
        let slot = free_slot(used);
        let mut session = session(&self.wake, &self.clipboard);
        let old = self.windows.or_first(beside);
        session.recent_files.clone_from(&old.session().recent_files);
        session.recent_folders.clone_from(&old.session().recent_folders);
        session.find.patterns.clone_from(&old.session().find.patterns);
        let moved = |at: Option<f32>| at.map(|at| at + 28.0);
        let place = old.place.map(|p| Place { x: moved(p.x), y: moved(p.y), maximized: false, full_screen: false, ..p });
        self.windows.add(|key| {
            let mut w = Window::new(key, slot, session, place);
            fill(&mut w);
            w
        })
    }

    fn front(&mut self) -> &mut Window {
        self.windows.or_first(self.front.key)
    }

    /// Brings a window to the front of everything, or only to the front of the app's own ones when the
    /// app stays behind the others.
    fn raise(&mut self, ctx: &Context, key: u64) {
        self.front.bring(key, Instant::now());
        if !self.background {
            let id = self.windows.viewport(key);
            ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
    }

    /// Wayland lets a window to the front only with the token that the desktop gave to what the user
    /// clicked on. Without one, as from a terminal, it can at least point the window out. With X11
    /// [`App::raise`] is enough: it refuses the token, and needs nothing pointed out.
    #[cfg(target_os = "linux")]
    fn activate(&self, ctx: &Context, key: u64, token: Option<&str>) {
        use egui::UserAttentionType::{Informational, Reset};
        use winit::platform::wayland::WindowExtWayland;
        let id = self.windows.viewport(key);
        let Some(window) = self.hooks.window(id) else { return };
        if let Some(token) = token {
            let token = winit::window::ActivationToken::from_raw(token.to_owned());
            let level = if self.wayland { log::Level::Warn } else { log::Level::Debug };
            window.activate_with_token(token).unwrap_or_else(|e| log::log!(level, "the window cannot come to the front: {e}"));
        } else {
            let point_out = window.xdg_toplevel().is_some() && !self.background;
            ctx.send_viewport_cmd_to(id, ViewportCommand::RequestUserAttention(if point_out { Informational } else { Reset }));
        }
    }

    /// Closes a window. The last one takes the app with it, which keeps what it held.
    fn close(&mut self, ctx: &Context, key: u64) {
        if self.windows.beside().is_empty() {
            return self.quit(ctx);
        }
        let list = self.list();
        let Some(w) = self.windows.get_mut(key) else { return };
        let at_risk = w.session().at_risk();
        if !at_risk.is_empty() {
            return w.ui.session.close(&at_risk, false, AfterClose::CloseWindow);
        }
        let unsaved = w.unsaved();
        if !unsaved.is_empty() {
            // It has to be on the disk before the only other copy goes.
            let job = Job { contents: vec![(w.slot.clone(), w.session().snapshot())], list };
            if let Err(e) = write_now(self.saver.as_ref(), job) {
                w.ui.say(not_kept(&e), true);
                return w.ui.session.close(&unsaved, false, AfterClose::CloseWindow);
            }
        }
        let first = self.windows.first().key == key;
        let Some((gone, neighbour)) = self.windows.remove(key) else { return };
        let front = if self.front.key == key { neighbour } else { self.front.key };
        if !unsaved.is_empty() {
            self.kept.push(gone.entry());
            self.windows.or_first(front).ui.say("The closed window had unsaved text. It comes back at the next start.", false);
        }
        if first {
            self.take_over(ctx, &gone, front);
        }
        self.raise(ctx, front);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// The first window takes over the native window of `gone`, and its own one goes.
    fn take_over(&mut self, ctx: &Context, gone: &Window, front: u64) {
        let next = self.windows.first_mut();
        next.moved();
        let full = std::mem::replace(&mut next.full_screen, gone.full_screen);
        let minimized = |id| self.hooks.window(id).and_then(|w| w.is_minimized());
        let minimized = [minimized(beside(next.key)), minimized(ViewportId::ROOT)];
        for told in moves_in([full, gone.full_screen], minimized, next.key == front) {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, told);
        }
        self.settle = next.place.filter(|_| !full);
    }

    /// Puts the first window where the one was that it shows now, as soon as it can be moved.
    fn settle(&mut self, ctx: &Context) {
        if !self.windows.first().full_screen
            && let Some(p) = self.settle.take()
        {
            if let Some((x, y)) = p.position() {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::OuterPosition(egui::pos2(x, y)));
            }
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::InnerSize(vec2(p.width, p.height)));
        }
    }

    /// Asks about text that the next start would not bring back, one window after the other, then
    /// leaves.
    fn quit(&mut self, ctx: &Context) {
        let some = |(_, tabs): &(u64, Vec<ViewId>)| !tabs.is_empty();
        let mut open = self.windows.iter().map(|w| (w.key, w.session().at_risk())).find(some);
        let mut why = None;
        if open.is_none() {
            let job = self.job(true);
            if let Err(e) = write_now(self.saver.as_ref(), job) {
                self.not_written();
                why = Some(not_kept(&e));
                open = self.windows.iter().map(|w| (w.key, w.unsaved())).find(some);
            }
        }
        let Some((key, tabs)) = open else { return self.leave(ctx) };
        self.raise(ctx, key);
        let w = self.windows.or_first(key);
        if let Some(why) = why {
            w.ui.say(why, true);
        }
        w.ui.session.close(&tabs, false, AfterClose::Quit);
    }

    /// Ends the app. What is open was written down before.
    fn leave(&mut self, ctx: &Context) {
        if self.leaving {
            return;
        }
        self.say_goodbye();
        if !(self.end)() {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
    }

    /// Answers everyone who still waits, and closes the control channel.
    fn say_goodbye(&mut self) {
        self.leaving = true;
        for (_, step) in self.steps.drain(..) {
            if let Step::Reply(reply, answer) = step {
                let _ = reply.send(Ok(answer));
            }
        }
        for w in self.waiting.drain(..) {
            let _ = w.reply.send(Ok(json!({})));
        }
        if let Some(control) = &self.control {
            control.stop();
        }
        // They are programs of their own and would stay behind.
        notebrace_engine::servers::end_all(crate::GOODBYE);
    }

    // ---- Keeping ----

    fn list(&self) -> List {
        List { windows: self.windows.iter().map(Window::entry).chain(self.kept.iter().cloned()).collect() }
    }

    fn look(&self) -> Vec<(u64, (u64, usize), Option<Place>)> {
        self.windows.iter().map(|w| (w.key, w.revision(), w.place)).collect()
    }

    /// What has to be written: the contents that are not on the disk yet, or `all`.
    fn job(&mut self, all: bool) -> Job {
        let mut contents = Vec::new();
        for w in self.windows.iter_mut() {
            let now = w.revision();
            if all || w.written != Some(now) {
                contents.push((w.slot.clone(), w.session().snapshot()));
                w.written = Some(now);
            }
        }
        Job { contents, list: self.list() }
    }

    /// The last writing failed, so that nobody knows what is on the disk.
    fn not_written(&mut self) {
        for w in self.windows.iter_mut() {
            w.written = None;
        }
        self.timer.failed(Instant::now());
    }

    fn keep(&mut self, ctx: &Context, now: Instant) {
        if let Some(e) = self.saver.as_ref().and_then(Saver::failure) {
            self.not_written();
            self.front().ui.say(not_kept(&e), true);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        let look = self.look();
        if look != self.seen {
            self.seen = look;
            self.timer.changed(now);
        }
        match self.timer.due_in(now) {
            Some(Duration::ZERO) => {
                self.timer.done();
                let job = self.job(false);
                if let Some(saver) = &self.saver {
                    saver.write(job);
                }
            }
            Some(wait) => ctx.request_repaint_after_for(wait, ViewportId::ROOT),
            None => {}
        }
    }

    // ---- Opening ----

    /// Opens what a command line asks for. Returns where each target went.
    fn open(&mut self, targets: &[Target], text: Option<&str>, new_window: bool, add: bool) -> (Vec<(u64, Option<DocId>)>, Vec<String>) {
        let mut key = if new_window { self.add_empty(self.front.key) } else { self.front().key };
        let (mut opened, mut failed) = (Vec::new(), Vec::new());
        for target in targets {
            let path = notebrace_engine::open::absolute(&target.path);
            let folder = target.path.is_dir();
            // A window that has a folder keeps it, and a file that is open stays where it is.
            if folder && !add && !self.windows.or_first(key).session().project.folders.is_empty() {
                key = self.add_empty(key);
            } else if !folder
                && !new_window
                && let Some(w) = self.windows.iter().find(|w| w.has_open(&path))
            {
                key = w.key;
            }
            let w = self.windows.or_first(key);
            let done = if folder && add { w.ui.session.open_folder(&path, true) } else { w.open(target) };
            match done {
                Ok(()) => opened.push((key, w.session().doc_with_path(&path))),
                Err(e) => failed.push(e),
            }
        }
        if text.is_some() {
            let session = &mut self.windows.or_first(key).ui.session;
            new_tab(session, text);
            opened.push((key, session.active_view().and_then(|v| session.doc_of(v)).map(|d| d.id)));
        }
        self.front.bring(key, Instant::now());
        (opened, failed)
    }

    fn open_args(&mut self, args: &Args) {
        if args.new_window || !args.targets.is_empty() {
            self.open(&args.targets, None, args.new_window, args.add);
        }
    }

    /// Files from Finder, the Dock and "Open With", and the system's wish to quit.
    fn take_files(&mut self, ctx: &Context) {
        for intake in self.intake.take() {
            match intake {
                Intake::Open(paths) => {
                    let targets: Vec<Target> = paths.into_iter().map(|path| Target { path, ..Target::default() }).collect();
                    self.open(&targets, None, false, false);
                    let front = self.front.key;
                    self.raise(ctx, front);
                }
                Intake::Quit => {
                    self.front().ui.run("app.quit", &json!({}));
                }
                // What is dropped on a window comes to the window itself.
                _ => {}
            }
        }
    }

    // ---- What the windows ask for ----

    fn serve(&mut self, ctx: &Context) {
        let keys: Vec<u64> = self.windows.iter().map(|w| w.key).collect();
        for key in keys {
            let requests = self.windows.or_first(key).ui.host_requests();
            for request in requests {
                self.answer(ctx, key, request);
                // The answer may be a message or a question, which the next pass shows.
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        }
    }

    fn answer(&mut self, ctx: &Context, key: u64, request: Request) {
        // It may have closed with the request before this one.
        let Some(w) = self.windows.get_mut(key) else { return };
        if let Some((dialog, act)) = dialog_for(w.session(), &request) {
            self.dialogs.ask(dialog, Then { window: key, act });
            self.asked = key;
            return;
        }
        match request {
            Request::SetClipboard(text) => self.copy(ctx, key, text),
            Request::FullScreen => {
                let full = w.full_screen;
                ctx.send_viewport_cmd_to(self.windows.viewport(key), ViewportCommand::Fullscreen(!full));
            }
            Request::NewWindow => {
                let new = self.add_empty(key);
                self.front.bring(new, Instant::now());
            }
            Request::TabToNewWindow(tab) => {
                let new = self.add_with(key, |w| {
                    w.restore((*tab.0).clone(), Session::restore_saved);
                });
                self.front.bring(new, Instant::now());
            }
            Request::CloseWindow => self.close(ctx, key),
            Request::Quit => self.quit(ctx),
            Request::Reveal(path) => {
                let (send, wake) = (self.notes.0.clone(), self.wake.clone());
                // The file manager may take its time to answer.
                std::thread::spawn(move || {
                    if let Err(e) = notebrace_files::ops::reveal(&path) {
                        let _ = send.send((key, format!("{} cannot be shown: {e}", path.display())));
                        wake();
                    }
                });
            }
            // The rest is for the window itself.
            _ => {}
        }
    }

    fn copy(&mut self, ctx: &Context, key: u64, text: String) {
        let written = self.clipboard.lock().unwrap_or_else(PoisonError::into_inner).write_text(&text);
        match written {
            Ok(_) => {}
            // Some Wayland desktops take text only from the window itself. That is the second choice,
            // because the app cannot read back what the window offers: both would wait for each other.
            Err(e) if self.wayland => {
                log::warn!("the window offers the copied text: {e}");
                ctx.copy_text(text);
            }
            Err(e) => self.say(key, format!("The clipboard did not take the text: {e}")),
        }
    }

    /// Says what went wrong in the window it is about, or in the first one when that is gone.
    fn say(&mut self, key: u64, text: String) {
        self.windows.or_first(key).ui.say(text, true);
    }

    /// Does what a dialog was shown for with what was chosen in it.
    fn chosen(&mut self, then: &Then, chosen: Chosen) {
        let paths = match chosen {
            Chosen::Paths(paths) => paths,
            Chosen::Saved { path, .. } => vec![path],
            Chosen::Unavailable(why) => return self.say(then.window, format!("The dialog could not be shown: {why}")),
            _ => return,
        };
        let Some(w) = self.windows.get_mut(then.window) else { return };
        for path in paths {
            let mut run = |command: &str| w.ui.session.run(command, &json!({"path": path_to_json(&path)})).map(drop).map_err(|e| e.to_string());
            let result = match then.act {
                Act::Open => w.open(&Target { path: path.clone(), ..Target::default() }),
                Act::OpenFolder { add } => w.ui.session.open_folder(&path, add),
                Act::SaveAs(view) => w.ui.session.save_to(view, &path, true),
                Act::SaveProject => run("project.save"),
                Act::OpenProject => run("project.open"),
            };
            match (result, then.act) {
                (Err(e), _) => w.ui.say(e, true),
                (Ok(()), Act::SaveAs(_) | Act::SaveProject) => {
                    w.ui.say(format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()), false)
                }
                _ => {}
            }
        }
    }

    // ---- The control channel ----

    fn take_control(&mut self, ctx: &Context) {
        let asks = self.control.as_ref().map(Server::take).unwrap_or_default();
        for Ask { method, params, reply } in asks {
            if self.leaving {
                break;
            }
            match self.control(ctx, &method, &params, &reply) {
                Ok(Some(answer)) => {
                    let _ = reply.send(Ok(answer));
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = reply.send(Err(e));
                }
            }
        }
        // A script goes on while the window is behind others. A picture comes back from the graphics
        // card with the painting after it.
        if !self.steps.is_empty() || Arc::strong_count(&self.pictures) > 1 {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        }
    }

    /// Does what a message asks for. `None` when `reply` is answered later.
    fn control(&mut self, ctx: &Context, method: &str, params: &Value, reply: &Sender<Answer>) -> Result<Option<Value>, String> {
        let text = |name: &str| params.get(name).and_then(Value::as_str);
        let key = match params.get("window").and_then(Value::as_u64) {
            Some(key) if self.windows.get_mut(key).is_some() => key,
            Some(key) => return Err(format!("there is no window {key}")),
            None => self.front().key,
        };
        let w = self.windows.or_first(key);
        match method {
            "command" => {
                let id = text("id").ok_or("the id of the command is missing")?;
                let args = params.get("args").filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
                let result = w.ui.session.run(id, &args).map_err(|e| e.to_string())?;
                self.later(key, reply, result);
                Ok(None)
            }
            "keys" => {
                let names = params.get("keys").and_then(Value::as_array).ok_or("keys has to be a list of names")?;
                let mut steps = Vec::new();
                for name in names {
                    let name = name.as_str().ok_or("keys has to be a list of names")?;
                    steps.push(Step::Press(Chord::parse(name).map_err(|e| e.to_string())?));
                }
                self.steps.extend(steps.into_iter().map(|s| (key, s)));
                self.later(key, reply, json!({}));
                Ok(None)
            }
            "type" => {
                let text = text("text").ok_or("the text is missing")?.to_owned();
                self.steps.push_back((key, Step::Type(text)));
                self.later(key, reply, json!({}));
                Ok(None)
            }
            "open" => {
                let targets = targets(params.get("paths").unwrap_or(&Value::Null))?;
                let is = |name: &str| params.get(name).and_then(Value::as_bool).unwrap_or_default();
                let (files, failed) = self.open(&targets, text("text"), is("new_window"), is("add"));
                let front = self.front.key;
                self.raise(ctx, front);
                #[cfg(target_os = "linux")]
                self.activate(ctx, front, text("activation"));
                if !failed.is_empty() {
                    return Err(failed.join("\n"));
                }
                if is("wait") && !files.is_empty() {
                    self.waiting.push(Waiting { files, reply: reply.clone() });
                } else {
                    self.later(front, reply, json!({"window": front}));
                }
                Ok(None)
            }
            "state" => Ok(Some(w.state())),
            "text" => {
                let s = w.session();
                let doc = s.active_view().and_then(|v| s.doc_of(v)).ok_or("no text is open")?;
                Ok(Some(json!({"text": &*doc.buffer.text()})))
            }
            "screenshot" => {
                let path = PathBuf::from(text("path").ok_or("the path is missing")?);
                if self.windows.viewport(key) != ViewportId::ROOT {
                    return Err("only the first window can be pictured".into());
                }
                let (reply, pending) = (reply.clone(), self.pictures.clone());
                let done = ScreenshotCallback::new(move |image| {
                    drop(pending);
                    let _ = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
                        let _ = reply.send(write_png(&path, &image));
                    });
                });
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Screenshot(done));
                Ok(None)
            }
            "windows" => {
                let front = self.front.key;
                let all: Vec<Value> = self
                    .windows
                    .iter()
                    .map(|w| json!({"window": w.key, "title": w.session().title(), "front": w.key == front, "place": w.place}))
                    .collect();
                Ok(Some(json!({"windows": all})))
            }
            "quit" => {
                if params.get("force").and_then(Value::as_bool).unwrap_or_default() {
                    let _ = reply.send(Ok(json!({})));
                    let job = self.job(true);
                    let _ = write_now(self.saver.as_ref(), job);
                    self.leave(ctx);
                } else {
                    w.ui.run("app.quit", &json!({}));
                    self.later(key, reply, json!({}));
                }
                Ok(None)
            }
            other => Err(format!("there is no method {other}")),
        }
    }

    /// Answers after the steps before it, when the windows show what they did.
    fn later(&mut self, key: u64, reply: &Sender<Answer>, answer: Value) {
        self.steps.push_back((key, Step::Reply(reply.clone(), answer)));
    }

    /// Does the next step of a script, one a pass: a panel that a key opens has the keyboard from
    /// the next one on.
    fn step(&mut self) {
        let Some((key, step)) = self.steps.pop_front() else { return };
        match (step, self.windows.get_mut(key)) {
            (Step::Reply(reply, answer), _) => {
                let _ = reply.send(Ok(answer));
            }
            (Step::Press(chord), Some(w)) => match typed(chord) {
                Some(c) => self.type_into(key, &c.to_string()),
                None => w.ui.press(chord),
            },
            (Step::Type(text), Some(_)) => self.type_into(key, &text),
            // A pause, or a window that is gone.
            _ => {}
        }
    }

    /// Types like the keyboard, which egui hands over with the next pass. A line a pass: the window
    /// takes the text that comes with a key it used for that key's own.
    fn type_into(&mut self, key: u64, text: &str) {
        let (line, rest) = match text.find(['\n', '\t']) {
            Some(at) => text.split_at(at + 1),
            None => (text, ""),
        };
        self.hooks.type_into(self.windows.viewport(key), events(line));
        self.steps.push_front((key, if rest.is_empty() { Step::Wait } else { Step::Type(rest.to_owned()) }));
    }

    // ---- Every pass ----

    /// Keeps the menu bar on the window in front, and its strip at the top in the app's hands.
    fn follow_front(&mut self, ctx: &Context, now: Instant) {
        let panel = self.dialogs.is_open() && self.menu.panel_has_keys();
        let w = self.windows.or_first(self.front.key);
        if let Some(wait) = self.menu.follow(w.key, w.session(), panel, now) {
            ctx.request_repaint_after_for(wait, ViewportId::ROOT);
        }
        if self.dialogs.is_open() {
            // Nothing tells when the keyboard goes to the dialog or comes back.
            ctx.request_repaint_after_for(Duration::from_millis(250), ViewportId::ROOT);
        }
    }

    /// What the menu bar chose, for the window in front.
    fn take_menu(&mut self) {
        let picked = self.menu.take();
        let key = self.front().key;
        // The menu bar works while a window has a dialog over it, but not for that window.
        let blocked = self.dialogs.is_open() && (self.asked == key || self.menu.panel_has_keys());
        self.picked.extend(picked.into_iter().filter(|_| !blocked).map(|p| (key, p)));
    }

    fn picked_for(&mut self, key: u64) -> Vec<Picked> {
        let (mine, others) = std::mem::take(&mut self.picked).into_iter().partition(|(k, _)| *k == key);
        self.picked = others;
        let mine: Vec<(u64, Picked)> = mine;
        mine.into_iter().map(|(_, p)| p).collect()
    }

    /// Tells AppKit to leave the strip at the top alone, where it would move the window from under
    /// a dragged tab. It can only be told about the window that has the keyboard.
    fn hold_strip(&mut self, ctx: &Context, id: ViewportId) {
        if cfg!(target_os = "macos") && self.told != Some(id) && ctx.input(|i| i.viewport().focused) == Some(true) {
            craft_window::mac::set_movable(false, &mut None);
            self.told = Some(id);
        }
    }

    /// Brings a window back that opened where no screen is any more.
    fn find_lost(&mut self, ctx: &Context) {
        let first = self.windows.first().key;
        for w in self.windows.iter_mut().filter(|w| !w.checked) {
            let id = if w.key == first { ViewportId::ROOT } else { beside(w.key) };
            let (Some(native), Some(place)) = (self.hooks.window(id), w.place) else { continue };
            w.checked = true;
            let screens: Vec<[f32; 4]> = native
                .available_monitors()
                .map(|m| {
                    let (at, size) = (m.position().to_logical::<f32>(m.scale_factor()), m.size().to_logical::<f32>(m.scale_factor()));
                    [at.x, at.y, at.x + size.width, at.y + size.height]
                })
                .collect();
            if let Some([left, top, ..]) = screens.first()
                && !place.is_reachable(&screens)
            {
                ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(egui::pos2(left + 60.0, top + 60.0)));
            }
        }
    }

    /// Answers those who wait for files that are closed now.
    fn look_after_waiting(&mut self) {
        let windows = &self.windows;
        let is_open = |(key, doc): &(u64, Option<DocId>)| {
            windows.iter().find(|w| w.key == *key).is_some_and(|w| doc.is_none_or(|d| w.session().docs.contains_key(&d)))
        };
        self.waiting.retain(|w| {
            let open = w.files.iter().any(is_open);
            if !open {
                let _ = w.reply.send(Ok(json!({})));
            }
            open
        });
    }

    fn after(&mut self, ctx: &Context) {
        let now = Instant::now();
        self.serve(ctx);
        if self.leaving {
            return;
        }
        self.look_after_waiting();
        self.follow_front(ctx, now);
        self.keep(ctx, now);
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.leaving {
            return;
        }
        // A frame can take several passes, all with the same news from the system: after the first
        // one, another window may already be where the one that closes was.
        let first = ctx.current_pass_index() == 0;
        let asked = ctx.input(|i| i.viewport().close_requested());
        let closing = first && asked;
        if asked {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        self.take_files(ctx);
        for (then, chosen) in self.dialogs.take_answers() {
            self.chosen(&then, chosen);
        }
        while let Ok((key, text)) = self.notes.1.try_recv() {
            self.say(key, text);
        }
        if first {
            self.step();
        }
        self.take_control(ctx);
        self.take_menu();
        // A window that a script or a second start opened just now is drawn in this pass.
        let dark = self.look.is_dark();
        for w in self.windows.iter_mut() {
            w.ui.system_dark = dark;
        }
        let key = self.windows.first().key;
        if ctx.input(|i| i.viewport().focused) == Some(true) {
            self.front.has_keys(key, Instant::now());
        }
        let picked = self.picked_for(key);
        let w = self.windows.first_mut();
        w.logic(ctx, picked);
        if closing {
            w.ui.run("window.close", &json!({}));
        }
        self.settle(ctx);
        // Nothing is drawn while every window is in the Dock or behind others, and the rest of the
        // work is done here. The menu bar is still there.
        let hidden = ctx.input(|i| i.raw.viewports.values().all(|v| v.visible() == Some(false)));
        if !std::mem::replace(&mut self.drawn, false) || hidden {
            for (key, picked) in std::mem::take(&mut self.picked) {
                self.windows.or_first(key).pick(picked);
            }
            self.after(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drawn = true;
        self.windows.first_mut().show(ui, ViewportId::ROOT);
        self.hold_strip(&ctx, ViewportId::ROOT);
        let keys: Vec<u64> = self.windows.beside().iter().map(|w| w.key).collect();
        for key in keys {
            self.show_beside(&ctx, key);
        }
        if self.leaving {
            return;
        }
        self.after(&ctx);
        self.find_lost(&ctx);
        let parent = self.hooks.window(self.windows.viewport(self.asked));
        self.dialogs.show_pending(parent.as_deref());
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.windows.first().ui.ground().to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        // Without the app's own quitting before it, such as when the windows cannot be drawn any more.
        if !self.leaving {
            let job = self.job(true);
            let _ = write_now(self.saver.as_ref(), job);
            self.say_goodbye();
        }
    }
}

impl App {
    /// One of the windows beside the first.
    fn show_beside(&mut self, ctx: &Context, key: u64) {
        let mut picked = self.picked_for(key);
        let w = self.windows.or_first(key);
        let id = beside(key);
        let shown = ctx.try_show_viewport_immediate(id, w.child(), |ui, _| {
            let ctx = ui.ctx().clone();
            // A frame can take several passes: what was chosen is done in the first one.
            w.logic(&ctx, std::mem::take(&mut picked));
            if ctx.current_pass_index() == 0 && ctx.input(|i| i.viewport().close_requested()) {
                w.ui.run("window.close", &json!({}));
            }
            w.show(ui, id);
            (ctx.input(|i| i.viewport().focused) == Some(true)).then_some(ctx)
        });
        if let Some(Some(ctx)) = shown {
            self.front.has_keys(key, Instant::now());
            self.hold_strip(&ctx, id);
        }
    }
}

fn write_now(saver: Option<&Saver>, job: Job) -> Result<(), String> {
    saver.ok_or("the app could not start the thread for it")?.write_now(job)
}

fn not_kept(why: &str) -> String {
    format!("What is open could not be written down for the next start: {why}")
}

/// The character a key types, when it is nothing else.
fn typed(chord: Chord) -> Option<char> {
    match chord.key {
        Key::Char(c) if chord.is_typed() => Some(if chord.mods.shift { c.to_uppercase().next().unwrap_or(c) } else { c }),
        Key::Space if chord.is_typed() => Some(' '),
        _ => None,
    }
}

/// `text` as egui reports it from the keyboard: a character at a time, and keys for the rest.
fn events(text: &str) -> Vec<egui::Event> {
    let mut out = Vec::new();
    for c in text.chars().filter(|c| *c != '\r') {
        let key = match c {
            '\n' => egui::Key::Enter,
            '\t' => egui::Key::Tab,
            _ => {
                out.push(egui::Event::Text(c.into()));
                continue;
            }
        };
        for pressed in [true, false] {
            out.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
        }
    }
    out
}

/// The files of an `open` message: names, or objects with a path, a line and a column.
fn targets(paths: &Value) -> Result<Vec<Target>, String> {
    let list = match paths {
        Value::Null => return Ok(Vec::new()),
        Value::Array(list) => list,
        _ => return Err("paths has to be a list".into()),
    };
    let one = |v: &Value| {
        let path = path_from_json(v.get("path").unwrap_or(v)).ok_or("each path has to be a text or an object with one")?;
        let number = |name: &str| v.get(name).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
        Ok(Target { path, line: number("line"), column: number("column") })
    };
    list.iter().map(one).collect()
}

/// The dialog for files that `request` needs, starting in the folder of the file in front, and what to do
/// with what is chosen in it. `None` when it needs none.
fn dialog_for(session: &Session, request: &Request) -> Option<(FileDialog, Act)> {
    let (dialog, act) = match request {
        Request::OpenFiles => (FileDialog::open_many().title("Open"), Act::Open),
        Request::OpenFolder { add } => {
            let title = if *add { "Add Folder" } else { "Open Folder" };
            (FileDialog::folder().title(title), Act::OpenFolder { add: *add })
        }
        Request::SaveAs(view) => (FileDialog::save().title("Save As").file_name(save_name(session, *view)), Act::SaveAs(*view)),
        Request::SaveProjectAs => {
            let name = session.project.name().unwrap_or_else(|| "Project".into());
            let name = format!("{}.{}", plain_name(&name), notebrace_engine::project::EXTENSION);
            (FileDialog::save().title("Save as Project File").file_name(name), Act::SaveProject)
        }
        Request::OpenProject => (FileDialog::open().title("Open Project File"), Act::OpenProject),
        _ => return None,
    };
    let file = session.active_view().and_then(|v| session.doc_of(v)).and_then(|d| d.path.as_deref()).and_then(Path::parent);
    let folder = file.or_else(|| session.project.folders.first().map(|f| f.path.as_path()));
    let dialog = match folder.filter(|f| f.is_dir()) {
        Some(folder) => dialog.directory(folder),
        None => dialog,
    };
    Some((dialog, act))
}

/// `name` without what a file name cannot hold.
fn plain_name(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    name.trim().trim_start_matches('.').to_owned()
}

/// The name a save dialog starts with.
fn save_name(session: &Session, view: ViewId) -> String {
    let Some(doc) = session.doc_of(view) else { return "untitled.txt".into() };
    let name = plain_name(&session.title_of(doc));
    if doc.path.is_some() || Path::new(&name).extension().is_some_and(|e| doc.language().extensions.iter().any(|x| e.eq_ignore_ascii_case(x))) {
        return name;
    }
    let extension = doc.language().extensions.first().map_or("txt", String::as_str);
    format!("{}.{extension}", if name.is_empty() { "untitled" } else { &name })
}

fn write_png(path: &Path, image: &egui::ColorImage) -> Answer {
    let [width, height] = image.size;
    // The window has no see-through parts; a viewer should not show any either.
    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let size = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
    image::save_buffer_with_format(path, &pixels, size(width)?, size(height)?, image::ColorType::Rgb8, image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(json!({"path": path_to_json(path), "width": width, "height": height}))
}

#[cfg(test)]
mod tests;
