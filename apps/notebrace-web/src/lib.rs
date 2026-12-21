//! NoteBrace in a web page: the editor on a canvas, its files in memory, and what the page can ask of
//! it. `packaging/web/npm` wraps this in the JavaScript API pages use; see `docs/web.md`.
//!
//! Everything here is for wasm32; on other systems the crate is empty.
#![cfg(target_arch = "wasm32")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod app;

use std::cell::RefMut;
use std::path::Path;

use notebrace_files::memory::{Change, shared};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

use app::{App, Options};

fn error(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

fn parse(json: &str) -> Result<Value, JsValue> {
    if json.trim().is_empty() { Ok(json!({})) } else { serde_json::from_str(json).map_err(error) }
}

/// One editor on one canvas. A page can have several; they share the files.
#[wasm_bindgen]
pub struct WebEditor {
    runner: eframe::WebRunner,
}

#[wasm_bindgen]
impl WebEditor {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WebEditor {
        WebEditor { runner: eframe::WebRunner::new() }
    }

    /// Starts the editor on `canvas` with `options`, as JSON (see `Options`). `listener` is called with
    /// a JSON list of what happened, after the frame it happened in.
    pub async fn start(&self, canvas: web_sys::HtmlCanvasElement, options: String, listener: js_sys::Function) -> Result<(), JsValue> {
        let options: Options = serde_json::from_str(&options).map_err(|e| error(format!("options: {e}")))?;
        let web_options = eframe::WebOptions {
            dithering: false,
            // The page goes on scrolling, and keys the editor does not use go to the page.
            should_stop_propagation: Box::new(|_| true),
            ..Default::default()
        };
        let make = move |cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
            Ok(Box::new(App::new(&cc.egui_ctx, options, listener)?))
        };
        self.runner.start(canvas, web_options, Box::new(make)).await
    }

    fn app(&self) -> Result<RefMut<'_, App>, JsValue> {
        self.runner.app_mut::<App>().ok_or_else(|| error("the editor has not started, or has stopped"))
    }

    /// The text in front.
    pub fn value(&self) -> Result<String, JsValue> {
        Ok(self.app()?.value())
    }

    /// Replaces the text in front, as one step that undo takes back.
    pub fn set_value(&self, text: String) -> Result<(), JsValue> {
        self.app()?.set_value(&text).map_err(error)
    }

    /// The language of the text in front, by its key: `rust`, `python`.
    pub fn language(&self) -> Result<String, JsValue> {
        Ok(self.app()?.language())
    }

    /// Runs a command by its id with JSON parameters, as keys and menus do. Answers its JSON result.
    pub fn run(&self, command: String, params: String) -> Result<String, JsValue> {
        let params = parse(&params)?;
        self.app()?.run(&command, &params).map(|v| v.to_string()).map_err(error)
    }

    /// Sets settings for this editor only, from a JSON object: `{"theme": "dark", "minimap": false}`.
    pub fn set_settings(&self, settings: String) -> Result<(), JsValue> {
        let Value::Object(settings) = parse(&settings)? else { return Err(error("settings are a JSON object")) };
        self.app()?.set_settings(settings);
        Ok(())
    }

    /// Opens the file at `path` of the page's files in a tab.
    pub fn open(&self, path: String) -> Result<(), JsValue> {
        self.app()?.open(Path::new(&path)).map_err(error)
    }

    /// Shows the folder at `path` of the page's files in the side bar; with `add`, beside the others.
    pub fn open_folder(&self, path: String, add: bool) -> Result<(), JsValue> {
        self.app()?.open_folder(Path::new(&path), add).map_err(error)
    }

    /// Saves the text in front as the file `path` of the page's files: the answer to `saveAs`.
    pub fn save_as(&self, path: String) -> Result<(), JsValue> {
        self.app()?.save_as(Path::new(&path)).map_err(error)
    }

    /// The editor takes the keyboard.
    pub fn focus(&self) -> Result<(), JsValue> {
        self.app()?.focus();
        Ok(())
    }

    /// Stops the editor and lets go of the canvas.
    pub fn destroy(&self) {
        self.runner.destroy();
    }

    /// The message of an error in the editor's own code that stopped it.
    pub fn crashed(&self) -> Option<String> {
        self.runner.panic_summary().map(|p| p.message())
    }
}

