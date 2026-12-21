use serde_json::{Value, json};

use super::{OK, here};
use crate::jobs::{Search, count};
use crate::request::{Panel, Request};
use crate::{CmdError, CommandSpec, Session, p};

fn has_pattern(s: &Session) -> Option<&'static str> {
    crate::needs_view(s).or_else(|| s.find.pattern.is_empty().then_some("nothing to find yet"))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::app("find.show", "Find…", "Find", |s, a| {
            let name = p::str(a, "panel").unwrap_or("find");
            let panel = Panel::by_name(name).ok_or_else(|| CmdError::Params(format!("there is no panel `{name}`")))?;
            if let Some(folder) = p::str(a, "where") {
                s.find.filter = folder.into();
            }
            s.open_panel(panel);
            s.find.backwards = panel == Panel::Live && p::flag(a, "backwards");
            OK
        })
        .params(r#"{"panel": "find|replace|files|live", "where": "src/", "backwards": only for live}"#),
        CommandSpec::app("find.set", "Set What to Find", "Find", |s, a| {
            let f = &mut s.find;
            for (key, field) in [("pattern", &mut f.pattern), ("replacement", &mut f.replacement), ("where", &mut f.filter)] {
                if let Some(text) = p::str(a, key) {
                    text.clone_into(field);
                }
            }
            f.as_bytes = p::bool(a, "bytes").or(f.as_bytes);
            let o = &mut f.options;
            for (key, field) in [
                ("regex", &mut o.regex),
                ("case", &mut o.case_sensitive),
                ("word", &mut o.whole_word),
                ("preserveCase", &mut o.preserve_case),
                ("wrap", &mut f.wrap),
                ("highlight", &mut f.highlight),
                ("context", &mut f.context),
            ] {
                if let Some(on) = p::bool(a, key) {
                    *field = on;
                }
            }
            s.find_changed(p::flag(a, "go"));
            match &s.find.error {
                Some(e) => Err(CmdError::Failed(e.clone())),
                None => OK,
            }
        })
        .params(r#"{"pattern": "", "replacement": "", "where": "", "regex|case|word|preserveCase|wrap|highlight|context|bytes": bool}"#)
        .hidden(),
        CommandSpec::app("find.toggle", "Switch a Find Option", "Find", |s, a| {
            let name = p::req_str(a, "option")?.to_owned();
            let f = &mut s.find;
            if name == "selection" {
                let on = !f.in_selection;
                s.limit_find(on);
                return OK;
            }
            if name == "bytes" {
                f.switch_bytes();
                s.find_changed(false);
                return OK;
            }
            let field = match name.as_str() {
                "regex" => &mut f.options.regex,
                "case" => &mut f.options.case_sensitive,
                "word" => &mut f.options.whole_word,
                "preserveCase" => &mut f.options.preserve_case,
                "wrap" => &mut f.wrap,
                "highlight" => &mut f.highlight,
                "context" => &mut f.context,
                _ => return Err(CmdError::Params(format!("there is no option `{name}`"))),
            };
            *field = !*field;
            s.find_changed(false);
            OK
        })
        .params(r#"{"option": "regex|case|word|preserveCase|wrap|selection|highlight|context|bytes"}"#)
        .hidden(),
        CommandSpec::motion("find.next", "Find Next", "Find", |s, a| step(s, true, p::flag(a, "stay")))
            .params(r#"{"stay": true} for Enter in Find While Typing: at the match shown"#)
            .when(has_pattern),
        CommandSpec::motion("find.previous", "Find Previous", "Find", |s, _| step(s, false, false)).when(has_pattern),
        CommandSpec::motion("find.useSelection", "Use Selection for Find", "Find", |s, _| {
            let id = s.current_id()?;
            let (text, word) = s.text_to_find(id).ok_or_else(|| CmdError::Disabled("there is no word at the caret".into()))?;
            s.find.look_for(&text);
            s.find.options.whole_word = word;
            s.find_changed(false);
            OK
        }),
        CommandSpec::motion("find.useSelectionForReplace", "Use Selection for Replace", "Find", |s, _| {
            let id = s.current_id()?;
            s.find.replacement = s.text_to_find(id).map(|t| t.0).unwrap_or_default();
            OK
        }),
        CommandSpec::motion("find.sameWord", "Find Word at Caret", "Find", |s, a| {
            let forward = p::bool(a, "forward").unwrap_or(true);
            s.run("find.useSelection", &Value::Null)?;
            s.note_jump();
            step(s, forward, false)
        })
        .params(r#"{"forward": bool}"#),
        CommandSpec::motion("find.selectAll", "Select All Matches", "Find", |s, _| {
            let id = s.current_id()?;
            let n = s.find_all(id).map_err(CmdError::Failed)?;
            if s.panel.is_some() {
                s.close_panel();
            }
            s.say(count(n, "match", "matches"));
            Ok(json!(n))
        })
        .when(has_pattern),
        CommandSpec::edit("find.replaceNext", "Replace Next", "Find", |s, _| {
            let id = s.current_id()?;
            s.replace_step(id).map_err(CmdError::Failed)?;
            OK
        })
        .when(has_pattern),
        CommandSpec::edit("find.replaceAll", "Replace All", "Find", |s, _| {
            let id = s.current_id()?;
            let n = s.replace_all(id).map_err(CmdError::Failed)?;
            s.say(if n == 0 { "No match".into() } else { format!("Replaced {}", count(n, "match", "matches")) });
            Ok(json!(n))
        })
        .when(has_pattern),
        CommandSpec::app("find.inFiles", "Find in Files", "Find", |s, _| {
            s.search_files(None).map_err(CmdError::Failed)?;
            OK
        }),
        CommandSpec::app("find.replaceInFiles", "Replace in Files", "Find", |s, a| {
            if !p::flag(a, "confirmed") {
                let replacement = s.find.replacement.clone();
                s.search_files(Some(replacement)).map_err(CmdError::Failed)?;
                return OK;
            }
            let (n, files) = s.replace_in_files().map_err(CmdError::Failed)?;
            s.say(format!("Replaced {} in {}", count(n, "match", "matches"), count(files, "file", "files")));
            Ok(json!({"matches": n, "files": files}))
        })
        .params(r#"{"confirmed": bool}"#)
        .when(|s| s.find.pattern.is_empty().then_some("nothing to find yet")),
        CommandSpec::app("find.cancel", "Cancel Find in Files", "Find", |s, _| {
            s.bg.search.iter().for_each(Search::cancel);
            OK
        })
        .when(|s| (!s.bg.is_searching()).then_some("no search is running")),
        CommandSpec::motion("find.openResult", "Open Result at Caret", "Find", |s, a| {
            let (_, view, doc) = here(s)?;
            let at = view.sels.newest().head;
            let jump = doc.jumps.get(doc.buffer.line_of(at)).cloned().flatten();
            let jump = jump.ok_or_else(|| CmdError::Disabled("there is no result on this line".into()))?;
            s.note_jump();
            let list = s.current_id()?;
            let view = s.open_file(&jump.path, false).map_err(CmdError::Failed)?;
            if p::flag(a, "beside") {
                s.show_beside(list, view);
            }
            s.go_to_line(view, jump.line, jump.column);
            s.ask(Request::FocusEditor);
            OK
        })
        .params(r#"{"beside": bool}"#),
    ]
}

fn step(s: &mut Session, forward: bool, stay: bool) -> crate::CmdResult {
    let id = s.current_id()?;
    let quick = s.panel == Some(Panel::Live);
    if quick
        && stay
        && let Some((view, _)) = s.pair(id)
    {
        // Typing has found it already: Enter stays there.
        let at = view.sels.newest().range();
        let found = s.find.last.as_ref().is_some_and(|(v, r, _)| *v == id && *r == at);
        if found && !s.find.pattern.is_empty() {
            s.find.remember();
            s.close_panel();
            return Ok(json!({"start": at.start, "end": at.end}));
        }
    }
    let forward = forward != (s.find.backwards && quick);
    let found = s.find_step(id, forward).map_err(CmdError::Failed)?;
    if quick && stay {
        s.close_panel();
    }
    Ok(json!({"start": found.start, "end": found.end}))
}
