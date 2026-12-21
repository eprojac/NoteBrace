//! The host around [`notebrace_ui::Ui`] in a web page: what the desktop app's window does, without
//! windows, dialogs or a disk of its own. What only the page can do (pick files, ask for a name) goes
//! to the page as an event.

use std::path::Path;
use std::sync::{Arc, Once};

use egui::Context;
use notebrace_engine::syntax::registry;
use notebrace_engine::{DocId, Request, Session};
use notebrace_files::memory::shared;
use notebrace_ui::Ui;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use wasm_bindgen::JsValue;

/// What a page asks for when it starts an editor.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    /// The text of a new tab, when no `path` is given.
    pub value: Option<String>,
    /// Its language by key (`rust`, `python`); otherwise found from `name` and the text.
    pub language: Option<String>,
    /// The name of that tab, such as `main.rs`, which also tells its language.
    pub name: Option<String>,
    /// A file of the page's files to open, such as `/project/src/main.rs`.
    pub path: Option<String>,
    /// A folder of the page's files to show in the side bar.
    pub folder: Option<String>,
    /// Settings for this editor, as in the settings file: `{"theme": "dark"}`.
    pub settings: Map<String, Value>,
    /// `"full"`: the menu bar, side bar, tabs and status bar, as in the app; `"editor"`: the text alone.
    pub chrome: Option<String>,
    /// The text cannot be changed.
    pub read_only: bool,
}

pub struct App {
    ui: Ui,
    ctx: Context,
    listener: js_sys::Function,
    /// The document in front and its revision, the title and the files' version when the page last heard.
    front: Option<(DocId, u64)>,
    title: String,
    files: u64,
    read_only: bool,
}

/// The settings, the session and every other file of the editor live in the page's files.
fn root() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| notebrace_files::dirs::set_root("/notebrace".into()));
}

impl App {
    pub fn new(ctx: &Context, options: Options, listener: js_sys::Function) -> Result<App, String> {
        root();
        Ui::install(ctx);
        // The page zooms; keys for it go to the editor's own text size.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let wake: Arc<dyn Fn() + Send + Sync> = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let mut session = Session::new(wake);
        if options.chrome.as_deref() == Some("editor") {
            for name in ["menu_bar", "side_bar", "tab_bar", "status_bar"] {
                session.set_for_window(name, json!(false));
            }
        } else if let Some(other) = options.chrome.as_deref().filter(|c| *c != "full") {
            return Err(format!("chrome is \"full\" or \"editor\", not \"{other}\""));
        }
        for (name, value) in options.settings {
            session.set_for_window(&name, value);
        }
        if let Some(folder) = &options.folder {
            session.open_folder(Path::new(folder), false)?;
        }
        if let Some(path) = &options.path {
            session.open_file(Path::new(path), false)?;
        } else if options.value.is_some() || options.folder.is_none() {
            let text = options.value.as_deref().unwrap_or_default();
            let name = options.name.as_deref().unwrap_or("Untitled");
            let lang = registry().detect(options.name.as_deref().map(Path::new), text.lines().next().unwrap_or_default());
            session.show_text(name, text, lang, false);
        }
        let mut ui = Ui::new(session);
        // There is no menu bar of the system: it is in the canvas, when the settings show it.
        ui.in_window_menu = true;
        if let Some(language) = &options.language {
            language_of_front(&mut ui.session, language)?;
        }
        let mut app =
            App { ui, ctx: ctx.clone(), listener, front: None, title: String::new(), files: shared().version(), read_only: options.read_only };
        app.keep_read_only();
        app.front = app.front_now();
        Ok(app)
    }

    pub fn value(&self) -> String {
        let session = &self.ui.session;
        session.active_view().and_then(|v| session.doc_of(v)).map(|d| d.buffer.text().to_string()).unwrap_or_default()
    }

    /// Replaces the text in front, as one step that undo takes back.
    pub fn set_value(&mut self, text: &str) -> Result<(), String> {
        let end = self.value().len();
        self.run("text.replaceRange", &json!({"start": 0, "end": end, "text": text})).map(drop)
    }

    pub fn language(&self) -> String {
        let session = &self.ui.session;
        session.active_view().and_then(|v| session.doc_of(v)).map(|d| d.language().key.clone()).unwrap_or_default()
    }

    pub fn run(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        let done = self.ui.session.run(command, params).map_err(|e| e.to_string());
        self.ctx.request_repaint();
        done
    }

