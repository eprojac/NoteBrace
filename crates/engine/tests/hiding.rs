//! Secrets behind stars and long words in short, wherever text shows.
mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{Ed, folder};
use notebrace_engine::display::Piece;
use notebrace_engine::holes::Stand;
use notebrace_engine::{PaletteKind, Request, ViewId};
use serde_json::{Value, json};

/// What a view shows, row by row.
fn shown(ed: &mut Ed, view: ViewId) -> Vec<String> {
    ed.s.sync_view(view);
    let (v, d) = ed.s.pair(view).unwrap();
    let piece = |p: Piece| match p {
        Piece::Text(r) => d.buffer.slice(r),
        Piece::Fold(_) => "[fold]".into(),
        Piece::Hole(_, Stand::Dots) => "\u{2026}".into(),
        Piece::Hole(_, Stand::Stars) => "*".into(),
    };
    (0..v.display.row_count()).map(|i| v.display.pieces(&d.buffer, &v.display.row(&d.buffer, i)).into_iter().map(piece).collect()).collect()
}

fn front(ed: &mut Ed) -> Vec<String> {
    let view = ed.s.active_view().unwrap();
    shown(ed, view)
}

fn hide(ed: &mut Ed, on: bool) {
    ed.s.set_for_window("hide_secrets", json!(on));
}

/// The text of the view in front with `«…»` around what shows as stars.
fn marked(ed: &mut Ed) -> String {
    let view = ed.view();
    ed.s.sync_view(view);
    let (v, d) = ed.s.pair(view).unwrap();
    let mut out = String::new();
    for i in 0..v.display.row_count() {
        let row = v.display.row(&d.buffer, i);
        if row.first && i > 0 {
            out.push('\n');
        }
        for piece in v.display.pieces(&d.buffer, &row) {
            match piece {
                Piece::Text(r) => out.push_str(&d.buffer.slice(r)),
                Piece::Hole(r, Stand::Stars) => out.push_str(&format!("«{}»", d.buffer.slice(r))),
                other => panic!("{other:?}"),
            }
        }
    }
    out
}

/// The examples: the name of a file and what is in it, with marks around what is secret.
fn examples() -> Vec<(&'static str, String)> {
    let all = include_str!("hiding.txt").split("===== ").skip(1);
    all.map(|file| file.split_once('\n').map(|(name, text)| (name, text.replace('\u{a6}', ""))).unwrap()).collect()
}

/// Lines of the examples that show something else than they must.
fn wrong_lines(settings: &[(&str, Value)]) -> String {
    let mut wrong = String::new();
    for (name, text) in examples() {
        let (_dir, root) = folder(&[(name, &text.replace(['«', '»'], ""))]);
        let mut ed = Ed::empty();
        ed.set("wrap_lines", json!(false)).set("shorten_long_values", json!(false));
        for (name, value) in settings {
            ed.set(name, value.clone());
        }
        hide(&mut ed, true);
        ed.s.open_file(&root.join(name), false).unwrap();
        for (line, (is, must)) in marked(&mut ed).lines().zip(text.lines()).enumerate().filter(|(_, (is, must))| is != must) {
            wrong += &format!("{name}:{}\n   must be {must}\n   is      {is}\n", line + 1);
        }
    }
    wrong
}