impl Default for WebEditor {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen(
    inline_js = "export function guarded(work) { try { work(); return true; } catch (e) { if (e instanceof RangeError) return false; throw e; } }"
)]
extern "C" {
    /// Runs `work`; false when the browser's stack ran out, which ends only `work`.
    fn guarded(work: &mut dyn FnMut()) -> bool;
}

/// Once for the page, or for a worker, before anything else.
#[wasm_bindgen(start)]
pub fn begin() {
    let _ = eframe::WebLogger::init(log::LevelFilter::Warn);
    // Code nested deeper than the browser's stack takes is a text that cannot be laid out, and the
    // editor goes on.
    let _ = notebrace_engine::tools::transform::code::STACK_GUARD.set(guard);
}

fn guard(work: &mut dyn FnMut()) -> bool {
    guarded(&mut || work())
}

/// The version of NoteBrace.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Puts a file into the page's files, with the folders above it. `modified` is in milliseconds since
/// 1970, as `File.lastModified` gives it. An editor that shows the file reads it again.
#[wasm_bindgen]
pub fn fs_put(path: &str, bytes: &[u8], modified: f64) -> Result<(), JsValue> {
    shared().put(Path::new(path), bytes, modified).map_err(error)
}

/// Puts a folder into the page's files.
#[wasm_bindgen]
pub fn fs_put_folder(path: &str) -> Result<(), JsValue> {
    shared().put_folder(Path::new(path)).map_err(error)
}

/// Takes a file or folder out of the page's files, with everything in it.
#[wasm_bindgen]
pub fn fs_forget(path: &str) {
    shared().forget(Path::new(path));
}

/// The bytes of a file of the page's files.
#[wasm_bindgen]
pub fn fs_read(path: &str) -> Result<Vec<u8>, JsValue> {
    Ok(shared().read(Path::new(path)).map_err(error)?.0.to_vec())
}

/// What is in a folder, as JSON: `[{"name": "src", "folder": true}, …]`.
#[wasm_bindgen]
pub fn fs_list(path: &str) -> Result<String, JsValue> {
    let list = shared().list(Path::new(path)).map_err(error)?;
    Ok(Value::Array(list.into_iter().map(|(name, folder)| json!({"name": name, "folder": folder})).collect()).to_string())
}

/// What the editors wrote, made or deleted since the last call, as JSON, for the page to copy to the
/// real files: `[{"type": "written", "path": "/p/a.rs"}, …]`.
#[wasm_bindgen]
pub fn fs_take_changes() -> String {
    let changes = shared().take_changes();
    let list = changes.into_iter().map(|change| match change {
        Change::Written(path) => json!({"type": "written", "path": path}),
        Change::Folder(path) => json!({"type": "folder", "path": path}),
        Change::Removed(path) => json!({"type": "removed", "path": path}),
    });
    Value::Array(list.collect()).to_string()
}

/// Lays out `text` as Beautify does in the editor, for a page or a worker without one. `language` is a
/// key such as `json` or `rust`, or a file name such as `a.py`; `settings` (JSON) are the editor's
/// settings, such as `{"indent_width": 2}`. Answers the text, or what made it impossible.
#[wasm_bindgen]
pub fn format(text: &str, language: &str, settings: &str) -> Result<String, JsValue> {
    let Value::Object(settings) = parse(settings)? else { return Err(error("settings are a JSON object")) };
    app::format(text, language, settings).map_err(error)
}

/// The languages the editor knows, as JSON: `[{"key": "rust", "name": "Rust"}, …]`.
#[wasm_bindgen]
pub fn languages() -> String {
    let list = notebrace_engine::syntax::registry().languages().iter().map(|l| json!({"key": l.key, "name": l.name}));
    Value::Array(list.collect()).to_string()
}
