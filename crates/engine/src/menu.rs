//! What the menu bar and the context menus hold, as commands.

use notebrace_config::settings::VisibleBlanks;
use notebrace_files::LineEnding;
use notebrace_syntax::registry;
use serde_json::{Value, json};

use crate::bytes::{BytesView, Columns, Shown};
use crate::request::Panel;
use crate::session::Session;
use crate::shortcuts;

#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Item(Item),
    Line,
    Sub(String, Vec<Entry>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub label: String,
    pub command: &'static str,
    pub args: Value,
    /// A tick, for things that are on or off.
    pub checked: Option<bool>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    pub title: &'static str,
    pub entries: Vec<Entry>,
}

/// The entry for `command` with the label it is registered with.
fn cmd(s: &Session, command: &'static str) -> Entry {
    Entry::Item(known(s, command))
}

fn named(label: impl Into<String>, command: &'static str, args: Value) -> Entry {
    Entry::Item(item(label, command, args))
}

fn known(s: &Session, command: &'static str) -> Item {
    item(s.registry.get(command).map_or(command, |c| c.label), command, json!({}))
}

fn item(label: impl Into<String>, command: &'static str, args: Value) -> Item {
    Item { label: label.into(), command, args, checked: None }
}

fn tick(item: Item, on: bool) -> Entry {
    Entry::Item(Item { checked: Some(on), ..item })
}

fn sub(label: &str, entries: Vec<Entry>) -> Entry {
    Entry::Sub(label.into(), entries)
}

/// The menu bar. `mac` leaves out what the system keeps in the app's own menu.
pub fn bar(s: &Session, mac: bool) -> Vec<Menu> {
    [
        ("File", file(s, mac)),
        ("Edit", edit(s)),
        ("Lines", lines(s)),
        ("Select", select(s)),
        ("Find", find(s)),
        ("Go", go(s)),
        ("View", view(s, mac)),
        ("Project", project(s)),
        ("Build", build(s)),
        ("Tools", tools(s)),
        ("Settings", settings(s)),
        ("Help", help(s, mac)),
    ]
    .map(|(title, entries)| Menu { title, entries })
    .into()
}

use Entry::Line;

fn file(s: &Session, mac: bool) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let doc = s.active_view().and_then(|v| s.doc_of(v));
    let open = |p: &std::path::PathBuf| named(crate::palette::home(p), "file.open", json!({"path": p.to_string_lossy()}));
    let mut recent: Vec<Entry> = s.recent_files.iter().take(12).map(open).collect();
    if !s.recent_folders.is_empty() {
        if !recent.is_empty() {
            recent.push(Line);
        }
        recent.extend(s.recent_folders.iter().take(8).map(open));
    }
    recent.extend([Line, c("file.clearRecent")]);
    let encodings = |id| {
        notebrace_files::Encoding::all()
            .iter()
            .map(|e| tick(item(e.name(), id, json!({"encoding": e.name()})), doc.is_some_and(|d| d.encoding == *e)))
            .collect::<Vec<_>>()
    };
    let mut out = vec![
        c("file.new"),
        c("file.open"),
        c("file.openFolder"),
        sub("Open Recent", recent),
        c("file.reopenClosed"),
        Line,
        c("file.save"),
        c("file.saveAs"),
        c("file.saveAll"),
        c("file.revert"),
        Line,
        sub("Encoding", vec![sub("Save As", encodings("view.encoding")), sub("Read Again As", encodings("file.reopenWithEncoding"))]),
        Line,
        c("file.rename"),
        c("file.copyPath"),
        c("file.reveal"),
        c("view.revealInSideBar"),
        Line,
        c("window.new"),
        Line,
        c("file.close"),
        c("tab.closeAll"),
        c("window.close"),
    ];
    if !mac {
        out.extend([Line, c("app.quit")]);
    }
    out
}

