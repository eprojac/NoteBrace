//! The window with the keys of Vim: the caret of each mode, the line at the bottom, the mouse and other
//! keyboards.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{MAC, Win};
use egui::{Color32, Event, ImeEvent, Modifiers, Rect, Shape, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

const TEXT: &str = "fn main() {\n    let one = 1;\n\tprintln!(\"{one}\");\n}\n// \u{26a1}\u{26a1}\n";

fn vim(text: &str) -> Win {
    let mut w = Win::on("a.rs", text);
    w.set("key_scheme", json!("vim"));
    // Then all of the caret shows all the time.
    w.set("caret_motion", json!("steady"));
    w
}

/// What is drawn in the colour of the caret, with how much of it shows. The line at the tab in front,
/// which is thinner, has it too.
fn carets(w: &mut Win, strength: f32) -> Vec<Rect> {
    let dark = w.h.input_mut().system_theme != Some(egui::Theme::Light);
    let notebrace_engine::config::scheme::Rgba(r, g, b, a) = w.s().prefs.scheme(dark).caret;
    let color = Color32::from_rgba_unmultiplied(r, g, b, a).gamma_multiply(strength);
    let rects = w
        .drawn()
        .into_iter()
        .filter_map(|s| if let Shape::Rect(r) = s.shape { (r.fill == color && r.rect.height() > 2.5).then_some(r.rect) } else { None });
    rects.collect()
}

fn named(w: &Win, label: &str) -> Option<String> {
    let _ = w.h.root().accesskit_node();
    w.h.query_all_by_label(label).next().map(|n| n.accesskit_node().value().unwrap_or_default())
}

#[test]
fn every_mode_has_a_caret_and_a_name() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut w = vim(TEXT);
        w.h.input_mut().system_theme = Some(theme);
        w.steps(2);
        look_at_every_mode(w, theme);
    }
}

fn look_at_every_mode(mut w: Win, theme: egui::Theme) {
    let cell = w.at(0, 1.0) - w.at(0, 0.0);
    let high = (w.at(1, 0.0) - w.at(0, 0.0)).y;
    let mut look = |keys: &str, name: &str, strength: f32, row: usize, column: f32, wide: f32, size: f32| {
        for key in keys.split(' ').filter(|k| !k.is_empty()) {
            if key.len() > 1 { w.press(key) } else { w.type_(key) }
        }
        assert!(w.shows(name), "{name}: {:?}", w.written().iter().map(|t| t.text.clone()).collect::<Vec<_>>());
        let at = w.at(row, column);
        let all = carets(&mut w, strength);
        let here = all.iter().find(|r| (r.width() - wide).abs() < 0.6 && (r.height() - size).abs() < 0.6);
        let here = here.unwrap_or_else(|| panic!("{name}: {all:?}"));
        assert!((here.left() - at.x).abs() < 1.6 && (here.center().y - at.y).abs() < high / 2.0, "{name}: {here:?} {at:?}");
        w.shot(&format!("vim-{theme:?}-{}", name.replace(' ', "-").to_lowercase()));
    };
    look("", "NORMAL", 0.5, 0, 0.0, cell.x, high);
    look("d", "NORMAL", 1.0, 0, 0.0, cell.x, 3.0);
    look("escape i", "INSERT", 1.0, 0, 0.0, 2.0, high - 2.0);
    look("escape R", "REPLACE", 1.0, 0, 0.0, cell.x, 3.0);
    look("escape l v l l", "VISUAL", 0.5, 0, 3.0, cell.x, high);
    // The cursor is on the line, and not on the next one where the selection ends.
    look("escape V j", "VISUAL LINE", 0.5, 1, 3.0, cell.x, high);
    look("", "29 characters in 2 lines", 0.5, 1, 3.0, cell.x, high);
    look("escape ctrl+v", "VISUAL BLOCK", 0.5, 1, 3.0, cell.x, high);
    // A tab is blank, and one column of it is enough. Some characters take two.
    look("escape j j j $ h h", "NORMAL", 0.5, 4, 2.0, cell.x, high);
    look("l", "NORMAL", 0.5, 4, 3.0, cell.x * 2.0, high);
    look("q a", "NORMAL   recording @a", 0.5, 4, 3.0, cell.x * 2.0, high);
}

