//! Which colour scheme a window has: names, files of the user, the list, projects, restarts.
mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};

use common::{Ed, home};
use serde_json::json;

/// The settings folder belongs to all tests here, so they take turns. Each starts with a clean one.
fn alone() -> (MutexGuard<'static, ()>, Ed) {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let user = home().join("User");
    let _ = std::fs::remove_dir_all(&user);
    std::fs::create_dir_all(user.join("schemes")).unwrap();
    (turn, Ed::new("|"))
}

fn write(name: &str, text: &str) {
    std::fs::write(home().join("User").join(name), text).unwrap();
}

/// The schemes in force on a dark and on a light system.
fn both(ed: &Ed) -> [&str; 2] {
    [true, false].map(|dark| ed.s.prefs.scheme(dark).name.as_str())
}

fn list(ed: &Ed) -> (String, String) {
    let p = ed.s.palette.as_ref().unwrap();
    (p.current().unwrap().label.clone(), ed.s.settings().theme.clone())
}

fn messages(ed: &mut Ed) -> String {
    ed.s.requests.drain(..).filter_map(|r| if let notebrace_engine::Request::Message { text, .. } = r { Some(text + "\n") } else { None }).collect()
}

#[test]
fn names_are_read_kindly_and_wrong_ones_are_told() {
    let (_turn, mut ed) = alone();
    assert_eq!(both(&ed), ["Clay Dark", "Clay Light"]);
    for (settings, schemes, told) in [
        (r#"{"theme": "Auto"}"#, ["Clay Dark", "Clay Light"], ""),
        (r#"{"theme": "harbor-night"}"#, ["Harbor Night", "Harbor Night"], ""),
        (r#"{"theme": "Harbour Night"}"#, ["Clay Dark", "Clay Light"], "\"theme\": there is no colour scheme called \"Harbour Night\""),
        (r#"{"theme_light": "Clay Lite"}"#, ["Clay Dark", "Clay Light"], "\"theme_light\": there is no colour scheme called \"Clay Lite\""),
        // What is not in use is nobody's problem.
        (r#"{"theme": "Mint Leaf", "theme_light": "Clay Lite"}"#, ["Mint Leaf", "Mint Leaf"], ""),
    ] {
        write("settings.json", settings);
        messages(&mut ed);
        ed.s.reload_prefs();
        assert_eq!(both(&ed), schemes, "{settings}");
        assert_eq!(messages(&mut ed).trim(), told, "{settings}");
    }
}

#[test]
fn a_scheme_of_the_user_may_keep_the_id_it_was_copied_with() {
    let (_turn, mut ed) = alone();
    write("schemes/mine.json", r##"{"id": "clay-dark", "name": "My Clay", "colors": {"bg": "#101010", "fg": "#eeeeee"}}"##);
    ed.s.reload_prefs();
    ed.cmd("view.theme");
    ed.s.palette_type("my clay");
    assert_eq!(list(&ed), ("My Clay".into(), "My Clay".into()));
    assert_eq!(ed.s.prefs.scheme(true).background.to_string(), "#101010");
    ed.s.palette_accept(notebrace_engine::palette::How::Here);
    assert_eq!(both(&ed), ["My Clay", "My Clay"]);
    ed.s.run("view.theme", &json!({"id": "clay dark"})).unwrap();
    assert_eq!(ed.s.prefs.scheme(true).background.to_string(), "#262624");
}

#[test]
fn a_scheme_file_with_a_mistake_keeps_the_look_until_it_is_right_again() {
    let (_turn, mut ed) = alone();
    let mine = r##"{"name": "Mine", "colors": {"bg": "#fffff0", "fg": "#222222"}}"##;
    write("schemes/mine.json", mine);
    write("settings.json", r#"{"theme": "Mine"}"#);
    ed.s.reload_prefs();
    write("schemes/mine.json", &mine.replace("\"name\": \"Mine\",", "\"name\": \"Mine\""));
    ed.s.reload_prefs();
    assert_eq!(both(&ed), ["Mine", "Mine"]);
    assert!(messages(&mut ed).contains("mine.json"));
    std::fs::remove_file(home().join("User/schemes/mine.json")).unwrap();
    ed.s.reload_prefs();
    assert_eq!(both(&ed), ["Clay Dark", "Clay Light"]);
    assert!(messages(&mut ed).contains("no colour scheme called \"Mine\""));
}

#[test]
fn the_list_starts_at_the_scheme_in_force() {
    let (_turn, mut ed) = alone();
    ed.s.run("view.theme", &json!({"id": "harbor-night"})).unwrap();
    ed.cmd("view.theme");
    assert_eq!(list(&ed), ("Harbor Night".into(), "Harbor Night".into()));
    ed.s.palette_type("mid");
    assert_eq!(list(&ed), ("Midnight Contrast".into(), "Midnight Contrast".into()));
    ed.s.palette_type("");
    assert_eq!(list(&ed), ("Midnight Contrast".into(), "Midnight Contrast".into()), "what is marked is what shows");
    ed.s.palette_cancel();
    assert_eq!(ed.s.settings().theme, "Harbor Night");
    // The same without any text, and with the id in the settings.
    write("settings.json", r#"{"theme": "harbor-night"}"#);
    let mut ed = Ed::empty();
    ed.s.reload_prefs();
    ed.s.show_palette(notebrace_engine::request::PaletteKind::Theme);
    assert_eq!(list(&ed).0, "Harbor Night");
}

#[test]
fn a_scheme_only_tried_on_is_gone_after_a_restart() {
    let (_turn, mut ed) = alone();
    let kept = |ed: &Ed| ed.s.snapshot().window_settings.get("theme").cloned();
    ed.cmd("view.theme");
    ed.s.palette_type("blood");
    assert_eq!(ed.s.settings().theme, "Blood Orange");
    assert_eq!(kept(&ed), None);
    ed.s.palette_cancel();
    ed.s.set_for_window("theme", json!("Mint Leaf"));
    ed.cmd("view.theme");
    ed.s.palette_type("blood");
    assert_eq!(kept(&ed), Some(json!("Mint Leaf")));
}

#[test]
fn a_project_with_a_scheme_of_its_own_says_so() {
    let (_turn, mut ed) = alone();
    ed.s.project.settings.insert("theme".into(), json!("Deep Teal"));
    ed.s.apply_prefs();
    messages(&mut ed);
    ed.s.run("view.theme", &json!({"id": "Fig Violet"})).unwrap();
    assert_eq!(both(&ed), ["Deep Teal", "Deep Teal"]);
    assert_eq!(messages(&mut ed).trim(), "Fig Violet is chosen, but this project has a colour scheme of its own");
}