fn edit(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let delete = |label: &str, by: &str, forward: bool| named(label, "edit.delete", json!({"by": by, "forward": forward}));
    vec![
        c("edit.undo"),
        c("edit.redo"),
        Line,
        c("edit.cut"),
        c("edit.copy"),
        c("edit.paste"),
        c("edit.pasteAndIndent"),
        c("edit.pasteFromHistory"),
        Line,
        sub(
            "Delete",
            vec![
                delete("Next Word", "words", true),
                delete("Previous Word", "words", false),
                delete("Rest of Line", "line", true),
                delete("Start of Line", "line", false),
                Line,
                c("edit.putBack"),
            ],
        ),
        sub(
            "Change Case",
            vec![
                c("text.upper"),
                c("text.lower"),
                c("text.title"),
                c("text.swapCase"),
                Line,
                c("text.snake"),
                c("text.upperSnake"),
                c("text.camel"),
                c("text.kebab"),
                c("text.pascal"),
            ],
        ),
        sub(
            "Encode and Decode",
            vec![
                c("text.encodeBase64"),
                c("text.decodeBase64"),
                c("text.encodeUrl"),
                c("text.decodeUrl"),
                c("text.encodeHtml"),
                c("text.decodeHtml"),
            ],
        ),
        sub("Tags", vec![c("text.closeTag"), c("text.wrapWithTag"), c("tools.expandAbbreviation")]),
        c("edit.swapNeighbours"),
        Line,
        c("text.beautify"),
        c("text.minify"),
        Line,
        c("text.insertDate"),
        c("tools.suggest"),
        tick(known(s, "view.overwrite"), s.active_view().and_then(|v| s.view(v)).is_some_and(|v| v.overwrite)),
    ]
}

fn lines(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        c("lines.indent"),
        c("lines.unindent"),
        c("lines.reindent"),
        Line,
        c("lines.moveUp"),
        c("lines.moveDown"),
        c("lines.duplicate"),
        c("lines.delete"),
        c("lines.join"),
        Line,
        c("lines.insertBefore"),
        c("lines.insertAfter"),
        Line,
        c("lines.comment"),
        c("lines.blockComment"),
        Line,
        sub(
            "Sort",
            vec![
                c("lines.sort"),
                named("Sort Lines, Capitals First", "lines.sort", json!({"caseSensitive": true})),
                c("lines.sortNumeric"),
                Line,
                c("lines.reverse"),
                c("lines.unique"),
                c("lines.shuffle"),
            ],
        ),
        c("lines.wrap"),
        c("lines.trimTrailing"),
    ]
}

fn select(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        c("select.all"),
        c("select.word"),
        c("select.line"),
        c("select.paragraph"),
        c("select.brackets"),
        c("select.tag"),
        c("select.indentation"),
        c("select.scope"),
        c("select.expand"),
        Line,
        c("select.addNext"),
        c("select.skipNext"),
        c("select.allMatches"),
        Line,
        named("Add Caret Above", "select.addLine", json!({"forward": false})),
        named("Add Caret Below", "select.addLine", json!({"forward": true})),
        c("select.splitIntoLines"),
        c("select.single"),
        Line,
        c("select.invert"),
        c("select.earlier"),
        c("select.later"),
    ]
}

fn find(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        named("Find…", "find.show", json!({"panel": "find"})),
        named("Find While Typing", "find.show", json!({"panel": "live"})),
        named("Replace…", "find.show", json!({"panel": "replace"})),
        named("Find in Files…", "find.show", json!({"panel": "files"})),
        Line,
        c("find.next"),
        c("find.previous"),
        c("find.selectAll"),
        c("find.replaceNext"),
        Line,
        named("Next Place with This Word", "find.sameWord", json!({"forward": true})),
        named("Previous Place with This Word", "find.sameWord", json!({"forward": false})),
        Line,
        c("find.useSelection"),
        c("find.useSelectionForReplace"),
        Line,
        c("go.nextFound"),
        c("go.previousFound"),
    ]
}

