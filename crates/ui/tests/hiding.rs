//! What a stream would show: pictures of two windows that differ only in their secrets must be the
//! same.
mod common;

use common::Win;
use egui::{Modifiers, Pos2, pos2, vec2};
use notebrace_engine::PaletteKind;
use notebrace_engine::display::Piece;
use notebrace_engine::text::{Sel, Selections};
use serde_json::json;

fn at(w: &mut Win, row: usize, column: f32) -> Pos2 {
    let caret = w.ui().place_of(row, column).expect("the text shows");
    pos2(caret.x, caret.y)
}

fn pixels(w: &mut Win) -> Vec<u8> {
    w.steps(2);
    // Also that of a field.
    w.h.ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
    w.steps(2);
    w.h.render().expect("a picture").into_raw()
}

type Step = (&'static str, fn(&mut Win, &str));

fn by_name(w: &mut Win, query: &str) {
    w.s().show_palette(PaletteKind::ByName(String::new()));
    w.s().palette_type(query);
}

/// Pictures after each of `steps`, for a window that hides secrets or not.
fn pictures(steps: &[Step], secret: &str, hide: bool) -> Vec<Vec<u8>> {
    let files = [
        (
            ".env",
            "# Local\nDB_PASSWORD=SECRET\nexport API_TOKEN='SECRET' # for tests\nURL=postgres://me:SECRET@db/x\nAGAIN=(SECRET)\nKEY=\"SECRET\nSECRET\"\n",
        ),
        ("app.yaml", "shop: here\npassword:\n  SECRET\nname: me\npasswords:\n  - SECRET # old\n"),
        ("notes.md", "# Password: SECRET\n\nIt opens with SECRET, they say.\n"),
    ]
    .map(|(name, text)| (name, text.replace("SECRET", secret)));
    let mut w = Win::sized(vec2(900.0, 500.0), 1.0).with_files(&files.each_ref().map(|(name, text)| (*name, text.as_str())));
    w.set("hide_secrets", json!(hide));
    // Pictures of a caret that fades depend on when they are taken.
    w.set("caret_motion", json!("steady"));
    w.open(".env");
    w.until("all files are read", |s| s.bg.symbols.progress() == (3, 3) && (!hide || s.veiled(secret) != secret));
    let picture = |(_, step): &Step| {
        step(&mut w, secret);
        pixels(&mut w)
    };
    steps.iter().map(picture).collect()
}

#[test]
fn pictures_do_not_tell_secrets_nor_their_length() {
    let steps: &[Step] = &[
        ("the text", |_, _| {}),
        ("a caret behind it", |w, _| {
            w.run("go.line", json!({"line": 2}));
            w.run("caret.moveTo", json!({"to": "hardLineEnd"}));
        }),
        ("a double click", |w, _| {
            let stars = at(w, 1, 15.0);
            w.clicks(stars, 2);
        }),
        ("a selection that ends in it", |w, _| {
            let (from, to) = (at(w, 1, 3.0), at(w, 2, 20.0));
            w.drag(from, to, Modifiers::NONE);
        }),
        ("carets on many lines", |w, _| w.run("select.splitIntoLines", json!({}))),
        ("keys that go into it", |w, _| {
            let before = at(w, 4, 7.0);
            w.click(before);
            w.press("shift+right shift+right");
        }),
        ("a list of lines", |w, _| by_name(w, ":2")),
        ("a list of places", |w, _| by_name(w, "#PASSWORD")),
        ("what was copied", |w, _| {
            w.s().palette_cancel();
            w.run("select.all", json!({}));
            w.run("edit.copy", json!({}));
            w.run("go.line", json!({"line": 2}));
            w.s().show_palette(PaletteKind::ClipboardHistory);
        }),
        ("the old text of a change", |w, _| {
            w.s().palette_cancel();
            w.run("go.line", json!({"line": 2}));
            w.run("lines.delete", json!({}));
            w.until("the change is known", |s| s.current().is_ok_and(|(_, d)| !d.hunks.is_empty()));
            w.run("diff.toggleHunk", json!({"line": 1}));
        }),
        ("values below their names", |w, _| w.open("app.yaml")),
        ("a line that wraps", |w, _| {
            w.set("wrap_lines", json!(true));
            w.set("wrap_column", json!(20));
        }),
        ("a file that counts as large", |w, _| w.set("large_file_limit", json!(10))),
        ("a heading", |w, _| {
            w.set("large_file_limit", json!(1_000_000));
            w.open("notes.md");
            by_name(w, "@");
        }),
        ("output", |w, secret| {
            w.s().palette_cancel();
            w.s().print(&format!("connected with {secret} now\n"));
            w.run("view.panel", json!({"panel": "output"}));
        }),
        ("the name of a new text", |w, secret| {
            w.run("file.new", json!({}));
            w.s().run("text.insert", &json!({"characters": secret})).unwrap();
        }),
        ("a question about it", |w, _| w.run("file.close", json!({}))),
    ];
    let two = |hide: bool| ["hunter2Hunter2", "aBc9-xYz7-0123456789-QwErTy"].map(|secret| pictures(steps, secret, hide));
    let differ = |[one, other]: [Vec<Vec<u8>>; 2]| -> Vec<&str> {
        steps.iter().zip(one.iter().zip(&other)).filter(|(_, (a, b))| a != b).map(|((what, _), _)| *what).collect()
    };
    assert_eq!(differ(two(true)), [""; 0]);
    let all: Vec<&str> = steps.iter().map(|(what, _)| *what).collect();
    assert_eq!(differ(two(false)), all, "where secrets do not show at all, the test proves nothing");
}

#[test]
fn the_status_bar_counts_what_shows() {
    let mut w = Win::project(&[("app.yaml", "password: plum-Orchard-42 # old\nuser: me\n")]);
    w.open("app.yaml");
    let view = w.s().active_view().unwrap();
    for (hide, sels, says) in [
        (false, vec![(31, 31)], "1 : 32"),
        (true, vec![(31, 31)], "1 : 25"),
        (true, vec![(10, 10)], "1 : 11"),
        (false, vec![(10, 25)], "15 characters"),
        (true, vec![(10, 25)], "Selected in 1 line"),
        (false, vec![(0, 36)], "36 characters in 2 lines"),
        (true, vec![(0, 36)], "Selected in 2 lines"),
        (false, vec![(0, 25), (32, 36)], "2 selections, 29 characters"),
        (true, vec![(0, 25), (32, 36)], "2 selections"),
        (true, vec![(0, 8), (32, 36)], "2 selections, 12 characters"),
        (true, vec![(0, 0), (32, 32)], "2 selections"),
        (true, vec![(32, 40)], "8 characters"),
    ] {
        w.set("hide_secrets", json!(hide));
        let sels = sels.into_iter().map(|(from, to)| Sel::new(from, to)).collect();
        w.s().select_by_mouse(view, Selections::from_vec(sels).unwrap(), false);
        w.steps(2);
        assert!(w.shows(says), "{hide} {says}");
    }
    // A double click takes all of the stars.
    let stars = at(&mut w, 0, 12.0);
    w.clicks(stars, 2);
    assert_eq!(w.marked(), "password: [plum-Orchard-42] # old\nuser: me\n");
}

#[test]
fn a_click_on_the_dots_opens_the_word() {
    let number = format!("0x{}", "1a2B".repeat(40));
    let mut w = Win::project(&[("a.rs", &format!("let a = {number};\nlet b = 2;\n"))]);
    w.open("a.rs");
    w.steps(3);
    w.shot("long-value");
    let short = |w: &mut Win| {
        let (view, doc) = w.current();
        view.display.pieces(&doc.buffer, &view.display.row(&doc.buffer, 0)).iter().any(|p| matches!(p, Piece::Hole(..)))
    };
    assert!(short(&mut w));
    // Eight columns before the number, ten of it, and the dots.
    let dots = at(&mut w, 0, 19.5);
    w.click(dots);
    w.steps(2);
    assert!(!short(&mut w), "a click opens it");
    w.run("caret.moveTo", json!({"to": "fileEnd"}));
    w.steps(2);
    assert!(short(&mut w), "it closes when the caret leaves");
    assert!(w.text().contains(&number));
    // Beside the dots the caret goes where the click was.
    let before = at(&mut w, 0, 12.1);
    w.click(before);
    w.steps(2);
    assert!(short(&mut w));
    assert_eq!(w.current().0.sels.newest().head, 12);
}

#[test]
fn the_page_of_this_shows_what_it_does() {
    let mut w = Win::sized(vec2(1280.0, 800.0), 1.0);
    w.run("settings.open", json!({"page": "secrets"}));
    w.steps(5);
    let plain = pixels(&mut w);
    w.set("hide_secrets", json!(true));
    w.steps(5);
    w.shot("settings-secrets-hidden");
    assert!(plain != pixels(&mut w));
}
