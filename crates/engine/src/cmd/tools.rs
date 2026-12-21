use notebrace_config::settings::BuildSaves;
use notebrace_text::{Edit, EditKind, Selections};
use notebrace_tools::{build, diff};
use serde_json::{Value, json};

use super::{OK, here};
use crate::document::DocKind;
use crate::jobs::count;
use crate::request::PaletteKind;
use crate::session::After;
use crate::{CmdError, CmdResult, CommandSpec, Session, ViewId, needs_view, p};

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    vec![
        app("tools.commands", "All Commands…", "Tools", |s, _| {
            s.show_palette(PaletteKind::Commands);
            OK
        }),
        app("tools.build", "Build", "Build", |s, a| run_build(s, p::str(a, "name"), p::str(a, "task")))
            .params(r#"{"name": "Cargo", "task": "Test"}"#),
        app("tools.pickBuild", "Choose and Build…", "Build", |s, _| {
            s.show_palette(PaletteKind::Builds);
            OK
        }),
        app("tools.chooseBuild", "Choose Build", "Build", |s, a| {
            s.build_choice = p::str(a, "name").map(str::to_owned);
            OK
        })
        .params(r#"{"name": "Cargo"} or nothing for automatic"#)
        .hidden(),
        app("tools.stopBuild", "Stop Build", "Build", |s, _| {
            s.bg.build.iter_mut().for_each(|b| b.job.kill());
            OK
        })
        .when(|s| s.bg.build.is_none().then_some("no build is running")),
        app("tools.newSnippet", "New Snippet File", "Tools", |s, _| {
            let text = "{\n\t// The language's key, such as \"rust\"; leave it out for every language.\n\t\"language\": \"\",\n\t\"snippets\": [\n\t\t{\n\t\t\t\"trigger\": \"hello\",\n\t\t\t\"label\": \"A greeting\",\n\t\t\t// $1 is where the caret goes first, $0 where it ends.\n\t\t\t\"body\": \"Hello, ${1:name}!$0\"\n\t\t}\n\t]\n}\n";
            user_file(s, "snippets", "my snippets.json", text)
        }),
        app("tools.newBuild", "New Build File", "Build", |s, _| {
            let text = "{\n\t\"name\": \"My build\",\n\t\"shell\": \"make\",\n\t\"start_in\": \"$folder\",\n\t// Finds file, line, column and message in the output.\n\t\"problem_pattern\": \"^(.+?):(\\\\d+):(?:(\\\\d+):)? ?(.*)$\"\n}\n";
            user_file(s, "builds", "my build.json", text)
        }),
        CommandSpec::motion("tools.countWords", "Count Words", "Tools", |s, _| {
            let (_, view, doc) = here(s)?;
            let text: String = if view.sels.all_empty() {
                doc.buffer.text().to_string()
            } else {
                view.sels.iter().map(|x| doc.buffer.slice(x.range())).collect::<Vec<_>>().join("\n")
            };
            let (words, chars, lines) = (text.split_whitespace().count(), text.chars().count(), text.lines().count());
            s.say([count(words, "word", "words"), count(chars, "character", "characters"), count(lines, "line", "lines")].join(", "));
            Ok(json!({"words": words, "characters": chars, "lines": lines}))
        }),
        CommandSpec::motion("tools.showScope", "Show Kind of Text", "Tools", |s, _| {
            s.highlight_around()?;
            let (_, view, doc) = here(s)?;
            let name = doc.scope_at(view.sels.newest().head).name().to_owned();
            let language = doc.language_at(view.sels.newest().head).name.clone();
            s.say(format!("{language}: {name}"));
            Ok(json!({"language": language, "scope": name}))
        }),
        // Macros.
        app("tools.recordMacro", "Record Macro", "Macros", |s, _| {
            let on = !s.macros.recording;
            s.record_macro(on);
            s.say(if on { "Recording a macro" } else { "Macro recorded" });
            OK
        }),
        CommandSpec {
            recorded: false,
            ..CommandSpec::edit("tools.playMacro", "Play Macro", "Macros", |s, a| {
                let steps = s.macros.steps.clone();
                for _ in 0..p::usize(a, "times").unwrap_or(1).min(10_000) {
                    play(s, &steps)?;
                }
                OK
            })
        }
        .params(r#"{"times": n}"#)
        .when(|s| needs_view(s).or_else(|| s.macros.steps.is_empty().then_some("no macro is recorded"))),
        app("tools.saveMacro", "Save Macro…", "Macros", |s, a| {
            let steps: Vec<Value> = s.macros.steps.iter().map(|(id, args)| json!([id, args])).collect();
            let Some(name) = p::str(a, "name").filter(|n| !n.trim().is_empty()) else {
                s.ask(crate::Request::Prompt {
                    title: "Name of the macro".into(),
                    value: String::new(),
                    command: "tools.saveMacro",
                    param: "name",
                    file: None,
                });
                return OK;
            };
            let file = crate::prefs::folder("macros").join(format!("{}.json", name.replace(['/', '\\', ':'], "-")));
            notebrace_files::store::write(&file, &steps).map_err(CmdError::failed)?;
            s.reload_prefs();
            s.say("Macro saved: it is in the Tools menu and the list of commands now");
            OK
        })
        .params(r#"{"name": "…"}"#)
        .when(|s| s.macros.steps.is_empty().then_some("no macro is recorded")),
        CommandSpec {
            recorded: false,
            ..CommandSpec::edit("macro", "Run Several Commands", "Macros", |s, a| {
                let steps = match (a.get("commands"), p::str(a, "name")) {
                    (Some(list), _) => steps_of(list)?,
                    (None, Some(name)) => {
                        let file = crate::prefs::folder("macros").join(format!("{name}.json"));
                        let text = std::fs::read_to_string(&file).map_err(|_| CmdError::Params(format!("there is no macro `{name}`")))?;
                        // Someone may have written it by hand: it stays as it is, whatever is wrong.
                        let list = crate::config::settings::parse_any(&text).map_err(|e| CmdError::Failed(format!("{name}.json: {e}")))?;
                        steps_of(&list.unwrap_or_default())?
                    }
                    _ => return Err(CmdError::Params("`commands` or `name` is required".into())),
                };
                play(s, &steps)
            })
        }
        .params(r#"{"commands": [["lines.join", {}], …]} or {"name": "saved macro"}"#)
        .hidden(),
        // Differences.
        CommandSpec::motion("diff.toggleHunk", "Show or Hide the Old Text", "Changes", |s, a| {
            fresh_hunks(s)?;
            let at = hunk_here(s, a)?;
            let (view, doc) = s.current_mut()?;
            let start = doc.hunks.get(at).map_or(0, |h| h.new.start);
            if view.open_hunks.contains(&start) {
                view.open_hunks.retain(|h| *h != start);
            } else {
                view.open_hunks.push(start);
            }
            OK
        })
        .params(r#"{"line": n from 0}"#),
        CommandSpec::edit("diff.revertHunk", "Revert Change", "Changes", |s, a| {
            fresh_hunks(s)?;
            let at = hunk_here(s, a)?;
            let (id, _, doc) = here(s)?;
            let Some(hunk) = doc.hunks.get(at) else { return OK };
            let edit: Edit = super::lines::revert_edit(doc, hunk);
            let start = edit.range.start;
            s.edit(id, vec![edit], After::To(Selections::caret(start)), EditKind::Other);
            OK
        })
        .params(r#"{"line": n from 0}"#),
        CommandSpec::motion("diff.showUnsaved", "Show Unsaved Changes", "Changes", |s, _| {
            let (_, _, doc) = here(s)?;
            let (name, place) = (s.title_of(doc), doc.place());
            let text = diff::unified(&doc.saved.text(), &doc.buffer.text(), &format!("{name} (saved)"), &format!("{name} (unsaved)"));
            if text.is_empty() {
                s.say("Nothing is unsaved");
                return OK;
            }
            let lang = notebrace_syntax::registry().by_key("diff").unwrap_or(notebrace_syntax::LangId::PLAIN);
            let view = s.show_text(&format!("Unsaved changes: {name}"), &text, lang, true);
            s.hide_changes(view, place);
            OK
        }),
    ]
}

fn steps_of(list: &Value) -> Result<Vec<(String, Value)>, CmdError> {
    let bad = || CmdError::Params("a macro is a list of [\"command\", {arguments}]".into());
    let one = |v: &Value| match v {
        Value::String(id) => Some((id.clone(), json!({}))),
        Value::Array(pair) => Some((pair.first()?.as_str()?.to_owned(), pair.get(1).cloned().unwrap_or(json!({})))),
        _ => None,
    };
    list.as_array().ok_or_else(bad)?.iter().map(|v| one(v).ok_or_else(bad)).collect()
}

fn play(s: &mut Session, steps: &[(String, Value)]) -> CmdResult {
    for (id, args) in steps {
        if id == "macro" || id.starts_with("tools.playMacro") {
            return Err(CmdError::Params("a macro cannot run macros".into()));
        }
        s.run(id, args)?;
    }
    OK
}

/// Compares the current text now if the comparison in the background has not caught up with it.
pub fn fresh_hunks(s: &mut Session) -> CmdResult {
    let (_, doc) = s.current_mut()?;
    if doc.hunks_rev.is_some_and(|rev| rev != doc.buffer.rev()) {
        doc.hunks = diff::hunks(&doc.baseline_text(), &doc.buffer.text());
        doc.hunks_rev = Some(doc.buffer.rev());
    }
    OK
}

/// The hunk the caret, or the given line, is on.
fn hunk_here(s: &Session, a: &Value) -> Result<usize, CmdError> {
    let (_, view, doc) = here(s)?;
    let line = p::usize(a, "line").unwrap_or_else(|| doc.buffer.line_of(view.sels.newest().head));
    let on = |h: &&diff::Hunk| h.new.contains(&line) || (h.new.is_empty() && (h.new.start == line || h.new.start == line + 1));
    doc.hunks.iter().position(|h| on(&h)).ok_or_else(|| CmdError::Disabled("this line has no change".into()))
}

pub(super) fn user_file(s: &mut Session, folder: &str, name: &str, text: &str) -> CmdResult {
    let dir = crate::prefs::folder(folder);
    std::fs::create_dir_all(&dir).map_err(CmdError::failed)?;
    let path = dir.join(name);
    let new = !path.exists();
    let view = s.open_file(&path, false).map_err(CmdError::Failed)?;
    if new {
        s.edit(view, vec![Edit::insert(0, text)], After::To(Selections::caret(0)), EditKind::Other);
    }
    OK
}

/// The builds that fit the file in front, best first, as `(system, task)`.
pub(crate) fn choices(s: &Session) -> Vec<(build::Recipe, Option<usize>)> {
    let doc = s.current().ok().map(|(_, d)| d).filter(|d| d.kind == DocKind::File);
    let lang = doc.map(|d| d.language().key.clone()).unwrap_or_default();
    let file = doc.and_then(|d| d.path.clone());
    let folder = s.build_variables().get("folder").map(std::path::PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    let mut all = s.project.builds.clone();
    all.extend(s.prefs.builds.iter().cloned());
    let own = s.project.builds.iter().collect::<Vec<_>>();
    let fitting = build::choose(&all, &lang, file.as_deref(), folder.as_deref());
    let mut out = Vec::new();
    for b in own.into_iter().chain(fitting) {
        if out.iter().any(|(o, _): &(build::Recipe, _)| o.name == b.name) {
            continue;
        }
        out.push((b.clone(), None));
        out.extend((0..b.tasks.len()).map(|i| (b.clone(), Some(i))));
    }
    out
}

fn run_build(s: &mut Session, name: Option<&str>, task: Option<&str>) -> CmdResult {
    let choices = choices(s);
    let name = name.map(str::to_owned).or_else(|| s.build_choice.clone());
    let wanted = |(b, v): &&(build::Recipe, Option<usize>)| {
        let task_name = v.and_then(|i| b.tasks.get(i)).map(|v| v.name.as_str());
        name.as_ref().is_none_or(|n| *n == b.name) && task_name == task
    };
    // One picked by hand runs whether it fits or not.
    let all = || s.project.builds.iter().chain(&s.prefs.builds);
    let picked = || {
        let system = all().find(|b| Some(&b.name) == name.as_ref())?;
        let found = task.map(|v| system.tasks.iter().position(|x| x.name == v));
        (found != Some(None)).then(|| (system.clone(), found.flatten()))
    };
    let Some((system, task)) = choices.iter().find(wanted).cloned().or_else(picked) else {
        return Err(CmdError::Disabled("no build fits this file: add one with Build > New Build File".into()));
    };
    let texts: Vec<ViewId> = match s.settings().build_saves_first {
        BuildSaves::None => Vec::new(),
        BuildSaves::File => s.active_view().into_iter().collect(),
        BuildSaves::All => s.dirty_docs().into_iter().filter_map(|d| s.tab_of(d)).collect(),
    };
    for view in texts {
        let Some(doc) = s.doc_of(view).filter(|d| d.is_dirty() && d.path.is_some()) else { continue };
        let name = s.title_of(doc);
        // With a question still open, the build would be about the old text.
        if !s.save(view, false).map_err(CmdError::Failed)? {
            return Err(CmdError::Failed(format!("not built, because {name} is not saved")));
        }
    }
    s.start_build(&system, task).map_err(CmdError::Failed)?;
    Ok(json!({"name": system.name}))
}
