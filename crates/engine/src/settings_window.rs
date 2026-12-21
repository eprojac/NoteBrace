//! The settings window: what is open in it, and who says what about a setting. The front end draws
//! it, `notebrace_config::pages` lists what is in it.

use notebrace_config::pages;
use notebrace_text::{Sel, Selections, word_at};
use serde_json::Value;

use crate::document::DocKind;
use crate::prefs::settings_file;
use crate::session::Session;
use crate::view::ViewId;

/// What the samples show. One line is too long for the window, some words come twice, and there are
/// brackets, tabs and blocks to fold; then tags; then secrets and a long number, none of them real.
const SAMPLES: [(&str, &str); 3] =
    [("javascript", include_str!("samples/basket.js")), ("html", include_str!("samples/list.html")), ("ini", include_str!("samples/shop.ini"))];
const TAGS: usize = 1;
const SECRETS: usize = 2;

#[derive(Default)]
pub struct SettingsWindow {
    /// The id of the page that shows.
    pub page: String,
    /// What is looked for.
    pub query: String,
    /// It was asked for just now, so the keyboard goes to the search.
    pub fresh: bool,
    /// Short texts that the settings act on, in the order of `SAMPLES`. They are in no pane.
    samples: Vec<ViewId>,
}

/// Who says what about a setting. The later ones win.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voices {
    /// The user's file.
    pub yours: Option<Value>,
    pub project: Option<Value>,
    /// Changed from a menu, until the window closes.
    pub window: Option<Value>,
    /// Names of the languages that have a value of their own.
    pub languages: Vec<String>,
}

/// Commands that make sense while the window is open. Every other one closes it, because what they
/// do would be behind it.
fn stays(command: &str) -> bool {
    let changes = ["settings.open", "settings.set", "settings.switch", "settings.reset", "settings.reload", "app.about", "app.quit"];
    changes.contains(&command) || command.starts_with("window.") || command.starts_with("view.font")
}

impl SettingsWindow {
    pub fn samples(&self) -> &[ViewId] {
        &self.samples
    }
}

impl Session {
    pub fn open_settings(&mut self, page: Option<&str>, query: Option<&str>) -> Result<(), String> {
        let wanted = page.map(|name| pages::pages().iter().find(|p| p.id == name).ok_or_else(|| format!("there is no page `{name}`"))).transpose()?;
        let mut window = self.settings_window.take().unwrap_or_default();
        if let Some(page) = wanted {
            window.page.clone_from(&page.id);
            window.query.clear();
        }
        if let Some(query) = query {
            query.clone_into(&mut window.query);
        }
        window.fresh = true;
        if window.samples.is_empty() {
            window.samples = SAMPLES.iter().map(|(language, text)| self.sample(language, text)).collect();
        }
        self.file_types.look_again();
        self.palette = None;
        self.completion = None;
        self.settings_window = Some(window);
        Ok(())
    }

    pub fn close_settings(&mut self) {
        let Some(window) = self.settings_window.take() else { return };
        for view in window.samples {
            self.close_view(view);
        }
        self.ask(crate::Request::FocusBack);
    }

    /// Makes room for what `command` does. True when closing was all it was meant to do.
    pub(crate) fn leave_settings_for(&mut self, command: &str) -> bool {
        if self.settings_window.is_none() || stays(command) {
            return false;
        }
        self.close_settings();
        matches!(command, "file.close")
    }

    fn sample(&mut self, language: &str, text: &str) -> ViewId {
        let language = notebrace_syntax::registry().by_key(language).unwrap_or(notebrace_syntax::LangId::PLAIN);
        let doc = self.new_doc(DocKind::File, text, language);
        self.change_doc(doc, |doc| {
            (doc.read_only, doc.name) = (true, Some("Sample".into()));
            doc.find_indent();
        });
        self.lone_view(doc)
    }

    /// The text that shows best what `setting` does, with the caret or the selection where one sees
    /// it.
    pub fn sample_for(&mut self, setting: &str) -> Option<ViewId> {
        let window = self.settings_window.as_ref()?;
        let page = if window.query.is_empty() { &window.page } else { &pages::find(setting)?.0.id };
        let sample = match setting {
            _ if page == "secrets" => SECRETS,
            "mark_tags" => TAGS,
            _ => 0,
        };
        let view = *window.samples.get(sample)?;
        let buffer = &self.doc_of(view)?.buffer;
        let text = buffer.text();
        let at = |part: &str| text.find(part).unwrap_or_default();
        let range = match setting {
            _ if sample == SECRETS => 0..0,
            "mark_tags" => at("<ul") + 2..at("<ul") + 2,
            "mark_same_text" => word_at(buffer, at("sum"), &self.settings().word_breaks),
            "visible_blanks" => at("\t\t\tsum")..at(";\n\t\t}") + 1,
            _ => at("(sum") + 1..at("(sum") + 1,
        };
        self.view_mut(view)?.sels = Selections::one(Sel::new(range.start, range.end));
        Some(view)
    }

    pub fn voices(&self, setting: &str) -> Voices {
        Voices {
            yours: self.prefs.user.get(setting).cloned(),
            project: self.project.settings.get(setting).filter(|value| self.project_wins(setting, value)).cloned(),
            window: self.prefs.window.get(setting).cloned(),
            languages: self.prefs.languages_with(setting),
        }
    }

    /// Takes a setting out of the user's file, and out of this window, so that the default counts
    /// again.
    pub fn reset_for_user(&mut self, name: &str) -> Result<(), String> {
        let path = settings_file();
        if self.prefs.user.get(name).is_some() {
            let text = notebrace_files::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            self.write_settings(&notebrace_config::settings::remove(&text, name)?)?;
        }
        self.prefs.window.remove(name);
        self.reload_prefs();
        Ok(())
    }
}