/// How light each point of a part of the picture is, as people see it.
fn lights(picture: &image::RgbaImage, part: Rect) -> Vec<f32> {
    let light = |x: u32, y: u32| {
        let part = |i: usize| (f32::from(picture.get_pixel(x, y).0[i]) / 255.0).powf(2.2);
        0.2126 * part(0) + 0.7152 * part(1) + 0.0722 * part(2)
    };
    let pixels = (part.left() as u32..part.right() as u32).flat_map(|x| (part.top() as u32..part.bottom() as u32).map(move |y| (x, y)));
    pixels.map(|(x, y)| light(x, y)).collect()
}

/// How much lighter one is than the other, as it is measured for text on a ground.
fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The contrast between the ground and the writing in a part of the picture.
fn contrast_in(picture: &image::RgbaImage, part: Rect) -> f32 {
    let (low, high) = lights(picture, part.shrink(2.0)).into_iter().fold((1.0_f32, 0.0_f32), |(low, high), l| (low.min(l), high.max(l)));
    ratio(low, high)
}

/// The colour of most points of a part of the picture: its ground.
fn ground_in(picture: &image::RgbaImage, part: Rect) -> [u8; 3] {
    let mut all: Vec<[u8; 3]> = (part.left() as u32..part.right() as u32)
        .flat_map(|x| (part.top() as u32..part.bottom() as u32).map(move |y| (x, y)))
        .map(|(x, y)| {
            let [r, g, b, _] = picture.get_pixel(x, y).0;
            [r, g, b]
        })
        .collect();
    all.sort_unstable();
    let most = all.chunk_by(|a, b| a == b).max_by_key(|same| same.len()).unwrap_or_default();
    most.first().copied().unwrap_or_default()
}

/// How far apart two colours are: the differences of red, green and blue added up.
fn apart(a: [u8; 3], b: [u8; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(b))).sum()
}

fn contrast(w: &mut Win, part: Rect) -> f32 {
    contrast_in(&w.h.render().unwrap(), part)
}

/// A part of the text: `columns` of `row`, as high as the row.
fn cells(w: &mut Win, row: usize, columns: std::ops::Range<f32>) -> Rect {
    let (start, end, next) = (w.at(row, columns.start), w.at(row, columns.end), w.at(row + 1, columns.start));
    Rect::from_min_max(pos2(start.x, start.y - (next.y - start.y) / 2.0), pos2(end.x, end.y + (next.y - start.y) / 2.0))
}

#[test]
fn every_mode_can_be_read_in_both_themes() {
    let mut seen = Vec::new();
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut w = vim("one two three\nfour five six\nseven\n");
        w.h.input_mut().system_theme = Some(theme);
        w.steps(2);
        let plain = cells(&mut w, 2, 6.0..12.0);
        for (keys, name, selected) in [
            ("", "NORMAL", None),
            ("d", "NORMAL", None),
            ("escape i", "INSERT", None),
            ("escape R", "REPLACE", None),
            ("escape l v l l", "VISUAL", Some(cells(&mut w, 0, 1.0..3.0))),
            ("escape V", "VISUAL LINE", Some(cells(&mut w, 0, 4.0..7.0))),
            ("escape ctrl+v j l l", "VISUAL BLOCK", Some(cells(&mut w, 1, 3.0..6.0))),
        ] {
            for key in keys.split(' ').filter(|k| !k.is_empty()) {
                if key.len() > 1 { w.press(key) } else { w.type_(key) }
            }
            w.shot(&format!("vim-read-{theme:?}-{}", name.replace(' ', "-").to_lowercase()));
            let picture = w.h.render().unwrap();
            let label = w.sign(name).rect.expand(2.0);
            seen.push((theme, name, "name", contrast_in(&picture, label)));
            if let Some(part) = selected {
                seen.push((theme, name, "selected letters", contrast_in(&picture, part)));
                seen.push((theme, name, "selected ground", apart(ground_in(&picture, part), ground_in(&picture, plain))));
            }
        }
        w.press("escape");
        for typed in [":set nu", "/tw"] {
            w.type_(typed);
            let picture = w.h.render().unwrap();
            let line = w.sign(typed).rect.expand(2.0);
            seen.push((theme, typed, "line", contrast_in(&picture, line)));
            w.press("escape");
        }
        // What was found shows in the text.
        w.type_("/o\n");
        let picture = w.h.render().unwrap();
        seen.push((theme, "/o", "found", apart(ground_in(&picture, cells(&mut w, 1, 1.0..2.0)), ground_in(&picture, plain))));
        w.shot(&format!("vim-read-{theme:?}-found"));
    }
    let least = |what: &str| match what {
        // The ground of what was found is lighter, and it has a frame.
        "selected ground" => 40.0,
        "found" => 24.0,
        _ => 4.5,
    };
    let poor: Vec<_> = seen.iter().filter(|(_, _, what, found)| *found < least(what)).collect();
    assert!(poor.is_empty(), "{poor:?}");
}