#[test]
fn files_show_everything_but_their_secrets() {
    let wrong = wrong_lines(&[]);
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn files_that_count_as_large_hide_the_same() {
    let wrong = wrong_lines(&[("large_file_limit", json!(1))]);
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn very_long_lines_and_very_large_files_hide_secrets_where_they_show() {
    let filler = "{\"name\":\"a word of it\"},".repeat(60_000);
    let json = format!("[{{\"password\":\"plum-1\"}},{filler}{{\"password\":\"plum-2\"}}]\npassword: plum-3\n");
    let env = format!("{}PLACE=plum-4\n# API_KEY=plum-5\n", "NAME=word\n".repeat(20_000));
    let (_dir, root) = folder(&[("list.json", &json), (".env", &env)]);
    for (name, limit) in [("list.json", 1 << 30), ("list.json", 1000), (".env", 1 << 30), (".env", 1000)] {
        let mut ed = Ed::empty();
        ed.set("wrap_lines", json!(false)).set("large_file_limit", json!(limit));
        hide(&mut ed, true);
        ed.s.open_file(&root.join(name), false).unwrap();
        assert_eq!(ed.messages().concat().contains("Secrets that go on for more than 16 KB may show"), limit == 1000);
        let text = marked(&mut ed);
        let found = (1..=5).filter(|n| text.contains(&format!("plum-{n}"))).inspect(|n| assert!(text.contains(&format!("«plum-{n}»")), "{name} {n}"));
        assert_eq!(found.count(), if name == ".env" { 2 } else { 3 });
        assert!(text.contains(if name == ".env" { "NAME=«word»" } else { "a word of it" }), "{name}");
        // What is typed is judged like what was there.
        ed.run("caret.moveTo", json!({"to": "fileEnd"}));
        ed.type_("password: plum-6");
        assert!(marked(&mut ed).ends_with("password: «plum-6»"), "{name}");
        // Far into a line nobody knows how much of it is hidden, so it is not told how long that is.
        let (v, d) = ed.s.pair(ed.view()).unwrap();
        let (b, end) = (&d.buffer, d.buffer.line_end(0));
        assert_eq!(v.display.column_of_line(b, end), (name == ".env").then_some("NAME=********".len()));
        assert!(!v.display.may_count(b, &(0..b.len())) && v.display.may_count(b, &(0..5)));
    }
}

#[test]
fn the_head_of_a_table_counts_for_rows_far_below_it() {
    let rows: String = (0..3000).map(|i| format!("{i},robot{i}@example.com,plum-{i}\n")).collect();
    let csv = format!("id,email,password\n{rows}");
    let (_dir, root) = folder(&[("logins.csv", &csv)]);
    for limit in [1 << 30, 1000] {
        let mut ed = Ed::empty();
        ed.set("large_file_limit", json!(limit));
        hide(&mut ed, true);
        ed.s.open_file(&root.join("logins.csv"), false).unwrap();
        ed.run("caret.moveTo", json!({"to": "fileEnd"}));
        assert!(marked(&mut ed).ends_with("2999,robot2999@example.com,«plum-2999»\n"), "{limit}");
    }
    // Lines of an older text, as changes show them.
    let mut ed = Ed::empty();
    hide(&mut ed, true);
    ed.s.open_file(&root.join("logins.csv"), false).unwrap();
    let (_, d) = ed.s.pair(ed.view()).unwrap();
    assert_eq!(ed.s.look(d).lines(&csv, 2900..2901), ["2899,robot2899@example.com,********"]);
}

/// Goes on until the `.env` files were read.
fn settle(ed: &mut Ed) {
    for _ in 0..20 {
        ed.s.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn long_words_are_short_by_default_and_the_text_stays_whole() {
    let number = format!("0x{}", "ab".repeat(80));
    let mut ed = Ed::with("rust", &format!("|let a = {number};"));
    assert_eq!(front(&mut ed), ["let a = 0xabababab\u{2026}abababab;"]);
    ed.run("settings.set", json!({"name": "shorten_from", "value": 200, "window": true}));
    assert!(!front(&mut ed).concat().contains('\u{2026}'));
    ed.run("settings.set", json!({"name": "shorten_from", "value": 127, "window": true}));
    ed.cmd("view.longValues");
    assert!(!front(&mut ed).concat().contains('\u{2026}'));
    ed.cmd("view.longValues");
    assert!(front(&mut ed).concat().contains('\u{2026}'));
    ed.cmd("select.all");
    ed.cmd("edit.copy");
    assert_eq!(ed.s.clipboard.latest().unwrap().text, format!("let a = {number};"));
}

#[test]
fn carets_open_long_words_and_leave_them_short_again() {
    let mut ed = Ed::new(&format!("|x {}", "ab".repeat(80)));
    let dots = |ed: &mut Ed| front(ed).concat().contains('\u{2026}');
    assert!(dots(&mut ed));
    for _ in 0..12 {
        ed.run("caret.move", json!({"by": "characters", "forward": true}));
    }
    assert!(dots(&mut ed), "in front of the dots");
    ed.run("caret.move", json!({"by": "characters", "forward": true}));
    assert!(!dots(&mut ed), "among what they stand for");
    ed.run("caret.moveTo", json!({"to": "hardLineEnd"}));
    assert!(dots(&mut ed));
}

#[test]
fn secrets_of_the_project_are_hidden_in_output_without_their_name() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".env"), "DB_PASSWORD=plum-Orchard-42\nPORT=3000\nFLAG_SECRET=1\n").unwrap();
    let mut ed = Ed::new("|");
    ed.s.open_folder(dir.path(), false).unwrap();
    ed.s.print("> run\nconnected with plum-Orchard-42 on port 3000, 1 try\nAPI_TOKEN=abc\n");
    let output = ed.s.output.unwrap();
    assert!(shown(&mut ed, output)[1].contains("plum"));
    hide(&mut ed, true);
    settle(&mut ed);
    assert_eq!(shown(&mut ed, output), ["> run", "connected with * on port 3000, 1 try", "API_TOKEN=*", ""]);
    ed.s.print("again plum-Orchard-42\n");
    assert_eq!(shown(&mut ed, output)[3], "again *", "also what comes later");
    assert!(ed.s.output_text().contains("again plum-Orchard-42"), "the text itself is whole");

    // A new secret counts as soon as it is saved, and the old one stays hidden.
    std::fs::write(dir.path().join(".env"), "DB_PASSWORD=other-Word-77\n").unwrap();
    ed.s.print("plum-Orchard-42 other-Word-77\n");
    for _ in 0..40 {
        settle(&mut ed);
        if shown(&mut ed, output)[4] == "* *" {
            break;
        }
    }
    assert_eq!(shown(&mut ed, output)[4], "* *");
    hide(&mut ed, false);
    ed.s.tick();
    assert!(shown(&mut ed, output)[1].contains("plum"));
}

#[test]
fn an_open_env_file_hides_its_values_everywhere_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(".env");
    std::fs::write(&file, "API_KEY=first-Value-1\n").unwrap();
    let mut ed = Ed::new("|");
    hide(&mut ed, true);
    ed.run("file.open", json!({"path": file.to_string_lossy()}));
    settle(&mut ed);
    assert_eq!(front(&mut ed), ["API_KEY=*", ""]);
    ed.type_("TOKEN=typed-Just-9\n");
    ed.s.tick();
    ed.s.print("typed-Just-9 first-Value-1\n");
    let output = ed.s.output.unwrap();
    assert_eq!(shown(&mut ed, output)[0], "* *");
    ed.s.requests.clear();
    ed.s.say("it was typed-Just-9");
    assert!(ed.s.requests.iter().any(|r| matches!(r, Request::Message { text, .. } if text == "it was ********")), "{:?}", ed.s.requests);

    // Neither what is copied nor what is suggested tells them.
    ed.cmd("select.all");
    ed.cmd("edit.copy");
    ed.s.show_palette(PaletteKind::ClipboardHistory);
    let list = format!("{:?}", ed.s.palette.as_ref().unwrap().items);
    assert!(list.contains("TOKEN=") && !list.contains("typed-Just"), "{list}");
    ed.s.palette = None;
    ed.run("caret.moveTo", json!({"to": "fileEnd"}));
    ed.type_("\nty");
    ed.s.open_completion(true);
    let words: Vec<String> = ed.s.completion.iter().flat_map(|c| c.shown.iter().map(|i| i.item.label.clone())).collect();
    assert!(!words.iter().any(|w| w.contains("typed") || w.contains("first")), "{words:?}");
}

