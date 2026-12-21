//! Files shown as bytes in the real window: every form in both themes, the mouse, the keys and small
//! windows.
mod common;

use std::io::{Seek, SeekFrom, Write};
use std::time::{Duration, Instant};

use common::{HOME, MAC, Win};
use egui::{Modifiers, PointerButton, Pos2, Vec2, vec2};
use notebrace_engine::bytes::{BytesView, Shown};
use notebrace_engine::{Request, Session};
use serde_json::json;

const ALT: Modifiers = if MAC { Modifiers::ALT } else { Modifiers { alt: true, shift: true, ..Modifiers::NONE } };

/// A file with something of everything: a head, text, numbers, zeros and noise.
fn sample() -> Vec<u8> {
    let mut out = b"\x7fAPP\x01\x02\0\0".to_vec();
    out.extend((0..40_u32).flat_map(|n| (n * 771).to_le_bytes()));
    out.extend(b"A readable part of this file\0and another one\0\0\0\0");
    out.extend("wide text".encode_utf16().flat_map(u16::to_le_bytes));
    out.extend([0; 3000]);
    let mut seed = 7_u32;
    out.extend((0..9000).map(|_| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as u8
    }));
    out.extend([0xFF; 2000]);
    out.extend((0..120).flat_map(|n| format!("entry {n}: {}\n", n * 37).into_bytes()));
    out
}

fn window(size: Vec2, name: &str, bytes: &[u8]) -> Win {
    let mut w = Win::sized(size, 1.0).with_files(&[]);
    // Pictures of a caret that blinks depend on when they are taken.
    w.set("caret_motion", json!("steady"));
    std::fs::write(w.root.join(name), bytes).unwrap();
    w.open(name);
    w.steps(3);
    w
}

fn shown(w: &mut Win) -> BytesView {
    let id = w.s().active_view().unwrap();
    *w.s().bytes(id).expect("bytes").0
}

/// The caret and the other end of the selection.
fn at(w: &mut Win) -> (u64, u64) {
    let v = shown(w);
    (v.head, v.anchor)
}

fn digits(w: &mut Win, at: u64) -> Pos2 {
    w.ui().place_of_byte(at, false).expect("the byte shows")
}

fn character(w: &mut Win, at: u64) -> Pos2 {
    w.ui().place_of_byte(at, true).expect("the byte shows")
}

fn pixels(w: &mut Win) -> Vec<u8> {
    w.steps(3);
    w.h.render().expect("a picture").into_raw()
}

/// What was copied since the last time.
fn copied(w: &mut Win) -> Option<String> {
    w.steps(1);
    w.ui().host_requests().into_iter().rev().find_map(|r| if let Request::SetClipboard(text) = r { Some(text) } else { None })
}

fn is_done(s: &mut Session) -> bool {
    let id = s.active_view().unwrap();
    s.bytes(id).is_some_and(|(_, b)| b.summed().is_none() && !b.is_listing() && !b.is_counting())
}

/// Waits until the picture is read, or there is a word about why not.
fn read_picture(w: &mut Win) {
    let start = Instant::now();
    while w.find("Reading the picture").is_some() {
        assert!(start.elapsed() < Duration::from_secs(20), "the picture is never read");
        std::thread::sleep(Duration::from_millis(5));
        w.steps(1);
    }
}

#[test]
fn every_form_draws_in_both_themes() {
    for theme in ["Clay Dark", "Clay Light"] {
        let mut w = window(vec2(1200.0, 760.0), "sample.bin", &sample());
        w.set("theme", json!(theme));
        let shade = theme.rsplit(' ').next().unwrap().to_lowercase();
        w.run("go.offset", json!({"offset": "0xB3"}));
        let mut seen = vec![pixels(&mut w)];
        for form in ["Bits", "Text", "Map"] {
            w.click_on(&format!("View: {form}"));
            w.until("it is read", is_done);
            assert_eq!(shown(&mut w).shown.label(), form);
            w.shot(&format!("bytes-{}-{shade}", form.to_lowercase()));
            seen.push(pixels(&mut w));
        }
        w.click_on("View: Hex");
        seen.dedup();
        assert_eq!(seen.len(), 4);
        assert!(w.find("View: Picture").is_none(), "it is no picture");
    }
}

