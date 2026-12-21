//! The keys in force as a list to learn from: one row for one thing to learn, however many keys belong to it.

use notebrace_config::keys::{Binding, Key, KeyScheme, Keymap, Mods};
use serde_json::Value;

use crate::Session;

/// One thing to learn.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub area: String,
    pub name: String,
    /// The keys as menus show them, in the order in which the name speaks of them.
    pub keys: Vec<String>,
}

/// What the keys have that fit none of [`ROWS`]. Only a person's own key file has such keys.
pub const OTHERS: &str = "Your own";

/// Every area with its rows: a name, and the commands that belong to it. Words after a command are
/// arguments it has to have.
const ROWS: [(&str, &[(&str, &[&str])]); 10] = [
    (
        "Files",
        &[
            ("New file", &["file.new"]),
            ("Open", &["file.open"]),
            ("Save", &["file.save"]),
            ("Save as", &["file.saveAs"]),
            ("Close", &["file.close"]),
            ("Open the file closed last again", &["file.reopenClosed"]),
            ("New window", &["window.new"]),
            ("Quit", &["app.quit"]),
        ],
    ),
    (
        "Editing",
        &[
            ("Undo, redo", &["edit.undo", "edit.redo"]),
            ("Cut", &["edit.cut"]),
            ("Copy", &["edit.copy"]),
            ("Paste", &["edit.paste"]),
            ("Paste and indent", &["edit.pasteAndIndent"]),
            ("Delete to the start, the end of the word", &["edit.delete words false", "edit.delete words true"]),
            ("Delete to the start, the end of the line", &["edit.delete line false", "edit.delete line true"]),
        ],
    ),
    (
        "Moving the caret",
        &[
            ("By characters and lines; this and the next four rows select with Shift", &["caret.move characters", "caret.move lines"]),
            ("By words", &["caret.move words false", "caret.move words true"]),
            ("To the start, the end of the line", &["caret.moveTo lineStart", "caret.moveTo lineEnd"]),
            ("To the start, the end of the file", &["caret.moveTo fileStart", "caret.moveTo fileEnd"]),
            ("By pages", &["caret.move pages false", "caret.move pages true"]),
            ("To the matching bracket", &["caret.moveTo bracket"]),
            (OF_A_MAC, &[]),
        ],
    ),
    (
        "Selecting",
        &[
            ("Everything", &["select.all"]),
            ("The line", &["select.line"]),
            ("The word, then the next one like it", &["select.addNext"]),
            ("Skip this one and take the next", &["select.skipNext"]),
            ("All that are the same", &["select.allMatches"]),
            ("A caret on each selected line", &["select.splitIntoLines"]),
            ("One more caret above, below", &["select.addLine false", "select.addLine true"]),
            ("Grow the selection", &["select.expand", "select.tag"]),
            ("Back to what was selected before", &["select.earlier"]),
        ],
    ),
    (
        "Lines and text",
        &[
            ("Indent, unindent", &["lines.indent", "lines.unindent"]),
            ("Move the line up, down", &["lines.moveUp", "lines.moveDown"]),
            ("Duplicate", &["lines.duplicate"]),
            ("Delete the line", &["lines.delete"]),
            ("Join with the next line", &["lines.join"]),
            ("New line below, above", &["lines.insertAfter", "lines.insertBefore"]),
            ("Comment, or no longer", &["lines.comment"]),
            ("Block comment, or no longer", &["lines.blockComment"]),
            ("Beautify: lay out data and code", &["text.beautify"]),
            ("Capital letters, small letters", &["text.upper", "text.lower"]),
        ],
    ),
    (
        "Finding",
        &[
            ("Find", &["find.show find"]),
            ("Replace", &["find.show replace"]),
            ("Find in files", &["find.show files"]),
            ("Next, previous match", &["find.next", "find.previous"]),
            ("Look for what is selected", &["find.useSelection"]),
            ("In a find panel: patterns, upper and lower case, whole words", &["find.toggle regex", "find.toggle case", "find.toggle word"]),
            ("In a find panel: replace all", &["find.replaceAll", "find.replaceInFiles"]),
            ("In a find panel: select every match", &["find.selectAll"]),
        ],
    ),
    (
        "Going places",
        &[
            ("File by name", &["go.byName"]),
            ("Symbol in this file", &["go.symbol"]),
            ("Symbol in the project", &["go.symbolInProject"]),
            ("Line", &["go.line"]),
            ("Definition", &["go.definition"]),
            ("Implementation", &["go.implementation"]),
            ("Where it is used", &["go.uses"]),
            ("Back, forward", &["go.back", "go.forward"]),
            ("Next, previous place found by a search or a build", &["go.nextFound", "go.previousFound"]),
            ("Next, previous change", &["go.nextChange", "go.previousChange"]),
            ("Bookmark, or no longer", &["bookmark.toggle"]),
            ("Next, previous bookmark", &["bookmark.next", "bookmark.previous"]),
        ],
    ),
    (
        "Tabs and panes",
        &[
            ("Next, previous tab", &["tab.next", "tab.previous"]),
            ("The tab used last, the other way round", &["tab.recent true", "tab.recent false"]),
            ("Tabs by number; 9 is the last one", &["tab.select"]),
            ("Two panes side by side; the second key goes back to one", &["tab.secondView", "view.panes two-beside", "view.panes one"]),
            ("Next, previous pane", &["pane.focusNext true", "pane.focusNext false"]),
            ("Panes by number", &["pane.focus"]),
        ],
    ),
    (
        "What is shown",
        &[
            ("Side bar", &["view.sideBar"]),
            ("Keyboard into the side bar", &["view.focusSideBar"]),
            ("Panel below the text", &["view.panel"]),
            ("Full screen", &["view.fullScreen"]),
            ("Larger, smaller text", &["view.fontLarger", "view.fontSmaller"]),
            ("Wrap long lines", &["view.wrap"]),
            ("Hide secrets", &["view.hideSecrets"]),
            ("Fold, unfold", &["fold.fold", "fold.unfold"]),
            ("Fold, unfold everything", &["fold.all", "fold.unfoldAll"]),
        ],
    ),
    (
        "Tools",
        &[
            ("List of all commands", &["tools.commands"]),
            ("Suggest", &["tools.suggest"]),
            ("Build", &["tools.build"]),
            ("Stop the build", &["tools.stopBuild"]),
            ("Record a macro, play it", &["tools.recordMacro", "tools.playMacro"]),
            ("Settings", &["settings.open"]),
            ("Keys: the list, or your own file", &["app.keyList", "settings.keys"]),
            ("Help", &["app.help"]),
        ],
    ),
];