/// A project with secrets in many files, which are to be hidden.
fn shop() -> (tempfile::TempDir, PathBuf, Ed) {
    let (dir, root) = folder(&[
        (".env", "DB_PASSWORD=plum-Orchard-42\nGREETING=plumHello\n"),
        ("config.yaml", "shop: here\npassword:\n  plumA1\nuser: me\nkeys:\n  password: plumB2 # plum\n"),
        ("notes.md", "# Password: plumC3\n\nThe door opens with plum-Orchard-42, says the plum.\n"),
        ("main.py", "def plum(x):\n    return connect(password='plumD4', plum=x)\n"),
        ("id_rsa", "-----BEGIN OPENSSH PRIVATE KEY-----\nplumE5\n-----END OPENSSH PRIVATE KEY-----\n"),
        ("data.xml", "<a>\n <password>\n  plumF6\n </password>\n</a>\n"),
    ]);
    let mut ed = Ed::empty();
    hide(&mut ed, true);
    ed.s.open_folder(&root, false).unwrap();
    ed.wait(|s| s.bg.symbols.progress() == (6, 6));
    settle(&mut ed);
    (dir, root, ed)
}

/// Every secret of the shop has a capital letter or a minus behind its plum.
fn tells(text: &str) -> bool {
    text.split("plum").skip(1).any(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase() || c == '-'))
}

