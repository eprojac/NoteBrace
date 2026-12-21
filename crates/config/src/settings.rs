//! The settings: a typed struct, the commented default file, and edits that leave comments alone.
//!
//! A settings file is one `{ }` group of names and values. Files are layered, later ones winning:
//! defaults, the user's file, the project's, the language's. [`Settings::from_layers`] merges the
//! parsed layers and lists what it could not use.

mod choices;
mod field;

pub use choices::{
    BeautifyData, BuildSaves, CaretMotion, DefaultLineEnding, IndentLine, KeyScheme, LanguageServers, SuggestionOrder, TrimOnSave, VisibleBlanks,
    WrapLines,
};

use crate::jsonc;
use craft_jsonc::{Node, NodeKind};
use field::{Field, closest, limit};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The default settings file, with a comment for every setting. It is shown to the user beside
/// their own file, and it says the same as [`Settings::default`].
pub const DEFAULT_TEXT: &str = include_str!("../data/settings.jsonc");

/// Reads a settings file. A file with nothing in it is an empty group. When a name is written
/// twice, the last one counts.
pub fn parse(text: &str) -> Result<Value, String> {
    match jsonc::read(text)?.root.map(|node| node.to_value()) {
        None => Ok(Value::Object(Map::new())),
        Some(value @ Value::Object(_)) => Ok(value),
        Some(other) => Err(format!("a settings file must be one group in {{ }}, but this one is {}", jsonc::describe(&other))),
    }
}

/// Reads a file of any other kind that the editor keeps as JSON with comments. Nothing for a file
/// that holds no value.
pub fn parse_any(text: &str) -> Result<Option<Value>, String> {
    Ok(jsonc::read(text)?.root.map(|node| node.to_value()))
}

/// Puts `key` into a settings file, or changes it there, and returns the new text. Comments, order
/// and spacing of everything else stay. Works on an empty file too.
pub fn set(text: &str, key: &str, value: &Value) -> Result<String, String> {
    parse(text)?;
    let new = craft_jsonc::parse(text, false)?.set(&[key], value)?;
    jsonc::check_size(&new)?;
    Ok(new)
}

/// Takes `key` out of a settings file, so that the layer below it counts again. The text comes back
/// as it was when the key is not there.
pub fn remove(text: &str, key: &str) -> Result<String, String> {
    parse(text)?;
    Ok(craft_jsonc::parse(text, false)?.remove(&[key]).unwrap_or_else(|| text.to_owned()))
}

/// Where the value of `key` stands in `text`.
fn node(text: &str, key: &str) -> Result<Option<Node>, String> {
    let root = craft_jsonc::parse(text, false)?.root.map(|root| root.kind);
    let Some(NodeKind::Object { members, .. }) = root else { return Ok(None) };
    Ok(members.into_iter().rfind(|m| m.key == key).map(|m| m.value))
}

/// The end of the comma that comes next after `from`, if only space and comments are before it.
fn comma(text: &str, from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        let rest = text.get(at..)?;
        let gap = rest.len() - rest.trim_start().len();
        let rest = rest.trim_start();
        at += gap;
        at += match rest {
            _ if rest.starts_with(',') => return Some(at + 1),
            _ if rest.starts_with("//") => rest.find('\n')?,
            _ if rest.starts_with("/*") => rest.find("*/")? + 2,
            _ => return None,
        };
    }
}

/// Puts `value` at the end of the list called `key`, which is made when there is none. Like
/// [`set`], this leaves everything else as it is.
pub fn add_entry(text: &str, key: &str, value: &Value) -> Result<String, String> {
    parse(text)?;
    let last = match node(text, key)? {
        Some(Node { start, end, kind: NodeKind::Array(items) }) => match items.last() {
            Some(last) => Some((last.start, last.end, end - 1)),
            None if !text.get(start + 1..end - 1).unwrap_or_default().trim().is_empty() => {
                return after_remarks(text, start + 1, end - 1, value);
            }
            None => None,
        },
        _ => None,
    };
    let Some((start, after, end)) = last else { return set(text, key, &Value::Array(vec![value.clone()])) };
    let line = text.get(..start).unwrap_or_default();
    let indent = line.rsplit('\n').next().unwrap_or_default();
    let alone = line.contains('\n') && indent.trim().is_empty();
    // What follows the last entry: a comma, and comments that belong to it.
    let tail = text.get(after..end).unwrap_or_default().trim_end();
    let remarks = tail.contains("//") || tail.contains("/*");
    let new = format!(
        "{}{}{tail}{}{}{}",
        text.get(..after).unwrap_or_default(),
        if comma(text, after).is_some() { "" } else { "," },
        if alone || remarks { format!("\n{}", if alone { indent } else { "" }) } else { " ".into() },
        on_one_line(value),
        text.get(after + tail.len()..).unwrap_or_default(),
    );
    jsonc::check_size(&new)?;
    parse(&new)?;
    Ok(new)
}

