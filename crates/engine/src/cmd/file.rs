use std::path::{Path, PathBuf};

use notebrace_files::{Encoding, LineEnding, ops};
use notebrace_syntax::LangId;
use serde_json::{Value, json};

use super::{OK, here};
use crate::document::DocKind;
use crate::request::{AfterClose, Request};
use crate::{CmdError, CmdResult, CommandSpec, Session, ViewId, needs_view, p};

fn fail(e: String) -> CmdError {
    CmdError::Failed(e)
}

fn path(a: &Value, k: &str) -> Result<PathBuf, CmdError> {
    p::req_str(a, k).map(PathBuf::from)
}

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    vec![
        app("file.new", "New File", "File", |s, a| {
            let lang = p::str(a, "language").and_then(|l| notebrace_syntax::registry().by_name(l)).unwrap_or(LangId::PLAIN);
            let doc = s.new_doc(DocKind::File, "", lang);
            let view = s.add_view(doc, s.focused);
            s.activate(view);
            if let Some(text) = p::str(a, "text") {
                super::insert_text(s, view, &text.replace("\r\n", "\n"));
            }
            s.ask(Request::FocusEditor);
            OK
        })
        .params(r#"{"text": "…", "language": "rust"}"#),
        app("file.open", "Open…", "File", |s, a| {
            let Some(path) = p::str(a, "path") else {
                s.ask(Request::OpenFiles);
                return OK;
            };
            let path = PathBuf::from(path);
            if notebrace_files::fs::is_dir(&path) {
                return s.open_folder(&path, p::flag(a, "add")).map_err(fail).and(OK);
            }
            if p::str(a, "path").is_some_and(|x| x.ends_with(&format!(".{}", crate::project::EXTENSION))) {
                return s.open_project(&path).map_err(fail).and(OK);
            }
            s.note_jump();
            let before = s.active_view();
            let view = s.open_file(&path, p::flag(a, "preview") && !p::flag(a, "beside")).map_err(fail)?;
            if let Some(before) = before.filter(|_| p::flag(a, "beside")) {
                s.show_beside(before, view);
            }
            if let Some(line) = p::usize(a, "line") {
                s.go_to_line(view, line.saturating_sub(1), p::usize(a, "column").unwrap_or(1).saturating_sub(1));
            }
            OK
        })
        .params(r#"{"path": "/…", "line": n, "column": n, "preview": bool, "beside": bool} or nothing to choose"#),
        app("file.openFolder", "Open Folder…", "File", |s, a| match p::str(a, "path") {
            Some(path) => s.open_folder(Path::new(path), p::flag(a, "add")).map_err(fail).and(OK),
            None => {
                s.ask(Request::OpenFolder { add: false });
                OK
            }
        })
        .params(r#"{"path": "/…", "add": bool}"#),
        app("file.openRecent", "Open Recent…", "File", |s, _| {
            s.show_palette(crate::PaletteKind::Recent);
            OK
        }),
        app("file.clearRecent", "Forget Recent Files", "File", |s, _| {
            s.recent_files.clear();
            s.recent_folders.clear();
            OK
        }),
        app("file.reopenClosed", "Reopen Last Closed Tab", "File", |s, _| s.reopen_closed().map_err(fail).and(OK))
            .when(|s| s.closed.is_empty().then_some("no closed file to open again")),
        app("file.save", "Save", "File", |s, a| {
            let id = s.current_id()?;
            let saved = s.save(id, p::flag(a, "overwrite")).map_err(fail)?;
            if saved && s.doc_of(id).is_some_and(|d| !d.is_dirty()) {
                s.say(format!("Saved {}", s.doc_of(id).map(|d| d.title()).unwrap_or_default()));
            }
            OK
        })
        .params(r#"{"overwrite": bool}"#)
        .when(needs_view),
        app("file.saveAs", "Save As…", "File", |s, a| {
            let id = tab(s, a)?;
            match p::str(a, "path") {
                Some(path) => {
                    s.save_to(id, Path::new(path), true).map_err(fail)?;
                    s.say("Saved");
                }
                None => s.ask(Request::SaveAs(id)),
            }
            OK
        })
        .params(r#"{"path": "/…"}"#)
        .when(needs_view),
        app("file.saveAll", "Save All", "File", |s, _| {
            let (mut saved, mut failed) = (0, Vec::new());
            for doc in s.dirty_docs() {
                match s.tab_of(doc).map(|view| s.save(view, false)) {
                    Some(Ok(true)) => saved += 1,
                    Some(Err(e)) => failed.push(e),
                    _ => {}
                }
            }
            if !failed.is_empty() {
                return Err(fail(failed.join("; ")));
            }
            s.say(format!("Saved {}", crate::jobs::count(saved, "file", "files")));
            OK
        }),
        app("file.revert", "Go Back to Saved Text", "File", |s, _| {
            let id = s.current()?.1.id;
            s.revert(id, None).map_err(fail).and(OK)
        })
        .when(needs_view),
        app("file.keepMine", "Keep This Version", "File", |s, _| {
            let (_, doc) = s.current_mut()?;
            if let Some(path) = &doc.path {
                doc.stamp = notebrace_files::stamp(path).ok();
            }
            doc.changed_on_disk = false;
            doc.history.forget_saved();
            OK
        })
        .when(needs_view)
        .hidden(),
        app("file.reopenWithEncoding", "Reopen with Encoding…", "File", |s, a| {
            let Some(name) = p::str(a, "encoding") else {
                s.show_palette(crate::PaletteKind::Encoding { save: false });
                return OK;
            };
            let encoding = Encoding::by_name(name).ok_or_else(|| CmdError::Params(format!("there is no encoding `{name}`")))?;
            let (_, _, doc) = here(s)?;
            if doc.is_dirty() {
                return Err(CmdError::Disabled("save the changes first".into()));
            }
            let id = doc.id;
            s.revert(id, Some(&encoding)).map_err(fail).and(OK)
        })
        .params(r#"{"encoding": "UTF-8"}"#)
        .when(needs_view),
        app("file.close", "Close Tab", "File", |s, a| {
            let one = p::usize(a, "view").map(|id| ViewId(id as u64)).filter(|id| s.views.contains_key(id));
            let views = match s.active_view() {
                _ if one.is_some() => one.into_iter().collect(),
                // Every tab shown side by side with the active one goes too.
                Some(v) => s.group_of(v).and_then(|g| s.groups.get(g)).map(|g| g.shown.clone()).unwrap_or_else(|| vec![v]),
                // Nothing in this group. The window goes only when there is nothing in the others either.
                None => {
                    let done = s.project.folders.is_empty() || s.settings().last_tab_closes_window;
                    if done && s.tabs().next().is_none() {
                        s.ask(Request::CloseWindow);
                    }
                    return OK;
                }
            };
            s.close(&views, p::flag(a, "force"), AfterClose::Nothing);
            OK
        })
        .params(r#"{"force": bool, "view": id}"#),
        app("file.switchHeader", "Header or Source", "Go", |s, _| {
            let (_, _, doc) = here(s)?;
            let path = doc.path.clone().ok_or_else(|| CmdError::Disabled("the text has no file".into()))?;
            let next = sibling(&path).ok_or_else(|| CmdError::Failed("no other file with this name".into()))?;
            s.open_file(&next, false).map_err(fail).and(OK)
        })
        .when(needs_view),
        app("file.copyPath", "Copy Path", "File", |s, a| {
            let path = match p::str(a, "path") {
                Some(path) => path.to_owned(),
                None => here(s)?.2.path.as_ref().map(|p| p.display().to_string()).ok_or_else(|| CmdError::Disabled("the text has no file".into()))?,
            };
            s.run("edit.setClipboard", &json!({"text": path}))
        })
        .params(r#"{"path": "/…"}"#),
        app("file.reveal", "Show in Finder", "File", |s, a| {
            let path = match p::str(a, "path") {
                Some(path) => PathBuf::from(path),
                None => here(s)?.2.path.clone().ok_or_else(|| CmdError::Disabled("the text has no file".into()))?,
            };
            s.ask(Request::Reveal(path));
            OK
        })
        .params(r#"{"path": "/…"}"#),
        // Files and folders, as the side bar's menu does them.
        app("file.create", "Create File", "Files", |s, a| {
            let made = ops::create_file(&path(a, "path")?).map_err(CmdError::failed)?;
            s.bg.names_changed();
            s.open_file(&made, false).map_err(fail).and(OK)
        })
        .params(r#"{"path": "/…"}"#)
        .hidden(),
        app("file.createFolder", "Create Folder", "Files", |s, a| {
            ops::create_folder(&path(a, "path")?).map_err(CmdError::failed)?;
            s.bg.names_changed();
            OK
        })
        .params(r#"{"path": "/…"}"#)
        .hidden(),
        app("file.rename", "Rename File…", "File", rename).params(r#"{"path": "/…", "to": "new name"}"#),
        app("file.duplicate", "Duplicate File", "Files", |s, a| {
            let made = ops::duplicate(&path(a, "path")?).map_err(CmdError::failed)?;
            s.bg.names_changed();
            Ok(json!(made.display().to_string()))
        })
        .params(r#"{"path": "/…"}"#)
        .hidden(),
        app("file.trash", "Move to Trash", "Files", |s, a| {
            let target = path(a, "path")?;
            if !p::flag(a, "confirmed") {
                s.ask(Request::ConfirmDelete(target));
                return OK;
            }
            ops::trash(&target).map(|_| s.path_gone(&target)).map_err(CmdError::failed).and(OK)
        })
        .params(r#"{"path": "/…", "confirmed": bool}"#)
        .hidden(),
        // Windows.
        app("window.new", "New Window", "Window", |s, _| {
            s.ask(Request::NewWindow);
            OK
        }),
        app("window.close", "Close Window", "Window", |s, _| {
            let risk = s.at_risk();
            if risk.is_empty() {
                s.ask(Request::CloseWindow);
            } else {
                s.close(&risk, false, AfterClose::CloseWindow);
            }
            OK
        }),
        // Tabs.
        app("tab.activate", "Show Tab", "Tabs", |s, a| {
            let id = ViewId(p::req_usize(a, "view")? as u64);
            let group = s.groups.iter_mut().find(|g| g.tabs.contains(&id)).ok_or_else(|| CmdError::Params("there is no such tab".into()))?;
            // A plain click shows this tab alone.
            group.shown = vec![id];
            s.activate(id);
            OK
        })
        .params(r#"{"view": id}"#)
        .hidden(),
        app("tab.keep", "Keep Previewed Tab", "Tabs", |s, a| {
            let id = tab(s, a)?;
            s.change_view(id, |v| v.preview = false);
            OK
        })
        .params(r#"{"view": id}"#)
        .hidden(),
        app("tab.next", "Next Tab", "Tabs", |s, _| neighbour(s, 1)).when(needs_view),
        app("tab.previous", "Previous Tab", "Tabs", |s, _| neighbour(s, -1)).when(needs_view),
        app("tab.recent", "Recently Used Tab", "Tabs", |s, a| {
            let next = s.groups.get_mut(s.focused).and_then(|g| g.walk(p::flag(a, "forward")));
            s.activate(next.ok_or_else(|| CmdError::Disabled("no tab is open".into()))?);
            OK
        })
        .params(r#"{"forward": bool}"#)
        .hidden(),
        app("tab.select", "Go to Tab", "Tabs", |s, a| {
            let i = p::req_usize(a, "index")?;
            let tabs = s.groups.get(s.focused).map(|g| g.tabs.clone()).unwrap_or_default();
            // The ninth is always the last.
            if let Some(v) = if i == 8 { tabs.last() } else { tabs.get(i) } {
                s.activate(*v);
            }
            OK
        })
        .params(r#"{"index": 0 to 8}"#)
        .hidden(),
        app("tab.closeOthers", "Close Other Tabs", "Tabs", |s, _| close_where(s, |_, at, i| i != at)).when(needs_view),
        app("tab.closeToRight", "Close Tabs to the Right", "Tabs", |s, _| close_where(s, |_, at, i| i > at)).when(needs_view),
        app("tab.closeUnmodified", "Close Tabs Without Changes", "Tabs", |s, _| close_all_where(s, |d| !d.is_dirty())).when(needs_view),
        app("tab.closeDeleted", "Close Tabs Whose Files Are Gone", "Tabs", |s, _| close_all_where(s, |d| d.missing)).when(needs_view),
        app("tab.closeAll", "Close All Tabs", "Tabs", |s, _| close_where(s, |_, _, _| true)).when(needs_view),
        app("tab.duplicate", "Second View in a New Tab", "Tabs", |s, _| clone_view(s).and(OK)).when(needs_view),
        app("tab.secondView", "Second View Beside", "Tabs", |s, _| {
            let old = s.current_id()?;
            let new = clone_view(s)?;
            s.show_beside(old, new);
            OK
        })
        .when(needs_view),
        app("tab.toggleShown", "Show Tab Beside", "Tabs", |s, a| {
            let id = ViewId(p::req_usize(a, "view")? as u64);
            for (i, g) in s.groups.iter_mut().enumerate().filter(|(_, g)| g.tabs.contains(&id)) {
                g.toggle_shown(id);
                s.focused = i;
            }
            OK
        })
        .params(r#"{"view": id}"#)
        .hidden(),
        app("tab.toNewWindow", "Move Tab to New Window", "Tabs", |s, a| {
            let id = tab(s, a)?;
            let alone = s.tab_alone(id).ok_or_else(|| CmdError::Disabled("only a file's tab can have a window of its own".into()))?;
            s.ask(Request::TabToNewWindow(crate::request::Moved(std::sync::Arc::new(alone))));
            s.close_view(id);
            OK
        })
        .params(r#"{"view": id} or nothing for the tab in front"#)
        .when(needs_view),
        app("tab.move", "Move Tab", "Tabs", |s, a| {
            let (id, group, index) = (ViewId(p::req_usize(a, "view")? as u64), p::req_usize(a, "group")?, p::usize(a, "index"));
            move_tab(s, id, group, index);
            OK
        })
        .params(r#"{"view": id, "group": n, "index": n}"#)
        .hidden(),
    ]
}

/// The tab a command is about: `view`, or else the one in front.
fn tab(s: &Session, a: &Value) -> Result<ViewId, CmdError> {
    p::usize(a, "view").map_or_else(|| s.current_id(), |id| Ok(ViewId(id as u64)))
}

fn rename(s: &mut Session, a: &Value) -> CmdResult {
    let from = match p::str(a, "path") {
        Some(path) => PathBuf::from(path),
        None => here(s)?.2.path.clone().ok_or_else(|| CmdError::Disabled("save the text first".into()))?,
    };
    let Some(to) = p::str(a, "to") else {
        let value = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
        s.ask(Request::Prompt { title: "New name".into(), value, command: "file.rename", param: "to", file: Some(from) });
        return OK;
    };
    let target = from.parent().unwrap_or(Path::new("/")).join(to);
    let target = ops::rename(&from, &target).map_err(CmdError::failed)?;
    s.path_moved(&from, &target);
    s.bg.names_changed();
    OK
}

/// The next file in the folder with the same name and another source ending.
fn sibling(path: &Path) -> Option<PathBuf> {
    const ENDINGS: &[&str] = &["h", "hpp", "hh", "hxx", "c", "cpp", "cc", "cxx", "m", "mm", "html", "ts", "js", "css", "scss"];
    let own = path.extension()?.to_str()?.to_lowercase();
    let at = ENDINGS.iter().position(|e| *e == own)?;
    (1..ENDINGS.len()).filter_map(|i| ENDINGS.get((at + i) % ENDINGS.len())).map(|e| path.with_extension(e)).find(|p| notebrace_files::fs::is_file(p))
}

/// Goes to the tab `by` places further in the group of the one in front, round its ends.
fn neighbour(s: &mut Session, by: isize) -> CmdResult {
    let Some(g) = s.groups.get(s.focused) else { return OK };
    let at = g.tabs.iter().position(|t| Some(*t) == g.active).unwrap_or(0);
    let next = (at as isize + by).rem_euclid(g.tabs.len().max(1) as isize) as usize;
    let Some(next) = g.tabs.get(next).copied() else { return OK };
    s.activate(next);
    OK
}

/// Closes the tabs of the focused group `f(session, active position, position)` picks.
fn close_where(s: &mut Session, f: impl Fn(&Session, usize, usize) -> bool) -> CmdResult {
    let Some(g) = s.groups.get(s.focused) else { return OK };
    let at = g.active.and_then(|v| g.tabs.iter().position(|t| *t == v)).unwrap_or(0);
    let views: Vec<ViewId> = g.tabs.iter().enumerate().filter(|(i, _)| f(s, at, *i)).map(|(_, v)| *v).collect();
    s.close(&views, false, AfterClose::Nothing);
    OK
}

fn close_all_where(s: &mut Session, f: impl Fn(&crate::Document) -> bool) -> CmdResult {
    let views: Vec<ViewId> = s.tabs().filter(|v| s.doc_of(*v).is_some_and(&f)).collect();
    s.close(&views, false, AfterClose::Nothing);
    OK
}

/// A second view of the active text, right of the first.
pub(super) fn clone_view(s: &mut Session) -> Result<ViewId, CmdError> {
    let (_, view, doc) = here(s)?;
    let (doc, old) = (doc.id, view.clone());
    let id = s.add_view(doc, s.focused);
    s.change_view(id, |v| *v = crate::View { id, preview: false, ..old });
    s.activate(id);
    Ok(id)
}

pub(super) fn move_tab(s: &mut Session, id: ViewId, group: usize, index: Option<usize>) {
    let from = s.group_of(id);
    let Some(tabs) = s.groups.get(group).map(|g| &g.tabs).filter(|_| from.is_some()) else { return };
    // Taking the tab out of the same group moves the places after it.
    let before = index.map_or(tabs.len(), |i| tabs.iter().take(i).filter(|v| **v != id).count());
    for (i, g) in s.groups.iter_mut().enumerate() {
        g.remove(id);
        if i == group {
            g.tabs.insert(before.min(g.tabs.len()), id);
        }
    }
    s.activate(id);
}

pub(super) fn set_line_ending(s: &mut Session, to: &str) -> CmdResult {
    let to = match to {
        "unix" => LineEnding::Unix,
        "windows" => LineEnding::Windows,
        "mac" => LineEnding::OldMac,
        _ => return Err(CmdError::Params("`to` is unix, windows or mac".into())),
    };
    let (_, doc) = s.current_mut()?;
    if doc.line_ending != to {
        doc.line_ending = to;
        doc.history.forget_saved();
    }
    OK
}
