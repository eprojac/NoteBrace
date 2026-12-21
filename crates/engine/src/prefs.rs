//! Settings, keys, colours, snippets and build recipes, read from the user folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use notebrace_config::keys::{self, Binding, KeyScheme, Keymap};
use notebrace_config::scheme::{self, Scheme};
use notebrace_config::{Platform, Settings, settings};
use notebrace_files::dirs;
use notebrace_syntax::{LangId, registry};
use notebrace_tools::build::{self, Recipe};
use notebrace_tools::snippet::{self, SnippetDef};
use serde_json::{Map, Value, json};

use crate::project::Project;
use crate::session::Session;

pub struct Prefs {
    pub platform: Platform,
    pub user: Value,
    /// Changes made from menus, for this window only.
    pub window: Map<String, Value>,
    /// The settings of the window: the user's and the project's, without those of a language.
    pub settings: Arc<Settings>,
    pub keymap: Keymap,
    /// The scheme that `keymap` is made of, with the bindings of the user's own file on top.
    pub key_scheme: KeyScheme,
    own_keys: Vec<Binding>,
    pub schemes: Vec<Scheme>,
    pub snippets: Vec<SnippetDef>,
    pub builds: Vec<Recipe>,
    /// Names of the macros kept in files.
    pub macros: Vec<String>,
    /// The user's own entries of the list of commands: `(name, command, args)`.
    pub entries: Vec<(String, String, Value)>,
    /// Settings files of single languages.
    by_language: HashMap<LangId, Value>,
    /// What is wrong in the user's files, in words for the user.
    pub problems: Vec<String>,
    cache: Mutex<HashMap<LangId, Arc<Settings>>>,
}

/// The language of a file: the user's word on what its name ends in, then what the editor knows.
pub(crate) fn language_of(settings: &Settings, path: Option<&Path>, first_line: &str) -> LangId {
    let own = &settings.language_by_ending;
    let name = path.filter(|_| !own.is_empty()).and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase());
    let wanted = |end: &str| own.iter().find(|(k, _)| k.trim_start_matches('*').trim_start_matches('.').eq_ignore_ascii_case(end));
    let found = name.as_deref().and_then(|name| {
        // The longest ending first: "blade.php" before "php".
        let ends = name.char_indices().filter(|(_, c)| *c == '.').map(|(i, _)| &name[i + 1..]);
        std::iter::once(name).chain(ends).find_map(wanted)
    });
    found.and_then(|(_, language)| registry().by_name(language)).unwrap_or_else(|| registry().detect(path, first_line))
}

pub fn settings_file() -> PathBuf {
    dirs::user().join("settings.json")
}

pub fn keys_file(platform: Platform) -> PathBuf {
    dirs::user().join(if platform == Platform::Mac { "keys-mac.json" } else { "keys-windows-linux.json" })
}

pub fn palette_file() -> PathBuf {
    dirs::user().join("palette.json")
}

pub fn language_file(lang: LangId) -> PathBuf {
    dirs::user().join("languages").join(format!("{}.json", registry().get(lang).key))
}

pub fn folder(name: &str) -> PathBuf {
    dirs::user().join(name)
}

/// A settings file's value. A missing file is empty; a broken one is reported and left out.
fn read_value(path: &Path, problems: &mut Vec<String>) -> Value {
    let Ok(text) = notebrace_files::fs::read_to_string(path) else { return Value::Null };
    settings::parse(&text).unwrap_or_else(|e| {
        problems.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
        Value::Null
    })
}

fn user_bindings(platform: Platform, problems: &mut Vec<String>) -> Vec<Binding> {
    let path = keys_file(platform);
    let Ok(text) = notebrace_files::fs::read_to_string(&path) else { return Vec::new() };
    let (bindings, wrong) = keys::parse(&text, platform);
    problems.extend(wrong.into_iter().map(|p| format!("keys: {p}")));
    bindings
}