/// The first entry of a list that has only comments, which are between `from` and `to`.
fn after_remarks(text: &str, from: usize, to: usize, value: &Value) -> Result<String, String> {
    let remarks = text.get(from..to).unwrap_or_default().trim_end();
    let space = |line: &str| line.chars().take_while(|c| c.is_whitespace()).collect::<String>();
    let before = if remarks.contains("//") || remarks.contains('\n') {
        // Below the comments, and as far in as they are.
        let indent = remarks.lines().skip(1).find(|l| !l.trim().is_empty()).map(space);
        let outer = || text.get(..from).and_then(|t| t.rsplit('\n').next()).map(space).unwrap_or_default() + "  ";
        format!("\n{}", indent.unwrap_or_else(outer))
    } else {
        " ".into()
    };
    let at = from + remarks.len();
    let new = format!("{}{before}{}{}", text.get(..at).unwrap_or_default(), on_one_line(value), text.get(at..).unwrap_or_default());
    jsonc::check_size(&new)?;
    parse(&new)?;
    Ok(new)
}

/// Takes the entry at `index` out of the list called `key`. The text comes back as it was when there
/// is none.
pub fn take_entry(text: &str, key: &str, index: usize) -> Result<String, String> {
    parse(text)?;
    let Some(Node { kind: NodeKind::Array(items), .. }) = node(text, key)? else { return Ok(text.to_owned()) };
    let Some(entry) = items.get(index) else { return Ok(text.to_owned()) };
    let (mut from, mut to) = (entry.start, entry.end);
    let mut text = text.to_owned();
    if let Some(end) = comma(&text, to) {
        text.replace_range(end - 1..end, "");
    } else if let Some(end) = index.checked_sub(1).and_then(|i| items.get(i)).and_then(|before| comma(&text, before.end)) {
        text.replace_range(end - 1..end, "");
        (from, to) = (from - 1, to - 1);
    }
    let line = text.get(..from).and_then(|t| t.rfind('\n')).map_or(0, |i| i + 1);
    let rest = text.get(to..).unwrap_or_default();
    let blank = rest.find('\n').filter(|n| rest.get(..*n).is_some_and(|r| r.trim().is_empty()));
    match blank {
        // The whole line goes with it.
        Some(n) if text.get(line..from).is_some_and(|t| t.trim().is_empty()) => (from, to) = (line, to + n + 1),
        _ => to += rest.len() - rest.trim_start_matches([' ', '\t']).len(),
    }
    text.replace_range(from..to, "");
    parse(&text)?;
    Ok(text)
}