/// The keys of a letter with Control that every text field of a Mac has are one row together.
const OF_A_MAC: &str =
    "As in every text field of a Mac: start and end of the line, on, back, down, up, delete on, back and to the end, swap, put back";
const OF_A_MAC_LETTERS: &str = "aefbnpdhkty";
const OF_A_MAC_COMMANDS: [&str; 7] =
    ["caret.move", "caret.moveTo", "edit.delete", "edit.swapNeighbours", "edit.putBack", "suggestion.next", "suggestion.previous"];

/// What a key does while one types. Nobody looks these up.
const TYPING: [&str; 19] = [
    "edit.newline",
    "edit.tab",
    "edit.untab",
    "edit.delete",
    "select.single",
    "text.insertPair",
    "text.stepOver",
    "text.deletePair",
    "text.openBraces",
    "suggestion.accept",
    "suggestion.next",
    "suggestion.previous",
    "suggestion.cancel",
    "snippet.expand",
    "snippet.nextField",
    "snippet.previousField",
    "snippet.leave",
    "find.openResult",
    "view.closePanel",
];

/// Everything with a key, in the order to show it.
pub fn rows(s: &Session) -> Vec<Row> {
    let platform = s.prefs.platform;
    let in_force = s.prefs.keymap.in_force().filter(|b| !is_typing(b));
    let (of_a_mac, mut left): (Vec<&Binding>, Vec<&Binding>) = in_force.partition(|b| platform.is_mac() && is_of_a_mac(b));
    let mut rows = Vec::new();
    let mut add = |area: &str, name: &str, bindings: &[&Binding]| {
        let mut keys: Vec<String> = Vec::new();
        // The same with Shift goes without saying.
        for b in bindings.iter().filter(|b| b.args.get("extend") != Some(&Value::Bool(true))) {
            let key = Keymap::label(b, platform);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if !keys.is_empty() {
            rows.push(Row { area: area.into(), name: name.into(), keys: shortened(keys) });
        }
    };
    for (area, named) in ROWS {
        for (name, commands) in named {
            let mut here = if *name == OF_A_MAC { of_a_mac.clone() } else { Vec::new() };
            for command in *commands {
                here.extend(left.extract_if(.., |b| fits(command, b)));
            }
            add(area, name, &here);
        }
    }
    for b in left {
        let known = s.registry.get(&b.command).map_or(b.command.as_str(), |c| c.label.trim_end_matches('…'));
        let name = if b.args.is_null() { known.to_owned() } else { format!("{known} {}", b.args) };
        add(OTHERS, &name, &[b]);
    }
    if s.prefs.key_scheme == KeyScheme::Vim {
        rows.extend(of_modes(notebrace_vim::help()));
    }
    rows
}

/// The keys of the modes, from their own list: areas with keys and what they do.
fn of_modes<'a>(help: &'a [(&str, &[(&str, &str)])]) -> impl Iterator<Item = Row> + 'a {
    let scheme = KeyScheme::Vim.title();
    help.iter().flat_map(move |(area, keys)| {
        keys.iter().map(move |(keys, what)| Row { area: format!("{scheme}: {area}"), name: (*what).into(), keys: vec![(*keys).into()] })
    })
}