#[test]
fn the_mouse_selects_in_both_columns() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &sample());
    let width = shown(&mut w).width;
    assert_eq!(width, 16);
    let there = digits(&mut w, 37);
    w.click(there);
    assert_eq!(at(&mut w), (37, 37));
    let there = character(&mut w, 70);
    w.click(there);
    assert_eq!(at(&mut w), (70, 70));
    // Dragging takes both ends, forwards and backwards, and from either column.
    let (from, to) = (digits(&mut w, 20), digits(&mut w, 41));
    w.drag(from, to, Modifiers::NONE);
    assert_eq!(at(&mut w), (41, 20));
    let (from, to) = (character(&mut w, 41), character(&mut w, 3));
    w.drag(from, to, Modifiers::NONE);
    assert_eq!(at(&mut w), (3, 41));
    let there = digits(&mut w, 10);
    w.click_with(there, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(at(&mut w), (10, 41));
    // Two clicks take a block, three a row, and so does one on the offset.
    w.run("bytes.block", json!({"size": 4}));
    let there = digits(&mut w, 22);
    w.clicks(there, 2);
    assert_eq!(at(&mut w), (23, 20));
    w.clicks(there, 3);
    assert_eq!(at(&mut w), (31, 16));
    let offset = digits(&mut w, 48) - vec2(90.0, 0.0);
    w.click(offset);
    assert_eq!(at(&mut w), (63, 48));
    w.shot("bytes-row-selected");
}

#[test]
fn a_rectangle_is_selected_and_copied_as_its_rows() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &(0..=255).collect::<Vec<u8>>());
    let (from, to) = (digits(&mut w, 18), digits(&mut w, 53));
    w.drag(from, to, ALT);
    let v = shown(&mut w);
    assert!(v.rect && (v.head, v.anchor) == (53, 18), "{v:?}");
    w.shot("bytes-rectangle");
    w.press(if MAC { "super+c" } else { "ctrl+c" });
    assert_eq!(copied(&mut w).as_deref(), Some("12 13 14 15\n22 23 24 25\n32 33 34 35"));
    let (from, to) = (character(&mut w, 0x41), character(&mut w, 0x53));
    w.drag(from, to, ALT);
    w.run("bytes.copy", json!({"as": "text"}));
    assert_eq!(copied(&mut w).as_deref(), Some("ABC\nQRS"));
    // A plain click ends it.
    let there = digits(&mut w, 100);
    w.click(there);
    assert!(shown(&mut w).is_caret());
}

#[test]
fn the_keys_go_through_the_bytes_and_their_controls() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &sample());
    w.press("right right down shift+right shift+down");
    assert_eq!(at(&mut w), (35, 18));
    let end = sample().len() as u64 - 1;
    w.press(if MAC { "super+down" } else { "ctrl+end" });
    assert_eq!(at(&mut w), (end, end));
    assert!(w.ui().place_of_byte(end, false).is_some(), "the end is in sight");
    w.press(&format!("pageup {HOME}"));
    let head = at(&mut w).0;
    assert!(head < end - 200 && w.ui().place_of_byte(head, false).is_some());
    w.type_("x");
    assert!(w.ui().message().is_some_and(|m| m.contains("cannot be changed")), "{:?}", w.ui().message());
    // Tab goes to the views, the arrows and Enter choose one, Escape goes back to the bytes.
    let before = at(&mut w);
    w.press("tab");
    w.shot("bytes-keyboard");
    w.press("tab enter");
    assert_eq!(shown(&mut w).shown, Shown::Bits);
    w.press("escape right");
    assert_eq!(at(&mut w).0, before.0 + 1);
    // After the bar come the values of the panel.
    w.press(&format!("{HOME} tab tab tab tab tab tab enter"));
    let head = at(&mut w).0;
    assert_eq!(copied(&mut w), Some(head.to_string()));
    w.press("tab enter escape");
    assert_eq!(copied(&mut w), Some(format!("0x{head:X}")));
    w.run("caret.set", json!({"offset": before.0 + 1}));
    // Shift+Tab starts with the last value of the panel, which Enter copies.
    w.press("shift+tab enter");
    assert!(copied(&mut w).is_some());
    w.press("escape left");
    assert_eq!(at(&mut w), before);
    // The menu of the rows opens and works without the mouse.
    w.press("tab tab tab tab tab enter");
    assert!(w.find("Blocks of 4 Bytes").is_some());
    w.press("tab tab");
    w.shot("bytes-keyboard-menu");
    w.press("enter");
    assert_eq!((shown(&mut w).columns.row, shown(&mut w).width), (8, 8));
    w.press("escape right");
    assert_eq!(at(&mut w).0, before.0 + 1);
}