#[test]
fn no_list_tells_a_secret() {
    let (_dir, root, mut ed) = shop();
    let list = |ed: &mut Ed, query: &str| {
        ed.s.palette_type(query);
        let items = &ed.s.palette.as_ref().unwrap().items;
        let all: Vec<String> = items.iter().map(|i| format!("{} {}", i.label, i.detail)).collect();
        // What is marked as matching lies in the text that shows.
        assert!(items.iter().all(|i| i.positions.iter().all(|p| i.label.is_char_boundary(*p))), "{all:?}");
        all.join("\n")
    };
    for (name, query, says) in [
        (".env", ":1", "DB_PASSWORD=********"),
        (".env", "#plum", "GREETING=********"),
        ("config.yaml", ":3", "********"),
        ("config.yaml", ":6", "password: ******** # plum"),
        ("config.yaml", "#plum", "password: ******** # plum"),
        ("notes.md", "@", "Password: ********"),
        ("notes.md", "@plum", "Password: ********"),
        ("notes.md", "#plum", "opens with ********, says the plum"),
        ("main.py", "#plum", "connect(password='********', plum=x)"),
        ("id_rsa", ":2", "********"),
        ("data.xml", "#plum", "********"),
    ] {
        ed.run("file.open", json!({"path": root.join(name)}));
        ed.s.show_palette(PaletteKind::ByName(String::new()));
        let all = list(&mut ed, query);
        assert!(all.contains(says) && !tells(&all), "{name} {query}: {all}");
        ed.s.palette_cancel();
    }
    ed.s.show_palette(PaletteKind::ProjectSymbols);
    let all = list(&mut ed, "password");
    assert!(all.contains("Password: ********") && !tells(&all), "{all}");
    ed.s.palette_cancel();
    ed.run("go.uses", json!({"symbol": "plum"}));
    let all = list(&mut ed, "");
    assert!(all.contains("password: ******** # plum") && all.contains("connect(password='********', plum=x)") && !tells(&all), "{all}");
}

#[test]
fn results_in_files_hide_what_the_files_hide() {
    let (_dir, _root, mut ed) = shop();
    ed.run("find.show", json!({"panel": "files"}));
    ed.s.find.pattern = "plum".into();
    ed.cmd("find.inFiles").wait(|s| !s.bg.is_searching());
    let rows = front(&mut ed).join("\n");
    for row in ["DB_PASSWORD=*", "GREETING=*", "password: * # plum", "# Password: *", "with *, says the plum", "password='*', plum=x"] {
        assert!(rows.contains(row), "{row} in {rows}");
    }
    assert!(!tells(&rows), "{rows}");
    // They move along with what is typed above them.
    ed.run("caret.moveTo", json!({"to": "fileStart"})).type_("two\nlines\n");
    let rows = front(&mut ed).join("\n");
    assert!(!tells(&rows) && rows.contains("password: * # plum"), "{rows}");
}