/// The macros in the user's folder, by name.
fn macros() -> Vec<String> {
    let files = std::fs::read_dir(folder("macros")).into_iter().flatten().flatten().map(|e| e.path());
    let mut names: Vec<String> = files
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// The entries of `palette.json`: `[{"title": "…", "run": "…", "with": {…}, "platform": "…"}]`.
/// Nothing when the file is broken.
fn entries(platform: Platform, problems: &mut Vec<String>) -> Option<Vec<(String, String, Value)>> {
    let Ok(text) = notebrace_files::fs::read_to_string(&palette_file()) else { return Some(Vec::new()) };
    let list = match settings::parse_any(&text) {
        Ok(Some(Value::Array(list))) => list,
        Ok(None) => Vec::new(),
        Ok(Some(_)) => {
            problems.push("palette.json: it must be a list in [ ]".into());
            return None;
        }
        Err(e) => {
            problems.push(format!("palette.json: {e}"));
            return None;
        }
    };
    let here = match platform {
        Platform::Mac => "macOS",
        Platform::Windows => "Windows",
        _ => "Linux",
    };
    let mut out = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        let text = |name: &str| entry.get(name).and_then(Value::as_str).filter(|t| !t.trim().is_empty());
        if text("platform").is_some_and(|p| !p.eq_ignore_ascii_case(here)) {
            continue;
        }
        match (text("title"), text("run")) {
            (Some(title), Some(command)) => {
                let args = entry.get("with").cloned().unwrap_or_else(|| Value::Object(Map::new()));
                out.push((title.to_owned(), command.to_owned(), args));
            }
            _ => problems.push(format!("palette.json: entry {} needs a \"title\" and a \"run\"", i + 1)),
        }
    }
    Some(out)
}

impl Prefs {
    pub fn load() -> Self {
        let platform = Platform::current();
        let mut this = Self {
            platform,
            user: Value::Null,
            window: Map::new(),
            settings: Arc::default(),
            keymap: Keymap::default(),
            key_scheme: KeyScheme::NoteBrace,
            own_keys: Vec::new(),
            schemes: scheme::builtin().to_vec(),
            snippets: snippet::builtin().to_vec(),
            builds: build::builtin().to_vec(),
            macros: Vec::new(),
            entries: Vec::new(),
            by_language: HashMap::new(),
            problems: Vec::new(),
            cache: Mutex::default(),
        };
        this.reload(&Project::default());
        this
    }

    /// Reads every file again. What cannot be read keeps its last good value.
    pub fn reload(&mut self, project: &Project) {
        let mut problems = Vec::new();
        let value = read_value(&settings_file(), &mut problems);
        if problems.is_empty() {
            self.user = value;
        }
        self.own_keys = user_bindings(self.platform, &mut problems);
        self.renew_keys();
        let (schemes, wrong) = scheme::load_dir(&folder("schemes"));
        // One whose file cannot be read just now stays as it was.
        let lost = |s: &&Scheme| !wrong.is_empty() && !scheme::builtin().contains(s) && !schemes.iter().any(|new| new.id == s.id);
        let kept: Vec<Scheme> = self.schemes.iter().filter(lost).cloned().collect();
        problems.extend(wrong);
        let own: Vec<Scheme> = schemes.into_iter().chain(kept).collect();
        let replaced = |b: &&Scheme| own.iter().any(|s| s.name.eq_ignore_ascii_case(&b.name));
        self.schemes = scheme::builtin().iter().filter(|b| !replaced(b)).cloned().chain(own.iter().cloned()).collect();
        let (snippets, wrong) = snippet::load_dir(&folder("snippets"));
        problems.extend(wrong);
        self.snippets = snippets.into_iter().chain(snippet::builtin().iter().cloned()).collect();
        let (builds, wrong) = build::load_dir(&folder("builds"));
        problems.extend(wrong);
        self.builds = builds.into_iter().chain(build::builtin().iter().cloned()).collect();
        self.read_languages(&mut problems);
        self.macros = macros();
        if let Some(entries) = entries(self.platform, &mut problems) {
            self.entries = entries;
        }
        self.problems = problems;
        self.resolve(project);
        self.problems.extend(self.missing_schemes());
        for (from, to) in &self.settings.language_by_ending {
            if registry().by_name(to).is_none() {
                self.problems.push(format!("\"language_by_ending\": there is no language called \"{to}\" for .{from}"));
            }
        }
        for name in self.user.get("language_server_commands").and_then(Value::as_object).into_iter().flatten().map(|(name, _)| name) {
            if registry().by_name(name).is_none() {
                self.problems.push(format!("\"language_server_commands\": there is no language called \"{name}\""));
            }
        }
        if self.settings.check_spelling
            && let Some(problem) = crate::spell::problem(&self.settings.spelling_language)
        {
            self.problems.push(problem);
        }
    }