#[test]
fn values_are_shown_and_copied() {
    let mut w = window(vec2(1200.0, 820.0), "a.bin", &[0x34, 0x12, 0, 0, 0, 0, 0, 0, 0x4D, 0x5A]);
    for label in ["Offset, hexadecimal: 0x0", "Unsigned 16 bits: 4660", "Binary: 0011 0100", "UTF-8: 4  U+0034"] {
        assert!(w.find(label).is_some(), "{label}");
    }
    w.click_on("Unsigned 16 bits: 4660");
    assert_eq!(copied(&mut w).as_deref(), Some("4660"));
    assert_eq!(w.ui().message(), Some("Copied 4660"));
    w.click_on("Order of bytes: Big Endian");
    assert!(w.find("Unsigned 16 bits: 13330").is_some());
    let (from, to) = (digits(&mut w, 1), digits(&mut w, 4));
    w.drag(from, to, Modifiers::NONE);
    assert!(w.find("Selected: 4").is_some() && w.find("Offset, hexadecimal: 0x1").is_some());
    assert!(w.find("4 bytes selected at 0x1").is_some(), "in the status bar");
    // Near the end there are not enough bytes for all of it.
    w.run("go.offset", json!({"offset": "9"}));
    assert!(w.find("Unsigned 32 bits: \u{2013}").is_some() && w.find("UTF-8: Z  U+005A").is_some());
    w.shot("bytes-values");
}

#[test]
fn a_click_in_the_list_and_on_the_map_goes_to_the_place() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &sample());
    w.click_on("View: Text");
    w.until("the list is there", is_done);
    let part = w.find("and another one at 0xC5").expect("the string is in the list");
    w.click(part);
    assert_eq!((shown(&mut w).shown, at(&mut w)), (Shown::Hex, (0xC5 + 14, 0xC5)));
    assert!(w.ui().place_of_byte(0xC5, true).is_some());
    w.click_on("View: Map");
    w.until("the map is there", is_done);
    w.steps(2);
    // The first tile is at the top left, under the line that says how much a tile is.
    let hint = w.find("Each tile is 256 bytes of the file").expect("the line over the map");
    let side = w.find("View: Hex").unwrap().x - 26.0;
    w.hover(Pos2::new(side + 48.0, hint.y + 26.0));
    w.steps(40);
    w.shot("bytes-map-hover");
    w.click(Pos2::new(side + 48.0, hint.y + 26.0));
    assert_eq!((shown(&mut w).shown, at(&mut w).0 % 256, at(&mut w).0 > 0), (Shown::Hex, 0, true));
}

#[test]
fn a_picture_shows_fitted_or_at_its_size() {
    let mut picture = image::RgbaImage::new(1600, 1000);
    for (x, y, point) in picture.enumerate_pixels_mut() {
        let inside = (x as f32 - 800.0).hypot(y as f32 - 500.0) < 420.0;
        *point = image::Rgba([(x / 7) as u8, (y / 4) as u8, 160, if inside { 255 } else { 0 }]);
    }
    for format in ["png", "jpg", "gif", "bmp", "webp", "ico"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("a.{format}"));
        let small = image::imageops::thumbnail(&picture, 160, 100);
        match format {
            "jpg" => image::DynamicImage::ImageRgba8(picture.clone()).into_rgb8().save(&path).unwrap(),
            "ico" => image::imageops::thumbnail(&picture, 64, 64).save(&path).unwrap(),
            "gif" => small.save(&path).unwrap(),
            _ => picture.save(&path).unwrap(),
        }
        let mut w = window(vec2(1000.0, 640.0), &format!("a.{format}"), &std::fs::read(&path).unwrap());
        assert_eq!(shown(&mut w).shown, Shown::Picture, "{format}");
        read_picture(&mut w);
        let size = match format {
            "ico" => "64 \u{d7} 64",
            "gif" => "160 \u{d7} 100",
            _ => "1,600 \u{d7} 1,000",
        };
        let kinds = [
            ("png", "PNG picture"),
            ("jpg", "JPEG picture"),
            ("gif", "GIF picture"),
            ("bmp", "BMP picture"),
            ("webp", "WebP picture"),
            ("ico", "Icon"),
        ];
        let kind = kinds.iter().find(|k| k.0 == format).unwrap().1;
        assert!(w.find(&format!("{kind}, {size} pixels")).is_some(), "{format}");
        let fitted = pixels(&mut w);
        w.shot(&format!("bytes-picture-{format}"));
        w.click_on("Size: 1:1");
        assert!(pixels(&mut w) != fitted, "{format}");
        if format == "png" {
            w.shot("bytes-picture-whole");
        }
        // Escape and the other views still work.
        w.click_on("View: Hex");
        assert!(w.ui().place_of_byte(0, false).is_some());
    }
}

