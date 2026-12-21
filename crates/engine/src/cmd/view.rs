use notebrace_config::settings::{VisibleBlanks, WrapLines};
use notebrace_files::Encoding;
use serde_json::{Value, json};

use super::{OK, here};
use crate::layout::Layout;
use crate::request::{PaletteKind, Panel, Request};
use crate::{CmdError, CmdResult, CommandSpec, Session, needs_view, p};

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    /// A View menu item that flips a setting for this window.
    macro_rules! flip {
        ($id:literal, $label:literal, $setting:ident) => {
            app($id, $label, "View", |s, _| {
                let on = !s.settings().$setting;
                s.set_for_window(stringify!($setting), json!(on));
                Ok(json!(on))
            })
        };
    }
    vec![
        flip!("view.sideBar", "Side Bar", side_bar),
        flip!("view.minimap", "Minimap", minimap),
        flip!("view.tabs", "Tabs", tab_bar),
        flip!("view.statusBar", "Status Bar", status_bar),
        flip!("view.menuBar", "Menu Bar", menu_bar),
        flip!("view.lineNumbers", "Line Numbers", line_numbers),
        flip!("view.spellCheck", "Spell Check", check_spelling),
        flip!("view.longValues", "Shorten Long Values", shorten_long_values),
        app("view.hideSecrets", "Hide Secrets", "View", |s, a| {
            let on = p::bool(a, "on").unwrap_or(!s.hides_secrets(s.settings()));
            // For every window, and the next time, too: whoever shares the screen counts on it.
            s.run("settings.set", &json!({"name": "hide_secrets", "value": on}))?;
            Ok(json!(on))
        })
        .params(r#"{"on": bool}"#),
        app("view.blanks", "White Space", "View", |s, _| {
            let next = if s.settings().visible_blanks == VisibleBlanks::Always { "selected" } else { "always" };
            s.set_for_window("visible_blanks", json!(next));
            OK
        }),
        app("view.indentGuides", "Indent Lines", "View", |s, _| {
            let next = if s.settings().indent_lines.is_empty() { json!(["every", "current"]) } else { json!([]) };
            s.set_for_window("indent_lines", next);
            OK
        }),
        app("view.guides", "Column Guides", "View", |s, a| {
            let columns = a.get("columns").cloned().unwrap_or_else(|| if s.settings().column_guides.is_empty() { json!([80]) } else { json!([]) });
            s.set_for_window("column_guides", columns);
            OK
        })
        .params(r#"{"columns": [80, 120]} or nothing to switch"#),
        app("view.wrap", "Wrap Lines", "View", |s, a| {
            let id = s.current_id()?;
            let on = p::bool(a, "on").unwrap_or_else(|| s.wrap_columns(id).is_none());
            let (view, doc) = s.current_mut()?;
            // Following the settings again when that is what they say.
            let set = match doc.settings.wrap_lines {
                WrapLines::On => Some(true),
                WrapLines::Off => Some(false),
                WrapLines::Auto => None,
            };
            view.wrap = (set != Some(on)).then_some(on);
            view.scroll_x = 0.0;
            view.reveal = Some(crate::view::Reveal::Nearest);
            Ok(json!(on))
        })
        .params(r#"{"on": bool}"#)
        .when(needs_view),
        app("view.overwrite", "Type Over Text", "Edit", |s, _| {
            let (view, _) = s.current_mut()?;
            view.overwrite = !view.overwrite;
            OK
        })
        .when(needs_view),
        app("view.revealInSideBar", "Show in Side Bar", "View", |s, _| {
            let path = s.current()?.1.path.clone().ok_or_else(|| CmdError::Disabled("this text has no file yet".into()))?;
            if !s.settings().side_bar {
                s.set_for_window("side_bar", json!(true));
            }
            let root = s.project.folders.iter().map(|f| f.path.clone()).find(|f| path.starts_with(f));
            let root = root.ok_or_else(|| CmdError::Disabled("the file is in none of the open folders".into()))?;
            s.open_folders.extend(path.ancestors().skip(1).take_while(|a| a.starts_with(&root)).map(std::path::Path::to_path_buf));
            s.ask(Request::RevealInSideBar(path));
            OK
        })
        .when(needs_view),
        app("view.focusSideBar", "Focus on Side Bar", "View", |s, _| {
            if !s.settings().side_bar {
                s.set_for_window("side_bar", json!(true));
            }
            s.ask(Request::FocusSideBar);
            OK
        }),
        app("view.fullScreen", "Full Screen", "View", |s, _| {
            s.ask(Request::FullScreen);
            OK
        }),
        app("view.focusMode", "Focus Mode", "View", |s, _| {
            s.focus_mode = !s.focus_mode;
            s.ask(Request::FullScreen);
            OK
        }),
        app("view.panel", "Output Panel", "View", |s, a| {
            let panel = Panel::by_name(p::str(a, "panel").unwrap_or("output")).ok_or_else(|| CmdError::Params("there is no such panel".into()))?;
            if s.panel == Some(panel) {
                s.close_panel();
            } else {
                s.output_view();
                s.open_panel(panel);
            }
            OK
        })
        .params(r#"{"panel": "output|find|replace|files"}"#),
        app("view.closePanel", "Close Panel", "View", |s, _| {
            s.cancel_panel();
            OK
        })
        .hidden(),
        CommandSpec {
            recorded: false,
            ..CommandSpec::motion("view.scrollLines", "Scroll", "View", |s, a| {
                let by = p::f64(a, "amount").unwrap_or(1.0);
                let id = s.current_id()?;
                s.sync_view(id);
                let (view, doc) = s.current_mut()?;
                view.scroll_row = (view.scroll_row - by).clamp(0.0, view.max_scroll(doc.settings.scroll_beyond_end));
                OK
            })
        }
        .params(r#"{"amount": lines up}"#)
        .hidden(),
        app("view.fontLarger", "Larger Text", "View", |s, _| font(s, 1.0)),
        app("view.fontSmaller", "Smaller Text", "View", |s, _| font(s, -1.0)),
        app("view.fontReset", "Normal Text Size", "View", |s, _| {
            s.prefs.window.remove("text_size");
            s.apply_prefs();
            OK
        }),
        // What the status bar shows about the text.
        app("view.language", "Choose Language…", "View", |s, a| {
            let Some(name) = p::str(a, "language") else {
                s.show_palette(PaletteKind::Language);
                return OK;
            };
            let lang = notebrace_syntax::registry().by_name(name).ok_or_else(|| CmdError::Params(format!("there is no language `{name}`")))?;
            let settings = s.prefs.for_language(lang, &s.project);
            let (_, doc) = s.current_mut()?;
            doc.settings = settings;
            doc.lang_chosen = true;
            doc.set_lang(lang);
            OK
        })
        .params(r#"{"language": "rust"}"#)
        .when(needs_view),
        app("view.languageForEnding", "Always Use This Language for Files of This Kind", "View", |s, a| {
            let (_, _, doc) = here(s)?;
            let ending = p::str(a, "extension").map(str::to_owned).or_else(|| ending(doc)).ok_or_else(|| CmdError::Disabled(NO_ENDING.into()))?;
            let language = match p::str(a, "language") {
                Some(name) => notebrace_syntax::registry().by_name(name).ok_or_else(|| CmdError::Params(format!("there is no language `{name}`")))?,
                None => doc.lang(),
            };
            let language = notebrace_syntax::registry().get(language);
            let mut all = s.settings().language_by_ending.clone();
            all.retain(|k, _| !k.trim_start_matches(['*', '.']).eq_ignore_ascii_case(&ending));
            all.insert(ending.clone(), language.key.clone());
            // From now on that decides, also for the one in front.
            s.current_mut()?.1.lang_chosen = false;
            s.set_for_user("language_by_ending", &json!(all)).map_err(CmdError::Failed)?;
            s.say(format!("Files that end in .{ending} open as {}", language.name));
            OK
        })
        .params(r#"{"extension": "tpl", "language": "html"} or nothing for the file in front"#)
        .when(|s| s.current().map_or(Some("no file is open"), |(_, d)| ending(d).is_none().then_some(NO_ENDING))),
        app("view.encoding", "Save with Encoding…", "File", |s, a| {
            let Some(name) = p::str(a, "encoding") else {
                s.show_palette(PaletteKind::Encoding { save: true });
                return OK;
            };
            let encoding = Encoding::by_name(name).ok_or_else(|| CmdError::Params(format!("there is no encoding `{name}`")))?;
            let (id, _, _) = here(s)?;
            let (_, doc) = s.current_mut()?;
            if doc.encoding != encoding {
                let old = std::mem::replace(&mut doc.encoding, encoding);
                doc.history.forget_saved();
                if doc.path.is_some()
                    && let Err(e) = s.save(id, false)
                {
                    // What cannot be written keeps the encoding that could.
                    s.current_mut()?.1.encoding = old;
                    return Err(CmdError::Failed(e));
                }
            }
            OK
        })
        .params(r#"{"encoding": "UTF-8"}"#)
        .when(needs_view),
        app("view.lineEnding", "Line Endings", "View", |s, a| super::file::set_line_ending(s, p::req_str(a, "to")?))
            .params(r#"{"to": "unix|windows|mac"}"#)
            .hidden(),
        app("view.indentation", "Indentation", "View", |s, a| {
            if p::flag(a, "detect") {
                let (_, doc) = s.current_mut()?;
                doc.indent_chosen = false;
                doc.find_indent();
                let label = doc.indent.label();
                s.say(label);
                return OK;
            }
            let (_, doc) = s.current_mut()?;
            if let Some(width) = p::usize(a, "width") {
                doc.indent.width = width.clamp(1, 16);
            }
            doc.indent_chosen = true;
            let tabs = p::bool(a, "tabs").unwrap_or(doc.indent.tabs);
            doc.indent.tabs = tabs;
            if p::flag(a, "convert") {
                return s.run(if tabs { "text.spacesToTabs" } else { "text.tabsToSpaces" }, &json!({}));
            }
            OK
        })
        .params(r#"{"tabs": bool, "width": 1 to 16, "convert": bool, "detect": bool}"#)
        .hidden()
        .when(needs_view),
        app("view.theme", "Colours…", "Settings", |s, a| {
            let Some(id) = p::str(a, "id") else {
                s.show_palette(PaletteKind::Theme);
                return OK;
            };
            let name = match s.prefs.scheme_called(id) {
                Some(scheme) => scheme.name.clone(),
                None if id == "auto" => id.to_owned(),
                None => return Err(CmdError::Params(format!("there is no colour scheme `{id}`"))),
            };
            if p::flag(a, "preview") {
                s.set_for_window("theme", json!(name));
                return OK;
            }
            s.set_for_user("theme", &json!(name)).map_err(CmdError::Failed)?;
            if s.settings().theme != name {
                s.say(format!("{name} is chosen, but this project has a colour scheme of its own"));
            }
            OK
        })
        .params(r#"{"id": "clay-dark", "preview": bool}"#),
        // Groups.
        app("view.panes", "Panes", "Panes", |s, a| {
            let layout = a.get("panes").and_then(Value::as_str).and_then(Layout::named);
            s.set_layout(layout.ok_or_else(|| CmdError::Params("there is no such arrangement of panes".into()))?);
            OK
        })
        .params(r#"{"panes": "one|two-beside|two-stacked|three-beside|three-stacked|two-by-two|four-beside"}"#)
        .hidden(),
        app("pane.focus", "Go to Pane", "Panes", |s, a| {
            let i = p::req_usize(a, "index")?;
            focus(s, i)
        })
        .params(r#"{"index": 0 to 8}"#)
        .hidden(),
        app("pane.focusNext", "Go to Next Pane", "Panes", |s, a| {
            let i = beside(s, p::flag(a, "forward"));
            focus(s, i)
        })
        .params(r#"{"forward": bool}"#)
        .hidden(),
        app("pane.moveTab", "Move Tab to Pane", "Panes", |s, a| {
            let i = p::req_usize(a, "index")?;
            send(s, i)
        })
        .params(r#"{"index": 0 to 8}"#)
        .hidden()
        .when(needs_view),
        app("pane.moveTabNext", "Move Tab to Next Pane", "Panes", |s, a| {
            let i = beside(s, p::flag(a, "forward"));
            send(s, i)
        })
        .params(r#"{"forward": bool}"#)
        .hidden()
        .when(needs_view),
        app("pane.new", "New Pane", "Panes", |s, a| {
            let n = s.groups.len();
            if n >= MOST_GROUPS {
                return Err(CmdError::Disabled("nine panes are the most there can be".into()));
            }
            s.set_layout(Layout::with_groups(n + 1));
            if p::flag(a, "moveTab") { send(s, n) } else { focus(s, n) }
        })
        .params(r#"{"moveTab": bool}"#),
        app("pane.close", "Close Pane", "Panes", |s, _| {
            let (n, at) = (s.groups.len(), s.focused);
            let gone = s.groups.remove(at);
            s.focused = at.saturating_sub(1);
            s.set_layout(Layout::with_groups(n - 1));
            let Some(g) = s.groups.get_mut(s.focused) else { return OK };
            g.tabs.extend(&gone.tabs);
            if let Some(v) = gone.active {
                g.activate(v);
            }
            OK
        })
        .when(|s| (s.groups.len() < 2).then_some("there is only one pane")),
    ]
}

const NO_ENDING: &str = "this file's name has no ending";

/// What the name of a document's file ends in, without the dot.
pub(crate) fn ending(doc: &crate::Document) -> Option<String> {
    let name = doc.path.as_ref()?.file_name()?.to_string_lossy().to_lowercase();
    name.rsplit_once('.').map(|(_, e)| e.to_owned()).filter(|e| !e.is_empty())
}

/// As many as there are digits to go to them with.
const MOST_GROUPS: usize = 9;

fn font(s: &mut Session, by: f32) -> CmdResult {
    let size = (s.settings().text_size + by).clamp(6.0, 72.0);
    s.set_for_window("text_size", json!(size));
    OK
}

fn beside(s: &Session, forward: bool) -> usize {
    let n = s.groups.len();
    (s.focused + if forward { 1 } else { n - 1 }) % n.max(1)
}

fn focus(s: &mut Session, i: usize) -> CmdResult {
    let Some(active) = s.groups.get(i).map(|g| g.active) else { return OK };
    s.completion = None;
    s.focused = i;
    if let Some(v) = active {
        s.activate(v);
    }
    s.ask(Request::FocusEditor);
    OK
}

fn send(s: &mut Session, i: usize) -> CmdResult {
    let id = s.current_id()?;
    super::file::move_tab(s, id, i, None);
    OK
}