fn go(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let tab = |i| named(if i == 8 { "Last Tab".into() } else { format!("Tab {}", i + 1) }, "tab.select", json!({"index": i}));
    vec![
        c("go.byName"),
        Line,
        c("go.back"),
        c("go.forward"),
        Line,
        c("go.line"),
        c("go.offset"),
        c("go.symbol"),
        c("go.symbolInProject"),
        c("go.text"),
        c("go.definition"),
        c("go.implementation"),
        c("go.uses"),
        Line,
        named("Matching Bracket", "caret.moveTo", json!({"to": "bracket"})),
        c("go.centre"),
        c("file.switchHeader"),
        Line,
        sub(
            "Bookmarks and Mark",
            vec![
                c("bookmark.next"),
                c("bookmark.previous"),
                c("bookmark.toggle"),
                c("bookmark.selectAll"),
                c("bookmark.clear"),
                Line,
                c("edit.setMark"),
                c("edit.selectToMark"),
                c("edit.deleteToMark"),
                c("edit.swapWithMark"),
                c("edit.clearMark"),
            ],
        ),
        sub("Changes", vec![c("go.nextChange"), c("go.previousChange"), Line, c("diff.toggleHunk"), c("diff.revertHunk"), c("diff.showUnsaved")]),
        sub(
            "Spelling Mistakes",
            vec![c("go.nextMisspelling"), c("go.previousMisspelling"), Line, tick(known(s, "view.spellCheck"), s.settings().check_spelling)],
        ),
        sub("Tabs", [c("tab.next"), c("tab.previous"), Line].into_iter().chain((0..9).map(tab)).collect()),
    ]
}

/// The layouts with a name, as the menu and the command list show them.
pub(crate) const PANES: [(&str, &str); 7] = [
    ("One Pane", "one"),
    ("Two Side by Side", "two-beside"),
    ("Two Stacked", "two-stacked"),
    ("Three Side by Side", "three-beside"),
    ("Three Stacked", "three-stacked"),
    ("Two by Two", "two-by-two"),
    ("Four Side by Side", "four-beside"),
];

fn view(s: &Session, mac: bool) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let set = s.settings();
    let doc = s.active_view().and_then(|v| s.doc_of(v));
    let languages = {
        let mut all: Vec<_> = registry().languages().iter().collect();
        all.sort_by_key(|l| l.name.to_lowercase());
        let own = doc.map(|d| d.lang());
        let always = crate::palette::always(s).map(|(label, id)| [Line, named(label, id, json!({}))]);
        let list = all.into_iter().map(|l| tick(item(l.name.clone(), "view.language", json!({"language": l.key})), own == Some(l.id)));
        list.chain(always.into_iter().flatten()).collect::<Vec<_>>()
    };
    let guides = |label: &str, at: &[usize]| tick(item(label, "view.guides", json!({"columns": at})), set.column_guides == at);
    let folds = [c("fold.fold"), c("fold.all")]
        .into_iter()
        .chain((2..=9).map(|n| named(format!("Fold from Depth {n}"), "fold.level", json!({"level": n}))))
        .chain([Line, c("fold.unfold"), c("fold.unfoldAll")])
        .collect();
    let panes = PANES
        .map(|(label, kind)| tick(item(label, "view.panes", json!({"panes": kind})), crate::Layout::named(kind).as_ref() == Some(&s.layout)))
        .into_iter()
        .chain([
            Line,
            c("pane.new"),
            named("Move Tab to New Pane", "pane.new", json!({"moveTab": true})),
            c("pane.close"),
            Line,
            named("Next Pane", "pane.focusNext", json!({"forward": true})),
            named("Previous Pane", "pane.focusNext", json!({"forward": false})),
            named("Move Tab to Next Pane", "pane.moveTabNext", json!({"forward": true})),
            named("Move Tab to Previous Pane", "pane.moveTabNext", json!({"forward": false})),
        ])
        .collect();
    let wrapped = s.active_view().is_some_and(|v| s.wrap_columns(v).is_some());
    let as_bytes = s.active_view().is_some_and(|v| s.shows_bytes(v));
    let mut out = vec![
        sub("Language", languages),
        sub("Indentation", indentation(s)),
        sub("Line Endings", line_endings(s)),
        Line,
        if as_bytes { c("view.asText") } else { c("view.asBytes") },
        sub("Bytes", bytes_view(s)),
        Line,
        tick(known(s, "view.wrap"), wrapped),
        tick(known(s, "view.lineNumbers"), set.line_numbers),
        tick(known(s, "view.blanks"), set.visible_blanks == VisibleBlanks::Always),
        tick(known(s, "view.longValues"), set.shorten_long_values),
        tick(known(s, "view.hideSecrets"), s.hides_secrets(set)),
        tick(known(s, "view.indentGuides"), !set.indent_lines.is_empty()),
        sub(
            "Column Guides",
            vec![
                guides("None", &[]),
                guides("At 80", &[80]),
                guides("At 100", &[100]),
                guides("At 120", &[120]),
                guides("At 80 and 120", &[80, 120]),
            ],
        ),
        sub("Folds", folds),
        Line,
        sub("Text Size", vec![c("view.fontLarger"), c("view.fontSmaller"), c("view.fontReset")]),
        c("view.theme"),
        Line,
        tick(known(s, "view.sideBar"), set.side_bar),
        tick(known(s, "view.tabs"), set.tab_bar),
        tick(known(s, "view.statusBar"), set.status_bar),
        tick(known(s, "view.minimap"), set.minimap),
    ];
    if !mac {
        out.push(tick(known(s, "view.menuBar"), set.menu_bar));
    }
    out.extend([
        tick(known(s, "view.panel"), s.panel == Some(Panel::Output)),
        Line,
        sub("Panes", panes),
        c("tab.duplicate"),
        c("tab.secondView"),
        Line,
        tick(known(s, "view.focusMode"), s.focus_mode),
        c("view.fullScreen"),
    ]);
    out
}