/// The ground under the clear parts of a picture is checked, light in a light theme and dark in a dark one.
#[test]
fn a_clear_picture_shows_the_ground_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    image::RgbaImage::new(64, 64).save(&path).unwrap();
    let mut w = window(vec2(900.0, 500.0), "a.png", &std::fs::read(&path).unwrap());
    read_picture(&mut w);
    for (theme, light) in [("Clay Dark", false), ("Clay Light", true), ("Clay Dark", false)] {
        w.set("theme", json!(theme));
        let (image, at) = (w.h.render().unwrap(), place_of_picture(&w).center());
        let [one, next] = [-4.0, 4.0].map(|x| image.get_pixel((at.x + x) as u32, at.y as u32 + 4)[0]);
        assert!(one != next && (one > 128) == light && (next > 128) == light, "{theme}: {one} beside {next}");
    }
}

#[test]
fn a_damaged_picture_says_so() {
    let mut w = window(vec2(900.0, 500.0), "a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR and no more");
    read_picture(&mut w);
    w.shot("bytes-picture-damaged");
    assert!(w.find("This picture cannot be shown: unexpected end of file").is_some() && w.find("View: Hex").is_some());
    // Sizes no picture can have, and one that would take many gigabytes.
    let bmp = |wide: i32, high: i32| {
        // The size of the file, where the points start, and forty bytes about the picture.
        let head = [154, 0, 54, 40, wide, high, 1 | 24 << 16, 0, 0, 0, 0, 0, 0];
        [b"BM".as_slice(), &head.map(i32::to_le_bytes).concat(), &[0x55; 100]].concat()
    };
    for (wide, high) in [(0, 0), (0, 5), (5, 0), (i32::MAX, i32::MAX), (i32::MIN, i32::MIN), (60_000, 60_000)] {
        std::fs::write(w.root.join("b.bmp"), bmp(wide, high)).unwrap();
        w.open("b.bmp");
        w.steps(2);
        assert_eq!(shown(&mut w).shown, Shown::Picture);
        read_picture(&mut w);
        assert!(w.find(&format!("BMP picture, {wide} \u{d7} {high} pixels")).is_none(), "{wide} {high}");
        w.run("file.close", json!({}));
    }
}

#[test]
fn the_menu_copies_in_every_form() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", b"\0\0\0Hello\0\0");
    let (from, to) = (digits(&mut w, 3), digits(&mut w, 7));
    w.drag(from, to, Modifiers::NONE);
    let inside = digits(&mut w, 5);
    for (label, want) in [
        ("Copy", "48 65 6c 6c 6f"),
        ("Copy as Text", "Hello"),
        ("Copy as Python Bytes", "b\"Hello\""),
        ("Copy as Base64", "SGVsbG8="),
        ("Copy as C Array", "unsigned char bytes[5] = {\n    0x48, 0x65, 0x6c, 0x6c, 0x6f,\n};"),
        ("Copy as Rust Array", "let bytes: [u8; 5] = [\n    0x48, 0x65, 0x6c, 0x6c, 0x6f,\n];"),
    ] {
        w.click_with(inside, PointerButton::Secondary, Modifiers::NONE);
        if label == "Copy" {
            w.shot("bytes-menu");
        }
        w.click_on(label);
        assert_eq!(copied(&mut w).as_deref(), Some(want), "{label}");
    }
    assert_eq!(at(&mut w), (7, 3), "what is selected stays");
    // Elsewhere the menu is about the byte under the mouse.
    let other = digits(&mut w, 1);
    w.click_with(other, PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(at(&mut w), (1, 1));
    w.click_on("Show as Text");
    assert!(w.text().contains("Hello"));
    w.run("view.asBytes", json!({}));
    w.click_on("Rows: 16 bytes in a row");
    w.click_on("Blocks of 4 Bytes");
    assert_eq!(shown(&mut w).columns.block, 4);
    assert!(w.find("Rows: 16 bytes in a row, blocks of 4").is_some());
}

#[test]
fn find_marks_matches_and_goes_to_them() {
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &sample());
    let plain = pixels(&mut w);
    w.run("find.show", json!({"panel": "find"}));
    w.steps(2);
    w.type_("00 00");
    w.until("the matches are counted", is_done);
    assert!(w.s().find.means_bytes() && at(&mut w).0 > 0);
    w.shot("bytes-find");
    assert!(pixels(&mut w) != plain);
    w.click_on("Look for bytes, such as de ad be ef");
    assert!(!w.s().find.means_bytes());
    w.press("escape");
    assert!(w.s().panel.is_none());
    w.press("right");
}