#[test]
fn stars_are_one_thing_for_carets_and_clicks() {
    let mut ed = Ed::with("yaml", "|password: two plum-words # old\nname: me\n");
    hide(&mut ed, true);
    ed.run("caret.moveTo", json!({"to": "hardLineStart"}));
    for (keys, is) in [("end", "password: two plum-words # old|\nname: me\n"), ("home", "|password: two plum-words # old\nname: me\n")] {
        ed.keys(keys).is(is);
    }
    let step = |ed: &mut Ed, by: &str, forward: bool, extend: bool| {
        ed.run("caret.move", json!({"by": by, "forward": forward, "extend": extend}));
    };
    let at = |ed: &mut Ed, text: &str| {
        let (text, sels) = common::parse(text);
        let view = ed.view();
        assert_eq!(text, ed.text());
        ed.s.select_by_mouse(view, sels, false);
    };
    let before = "password: |two plum-words # old\nname: me\n";
    let behind = "password: two plum-words| # old\nname: me\n";
    at(&mut ed, before);
    for by in ["characters", "words"] {
        step(&mut ed, by, true, false);
        ed.is(behind);
        step(&mut ed, by, false, false);
        ed.is(before);
    }
    step(&mut ed, "characters", true, true);
    ed.is("password: «two plum-words|» # old\nname: me\n");
    // A click, a double click and a selection that ends among them.
    for (there, is) in [
        ("password: two pl|um-words # old\nname: me\n", before),
        ("password: two «plum|»-words # old\nname: me\n", "password: «two plum-words|» # old\nname: me\n"),
        ("password: two plum-wo«rds # old\nna|»me: me\n", "password: «two plum-words # old\nna|»me: me\n"),
        ("pass«|word: two pl»um-words # old\nname: me\n", "pass«|word: two plum-words» # old\nname: me\n"),
    ] {
        at(&mut ed, there);
        ed.is(is);
    }
    at(&mut ed, "password: two plum-words # old\nname|: me\n");
    step(&mut ed, "lines", false, false);
    ed.is("pass|word: two plum-words # old\nname: me\n");
    // What stands there can still be replaced.
    at(&mut ed, "password: two plum|-words # old\nname: me\n");
    ed.cmd("select.word").type_("x").is("password: x| # old\nname: me\n");
}

#[test]
fn what_is_typed_into_an_env_file_never_shows() {
    let (_dir, root) = folder(&[(".env", "")]);
    let mut ed = Ed::empty();
    hide(&mut ed, true);
    ed.run("file.open", json!({"path": root.join(".env")}));
    ed.type_("DB_PASSWORD=");
    for (i, c) in "none$plum {x} # %y%".chars().enumerate() {
        ed.type_(&c.to_string());
        let shown = front(&mut ed).concat();
        assert!(shown.trim_end().starts_with("DB_PASSWORD=*") && !shown.contains(['n', 'p', 'x']), "{i}: {shown}");
    }
}

#[test]
fn changes_and_new_names_hide_what_the_file_hides() {
    let (_dir, root) = folder(&[(".env", "PORT=3000\n"), ("notes.txt", "PORT=3000\n")]);
    let mut ed = Ed::empty();
    hide(&mut ed, true);
    ed.run("file.open", json!({"path": root.join(".env")}));
    ed.type_("NAME=shop\n");
    ed.cmd("diff.showUnsaved");
    let changes = marked(&mut ed);
    assert!(changes.contains("+NAME=«shop»\n PORT=«3000»"), "{changes}");
    ed.run("file.open", json!({"path": root.join("notes.txt")}));
    assert_eq!(marked(&mut ed), "PORT=3000\n");
    ed.run("file.rename", json!({"to": ".env.local"}));
    assert_eq!(marked(&mut ed), "PORT=«3000»\n");
}

#[test]
fn a_value_that_is_not_closed_yet_hides_what_comes_below() {
    let (_dir, root) = folder(&[(".env", "\n# The colours of the shop\n# are written elsewhere.\nPLACE=home\n")]);
    let mut ed = Ed::empty();
    ed.set("close_brackets", json!(false));
    hide(&mut ed, true);
    ed.run("file.open", json!({"path": root.join(".env")}));
    assert_eq!(front(&mut ed)[1..], ["# The colours of the shop", "# are written elsewhere.", "PLACE=*", ""]);
    ed.type_slowly("KEY=\"one");
    assert_eq!(front(&mut ed), ["KEY=\"*", "*", "*", "*", ""]);
    ed.type_slowly("\"");
    assert_eq!(front(&mut ed), ["KEY=\"*\"", "# The colours of the shop", "# are written elsewhere.", "PLACE=*", ""]);
}