fn project(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        c("project.addFolder"),
        c("project.removeFolders"),
        c("project.refresh"),
        Line,
        c("project.open"),
        c("project.switch"),
        Line,
        c("project.save"),
        c("project.edit"),
        c("project.close"),
    ]
}

fn build(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let choice = &s.build_choice;
    let mut names: Vec<&str> = s.project.builds.iter().chain(&s.prefs.builds).map(|b| b.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let mut choices = vec![tick(item("Whichever Fits", "tools.chooseBuild", json!({})), choice.is_none()), Line];
    choices.extend(names.into_iter().map(|n| tick(item(n, "tools.chooseBuild", json!({"name": n})), choice.as_deref() == Some(n))));
    vec![c("tools.build"), c("tools.pickBuild"), c("tools.stopBuild"), Line, sub("Build for This Window", choices), c("tools.newBuild")]
}

fn tools(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let mut out = vec![
        c("tools.commands"),
        Line,
        c("tools.snippets"),
        c("tools.newSnippet"),
        Line,
        tick(known(s, "tools.recordMacro"), s.macros.recording),
        c("tools.playMacro"),
        c("tools.saveMacro"),
    ];
    if !s.prefs.macros.is_empty() {
        out.push(sub("Saved Macros", s.prefs.macros.iter().map(|n| named(n, "macro", json!({"name": n}))).collect()));
    }
    out.extend([Line, c("tools.countWords"), c("tools.showScope")]);
    out
}

fn settings(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        c("settings.open"),
        c("settings.text"),
        c("settings.keys"),
        c("settings.keyScheme"),
        c("view.theme"),
        c("settings.language"),
        Line,
        c("settings.palette"),
        c("settings.folder"),
    ]
}

fn help(s: &Session, mac: bool) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let mut out = vec![c("app.help"), c("app.keyList")];
    if !mac {
        out.extend([Line, c("app.about")]);
    }
    out
}

/// How bytes are shown: the views, and how the rows are set.
pub fn bytes_view(s: &Session) -> Vec<Entry> {
    let mut out: Vec<Entry> =
        Shown::ALL.map(|v| tick(item(v.label(), "bytes.show", json!({"as": v.name()})), bytes_now(s).is_some_and(|b| b.shown == v))).into();
    out.push(Line);
    out.extend(byte_columns(s));
    out
}