    /// The settings files of single languages. One that cannot be read keeps its last good values.
    fn read_languages(&mut self, problems: &mut Vec<String>) {
        for language in registry().languages() {
            let path = language_file(language.id);
            if !notebrace_files::fs::exists(&path) {
                self.by_language.remove(&language.id);
                continue;
            }
            let before = problems.len();
            let value = read_value(&path, problems);
            if problems.len() == before {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                problems.extend(Settings::from_layers(&[&value]).1.into_iter().map(|p| format!("{name}: {p}")));
                self.by_language.insert(language.id, value);
            }
        }
    }

    /// What the user, and not a project, says about a setting for texts in this language.
    pub(crate) fn own(&self, setting: &str, lang: LangId) -> Option<&Value> {
        let of_language = || self.by_language.get(&lang).and_then(|values| values.get(setting));
        self.window.get(setting).or_else(of_language).or_else(|| self.user.get(setting))
    }

    /// Names of the languages whose own file has this setting.
    pub(crate) fn languages_with(&self, setting: &str) -> Vec<String> {
        let own = self.by_language.iter().filter(|(_, values)| values.get(setting).is_some());
        let mut names: Vec<String> = own.map(|(id, _)| registry().get(*id).name.clone()).collect();
        names.sort();
        names
    }

    /// The language of a file, by its name and its first line.
    pub fn detect(&self, path: Option<&Path>, first_line: &str) -> LangId {
        language_of(&self.settings, path, first_line)
    }

    /// Puts the layers together again.
    pub fn resolve(&mut self, project: &Project) {
        let (settings, problems) =
            Settings::from_layers(&[&self.user, &Value::Object(project.settings.clone()), &Value::Object(self.window.clone())]);
        self.settings = Arc::new(settings);
        self.problems.extend(problems);
        self.cache = Mutex::default();
        if self.chosen_keys() != self.key_scheme {
            self.renew_keys();
        }
    }

    /// The key scheme the user chose. A project has no say in what their keys do.
    fn chosen_keys(&self) -> KeyScheme {
        Settings::from_layers(&[&self.user, &Value::Object(self.window.clone())]).0.key_scheme
    }

    /// How many bindings the user's own key file has.
    pub fn own_keys(&self) -> usize {
        self.own_keys.len()
    }

    /// Puts the keys of the scheme and the user's own together.
    fn renew_keys(&mut self) {
        self.key_scheme = self.chosen_keys();
        self.keymap = Keymap::new(vec![keys::defaults(self.key_scheme, self.platform).to_vec(), self.own_keys.clone()]);
    }

    /// Settings for a text in this language: its own file beats the user's and the project's, and
    /// between them is how the language is usually indented.
    pub fn for_language(&self, lang: LangId, project: &Project) -> Arc<Settings> {
        let Ok(mut cache) = self.cache.lock() else { return self.settings.clone() };
        cache
            .entry(lang)
            .or_insert_with(|| {
                let own = self.by_language.get(&lang).unwrap_or(&Value::Null);
                // How wide a tab is stays the user's choice.
                let usual = match registry().get(lang).default_indent {
                    Some((true, _)) => json!({"indent_with_spaces": false}),
                    Some((false, width)) => json!({"indent_with_spaces": true, "indent_width": width}),
                    None => Value::Null,
                };
                let layers = [&self.user, &Value::Object(project.settings.clone()), &usual, own, &Value::Object(self.window.clone())];
                Arc::new(Settings::from_layers(&layers).0)
            })
            .clone()
    }

    /// The scheme with this name, or else with this id. One of the user's may have the id of the
    /// built-in one it started from.
    pub fn scheme_called(&self, name: &str) -> Option<&Scheme> {
        let name = name.trim();
        let named = self.schemes.iter().find(|s| s.name.eq_ignore_ascii_case(name));
        named.or_else(|| self.schemes.iter().rev().find(|s| s.id.eq_ignore_ascii_case(name)))
    }

    /// The scheme to draw with. Where the settings name one that is not there, the default one.
    pub fn scheme(&self, system_is_dark: bool) -> &Scheme {
        let usual = || scheme::builtin().iter().find(|s| s.dark == system_is_dark).unwrap_or_else(|| &scheme::builtin()[0]);
        self.scheme_called(self.settings.scheme_name(system_is_dark)).unwrap_or_else(usual)
    }

