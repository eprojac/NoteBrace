//! What is said: the first message, and the answers to what a server asks.

use std::path::Path;

use serde_json::{Value, json};

use crate::units::Units;
use crate::uri;

pub(crate) const DEFINITION: &str = "textDocument/definition";
pub(crate) const IMPLEMENTATION: &str = "textDocument/implementation";

/// The error codes of the protocol.
const NO_SUCH_METHOD: i64 = -32601;
/// The server gave up the question because something changed. It may well answer it now.
const PASSING: [i64; 2] = [-32801, -32802];

/// What happened to a file on the disk, with the numbers of the protocol.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

/// What a server says about itself.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Abilities {
    pub units: Units,
    pub definition: bool,
    pub implementation: bool,
    /// It wants to hear when a text was saved.
    pub hear_saves: bool,
    /// It wants to hear when files change on the disk.
    pub hear_changes: bool,
}

/// What goes with `initialize`. Only what is really used is offered: a server then leaves the rest out.
/// It has to say in its answer whether it finds definitions and implementations, and not some time
/// later, so that nobody is told too soon that it cannot. `watches`: it looks for changed files by
/// itself, unless somebody offers to tell it.
pub(crate) fn hello(root: Option<&Path>, watches: bool) -> Value {
    let places = json!({"linkSupport": true});
    let mut workspace = json!({"configuration": true, "workspaceFolders": true});
    if let Some(offers) = workspace.as_object_mut().filter(|_| !watches) {
        offers.insert("didChangeWatchedFiles".into(), json!({"dynamicRegistration": true}));
    }
    json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "NoteBrace", "version": env!("CARGO_PKG_VERSION")},
        "rootUri": root.and_then(uri::of_path),
        "rootPath": root.and_then(Path::to_str),
        "workspaceFolders": folders(root),
        "capabilities": {
            "general": {"positionEncodings": ["utf-8", "utf-16"]},
            "window": {"workDoneProgress": true},
            "workspace": workspace,
            "textDocument": {"synchronization": {"didSave": true}, "definition": places, "implementation": places},
        },
    })
}

fn folders(root: Option<&Path>) -> Value {
    let Some(root) = root else { return Value::Null };
    let name = root.file_name().map_or_else(|| root.to_string_lossy(), std::ffi::OsStr::to_string_lossy);
    json!([{"uri": uri::of_path(root), "name": name}])
}

pub(crate) fn abilities(answer: &Value) -> Abilities {
    let said = |name: &str| answer.get("capabilities").and_then(|c| c.get(name));
    let yes = |v: &Value| !v.is_null() && v != &Value::Bool(false);
    let can = |name: &str| said(name).is_some_and(yes);
    // Older servers only give a number for how they want to hear of changes. They mean saves as well.
    let hear_saves = said("textDocumentSync").is_some_and(|v| v.as_u64().is_some_and(|n| n > 0) || v.get("save").is_some_and(yes));
    Abilities {
        units: if said("positionEncoding").and_then(Value::as_str) == Some("utf-8") { Units::Utf8 } else { Units::Utf16 },
        definition: can("definitionProvider"),
        implementation: can("implementationProvider"),
        hear_saves,
        hear_changes: false,
    }
}

impl Abilities {
    /// Which files it wants to hear of does not matter here: it hears of all in the project.
    pub fn registered(&mut self, params: &Value) {
        let mut entries = params.get("registrations").and_then(Value::as_array).into_iter().flatten();
        self.hear_changes |= entries.any(|e| e.get("method").and_then(Value::as_str) == Some("workspace/didChangeWatchedFiles"));
    }
}

/// Whether the answer is an error that says no more than "ask again".
pub(crate) fn is_passing(answer: &Value) -> bool {
    answer.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64).is_some_and(|code| PASSING.contains(&code))
}

/// The answer to something a server asks. It gets no settings: for everything it asks about, its own
/// usual value counts.
pub(crate) fn reply(id: &Value, method: &str, params: &Value, root: Option<&Path>) -> Value {
    let result = match method {
        "workspace/configuration" => {
            let count = params.get("items").and_then(Value::as_array).map_or(0, Vec::len);
            Value::Array(vec![Value::Null; count])
        }
        "workspace/workspaceFolders" => folders(root),
        "window/workDoneProgress/create" | "client/registerCapability" | "client/unregisterCapability" => Value::Null,
        _ => {
            let error = json!({"code": NO_SUCH_METHOD, "message": format!("method not found: {method}")});
            return json!({"jsonrpc": "2.0", "id": id, "error": error});
        }
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub(crate) fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// A message nobody answers.
pub(crate) fn notice(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_tells_what_it_can_do() {
        let told = |capabilities: Value| abilities(&json!({"capabilities": capabilities}));
        assert_eq!(told(json!({})), Abilities::default());
        let all = told(json!({"positionEncoding": "utf-8", "definitionProvider": {"workDoneProgress": true}, "implementationProvider": true}));
        assert_eq!(all, Abilities { units: Units::Utf8, definition: true, implementation: true, ..Abilities::default() });
        let none = told(json!({"positionEncoding": "utf-32", "definitionProvider": false, "implementationProvider": null}));
        assert_eq!(none, Abilities::default());
        for (sync, saves) in [(json!(1), true), (json!({"save": {"includeText": false}}), true), (json!({"change": 1}), false), (json!(0), false)] {
            assert_eq!(told(json!({"textDocumentSync": sync})).hear_saves, saves, "{sync}");
        }
        let mut later = none;
        later.registered(&json!({"registrations": [{"id": "1", "method": "x"}]}));
        assert!(!later.hear_changes);
        later.registered(&json!({"registrations": [{"id": "1", "method": "x"}, {"id": "2", "method": "workspace/didChangeWatchedFiles"}]}));
        assert!(later.hear_changes);
    }

    #[test]
    fn only_what_is_done_is_offered() {
        let hello = hello(None, false);
        assert!(hello["rootUri"].is_null() && hello["rootPath"].is_null() && hello["workspaceFolders"].is_null());
        // A server that could say later that it finds implementations would be told off before.
        assert_eq!(hello["capabilities"]["textDocument"]["implementation"], json!({"linkSupport": true}));
        let offers = |watches: bool| !super::hello(None, watches)["capabilities"]["workspace"]["didChangeWatchedFiles"].is_null();
        assert!(offers(false) && !offers(true));
    }

    #[cfg(unix)]
    #[test]
    fn every_question_of_a_server_gets_an_answer() {
        let ask = |method: &str, params: Value| reply(&json!("a"), method, &params, Some(Path::new("/x/my project")));
        assert_eq!(ask("workspace/configuration", json!({"items": [{}, {}]}))["result"], json!([null, null]));
        assert_eq!(ask("workspace/workspaceFolders", Value::Null)["result"], json!([{"uri": "file:///x/my%20project", "name": "my project"}]));
        for method in ["window/workDoneProgress/create", "client/registerCapability", "client/unregisterCapability"] {
            let answer = ask(method, json!({}));
            assert!(answer.get("result").is_some_and(Value::is_null) && answer.get("error").is_none() && answer["id"] == "a", "{answer}");
        }
        let unknown = ask("workspace/applyEdit", json!({}));
        assert_eq!((unknown["error"]["code"].as_i64(), unknown.get("result")), (Some(-32601), None));
    }
}