fn bytes_now(s: &Session) -> Option<&BytesView> {
    Some(s.bytes(s.active_view()?)?.0)
}

/// Bytes in a row, and how they are put together.
pub fn byte_columns(s: &Session) -> Vec<Entry> {
    let now = bytes_now(s).map(|b| b.columns);
    let row = |n: u64| {
        let label = if n == 0 { "As Many Bytes in a Row as Fit".into() } else { format!("{n} Bytes in a Row") };
        tick(item(label, "bytes.row", json!({"bytes": n})), now.is_some_and(|c| c.row == n))
    };
    let block = |n: u64| {
        let label = if n == 1 { "Single Bytes".into() } else { format!("Blocks of {n} Bytes") };
        tick(item(label, "bytes.block", json!({"size": n})), now.is_some_and(|c| c.block == n))
    };
    let order = |label, little| tick(item(label, "bytes.order", json!({"little": little})), now.is_some_and(|c| c.little == little));
    let mut out: Vec<Entry> = Columns::ROWS.map(row).into();
    out.push(Line);
    out.extend(Columns::BLOCKS.map(block));
    out.extend([Line, order("Blocks as They Are in the File", false), order("Blocks with the Last Byte First", true)]);
    out
}

/// The ways to copy bytes.
pub(crate) const BYTE_FORMS: [(&str, &str); 5] = [
    ("Copy as Text", "text"),
    ("Copy as C Array", "c"),
    ("Copy as Rust Array", "rust"),
    ("Copy as Python Bytes", "python"),
    ("Copy as Base64", "base64"),
];

/// The menu of a right click among bytes.
pub fn bytes(s: &Session) -> Vec<Entry> {
    let mut out = vec![named("Copy", "bytes.copy", json!({"as": "hex"}))];
    out.extend(BYTE_FORMS.map(|(label, form)| named(label, "bytes.copy", json!({"as": form}))));
    let own = [
        Line,
        cmd(s, "select.all"),
        named("Go to Offset…", "go.offset", json!({})),
        Line,
        cmd(s, "view.asText"),
        Line,
        cmd(s, "file.copyPath"),
        cmd(s, "file.reveal"),
        cmd(s, "view.revealInSideBar"),
    ];
    out.extend(own);
    out
}

/// The menu of a right click in the text.
pub fn text(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    let mut out = vec![c("edit.cut"), c("edit.copy"), c("edit.paste"), Line, c("select.all"), Line];
    // What is there to do with a name is only offered on one.
    let of_names = [("go.definition", "Go to Definition"), ("go.implementation", "Go to Implementation"), ("go.uses", "Where It Is Used")];
    let here = of_names.into_iter().filter(|(id, _)| s.is_enabled(id)).map(|(id, label)| named(label, id, json!({})));
    out.extend(here);
    if !matches!(out.last(), Some(Line)) {
        out.push(Line);
    }
    if s.current().is_ok_and(|(v, d)| d.hunks.iter().any(|h| h.new.contains(&d.buffer.line_of(v.sels.newest().head)))) {
        out.extend([c("diff.toggleHunk"), c("diff.revertHunk"), Line]);
    }
    out.extend([c("bookmark.toggle"), c("fold.fold"), c("lines.comment"), Line, c("file.copyPath"), c("file.reveal"), c("view.revealInSideBar")]);
    out
}

/// What lines can be indented with.
pub fn indentation(s: &Session) -> Vec<Entry> {
    let indent = s.current().ok().map(|(_, d)| (d.indent.tabs, d.indent.width));
    let kind = |label: &str, tabs: bool| tick(item(label, "view.indentation", json!({"tabs": tabs})), indent.is_some_and(|i| i.0 == tabs));
    let mut out = vec![kind("Indent with Spaces", false), kind("Indent with Tabs", true), Entry::Line];
    out.extend((1..=8).map(|n| tick(item(format!("Width {n}"), "view.indentation", json!({"width": n})), indent.is_some_and(|i| i.1 == n))));
    out.extend([
        Entry::Line,
        named("Work It Out from the Text", "view.indentation", json!({"detect": true})),
        named("Turn Tabs into Spaces", "view.indentation", json!({"tabs": false, "convert": true})),
        named("Turn Spaces into Tabs", "view.indentation", json!({"tabs": true, "convert": true})),
    ]);
    out
}