/// `{"path": "src", "name": "Source"}`
fn on_one_line(value: &Value) -> String {
    match value {
        Value::Object(members) => {
            let members: Vec<String> = members.iter().map(|(k, v)| format!("{}: {}", Value::from(k.as_str()), on_one_line(v))).collect();
            format!("{{{}}}", members.join(", "))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(on_one_line).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

macro_rules! settings {
    ($($(#[$doc:meta])* $name:ident : $ty:ty = $default:expr $(, $low:literal to $high:literal)?;)*) => {
        /// Every setting, with the type it has. The names are the ones in the settings file.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Settings { $($(#[$doc])* pub $name: $ty,)* }

        impl Default for Settings {
            fn default() -> Settings {
                Settings { $($name: $default,)* }
            }
        }

        impl Settings {
            /// Every setting's name, in the order of the default file.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name)),*];

            /// One setting as JSON, for the context key `setting.<name>`.
            pub fn get(&self, name: &str) -> Option<Value> {
                match name {
                    $(stringify!($name) => Some(Field::write(&self.$name)),)*
                    _ => None,
                }
            }

            /// The smallest and the largest number a setting takes, if it has them.
            pub fn range(name: &str) -> Option<(f64, f64)> {
                match name {
                    $($(stringify!($name) => Some((f64::from($low), f64::from($high))),)?)*
                    _ => None,
                }
            }

            /// Takes one value. `Err` says what is wrong with it, `Ok` may hold a remark.
            fn take(&mut self, name: &str, value: &Value) -> Option<Result<Option<String>, String>> {
                match name {
                    $(stringify!($name) => Some(Field::read(value).map(|read| {
                        self.$name = read;
                        settings!(@limit self.$name, stringify!($name) $(, $low, $high)?)
                    })),)*
                    _ => None,
                }
            }
        }
    };
    (@limit $field:expr, $name:expr, $low:literal, $high:literal) => { limit($name, &mut $field, $low, $high) };
    (@limit $field:expr, $name:expr) => { None };
}

settings! {
    // Look
    /// A scheme's name, or "auto" to follow the system's light or dark mode.
    theme: String = "auto".into();
    /// The scheme used in dark mode when `theme` is "auto".
    theme_dark: String = "Clay Dark".into();
    /// The scheme used in light mode when `theme` is "auto".
    theme_light: String = "Clay Light".into();
    /// The font of the text; empty for the bundled one.
    text_font: String = String::new();
    /// Size of the text, in points.
    text_size: f32 = 13.0, 4.0 to 144.0;
    /// Empty space above each line, in points.
    space_above_lines: f32 = 1.0, 0.0 to 100.0;
    /// Empty space below each line, in points.
    space_below_lines: f32 = 1.0, 0.0 to 100.0;
    /// Whether pairs such as `->` are drawn as one sign when the font has one.
    ligatures: bool = false;
    /// Size of the whole window's contents; 1.0 is normal.
    interface_scale: f32 = 1.0, 0.5 to 4.0;
    /// How the caret shows and hides.
    caret_motion: CaretMotion = CaretMotion::Fade;
    /// A thicker caret.
    caret_thick: bool = false;
    /// A caret as wide as a letter.
    caret_block: bool = false;
    /// Tints the line the caret is on.
    tint_caret_line: bool = true;
    /// Shows the number of the caret's line in a stronger colour.
    strong_caret_number: bool = true;
    /// Line numbers.
    line_numbers: bool = true;
    /// Counts line numbers from the caret's line.
    count_from_caret: bool = false;
    /// The strip left of the text with numbers, marks and fold arrows.
    show_gutter: bool = true;
    /// Empty space left and right of the text, in points.
    text_margin: f32 = 6.0, 0.0 to 400.0;
    /// Arrows in the gutter that fold a block.
    fold_arrows: bool = true;
    /// Shows the fold arrows only while the pointer is over the gutter.
    fold_arrows_on_hover: bool = true;
    /// Columns that get a thin vertical line.
    column_guides: Vec<usize> = Vec::new();
    /// Where spaces and tabs are drawn as marks.
    visible_blanks: VisibleBlanks = VisibleBlanks::Selected;
    /// Which of the lines that show indentation are drawn.
    indent_lines: Vec<IndentLine> = vec![IndentLine::Every, IndentLine::Current];
    /// An outline around the part of the minimap that is on screen.
    minimap_outline: bool = false;
    /// The small picture of the whole file on the right.
    minimap: bool = true;
    /// Its width, in points.
    minimap_width: u32 = 100, 20 to 600;
    /// Lets the last line scroll up to the top of the window.
    scroll_beyond_end: bool = true;
    /// How far one turn of the wheel scrolls; 1.0 is normal.
    wheel_speed: f32 = 1.0, 0.1 to 20.0;
    /// Leaves out the middle of very long words and numbers. A click on the dots shows all.
    shorten_long_values: bool = true;
    /// Words of this many characters and more are shortened.
    shorten_from: usize = 127, 24 to 100_000;
    /// Shows passwords, keys and tokens as stars, for when others see the screen, and all values in `.env` files.
    hide_secrets: bool = false;
    /// Marks the bracket that belongs to the one at the caret.
    mark_brackets: bool = true;
    /// Marks the tag that belongs to the one at the caret.
    mark_tags: bool = true;
    /// Marks other places with the same text as the selection.
    mark_same_text: bool = true;
    /// Moves and fades smoothly.
    smooth_motion: bool = true;
    /// Dims the panes that do not have the keyboard.
    dim_other_groups: bool = true;

    // Text
    /// Columns a tab takes up.
    indent_width: usize = 4, 1 to 32;
    /// The Tab key inserts spaces.
    indent_with_spaces: bool = false;
    /// Takes tabs or spaces, and how many, from the file itself when it is opened.
    indent_from_file: bool = true;
    /// A new line starts as deep as the one above.
    indent_new_lines: bool = true;
    /// Goes one level deeper after an opening bracket and back at a closing one.
    indent_after_brackets: bool = true;
    /// Removes indentation the editor added to a line that stayed empty.
    clear_unused_indent: bool = true;
    /// Whether long lines wrap.
    wrap_lines: WrapLines = WrapLines::On;
    /// The column where lines wrap; 0 is the window's edge.
    wrap_column: usize = 0, 0 to 10000;
    /// The wrapped part of a line starts as deep as the line.
    wrap_keeps_indent: bool = true;
    /// Characters that end a word.
    word_breaks: String = "()[]{}<>\"'`.,:;!?/\\|&@#$%^~*+-=".into();
    /// Typing an opening bracket or a quote also inserts the closing one.
    close_brackets: bool = true;
    /// Typing `</` finishes the closing tag.
    close_tags: bool = true;
    /// Selected text can be dragged to another place.
    drag_selection: bool = true;
    /// Copy and cut take the whole line when nothing is selected.
    copy_whole_line: bool = true;
    /// Shift+Tab takes a level of indentation away.
    shift_tab_outdents: bool = true;
    /// Opening the find panel puts the selected text into it.
    find_starts_with_selection: bool = true;
    /// Opening the find panel with several lines selected searches only in them.
    find_inside_selected_lines: bool = false;
    /// Underlines misspelt words.
    check_spelling: bool = false;
    /// What happens to JSON, or anything like it, that is opened or pasted on one line.
    beautify_data: BeautifyData = BeautifyData::Offer;
    /// The language of the spell checker.
    spelling_language: String = "en_US".into();
    /// Words the spell checker passes over.
    spelling_passes: Vec<String> = Vec::new();
    /// Words added to the dictionary.
    spelling_additions: Vec<String> = Vec::new();

    // Suggestions
    /// Offers suggestions while typing.
    suggestions: bool = true;
    /// Waiting time before the list opens, in milliseconds.
    suggestion_delay: u64 = 60, 0 to 10000;
    /// Tab takes the chosen suggestion.
    tab_takes_suggestion: bool = true;
    /// Enter takes the chosen suggestion.
    enter_takes_suggestion: bool = true;
    /// Files larger than this many bytes get no suggestions while typing.
    suggestion_file_limit: u64 = 5_000_000;
    /// Whether the list keeps its order while more letters are typed.
    suggestion_order: SuggestionOrder = SuggestionOrder::Settled;
    /// Tab expands snippet triggers.
    tab_expands_snippets: bool = true;

    // Files
    /// The encoding of new files.
    new_file_encoding: String = "UTF-8".into();
    /// The encoding tried for files that are not valid UTF-8.
    older_file_encoding: String = "Western (Windows 1252)".into();
    /// Languages of files by what their names end in, before what the editor knows itself.
    language_by_ending: BTreeMap<String, String> = BTreeMap::new();
    /// The line ending of new files.
    new_file_line_ending: DefaultLineEnding = DefaultLineEnding::System;
    /// Which spaces at the end of lines are removed on save.
    trim_lines_on_save: TrimOnSave = TrimOnSave::Never;
    /// Makes sure a saved file ends with a line ending.
    end_with_newline_on_save: bool = false;
    /// Saves a file when you switch to another tab or window.
    save_when_leaving: bool = false;
    /// Keeps unsaved text when the app closes and brings it back at the next start.
    keep_unsaved_text: bool = true;
    /// Opens the same files again at the next start.
    reopen_last_files: bool = true;
    /// Loads a file again when another program changed it and there is nothing unsaved here.
    follow_changes_on_disk: bool = true;
    /// From this many bytes on, a file opens without colours and other costly help.
    large_file_limit: u64 = 33_554_432;
    /// Endings the settings window made NoteBrace the app for, besides the kinds it lists.
    own_file_types: Vec<String> = Vec::new();
    /// Files left out of the side bar, the file list and the search.
    hidden_files: Vec<String> = list(&[".DS_Store", "Thumbs.db", "desktop.ini", "*.o", "*.obj", "*.a", "*.lib", "*.so", "*.dylib", "*.dll", "*.exe", "*.pdb", "*.class", "*.pyc", "*.swp"]);
    /// Folders left out of the side bar, the file list and the search.
    hidden_folders: Vec<String> = list(&["node_modules", "target", "dist", "build/cache", ".venv", "__pycache__", ".git", ".hg", ".svn"]);
    /// Files shown in the side bar but left out of the file list and the search.
    unsearched_files: Vec<String> = list(&["*.pdf", "*.zip", "*.gz", "*.7z", "*.png", "*.jpg", "*.jpeg", "*.gif", "*.webp", "*.ico", "*.woff", "*.woff2", "*.ttf", "*.otf", "*.mp3", "*.mp4", "*.mov", "*.psd", "*.db"]);
    /// Reads the project's files in the background so that symbols can be found in all of them.
    index_project: bool = true;
    /// Leaves out what the project's `.gitignore` files name.
    use_gitignore: bool = false;

    // Window
    /// The side bar.
    side_bar: bool = true;
    /// Its width, in points.
    side_bar_width: u32 = 232, 80 to 2000;
    /// The row of tabs.
    tab_bar: bool = true;
    /// A close button on every tab.
    tab_close_buttons: bool = true;
    /// The status bar.
    status_bar: bool = true;
    /// The menu bar inside the window, on systems that have it there.
    menu_bar: bool = true;
    /// One click in the side bar shows a file without keeping a tab for it.
    click_previews_file: bool = true;
    /// Colours the names of tabs with unsaved changes.
    tint_unsaved_tabs: bool = false;
    /// The width of a tab when there is room, in points.
    tab_width: u32 = 180, 40 to 1000;
    /// Colours changed and new files in the side bar.
    git_colors: bool = true;
    /// Marks changed lines in the gutter.
    change_marks: bool = true;
    /// Line and column in the status bar.
    status_position: bool = true;
    /// The file's encoding in the status bar.
    status_encoding: bool = false;
    /// The file's line ending in the status bar.
    status_line_ending: bool = false;
    /// Tabs or spaces in the status bar.
    status_indent: bool = true;
    /// The language in the status bar.
    status_language: bool = true;
    /// Shows a build's messages at the lines they are about.
    errors_beside_lines: bool = true;
    /// Lists a name's definitions when the pointer rests on it.
    hover_shows_definitions: bool = true;
    /// When language servers are started, to find definitions and implementations. A project can only
    /// keep them off.
    language_servers: LanguageServers = LanguageServers::WhenAsked;
    /// The user's own commands for language servers, by language. Those in a project do not count.
    language_server_commands: BTreeMap<String, String> = BTreeMap::new();
    /// Closing the last tab closes the window.
    last_tab_closes_window: bool = false;
    /// Opens the output panel when a build starts.
    build_opens_panel: bool = true;
    /// What is saved before a build starts.
    build_saves_first: BuildSaves = BuildSaves::File;
    /// Which keys do what, before the user's own key file.
    key_scheme: KeyScheme = KeyScheme::NoteBrace;
    /// With the Vim keys: Ctrl with a letter is Vim's, and not the copy, paste and close of the window.
    vim_ctrl_keys: bool = true;
    /// With the Vim keys: what is yanked, deleted and put goes through the clipboard of the system.
    vim_clipboard: bool = false;
    /// With the Vim keys: letters that leave insert mode when they are typed one after the other.
    vim_leave_insert: String = String::new();
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

impl Settings {
    /// Merges parsed settings files, later ones winning, on top of the defaults. A value of the
    /// wrong kind and an unknown name are left out and described in the returned list; a number
    /// outside its range is moved to the nearest end.
    pub fn from_layers(layers: &[&Value]) -> (Settings, Vec<String>) {
        let mut settings = Settings::default();
        let problems = layers.iter().flat_map(|layer| settings.apply(layer)).collect();
        (settings, problems)
    }

    /// Takes over every usable value of one parsed settings file and describes the others. A layer
    /// that is null counts as absent.
    pub fn apply(&mut self, layer: &Value) -> Vec<String> {
        let entries = match layer {
            Value::Object(entries) => entries,
            Value::Null => return Vec::new(),
            other => return vec![format!("settings must be a group in {{ }}, but these are {}", jsonc::describe(other))],
        };
        let mut problems = jsonc::Problems::default();
        for (name, value) in entries {
            match self.take(name, value) {
                Some(Ok(None)) => {}
                Some(Ok(Some(remark))) => problems.add(|| remark),
                Some(Err(why)) => problems.add(|| format!("\"{name}\" {why}; it is not used")),
                None => problems.add(|| {
                    let unknown = format!("there is no setting called \"{}\"", jsonc::shortened(name));
                    closest(name, Settings::NAMES).map_or(unknown.clone(), |near| format!("{unknown}; did you mean \"{near}\"?"))
                }),
            }
        }
        problems.finish()
    }

    /// Every setting as one JSON group, in the order of the default file.
    pub fn to_value(&self) -> Value {
        Value::Object(Settings::NAMES.iter().filter_map(|name| Some(((*name).to_owned(), self.get(name)?))).collect())
    }

    /// The name of the colour scheme to use, given whether the system is in dark mode.
    pub fn scheme_name(&self, system_is_dark: bool) -> &str {
        match (self.follows_system(), system_is_dark) {
            (true, true) => &self.theme_dark,
            (true, false) => &self.theme_light,
            (false, _) => &self.theme,
        }
    }

    /// Whether the system's light or dark mode picks the scheme.
    pub fn follows_system(&self) -> bool {
        self.theme.trim().eq_ignore_ascii_case("auto")
    }
}