    pub fn set_settings(&mut self, settings: Map<String, Value>) {
        for (name, value) in settings {
            self.ui.session.set_for_window(&name, value);
        }
        self.ctx.request_repaint();
    }

    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        self.ui.session.open_file(path, false)?;
        self.keep_read_only();
        self.ctx.request_repaint();
        Ok(())
    }

    pub fn open_folder(&mut self, path: &Path, add: bool) -> Result<(), String> {
        self.ui.session.open_folder(path, add)?;
        self.ctx.request_repaint();
        Ok(())
    }

    pub fn save_as(&mut self, path: &Path) -> Result<(), String> {
        let view = self.ui.session.active_view().ok_or("no file is open")?;
        self.ui.session.save_to(view, path, true)?;
        self.ui.say(format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()), false);
        self.ctx.request_repaint();
        Ok(())
    }

    pub fn focus(&mut self) {
        self.ui.session.ask(Request::FocusEditor);
        self.ctx.request_repaint();
    }

    fn front_now(&self) -> Option<(DocId, u64)> {
        let session = &self.ui.session;
        session.active_view().and_then(|v| session.doc_of(v)).map(|d| (d.id, d.buffer.rev()))
    }

    /// An editor that only shows keeps every text it opens as it is.
    fn keep_read_only(&mut self) {
        if !self.read_only {
            return;
        }
        let session = &mut self.ui.session;
        if let Some(doc) = session.active_view().and_then(|v| session.doc_of_mut(v)) {
            doc.read_only = true;
        }
    }

    /// Answers what only a host can, and tells the page what happened in this frame.
    fn serve(&mut self) {
        let mut events = Vec::new();
        for request in self.ui.host_requests() {
            let event = match request {
                Request::SetClipboard(text) => {
                    self.ctx.copy_text(text);
                    continue;
                }
                Request::OpenFiles => json!({"type": "open-files"}),
                Request::OpenFolder { add } => json!({"type": "open-folder", "add": add}),
                Request::SaveAs(view) => {
                    let doc = self.ui.session.doc_of(view);
                    let path = doc.and_then(|d| d.path.clone());
                    let name = doc.map(|d| d.title()).unwrap_or_default();
                    json!({"type": "save-as", "path": path, "name": name})
                }
                Request::FullScreen => json!({"type": "full-screen"}),
                Request::Reveal(path) => json!({"type": "reveal", "path": path}),
                Request::NewWindow | Request::TabToNewWindow(_) => {
                    self.ui.say("A web page has one window for an editor", true);
                    continue;
                }
                Request::CloseWindow | Request::Quit => json!({"type": "close"}),
                Request::SaveProjectAs | Request::OpenProject => {
                    self.ui.say("Projects are not kept in a web page: open a folder instead", true);
                    continue;
                }
                // The rest the editor answers itself.
                _ => continue,
            };
            events.push(event);
        }
        self.keep_read_only();
        let front = self.front_now();
        if front != self.front {
            let same_doc = front.map(|f| f.0) == self.front.map(|f| f.0);
            events.push(if same_doc { json!({"type": "change"}) } else { self.tab_event() });
            self.front = front;
        }
        let title = self.ui.session.title();
        if title != self.title {
            events.push(json!({"type": "title", "title": title}));
            self.title = title;
        }
        let files = shared();
        if files.has_changes() && files.version() != self.files {
            self.files = files.version();
            events.push(json!({"type": "files"}));
        }
        drop(files);
        if !events.is_empty() {
            self.tell(Value::Array(events));
        }
    }

    fn tab_event(&self) -> Value {
        let session = &self.ui.session;
        let doc = session.active_view().and_then(|v| session.doc_of(v));
        json!({
            "type": "tab",
            "path": doc.and_then(|d| d.path.clone()),
            "name": doc.map(|d| d.title()),
            "language": doc.map(|d| d.language().key.clone()),
        })
    }

    /// The page hears after this frame, so that it can ask the editor for more.
    fn tell(&self, events: Value) {
        let listener = self.listener.clone();
        let events = JsValue::from_str(&events.to_string());
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = listener.call1(&JsValue::NULL, &events) {
                log::warn!("the page's listener failed: {e:?}");
            }
        });
    }
}

fn language_of_front(session: &mut Session, language: &str) -> Result<(), String> {
    registry().by_key(language).ok_or_else(|| format!("no language has the key \"{language}\""))?;
    session.run("view.language", &json!({"language": language})).map(drop).map_err(|e| e.to_string())
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.ui.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let all = ui.ctx().content_rect();
        ui.painter().rect_filled(all, 0.0, self.ui.ground());
        self.ui.show(ui);
        self.serve();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.ui.ground().to_normalized_gamma_f32()
    }

    /// How [`crate::WebEditor`] reaches the editor inside the runner.
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(&mut *self)
    }
}

/// Lays out `text` as Beautify does in the editor, without one. `language` is a key or a file name.
pub fn format(text: &str, language: &str, settings: Map<String, Value>) -> Result<String, String> {
    root();
    let mut session = Session::new(Arc::new(|| {}));
    for (name, value) in settings {
        session.set_for_window(&name, value);
    }
    let lang = registry().by_key(language).unwrap_or_else(|| registry().detect(Some(Path::new(language)), text.lines().next().unwrap_or_default()));
    let view = session.show_text("Untitled", text, lang, false);
    session.beautify(view, false).map_err(|e| e.to_string())?;
    // A long text is laid out "in the background", which here is at once: it waits to be picked up.
    session.tick();
    let failed = session.requests.iter().find_map(|r| match r {
        Request::Message { text, bad: true } => Some(text.clone()),
        _ => None,
    });
    if let Some(why) = failed {
        return Err(why);
    }
    Ok(session.doc_of(view).map(|d| d.buffer.text().to_string()).unwrap_or_default())
}