pub fn line_endings(s: &Session) -> Vec<Entry> {
    let now = s.current().ok().map(|(_, d)| d.line_ending);
    [("Unix (LF)", "unix", LineEnding::Unix), ("Windows (CRLF)", "windows", LineEnding::Windows), ("Old Mac (CR)", "mac", LineEnding::OldMac)]
        .map(|(label, to, e)| tick(item(label, "view.lineEnding", json!({"to": to})), now == Some(e)))
        .into()
}

/// The menu of a tab. The tab is the active one while it is open.
pub fn tab(s: &Session) -> Vec<Entry> {
    let c = |id| cmd(s, id);
    vec![
        c("file.close"),
        c("tab.closeOthers"),
        c("tab.closeToRight"),
        c("tab.closeUnmodified"),
        c("tab.closeDeleted"),
        c("tab.closeAll"),
        Line,
        c("tab.duplicate"),
        c("tab.secondView"),
        named("Move to New Pane", "pane.new", json!({"moveTab": true})),
        c("tab.toNewWindow"),
        Line,
        c("file.copyPath"),
        c("file.reveal"),
        c("view.revealInSideBar"),
    ]
}

/// Menu entries that a command's keys are shown for, flattened.
fn walk<'a>(entries: &'a [Entry], f: &mut dyn FnMut(&'a Item)) {
    for e in entries {
        match e {
            Entry::Item(i) => f(i),
            Entry::Sub(_, inner) => walk(inner, f),
            Entry::Line => {}
        }
    }
}

/// Everything with a key, as a page.
pub fn key_list(s: &Session) -> String {
    let mut out = format!(
        "# Keys\n\nThe key scheme is {}. Choose another one in Settings > Key Scheme, and change single keys in Settings > Keys.\n\n\
        Whatever has no key is in the menus and in the list of all commands, and your own key file can give it one.\n",
        s.prefs.key_scheme.title()
    );
    let mut area = String::new();
    for row in shortcuts::rows(s) {
        if row.area != area {
            out.push_str(&format!("\n## {}\n\n", row.area));
            area = row.area;
        }
        let keys: Vec<String> = row.keys.iter().map(|key| as_code(key)).collect();
        out.push_str(&format!("- {} {}\n", keys.join(" "), row.name));
    }
    out
}

/// A key as Markdown shows it: between signs that do not occur in it.
pub fn as_code(key: &str) -> String {
    if key.contains('`') { format!("`` {key} ``") } else { format!("`{key}`") }
}

/// The help in the words of this computer: of `{Command|Ctrl}` a Mac gets the first, and behind every menu
/// entry that is named in bold stand the keys it has now.
pub fn help_page(s: &Session) -> String {
    let mac = s.prefs.platform.is_mac();
    let mut text = String::new();
    for part in include_str!("../help.md").split('}') {
        let (before, words) = part.split_once('{').unwrap_or((part, ""));
        let (on_mac, elsewhere) = words.split_once('|').unwrap_or_default();
        text += before;
        text += if mac { on_mac } else { elsewhere };
    }
    for menu in bar(s, mac) {
        walk(&menu.entries, &mut |i| {
            if let Some(keys) = s.prefs.shortcut(i.command, &i.args) {
                let name = format!("**{} > {}**", menu.title, i.label.trim_end_matches('…'));
                text = text.replace(&name, &format!("{name} (`{keys}`)"));
            }
        });
    }
    // What is bold or code stays on one line, or it would not show as that.
    for sign in ["**", "`"] {
        let parts = text.split(sign).enumerate().map(|(i, part)| if i % 2 == 1 { part.replace(' ', "\u{a0}") } else { part.into() });
        text = parts.collect::<Vec<_>>().join(sign);
    }
    notebrace_tools::transform::wrap_paragraph(&text, 100, 4).replace('\u{a0}', " ")
}
