use std::path::{Path, PathBuf};

use notebrace_config::keys::{self, KeyScheme};
use notebrace_config::settings;
use notebrace_syntax::LangId;
use notebrace_text::{Edit, EditKind, Selections};
use serde_json::{Value, json};

use super::{OK, here};
use crate::request::{AfterClose, PaletteKind, Request};
use crate::session::After;
use crate::{CmdError, CmdResult, CommandSpec, Session, p, prefs};

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    vec![
        app("settings.open", "Settings…", "Settings", |s, a| {
            s.open_settings(p::str(a, "page"), p::str(a, "find")).map_err(CmdError::Params).and(OK)
        })
        .params(r#"{"page": "look", "find": "what to look for"}"#),
        app("settings.text", "Settings as Text…", "Settings", |s, _| {
            let mine = "// Your settings. They win over the defaults on the left.\n{\n\t\n}\n";
            beside_defaults(s, "Default settings", settings::DEFAULT_TEXT, &prefs::settings_file(), mine)
        }),
        app("settings.keys", "Keys…", "Settings", |s, _| {
            let mine = "// Your key bindings. They win over the defaults on the left.\n[\n\t\n]\n";
            let platform = s.prefs.platform;
            let defaults = keys::default_text(s.prefs.key_scheme, platform);
            beside_defaults(s, "Default key bindings", &defaults, &prefs::keys_file(platform), mine)
        }),
        app("settings.keyScheme", "Key Scheme…", "Settings", |s, a| {
            let Some(word) = p::str(a, "scheme") else {
                s.show_palette(PaletteKind::KeyScheme);
                return OK;
            };
            let scheme = KeyScheme::ALL.iter().find(|k| k.word() == word);
            let scheme = scheme.ok_or_else(|| CmdError::Params(format!("there is no key scheme `{word}`")))?;
            s.set_for_user("key_scheme", &json!(word)).map_err(CmdError::Failed)?;
            s.say(format!("Key scheme: {}. Help > List of Keys shows what every key does.", scheme.title()));
            OK
        })
        .params(r#"{"scheme": "a word of the setting key_scheme"}"#),
        app("settings.language", "Settings for This Language…", "Settings", |s, _| {
            let lang = here(s)?.2.lang();
            let mine = format!("// Settings for {} only.\n{{\n\t\n}}\n", notebrace_syntax::registry().get(lang).name);
            beside_defaults(s, "Default settings", settings::DEFAULT_TEXT, &prefs::language_file(lang), &mine)
        })
        .when(crate::needs_view),
        app("settings.set", "Change a Setting", "Settings", |s, a| {
            let name = p::req_str(a, "name")?;
            if notebrace_config::Settings::default().get(name).is_none() {
                return Err(CmdError::Params(format!("there is no setting `{name}`")));
            }
            let value = a.get("value").cloned().ok_or_else(|| CmdError::Params("`value` is required".into()))?;
            if let Some(wrong) = notebrace_config::Settings::from_layers(&[&json!({name: value.clone()})]).1.into_iter().next() {
                return Err(CmdError::Params(wrong));
            }
            if p::flag(a, "window") {
                s.set_for_window(name, value);
                return OK;
            }
            s.set_for_user(name, &value).map_err(CmdError::Failed).and(OK)
        })
        .params(r#"{"name": "text_size", "value": 14, "window": bool}"#)
        .hidden(),
        app("settings.reset", "Set Back to the Default", "Settings", |s, a| {
            let name = p::req_str(a, "name")?;
            if !notebrace_config::Settings::NAMES.contains(&name) {
                return Err(CmdError::Params(format!("there is no setting `{name}`")));
            }
            s.reset_for_user(name).map_err(CmdError::Failed).and(OK)
        })
        .params(r#"{"name": "text_size"}"#)
        .hidden(),
        app("settings.switch", "Switch a Setting", "Settings", |s, a| {
            let name = p::req_str(a, "name")?;
            let Some(Value::Bool(on)) = s.settings().get(name) else {
                return Err(CmdError::Params(format!("there is no setting `{name}` that is on or off")));
            };
            s.set_for_window(name, json!(!on));
            OK
        })
        .params(r#"{"name": "line_numbers"}"#)
        .hidden(),
        app("settings.palette", "Own Entries in the Command List…", "Settings", |s, _| {
            let mine = "// Your own entries for the list of commands.\n[\n\t// {\"title\": \"Wide Tabs\", \"run\": \"view.indentation\", \"with\": {\"width\": 8}}\n]\n";
            super::tools::user_file(s, "", "palette.json", mine)
        }),
        app("spelling.add", "Add Word to Dictionary", "Tools", |s, a| {
            let word = p::req_str(a, "word")?.to_owned();
            let window = p::flag(a, "window");
            let name = if window { "spelling_passes" } else { "spelling_additions" };
            let mut words = if window { s.settings().spelling_passes.clone() } else { s.settings().spelling_additions.clone() };
            if !words.contains(&word) {
                words.push(word);
            }
            if window {
                s.set_for_window(name, json!(words));
                return OK;
            }
            s.set_for_user(name, &json!(words)).map_err(CmdError::Failed).and(OK)
        })
        .params(r#"{"word": "…", "window": only until this window closes}"#)
        .hidden(),
        app("settings.folder", "Open Settings Folder", "Settings", |s, _| {
            let dir = notebrace_files::dirs::user();
            std::fs::create_dir_all(&dir).map_err(CmdError::failed)?;
            s.ask(Request::Reveal(dir));
            OK
        }),
        app("settings.reload", "Read Settings Again", "Settings", |s, _| {
            s.reload_prefs();
            OK
        })
        .hidden(),
        // The project.
        app("project.open", "Open Project File…", "Project", |s, a| match p::str(a, "path") {
            Some(path) => s.open_project(Path::new(path)).map_err(CmdError::Failed).and(OK),
            None => {
                s.ask(Request::OpenProject);
                OK
            }
        })
        .params(r#"{"path": "/….notebrace-project"}"#),
        app("project.switch", "Recent Projects and Folders…", "Project", |s, _| {
            s.show_palette(PaletteKind::Recent);
            OK
        }),
        app("project.save", "Save as Project File…", "Project", |s, a| match p::str(a, "path") {
            Some(path) => {
                let mut path = PathBuf::from(path);
                if path.extension().is_none() {
                    path.set_extension(crate::project::EXTENSION);
                }
                s.project.save(&path).map_err(CmdError::Failed)?;
                s.recent_folders.retain(|p| *p != path);
                s.recent_folders.insert(0, path);
                s.bg.names_changed();
                OK
            }
            None => {
                s.ask(Request::SaveProjectAs);
                OK
            }
        })
        .params(r#"{"path": "/…"}"#),
        app("project.close", "Close Project", "Project", |s, _| {
            s.project = Default::default();
            s.folders_changed();
            OK
        })
        .when(|s| s.project.folders.is_empty().then_some("no folder is open")),
        app("project.edit", "Change Project File", "Project", |s, _| {
            let file = s.project.file.clone().ok_or_else(|| CmdError::Disabled("save the project first".into()))?;
            s.open_file(&file, false).map_err(CmdError::Failed).and(OK)
        })
        .when(|s| s.project.file.is_none().then_some("the project is not saved in a file")),
        app("project.addFolder", "Add Folder…", "Project", |s, a| match p::str(a, "path") {
            Some(path) => s.open_folder(Path::new(path), true).map_err(CmdError::Failed).and(OK),
            None => {
                s.ask(Request::OpenFolder { add: true });
                OK
            }
        })
        .params(r#"{"path": "/…"}"#),
        app("project.removeFolder", "Take Folder Out", "Project", |s, a| {
            let path = PathBuf::from(p::req_str(a, "path")?);
            s.project.folders.retain(|f| f.path != path);
            s.folders_changed();
            s.project.save_again().map_err(CmdError::Failed).and(OK)
        })
        .params(r#"{"path": "/…"}"#)
        .hidden(),
        app("project.removeFolders", "Take All Folders Out", "Project", |s, _| {
            s.project.folders.clear();
            s.folders_changed();
            s.project.save_again().map_err(CmdError::Failed).and(OK)
        })
        .when(|s| s.project.folders.is_empty().then_some("no folder is open")),
        app("project.refresh", "Read Folders Again", "Project", |s, _| {
            s.folders_changed();
            OK
        }),
        // The app.
        app("app.about", "About NoteBrace", "App", |s, _| {
            s.ask(Request::About);
            OK
        }),
        app("app.help", "NoteBrace Help", "Help", |s, _| {
            let text = crate::menu::help_page(s);
            let lang = notebrace_syntax::registry().by_key("markdown").unwrap_or(LangId::PLAIN);
            s.show_text("NoteBrace Help", &text, lang, true);
            OK
        }),
        app("app.keyList", "List of Keys", "Help", |s, _| {
            let text = crate::menu::key_list(s);
            let lang = notebrace_syntax::registry().by_key("markdown").unwrap_or(LangId::PLAIN);
            s.show_text("Keys", &text, lang, true);
            OK
        }),
        app("app.quit", "Quit NoteBrace", "App", |s, _| {
            let risk = s.at_risk();
            if risk.is_empty() {
                s.ask(Request::Quit);
            } else {
                s.close(&risk, false, AfterClose::Quit);
            }
            OK
        }),
    ]
}

/// Shows defaults, read only, beside the user's own file, which is made when it is missing.
fn beside_defaults(s: &mut Session, name: &str, defaults: &str, mine: &Path, start: &str) -> CmdResult {
    let lang = notebrace_syntax::registry().by_key("json").unwrap_or(LangId::PLAIN);
    notebrace_files::fs::create_dir_all(mine.parent().unwrap_or(mine)).map_err(CmdError::failed)?;
    let left = s.show_text(name, defaults, lang, true);
    let right = s.open_file(mine, false).map_err(CmdError::Failed)?;
    if s.doc_of(right).is_some_and(|d| d.buffer.is_empty()) {
        let caret = start.find("\t\n").map_or(0, |i| i + 1);
        s.edit(right, vec![Edit::insert(0, start)], After::To(Selections::caret(caret)), EditKind::Other);
    }
    s.show_beside(left, right);
    s.ask(Request::FocusEditor);
    Ok(json!({"view": right.0}))
}