#[cfg(unix)]
#[test]
fn output_that_comes_in_parts_never_shows_the_beginning_of_a_secret() {
    let (_dir, _root, mut ed) = shop();
    let recipe = serde_json::from_value(json!({"name": "Slow", "shell": "sleep 3"})).unwrap();
    ed.s.start_build(&recipe, None).unwrap();
    let output = ed.s.output.unwrap();
    for (part, last) in [("it is plum-Or", "it is *"), ("chard-42 now", "it is * now"), ("\npl", "*"), ("an", "plan")] {
        ed.s.print(part);
        assert_eq!(shown(&mut ed, output).last().unwrap(), last);
    }
}

#[test]
fn fields_and_messages_do_not_tell_a_secret() {
    let mut ed = Ed::with("ini", "password=«plumOrchard9|»\nname=x\n");
    ed.cmd("find.show");
    assert_eq!(ed.s.find.pattern, "plumOrchard9");
    ed.s.find.replacement = "plumOrchard8".into();
    ed.cmd("find.next");
    hide(&mut ed, true);
    assert_eq!((ed.s.find.pattern.as_str(), ed.s.find.replacement.as_str()), ("", ""), "left from before");
    ed.cmd("find.show");
    assert_eq!(ed.s.find.pattern, "");
    for command in ["go.definition", "go.uses"] {
        assert_eq!(ed.refused(command, json!({})), "this is hidden while Hide Secrets is on");
    }
    // What was looked for before comes back with a key, but for secrets.
    ed.s.find.patterns = vec!["password=plumOrchard9".into(), "name".into()];
    assert_eq!(ed.s.earlier(0), ["name"]);
    ed.s.find.replacements = vec!["a".into()];
    ed.s.find.filters = vec!["*.rs".into()];
    assert_eq!((ed.s.earlier(1), ed.s.earlier(2)), (vec!["a".to_owned()], vec!["*.rs".to_owned()]));
}

#[test]
fn copies_are_listed_without_the_secrets_they_were_made_with() {
    let mut ed = Ed::with("yaml", "password: «plumOrchard9|»\nname: me\n");
    ed.cmd("edit.copy");
    ed.cmd("select.all");
    ed.cmd("edit.copy");
    assert_eq!(ed.s.clipboard.resolve("token=plumOrchard7\r\n").text, "token=plumOrchard7\n", "from another program");
    hide(&mut ed, true);
    ed.s.show_palette(PaletteKind::ClipboardHistory);
    let list: Vec<&str> = ed.s.palette.as_ref().unwrap().items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(list, ["token=********", "password: ********", "********"], "also what was copied before");
    ed.s.palette_cancel();
    assert_eq!(ed.s.clipboard.latest().unwrap().text, "token=plumOrchard7\n", "pasting is whole");
    let back = ed.s.clipboard.resolve("plumOrchard9");
    assert_eq!((back.text.as_str(), back.shown.as_str()), ("plumOrchard9", "********"), "it comes back from the system as it was copied");
}

#[test]
fn a_text_without_a_file_does_not_tell_a_secret_in_its_title() {
    let mut ed = Ed::new("password=hunter2|\n");
    assert!(ed.s.title().contains("hunter2"));
    hide(&mut ed, true);
    assert!(ed.s.title().contains("password=********"), "{}", ed.s.title());

    // A value alone, as it is pasted, is known from the project, and the project has no say in it.
    let (_dir, _root, mut ed) = shop();
    ed.s.prefs.user = json!({"hide_secrets": true});
    ed.s.project.settings = json!({"hide_secrets": false}).as_object().unwrap().clone();
    ed.s.apply_prefs();
    ed.cmd("file.new").type_("plum-Orchard-42");
    assert!(ed.s.title().contains("********"), "{}", ed.s.title());
    assert_eq!(front(&mut ed), ["*"]);
}