#[test]
fn small_windows_and_groups_have_room_for_bytes() {
    for (i, size) in [vec2(1600.0, 900.0), vec2(700.0, 420.0), vec2(420.0, 300.0), vec2(220.0, 160.0), vec2(120.0, 80.0)].into_iter().enumerate() {
        let mut w = window(size, "a.bin", &sample());
        for form in Shown::ALL {
            if form != Shown::Picture {
                w.run("bytes.show", json!({"as": form.name()}));
                w.steps(4);
                w.shot(&format!("bytes-small-{i}-{}", form.name()));
            }
        }
        w.run("bytes.show", json!({"as": "hex"}));
        w.run("bytes.row", json!({"bytes": 32}));
        w.run("go.offset", json!({"offset": "0x41F"}));
        w.steps(2);
        if size.x > 200.0 {
            assert!(w.ui().place_of_byte(0x41F, false).is_some(), "{size}");
        }
        // The panel is there only where there is room for it.
        assert_eq!(w.find("Read As").is_some(), size.x - if size.x > 700.0 { 220.0 } else { 0.0 } >= 700.0 && size.x > 900.0, "{size}");
    }
}

#[test]
fn bytes_and_text_stand_side_by_side() {
    let mut w = Win::project(&[("a.txt", "one\ntwo\nthree\n")]);
    w.open("a.txt");
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.run("tab.duplicate", json!({}));
    w.run("pane.moveTab", json!({"index": 1}));
    w.run("view.asBytes", json!({}));
    w.steps(3);
    w.shot("bytes-beside-text");
    let there = digits(&mut w, 5);
    w.click(there);
    assert_eq!(at(&mut w).0, 5);
}

#[test]
fn two_groups_one_above_the_other_show_bytes() {
    let mut w = window(vec2(900.0, 800.0), "a.bin", &sample());
    w.run("view.panes", json!({"panes": "two-stacked"}));
    w.run("tab.duplicate", json!({}));
    w.run("pane.moveTab", json!({"index": 1}));
    for form in ["map", "text", "hex"] {
        for view in w.s().views.keys().copied().collect::<Vec<_>>() {
            w.s().show_bytes_as(view, Shown::ALL.into_iter().find(|s| s.name() == form).unwrap());
        }
        w.steps(4);
        w.shot(&format!("bytes-stacked-{form}"));
    }
    let there = digits(&mut w, 5);
    w.click(there);
    let heads: Vec<u64> = w.s().views.values().filter_map(|v| v.bytes.map(|b| b.head)).collect();
    assert!(heads.contains(&5) && heads.contains(&0), "{heads:?}");
}

#[test]
fn saving_what_is_no_text_asks_first() {
    let mut w = window(vec2(900.0, 500.0), "a.bin", b"\0one\r\ntwo\nthree\r\n");
    // The question shows the sign for unreadable bytes, and not every system has a font for it.
    w.h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    w.run("view.asText", json!({}));
    w.type_("x");
    w.run("file.save", json!({}));
    w.steps(2);
    w.shot("bytes-save-question");
    let on_disk = |w: &Win| std::fs::read(w.root.join("a.bin")).unwrap();
    assert_eq!(on_disk(&w), b"\0one\r\ntwo\nthree\r\n");
    w.click_on("Save Anyway");
    w.steps(2);
    assert_eq!(on_disk(&w), b"x\0one\r\ntwo\r\nthree\r\n");
}

#[test]
fn secrets_do_not_show_as_bytes() {
    let window = |secret: &str, hide: bool| {
        let mut w = Win::sized(vec2(900.0, 500.0), 1.0).with_files(&[(".env", &format!("KEY={secret}\n"))]);
        w.set("hide_secrets", json!(hide));
        w.calm();
        w.open(".env");
        w.run("view.asBytes", json!({}));
        w
    };
    let mut seen = Vec::new();
    for secret in ["hunter2Hunter2", "aBc9-xYz7-0123"] {
        let mut w = window(secret, true);
        assert!(w.find("This file may hold secrets. Its bytes are hidden while Hide Secrets is on.").is_some());
        for form in ["hex", "bits", "text", "map"] {
            w.run("bytes.show", json!({"as": form}));
            w.steps(10);
            assert!(w.find("Read As").is_none());
            seen.push((form, pixels(&mut w)));
        }
        w.shot("bytes-hidden");
        w.press(if MAC { "super+c" } else { "ctrl+c" });
        assert!(copied(&mut w).is_none());
    }
    for i in 0..4 {
        let (form, one, other) = (seen[i].0, &seen[i].1, &seen[i + 4].1);
        let points = one.chunks(4).zip(other.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| (at % 900, at / 900));
        let (x, y): (Vec<_>, Vec<_>) = points.unzip();
        assert_eq!((x.len(), x.iter().min(), x.iter().max(), y.iter().min(), y.iter().max()), (0, None, None, None, None), "{form} differs");
    }
    assert!(pixels(&mut window("hunter2Hunter2", false)) != pixels(&mut window("aBc9-xYz7-0123", false)), "otherwise this proves nothing");
}

