//! The data of the manual's web site, `site/data/app.json`, against the engine: every command with its
//! name, area and keys, the menus, and the keys of every scheme as Help > List of Keys shows them.
//!
//! A few names differ between the systems, such as the one of the Trash, so the file holds those of a Mac
//! and only a Mac compares it. `NOTEBRACE_WRITE_SITE=1` writes it anew.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::Ed;
use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::{self, KeyScheme, Keymap};
use notebrace_engine::menu::{self, Entry};
use notebrace_engine::{cmd, shortcuts};
use serde_json::{Value, json};

const PLATFORMS: [(&str, Platform); 3] = [("mac", Platform::Mac), ("windows", Platform::Windows), ("linux", Platform::Linux)];

fn use_keys(ed: &mut Ed, scheme: KeyScheme, platform: Platform) {
    ed.s.prefs.platform = platform;
    ed.s.prefs.key_scheme = scheme;
    ed.s.prefs.keymap = Keymap::new(vec![keys::defaults(scheme, platform).to_vec()]);
}

/// The keys of a command with these arguments in NoteBrace's own scheme, on each system.
fn keys_of(ed: &mut Ed, command: &str, args: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for (name, platform) in PLATFORMS {
        use_keys(ed, KeyScheme::NoteBrace, platform);
        if let Some(keys) = ed.s.prefs.shortcut(command, args) {
            out.insert(name.into(), keys.into());
        }
    }
    out.into()
}

fn entries(ed: &mut Ed, list: &[Entry]) -> Vec<Value> {
    list.iter()
        .map(|entry| match entry {
            Entry::Item(i) => json!({"label": i.label, "command": i.command, "args": i.args, "keys": keys_of(ed, i.command, &i.args)}),
            Entry::Line => json!("-"),
            Entry::Sub(label, below) => json!({"label": label, "entries": entries(ed, below)}),
        })
        .collect()
}

fn data() -> String {
    let mut ed = Ed::empty();
    let mut commands: Vec<Value> = Vec::new();
    for spec in cmd::all() {
        let keys = keys_of(&mut ed, spec.id, &json!({}));
        commands.push(json!({
            "id": spec.id, "label": spec.label, "area": spec.area, "params": spec.params,
            "listed": spec.palette, "edits": spec.edits, "keys": keys,
        }));
    }
    commands.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let bar = menu::bar(&ed.s, true);
    let menus: Vec<Value> = bar.iter().map(|m| json!({"title": m.title, "entries": entries(&mut ed, &m.entries)})).collect();
    let mut schemes = Vec::new();
    for scheme in KeyScheme::ALL {
        let mut systems = serde_json::Map::new();
        for (name, platform) in PLATFORMS {
            use_keys(&mut ed, *scheme, platform);
            let rows: Vec<Value> = shortcuts::rows(&ed.s).into_iter().map(|r| json!({"area": r.area, "name": r.name, "keys": r.keys})).collect();
            systems.insert(name.into(), rows.into());
        }
        schemes.push(json!({"id": scheme.word(), "title": scheme.title(), "keys": systems}));
    }
    let all = json!({"commands": commands, "menus": menus, "schemes": schemes});
    serde_json::to_string_pretty(&all).unwrap() + "\n"
}

#[test]
fn the_site_knows_the_commands_menus_and_keys_of_the_app() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../site/data/app.json");
    let now = data();
    if std::env::var_os("NOTEBRACE_WRITE_SITE").is_some() {
        std::fs::write(path, &now).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap_or_default();
    assert!(written == now, "site/data/app.json is not what the app has: run this test with NOTEBRACE_WRITE_SITE=1");
}