#[test]
fn what_stands_under_the_block_can_be_read() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut w = vim("// MMM\nlet M = 1;\n");
        w.h.input_mut().system_theme = Some(theme);
        for keys in ["$", "j0", "w"] {
            w.type_(keys);
            let caret = carets(&mut w, 0.5)[0];
            let found = contrast(&mut w, caret);
            assert!(found > 4.5, "{theme:?} {keys}: {found}");
        }
    }
}

#[test]
fn the_keys_so_far_show_until_the_command_is_complete() {
    let mut w = vim("one");
    w.type_("d");
    assert!(w.shows("d"));
    // The window loses the keyboard: nothing is left over.
    w.h.input_mut().focused = false;
    w.steps(2);
    assert!(!w.shows("d"));
    w.h.input_mut().focused = true;
    // Nor of the line at the bottom.
    w.type_(":w");
    assert!(w.shows(":w"));
    w.h.input_mut().focused = false;
    w.steps(2);
    assert!(!w.shows(":w") && w.shows("NORMAL"));
    w.h.input_mut().focused = true;
    w.type_("ld");
    w.press("escape");
    assert!(!w.shows("d"));
    // With other keys nothing of it is there.
    w.set("key_scheme", json!("notebrace"));
    assert!(!w.shows("NORMAL"));
    w.type_("x");
    assert_eq!(w.text(), "oxne");
}

#[test]
fn the_line_at_the_bottom_shows_what_is_typed_and_what_it_finds() {
    let mut w = vim("one two\nthree two\n");
    w.type_("/tw");
    assert!(w.shows("/tw") && !w.shows("COMMAND"));
    assert_eq!(named(&w, "Search").as_deref(), Some("/tw"));
    let found = |w: &mut Win| {
        let id = w.s().active_view().unwrap();
        w.s().marks(id, 0..18).len()
    };
    assert_eq!(found(&mut w), 2);
    // The caret is in the line, and the one in the text is gone.
    let line = w.sign("/tw").rect;
    let all = carets(&mut w, 1.0);
    assert!(all.len() == 1 && (all[0].center().x - line.right()).abs() < 2.0 && line.y_range().contains(all[0].center().y), "{all:?} {line:?}");
    assert!(carets(&mut w, 0.5).is_empty());
    w.shot("vim-search");
    w.press("enter");
    assert_eq!(w.marked(), "one |two\nthree two\n");
    assert!(w.shows("NORMAL"));
    w.type_(":no");
    assert_eq!(named(&w, "Command").as_deref(), Some(":no"));
    w.shot("vim-command");
    // An input method writes into the line, and shows what it is composing there.
    w.send(Event::Ime(ImeEvent::Preedit { text: "\u{e9}".into(), active_range_chars: None }));
    let drawn = w.sign("\u{e9}").rect;
    assert!(line.y_range().contains(drawn.center().y));
    w.send(Event::Ime(ImeEvent::Commit("\u{e9}t".into())));
    assert!(w.shows(":no\u{e9}t"));
    // Clicking elsewhere ends it.
    let at = w.at(0, 2.0);
    w.click(at);
    assert!(!w.shows(":no\u{e9}t") && w.marked().starts_with("on|e"));
    // So does a list that takes the keyboard.
    w.type_(":no");
    w.run("tools.commands", json!({}));
    w.press("escape");
    assert!(w.shows("NORMAL"));
}

#[test]
fn the_line_is_there_without_a_status_bar_and_when_it_is_long() {
    let mut w = vim("one");
    w.run("view.focusMode", json!({}));
    assert!(!w.shows("NORMAL"));
    w.type_(":");
    let long = "abcdefghij".repeat(30);
    w.type_(&long);
    let line = w.sign(&format!(":{long}")).rect;
    let caret = carets(&mut w, 1.0)[0];
    let window = w.h.ctx.content_rect();
    assert!(line.left() < 0.0 && window.contains_rect(caret) && line.bottom() > window.bottom() - 26.0, "{line:?} {caret:?}");
    w.press("escape");
    assert!(!w.shows(&format!(":{long}")));
}