#[test]
fn a_file_without_bytes_says_so() {
    let mut w = window(vec2(900.0, 500.0), "a.bin", b"");
    w.run("view.asBytes", json!({}));
    assert!(w.find("This file is empty.").is_some());
}

fn top(w: &mut Win) -> f64 {
    let id = w.s().active_view().unwrap();
    w.s().view(id).unwrap().scroll_row
}

fn hold(w: &mut Win, at: Pos2, pressed: bool) {
    w.button(at, PointerButton::Primary, pressed, Modifiers::NONE);
}

#[test]
fn the_bar_beside_bytes_is_dragged() {
    let mut w = window(vec2(1200.0, 400.0), "a.bin", &sample());
    // Beside the digits there is the panel with what they mean.
    for (form, right) in [("hex", 1200.0 - 268.0), ("text", 1200.0)] {
        w.run("bytes.show", json!({"as": form}));
        w.until("the list is there", is_done);
        let bar = |y: f32| Pos2::new(right - 5.0, y);
        assert_eq!(top(&mut w), 0.0, "{form}");
        w.hover(bar(300.0));
        hold(&mut w, bar(300.0), true);
        let half = top(&mut w);
        assert!(half > 20.0, "{form}: {half}");
        w.hover(bar(310.0));
        assert!(top(&mut w) > half, "{form}");
        w.hover(bar(0.0));
        assert_eq!(top(&mut w), 0.0, "{form}");
        hold(&mut w, bar(0.0), false);
    }
}

#[test]
fn rows_wider_than_their_tab_are_moved_sideways() {
    let mut w = window(vec2(690.0, 420.0), "a.bin", &sample());
    w.run("bytes.row", json!({"bytes": 32}));
    let before = digits(&mut w, 0);
    let bar = |by: f32| Pos2::new(before.x + by, 420.0 - 26.0 - 5.0);
    w.drag(bar(0.0), bar(100.0), Modifiers::NONE);
    assert!(w.ui().place_of_byte(0, false).is_none_or(|now| now.x < before.x - 50.0));
    assert_eq!(at(&mut w), (0, 0), "nothing is selected with it");
    w.drag(bar(100.0), bar(-100.0), Modifiers::NONE);
    assert_eq!(digits(&mut w, 0), before);
}

#[test]
fn the_bytes_at_the_top_stay_there_when_rows_get_longer() {
    let mut w = window(vec2(1200.0, 400.0), "a.bin", &sample());
    for (bytes, row) in [(16, 40.0), (32, 20.0), (8, 80.0)] {
        w.run("bytes.row", json!({"bytes": bytes}));
        if bytes == 16 {
            let id = w.s().active_view().unwrap();
            w.s().view_mut(id).unwrap().scroll_row = row;
            w.steps(1);
        }
        assert_eq!(top(&mut w), row, "{bytes} bytes in a row");
    }
}

#[test]
fn bytes_scroll_along_with_a_drag_past_their_edge() {
    let mut w = window(vec2(1200.0, 400.0), "a.bin", &sample());
    let from = digits(&mut w, 40);
    let (below, above) = (Pos2::new(from.x, 395.0), Pos2::new(from.x, 5.0));
    hold(&mut w, from, true);
    w.hover(below);
    w.steps(20);
    let down = top(&mut w);
    assert!(down > 2.0 && at(&mut w).0 > 400, "at row {down}");
    w.hover(above);
    w.steps(60);
    assert_eq!((top(&mut w), at(&mut w)), (0.0, (8, 40)));
    // Where the pointer is outside the window nothing more is selected.
    w.send(egui::Event::PointerGone);
    assert_eq!(at(&mut w), (8, 40));
    hold(&mut w, above, false);
    w.run("go.offset", json!({"offset": "3000"}));
    w.run("go.centre", json!({}));
    let middle = digits(&mut w, 3000).y;
    assert!((middle - 240.0).abs() < 25.0, "the byte is in the middle, at {middle}");
}