    /// Says which names of schemes in the settings lead nowhere.
    fn missing_schemes(&self) -> Vec<String> {
        let s = &self.settings;
        let names = [("theme", &s.theme), ("theme_dark", &s.theme_dark), ("theme_light", &s.theme_light)];
        let used = names.into_iter().filter(|(setting, _)| (*setting == "theme") != s.follows_system());
        used.filter(|(_, name)| self.scheme_called(name).is_none())
            .map(|(setting, name)| format!("\"{setting}\": there is no colour scheme called \"{name}\""))
            .collect()
    }

    /// The keys of a command, as menus show them.
    pub fn shortcut(&self, command: &str, args: &Value) -> Option<String> {
        self.keymap.shortcut(command, args).map(|b| Keymap::label(b, self.platform))
    }
}

impl Session {
    /// Reads the user's files again and applies them to everything open.
    pub fn reload_prefs(&mut self) {
        let old = self.prefs.settings.clone();
        self.prefs.reload(&self.project);
        self.take_over(&old);
        if let Some(first) = self.prefs.problems.first().cloned() {
            self.complain(first);
        }
    }

    /// Gives every open text its settings again.
    pub fn apply_prefs(&mut self) {
        let old = self.prefs.settings.clone();
        self.prefs.resolve(&self.project);
        self.take_over(&old);
    }

    /// Does what the settings ask for wherever they differ from what was in force.
    fn take_over(&mut self, old: &Settings) {
        self.follow_key_scheme();
        let new = self.prefs.settings.clone();
        let mut marks = Vec::new();
        for doc in self.docs.values_mut() {
            if new.language_by_ending != old.language_by_ending && !doc.lang_chosen && !doc.binary && doc.path.is_some() {
                let first = doc.buffer.line(0);
                let lang = self.prefs.detect(doc.path.as_deref(), &first);
                if lang != doc.lang() && !doc.is_large() {
                    doc.set_lang(lang);
                }
            }
            let now = self.prefs.for_language(doc.lang(), &self.project);
            let was = std::mem::replace(&mut doc.settings, now);
            let indent = |s: &Settings| (s.indent_width, s.indent_with_spaces, s.indent_from_file);
            if indent(&was) != indent(&doc.settings) || (doc.path.is_none() && doc.buffer.is_empty()) {
                doc.find_indent();
            }
            if was.change_marks != doc.settings.change_marks {
                doc.hunks.clear();
                doc.hunks_rev = None;
                marks.push(doc.id);
            }
        }
        marks.into_iter().for_each(|doc| self.want_baseline(doc));
        let files = |s: &Settings| {
            let lists = [&s.hidden_files, &s.hidden_folders, &s.unsearched_files].map(Clone::clone);
            (lists, s.index_project, s.use_gitignore)
        };
        if files(old) != files(&new) {
            self.folders_changed();
        }
        if old.git_colors != new.git_colors {
            self.bg.show_git(new.git_colors);
        }
        if self.hides_secrets(&new) && !self.secrets.are_followed() {
            // What was looked for before may be one.
            self.find.pattern.clear();
            self.find.replacement.clear();
        }
        self.servers_follow_settings();
        self.ask(crate::Request::SettingsChanged);
    }

    /// Changes a setting in this window only: what the View menu does.
    pub fn set_for_window(&mut self, name: &str, value: Value) {
        self.prefs.window.insert(name.into(), value);
        self.apply_prefs();
    }

    /// Writes a setting to the user's file, keeping its comments.
    pub fn set_for_user(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let path = settings_file();
        let text = notebrace_files::fs::read_to_string(&path).unwrap_or_else(|_| "{\n}\n".into());
        self.write_settings(&settings::set(&text, name, value)?)?;
        self.prefs.window.remove(name);
        self.reload_prefs();
        Ok(())
    }

    pub(crate) fn write_settings(&self, text: &str) -> Result<(), String> {
        notebrace_files::fs::create_dir_all(&dirs::user()).map_err(|e| e.to_string())?;
        let options =
            notebrace_files::SaveOptions { encoding: notebrace_files::Encoding::UTF8, line_ending: notebrace_files::LineEnding::Unix, expect: None };
        notebrace_files::save(&settings_file(), text, &options).map(|_| ()).map_err(|e| e.to_string())
    }
}