#[test]
fn secrets_in_the_line_at_the_bottom_are_stars() {
    let mut w = vim("one");
    w.set("hide_secrets", json!(true));
    let secret = concat!("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789");
    w.type_(&format!(":{secret}"));
    let drawn: Vec<String> = w.written().into_iter().map(|t| t.text).collect();
    assert!(drawn.contains(&":********".to_owned()) && !drawn.iter().any(|t| t.contains("abcdefghijkl")), "{drawn:?}");
    let (line, caret) = (w.sign(":********").rect, carets(&mut w, 1.0)[0]);
    assert!((caret.center().x - line.right()).abs() < 2.0);
}

#[test]
fn the_mouse_points_and_selects_as_in_vim() {
    let mut w = vim("one two three\n");
    let (two, end, behind) = (w.at(0, 4.4), w.at(0, 6.4), w.at(0, 20.0));
    w.click(behind);
    assert_eq!(w.marked(), "one two thre|e\n");
    w.drag(two, end, Modifiers::NONE);
    assert_eq!(w.marked(), "one [tw]o three\n");
    assert!(w.shows("VISUAL"));
    w.type_("x");
    assert_eq!(w.marked(), "one |o three\n");
    let word = w.at(0, 7.5);
    w.clicks(word, 2);
    assert_eq!(w.marked(), "one o [three]\n");
    w.click(two);
    assert!(w.shows("NORMAL"));
    w.type_("i");
    w.click(behind);
    assert_eq!(w.marked(), "one o three|\n");
    assert!(w.shows("INSERT"));
}

#[test]
fn keys_count_by_their_place_where_letters_are_not_latin() {
    let mut w = vim("one two");
    let mut key = |key: egui::Key, shift: bool, typed: &str| {
        let modifiers = Modifiers { shift, ..Modifiers::NONE };
        let event = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
        w.h.input_mut().events.extend([event(true), Event::Text(typed.into()), event(false)]);
        w.steps(1);
        w.marked()
    };
    assert_eq!(key(egui::Key::L, false, "\u{434}"), "o|ne two");
    assert_eq!(key(egui::Key::Num4, true, ";"), "one tw|o");
    assert_eq!(key(egui::Key::V, true, "\u{41c}"), "[one two]");
    assert_eq!(key(egui::Key::Semicolon, true, "\u{416}"), "[one two]");
    assert!(w.written().iter().any(|t| t.text.starts_with(':')));
}

#[test]
fn two_keys_at_once_and_a_paste_of_nothing() {
    let mut w = vim("one two");
    let push = |w: &mut Win, event: Event| w.h.input_mut().events.push(event);
    // A key with Control brings no text: the letter after it is one of its own.
    let ctrl = Modifiers { ctrl: true, command: !MAC, ..Modifiers::NONE };
    let press = |key: egui::Key, modifiers: Modifiers| Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    push(&mut w, press(egui::Key::V, ctrl));
    push(&mut w, press(egui::Key::L, Modifiers::NONE));
    push(&mut w, Event::Text("l".into()));
    w.steps(1);
    assert!(w.shows("VISUAL BLOCK"));
    assert_eq!(w.marked(), "[on]e two");
    w.press("escape");
    // Where Control+V pastes, the system sends what there is instead of the key.
    if !MAC {
        let image = egui::ColorImage::filled([1, 1], Color32::WHITE);
        w.send(Event::PasteImage(std::sync::Arc::new(image)));
        w.steps(1);
        assert!(w.shows("VISUAL BLOCK"));
    }
}

#[test]
fn an_input_method_composes_only_where_text_is_typed() {
    let mut w = vim("one");
    let composes = |w: &Win| w.h.output().platform_output.ime.is_some();
    assert!(!composes(&w));
    for (keys, on) in [("i", true), (":", false)] {
        w.type_(keys);
        assert_eq!(composes(&w), on || keys == ":", "{keys}");
        w.press("escape");
        assert!(!composes(&w));
    }
    w.type_("r");
    assert!(composes(&w));
    w.press("escape");
    w.set("key_scheme", json!("sublime"));
    assert!(composes(&w));
}

#[test]
fn the_settings_of_vim_say_when_they_count() {
    let mut w = Win::sized(vec2(1100.0, 900.0), 1.0);
    w.run("settings.open", json!({"page": "keys"}));
    w.wheel(pos2(700.0, 600.0), vec2(0.0, 2000.0));
    let note = "Counts only while \u{201c}Key scheme\u{201d} is Vim.";
    assert_eq!(w.written().iter().filter(|t| t.text == note).count(), 3, "{:?}", w.written().iter().map(|t| t.text.clone()).collect::<Vec<_>>());
    w.shot("vim-settings");
    w.set("key_scheme", json!("vim"));
    assert!(w.shows("Ctrl keys as in Vim") && !w.shows(note));
}