#[test]
fn a_column_of_bytes_is_selected_with_the_right_button() {
    if MAC {
        return;
    }
    let mut w = window(vec2(1200.0, 700.0), "a.bin", &sample());
    let (from, to) = (digits(&mut w, 2), digits(&mut w, 37));
    w.hover(from);
    w.button(from, PointerButton::Secondary, true, Modifiers::SHIFT);
    w.hover(to);
    w.button(to, PointerButton::Secondary, false, Modifiers::SHIFT);
    w.steps(2);
    w.run("bytes.copy", json!({"as": "hex"}));
    assert_eq!(copied(&mut w).map(|text| text.lines().count()), Some(3));
    assert!(!w.shows("Copy as Text"), "no menu opens");
}

/// Where the picture is drawn, with what of it is outside the tab.
fn place_of_picture(w: &Win) -> egui::Rect {
    let pictures = w.drawn().into_iter().filter_map(|s| if let egui::Shape::Mesh(m) = s.shape { Some(m.calc_bounds()) } else { None });
    pictures.max_by(|a, b| a.area().total_cmp(&b.area())).expect("a picture")
}

#[test]
fn a_picture_larger_than_its_tab_is_moved() {
    let mut picture = image::RgbImage::new(1600, 1000);
    picture.enumerate_pixels_mut().for_each(|(x, y, point)| *point = image::Rgb([(x / 7) as u8, (y / 4) as u8, 160]));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    picture.save(&path).unwrap();
    let mut w = window(vec2(690.0, 420.0), "a.png", &std::fs::read(&path).unwrap());
    read_picture(&mut w);
    w.click_on("Size: 1:1");
    let (a, b) = (Pos2::new(400.0, 200.0), Pos2::new(500.0, 260.0));
    w.hover(a);
    let middle = place_of_picture(&w);
    assert_eq!(middle.size(), vec2(1600.0, 1000.0));
    w.drag(a, b, Modifiers::NONE);
    assert_eq!(place_of_picture(&w), middle.translate(b - a));
    w.drag(b, a, Modifiers::NONE);
    assert_eq!(place_of_picture(&w), middle);
    // The wheel goes as far as the corner, and then no further.
    w.wheel(a, vec2(3000.0, 3000.0));
    let corner = place_of_picture(&w);
    assert!(corner.max.x < 690.0 && corner.max.y < 420.0 && corner.max.x > a.x, "{corner}");
    w.wheel(a, vec2(500.0, 500.0));
    assert_eq!(place_of_picture(&w), corner);
    // A narrow tab has the picture, and no room for the two buttons.
    let mut w = window(vec2(220.0, 160.0), "a.png", &std::fs::read(&path).unwrap());
    read_picture(&mut w);
    assert!(w.find("PNG picture, 1,600 \u{d7} 1,000 pixels").is_some() && w.find("Size: 1:1").is_none());
}

#[test]
fn pictures_too_large_to_show_say_so() {
    // A head that promises 30,000 times 30,000 points.
    let mut head = b"BM".to_vec();
    head.extend([0; 8]);
    for number in [54_u32, 40, 30_000, 30_000, 24 << 16 | 1, 0, 0, 0, 0, 0, 0] {
        head.extend(number.to_le_bytes());
    }
    let mut w = window(vec2(900.0, 500.0), "a.bmp", &head);
    read_picture(&mut w);
    assert!(w.find("This picture is too large to be shown.").is_some());

    // A wide one is made smaller in the memory of the graphics, and still says its own size.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    image::RgbImage::from_pixel(9000, 40, image::Rgb([200, 30, 30])).save(&path).unwrap();
    let mut w = window(vec2(900.0, 500.0), "a.png", &std::fs::read(&path).unwrap());
    read_picture(&mut w);
    assert!(w.find("PNG picture, 9,000 \u{d7} 40 pixels").is_some());
}

#[test]
fn a_very_long_list_of_readable_parts_ends_before_the_file() {
    let mut w = window(vec2(900.0, 500.0), "a.bin", &b"abcd\0".repeat(520_000));
    w.run("bytes.show", json!({"as": "text"}));
    let said = |w: &Win| w.written().iter().find(|t| t.text.contains("readable parts")).map(|t| t.text.clone()).unwrap();
    assert!(said(&w).ends_with("of at least four characters so far"), "{}", said(&w));
    // More of it is listed each time its end comes into sight.
    w.until("the list is full", |s| {
        s.run("caret.moveTo", &json!({"to": "fileEnd"})).unwrap();
        let id = s.active_view().unwrap();
        s.bytes(id).is_some_and(|(_, b)| b.is_cut())
    });
    assert!(said(&w).starts_with("The first 5") && said(&w).ends_with("The rest of the file is not listed"), "{}", said(&w));
}

