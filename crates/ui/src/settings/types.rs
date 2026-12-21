//! The page about which files open in NoteBrace: a row for each kind of file, and one for the
//! endings the user adds.

use std::sync::LazyLock;

use egui::{Painter, Rect, Ui, pos2, vec2};
use notebrace_config::pages::{Look, Row};
use notebrace_engine::Session;
use notebrace_engine::file_types::{COMMON, OWN, row_of};
use notebrace_kinds::{Ability, Kind, kinds, other_meaning, valid_ending};
use serde_json::{Value, json};

use super::SettingsUi;
use super::controls::{self, At};
use super::rows::{Note, names};

/// The id of the page.
pub const PAGE: &str = "types";
const TAKE: &str = "Use NoteBrace";
const GIVE: &str = "Give back";

/// The rows of one part of the page, under a title.
pub struct Part {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// The parts of the page that come from the list of kinds. The endings of the user follow them.
pub fn parts() -> &'static [Part] {
    static PARTS: LazyLock<Vec<Part>> = LazyLock::new(|| {
        let rows = |common: bool| kinds().iter().filter(|k| k.recommended == common).map(row).collect();
        // macOS asks about each type, so there a row for all of them would ask dozens of times.
        let mut all: Vec<Row> = if cfg!(target_os = "macos") { Vec::new() } else { vec![common()] };
        all.extend::<Vec<Row>>(rows(true));
        vec![Part { title: "Code and text", rows: all }, Part { title: "Usually opened by other apps", rows: rows(false) }]
    });
    &PARTS
}

const WORDS: &str = "double click, default app, default editor, open with, associate, association, file extension";

fn common() -> Row {
    Row {
        run: COMMON.into(),
        title: "All of these".into(),
        detail: "Every kind in this list at once. You can still give single kinds back.".into(),
        words: format!("{WORDS}, every code file, all coding files"),
        look: Look::Types,
        ..Row::default()
    }
}

fn row(kind: &Kind) -> Row {
    let files = kind.endings.iter().map(|e| format!(".{e} files")).chain(kind.names.iter().cloned());
    Row {
        run: row_of(kind),
        title: kind.title.clone(),
        detail: kind.detail.clone(),
        words: files.chain([WORDS.to_owned()]).collect::<Vec<_>>().join(", "),
        look: Look::Types,
        ..Row::default()
    }
}

/// The buttons a row has now, and whether each makes NoteBrace the app.
fn buttons(s: &mut Session, row: &Row) -> Vec<(&'static str, bool)> {
    let able = !matches!(s.file_types.ability(), Some(Ability::No(_)));
    let Some(standing) = s.standing(row.id()).filter(|standing| able && standing.all > 0) else { return Vec::new() };
    let mut all = Vec::new();
    if standing.ours > 0 {
        all.push((GIVE, false));
    }
    if standing.ours < standing.all {
        all.push((TAKE, true));
    }
    all
}

pub(super) fn width(s: &mut Session, p: &Painter, row: &Row) -> f32 {
    let all = buttons(s, row);
    all.iter().map(|(text, _)| controls::width_of(p, text) + 26.0).sum::<f32>() + 6.0 * all.len().saturating_sub(1) as f32
}

pub(super) fn draw(ui: &Ui, s: &mut Session, at: At<'_>, row: &Row, rect: Rect) {
    let at = At { dim: at.dim || s.file_types.any_busy(), ..at };
    let mut left = rect.left();
    for (text, on) in buttons(s, row) {
        let place = Rect::from_min_size(pos2(left, rect.top()), vec2(controls::width_of(ui.painter(), text) + 26.0, rect.height()));
        left = place.right() + 6.0;
        if controls::button(ui, place, at, text, text, &format!("{text}: {}", row.title)) {
            s.take_file_types(row.id(), on);
        }
    }
}

/// `.rs and .toml`; a few of many.
fn dotted(endings: &[String]) -> String {
    const SHOWN: usize = 14;
    let mut all: Vec<String> = endings.iter().take(SHOWN).map(|e| format!(".{e}")).collect();
    if endings.len() > SHOWN {
        all.push(format!("{} more", endings.len() - SHOWN));
    }
    names(&all)
}

/// What a row says about its files: which they are, who opens them, and what came of a change.
pub(super) fn notes(s: &mut Session, row: &Row) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut say = |text: String| notes.push(Note { text, bad: false });
    let kind = kinds().iter().find(|k| row_of(k) == row.id());
    if let Some(kind) = kind {
        say(dotted(&kind.endings));
        for (ending, other) in kind.endings.iter().filter_map(|e| Some((e, other_meaning(e)?))) {
            say(format!("Files ending in .{ending} can also be {other}."));
        }
    }
    let Some(standing) = s.standing(row.id()) else { return notes };
    if s.file_types.is_busy(row.id()) {
        let asks = standing.questions > 0 && cfg!(target_os = "macos");
        say(if asks { "Waiting for macOS, which asks you about it.".into() } else { "One moment\u{2026}".into() });
        return notes;
    }
    let others = match standing.others.as_slice() {
        [] => String::new(),
        [one, two, three, _, ..] => format!("{one}, {two}, {three} and others"),
        few => names(few),
    };
    if standing.all == 0 {
    } else if standing.ours == standing.all {
        say("NoteBrace opens them.".into());
    } else if standing.ours > 0 {
        let rest = if others.is_empty() { "nothing opens the others".to_owned() } else { format!("{others} the others") };
        say(format!("NoteBrace opens {} of {}, {rest}.", standing.ours, standing.all));
    } else if !others.is_empty() {
        say(format!("Now opened by {others}."));
    }
    if standing.questions > 1 && standing.ours < standing.all && cfg!(target_os = "macos") {
        say(format!("macOS will ask you {} times, once for each type.", standing.questions));
    }
    if let Some((text, bad)) = s.file_types.told(row.id()) {
        notes.push(Note { text: text.to_owned(), bad });
    }
    notes
}

/// What stands over the rows when the system has something against it, or leaves it to the user.
pub(super) fn hint(s: &mut Session) -> Option<String> {
    s.standing(OWN);
    match s.file_types.ability()? {
        Ability::Direct => None,
        Ability::ThroughSystemSettings(text) | Ability::No(text) => Some(text.clone()),
    }
}

impl SettingsUi {
    /// The endings the user added, with a field for more. One that is added is asked for at once, and
    /// one that is taken out goes back to the app before.
    pub(super) fn own_types(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row, list: &[Value]) {
        let own: Vec<String> = list.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        let shown: Vec<String> = own.iter().map(|e| format!(".{e}")).collect();
        let (gone, new, _) = self.chips(ui, at, &shown, "Ending, such as tpl", 130.0, 0.0);
        if s.file_types.any_busy() {
            return;
        }
        if let Some(i) = gone.filter(|i| *i < own.len()) {
            let mut own = own;
            let ending = own.remove(i);
            self.change(s, row, json!(own));
            s.take_endings(row.id(), vec![ending], false);
        } else if let Some(new) = new {
            match valid_ending(&new) {
                None => self.told(
                    row,
                    Some(format!("\u{201c}{new}\u{201d} cannot be the ending of a file. Type the letters after the last dot, such as tpl.")),
                ),
                Some(ending) if own.contains(&ending) => self.told(row, Some(format!("\u{201c}.{ending}\u{201d} is there already."))),
                Some(ending) => {
                    let own: Vec<String> = own.into_iter().chain([ending.clone()]).collect();
                    self.change(s, row, json!(own));
                    s.take_endings(row.id(), vec![ending], true);
                }
            }
        }
    }
}