/// `⌘1 … ⌘9` for nine keys that only count on.
fn shortened(keys: Vec<String>) -> Vec<String> {
    let without_number = |key: &str| key.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
    match keys.as_slice() {
        [first, _, _, .., last] if keys.iter().all(|key| without_number(key) == without_number(first)) => vec![format!("{first} … {last}")],
        _ => keys,
    }
}

/// Whether a binding runs `command`, the first word, with every other word as one of its arguments.
fn fits(command: &str, b: &Binding) -> bool {
    let mut words = command.split(' ');
    let is = |value: &Value, word: &str| value.as_str() == Some(word) || value.as_bool().is_some_and(|yes| word.parse() == Ok(yes));
    let has = |word: &str| b.args.as_object().is_some_and(|args| args.iter().any(|(name, value)| name != "extend" && is(value, word)));
    words.next() == Some(&b.command) && words.all(has)
}

fn is_typing(b: &Binding) -> bool {
    let plain = matches!(b.keys.as_slice(), [key] if !key.mods.any_command());
    plain && TYPING.contains(&b.command.as_str())
}

fn is_of_a_mac(b: &Binding) -> bool {
    let letter = matches!(b.keys.as_slice(), [key] if key.mods == Mods::CTRL && matches!(key.key, Key::Char(c) if OF_A_MAC_LETTERS.contains(c)));
    letter && OF_A_MAC_COMMANDS.contains(&b.command.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_a_mode_come_under_its_area_with_the_name_of_the_scheme() {
        let help: &[(&str, &[(&str, &str)])] = &[("Moving", &[("w", "To the next word"), ("b", "To the word before")]), ("Empty", &[])];
        let row = |name: &str, keys: &str| Row { area: format!("{}: Moving", KeyScheme::Vim.title()), name: name.into(), keys: vec![keys.into()] };
        assert_eq!(of_modes(help).collect::<Vec<_>>(), [row("To the next word", "w"), row("To the word before", "b")]);
    }
}