#[test]
fn bytes_of_a_pane_not_in_use_step_back() {
    let mut w = Win::project(&[("a.txt", "one\ntwo\nthree\n"), ("b.txt", "four\n")]);
    w.open("a.txt");
    w.run("view.panes", json!({"panes": "two-beside"}));
    w.open("a.txt");
    w.run("view.asBytes", json!({}));
    w.run("pane.focus", json!({"index": 1}));
    w.open("b.txt");
    w.steps(3);
    assert!(w.find("View: Hex").is_some(), "the bytes are still there");
    w.set("caret_motion", json!("steady"));
    w.set("dim_other_groups", json!(false));
    let clear = pixels(&mut w);
    w.set("dim_other_groups", json!(true));
    assert!(pixels(&mut w) != clear);
}

#[test]
fn a_long_search_among_bytes_tells_how_far_it_is() {
    let mut w = Win::sized(vec2(900.0, 500.0), 1.0).with_files(&[]);
    // It takes no room on the disk: nothing was ever written to it.
    std::fs::File::create(w.root.join("a.bin")).unwrap().set_len(2 << 30).unwrap();
    w.open("a.bin");
    w.run("find.set", json!({"pattern": "no such text"}));
    w.run("find.next", json!({}));
    let says = |w: &Win| w.written().iter().any(|t| t.text.starts_with("Searching: ") && t.text.ends_with("Escape stops it"));
    assert!(says(&w));
    w.press("escape");
    assert!(!says(&w));
}

/// `cargo test --release -p notebrace-ui --test bytes -- --ignored --nocapture` prints how long large
/// files take.
#[test]
#[ignore = "a measurement"]
fn how_long_large_files_take() {
    let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
    for (name, size, full) in [("300 MB", 300_u64 << 20, true), ("5 GB, sparse", 5 << 30, false)] {
        let mut w = Win::sized(vec2(1400.0, 900.0), 1.0).with_files(&[]);
        let path = w.root.join("large.bin");
        let mut file = std::fs::File::create(&path).unwrap();
        if full {
            let block: Vec<u8> = sample().into_iter().cycle().take(1 << 20).collect();
            (0..size >> 20).for_each(|_| file.write_all(&block).unwrap());
        } else {
            file.set_len(size).unwrap();
            file.seek(SeekFrom::End(-100)).unwrap();
        }
        file.write_all(b"needle in the hay").unwrap();
        drop(file);
        let start = Instant::now();
        w.s().run("file.open", &json!({"path": path})).unwrap();
        let opened = ms(start);
        w.steps(1);
        println!("{name}: opened in {opened:.1} ms, with the first pass {:.1} ms", ms(start));
        w.steps(5);
        for (what, keys) in [("a row further", "down"), ("a page further", "pagedown"), ("the end", "super+down"), ("a row back", "up")] {
            let command = if keys == "super+down" {
                ("caret.moveTo", json!({"to": "fileEnd"}))
            } else {
                ("caret.move", json!({"by": if keys == "pagedown" { "pages" } else { "lines" }, "forward": keys != "up"}))
            };
            let n = if keys == "super+down" { 1 } else { 200 };
            let (mut worst, start) = (0.0_f64, Instant::now());
            for _ in 0..n {
                let one = Instant::now();
                w.s().run(command.0, &command.1).unwrap();
                w.h.step();
                worst = worst.max(ms(one));
            }
            println!("{name}: {what}, drawn in {:.2} ms, {worst:.2} at most", ms(start) / f64::from(n));
        }
        let id = w.s().active_view().unwrap();
        w.run("caret.moveTo", json!({"to": "fileStart"}));
        w.run("find.set", json!({"pattern": "needle in the hay"}));
        let start = Instant::now();
        w.s().run("find.next", &json!({})).unwrap();
        while w.s().bytes(id).unwrap().1.sought().is_some() {
            w.s().tick();
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("{name}: text at the end found in {:.0} ms", ms(start));
        assert!(at(&mut w).0 > size - 100);
        let start = Instant::now();
        w.s().run("bytes.show", &json!({"as": "map"})).unwrap();
        loop {
            w.s().sync_bytes(id);
            if w.s().bytes(id).unwrap().1.summed().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("{name}: the map is whole after {:.0} ms", ms(start));
    }
}
