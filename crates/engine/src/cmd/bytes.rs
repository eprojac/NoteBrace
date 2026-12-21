use notebrace_bytes::form::Form;
use serde_json::Value;

use super::OK;
use crate::bytes::{Columns, Shown};
use crate::request::Request;
use crate::{CmdError, CmdResult, CommandSpec, Session, needs_view, p};

fn needs_bytes(s: &Session) -> Option<&'static str> {
    needs_view(s).or_else(|| (!s.active_view().is_some_and(|v| s.shows_bytes(v))).then_some("this tab shows no bytes"))
}

fn needs_text(s: &Session) -> Option<&'static str> {
    needs_view(s).or_else(|| s.active_view().is_some_and(|v| s.shows_bytes(v)).then_some("the bytes show already"))
}

pub fn specs() -> Vec<CommandSpec> {
    let app = CommandSpec::app;
    vec![
        app("view.asBytes", "Show as Bytes", "View", |s, _| {
            let id = s.current_id()?;
            s.show_as_bytes(id).map_err(CmdError::Failed).and(OK)
        })
        .when(needs_text),
        app("view.asText", "Show as Text", "View", |s, _| {
            let id = s.current_id()?;
            s.show_as_text(id).map_err(CmdError::Failed).and(OK)
        })
        .when(needs_bytes),
        app("go.offset", "Offset…", "Go", |s, a| {
            let Some(text) = p::str(a, "offset") else {
                let title = "Go to Offset: 1234, 0x4D2, or +16 from the caret".into();
                s.ask(Request::Prompt { title, value: String::new(), command: "go.offset", param: "offset", file: None });
                return OK;
            };
            let id = s.current_id()?;
            s.go_to_offset(id, text).map_err(CmdError::Failed).and(OK)
        })
        .params(r#"{"offset": "0x4D2"} or nothing to ask"#)
        .when(needs_bytes),
        app("bytes.show", "Choose How Bytes Show", "View", |s, a| {
            let shown = named(a, "as", Shown::by_name)?;
            let id = s.current_id()?;
            if shown == Shown::Picture && s.bytes(id).is_some_and(|(_, b)| !b.is_picture()) {
                return Err(CmdError::Disabled("this file is no picture that can be shown".into()));
            }
            s.show_bytes_as(id, shown);
            OK
        })
        .params(r#"{"as": "hex|bits|text|picture|map"}"#)
        .when(needs_bytes)
        .hidden(),
        app("bytes.copy", "Copy Bytes", "Edit", |s, a| {
            let form = named(a, "as", Form::by_name)?;
            let id = s.current_id()?;
            s.copy_bytes(id, form).map(Value::from).map_err(CmdError::Failed)
        })
        .params(r#"{"as": "hex|text|c|rust|python|base64"}"#)
        .when(needs_bytes)
        .hidden(),
        app("bytes.row", "Set Bytes in a Row", "View", |s, a| {
            let row = one_of(a, "bytes", &Columns::ROWS)?;
            set(s, |c| c.row = row)
        })
        .params(r#"{"bytes": 8|16|32, or 0 for as many as fit}"#)
        .when(needs_bytes)
        .hidden(),
        app("bytes.block", "Set Bytes in a Block", "View", |s, a| {
            let block = one_of(a, "size", &Columns::BLOCKS)?;
            set(s, |c| c.block = block)
        })
        .params(r#"{"size": 1|2|4|8}"#)
        .when(needs_bytes)
        .hidden(),
        app("bytes.order", "Set the Order of Bytes in a Block", "View", |s, a| {
            let little = p::flag(a, "little");
            set(s, |c| c.little = little)
        })
        .params(r#"{"little": bool} for the last byte first"#)
        .when(needs_bytes)
        .hidden(),
    ]
}

fn named<T>(a: &Value, key: &str, by_name: fn(&str) -> Option<T>) -> Result<T, CmdError> {
    let name = p::req_str(a, key)?;
    by_name(name).ok_or_else(|| CmdError::Params(format!("`{key}` cannot be `{name}`")))
}

fn one_of(a: &Value, key: &str, list: &[u64]) -> Result<u64, CmdError> {
    let n = p::req_usize(a, key)? as u64;
    if list.contains(&n) { Ok(n) } else { Err(CmdError::Params(format!("`{key}` has to be one of {list:?}"))) }
}

/// Sets the rows of the tab in front, and of those that are opened from now on.
fn set(s: &mut Session, change: impl FnOnce(&mut Columns)) -> CmdResult {
    let id = s.current_id()?;
    let Some((view, _)) = s.bytes_mut(id) else { return OK };
    change(&mut view.columns);
    // A rectangle is made of blocks, which are others now.
    (view.anchor, view.rect) = if view.rect { (view.head, false) } else { (view.anchor, false) };
    s.columns = view.columns;
    s.changes += 1;
    OK
}
