//! The keys of Vim, while they are the ones in use: who gets a key press, and the editor as Vim sees it.

use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::LazyLock;

use notebrace_config::keys::{Chord, Key, KeyScheme, Mods};
use notebrace_search::find::{Finder, Options as FindOptions};
use notebrace_text::{Buffer, Edit, EditKind, Sel, Selections};
use notebrace_vim::{Host, Mode, Options, Place, Taken, Vim};
use serde_json::{Value, json};

use crate::clipboard::Copied;
use crate::cmd::{OK, indent_after};
use crate::context::Handled;
use crate::document::{DocId, Document};
use crate::request::Request;
use crate::session::{After, Session, sentence};
use crate::view::{Reveal, View, ViewId};
use crate::{CmdResult, p};

/// Vim, and what the editor keeps for it.
pub(crate) struct VimKeys {
    /// Away while it works on a key: what it asks the editor for then does not come back to it.
    vim: Option<Vim>,
    /// Its mode after the last key.
    mode: Mode,
    /// What it knows: the view, its carets and the revision of its text.
    seen: Option<(ViewId, Selections, u64)>,
    /// The step of undo that goes on: its text, the steps before it, and how often it was begun.
    step: Option<(DocId, usize, usize)>,
    /// What was searched for.
    found: Option<Finder>,
    /// The last letter that was typed is not of the Latin alphabet.
    other_letters: bool,
    /// The key goes on from a binding that led nowhere: the longer bindings that begin with it do not
    /// wait for it again.
    alone: bool,
}

impl Default for VimKeys {
    fn default() -> Self {
        Self { vim: Some(Vim::default()), mode: Mode::Normal, seen: None, step: None, found: None, other_letters: false, alone: false }
    }
}

impl VimKeys {
    /// Something else than Vim changed a text, which was `before` until then.
    pub(crate) fn edited(&mut self, doc: &Document, before: &Buffer, edits: &[Edit]) {
        if let Some(vim) = &mut self.vim {
            vim.edited(doc.id.0, before, &doc.buffer, edits);
        }
    }
}

/// Whether what is typed goes into the text.
const fn inserts(mode: Mode) -> bool {
    matches!(mode, Mode::Insert | Mode::Replace)
}

const fn is_latin(c: char) -> bool {
    matches!(c, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' | '\u{ff21}'..='\u{ff5a}')
}

/// Whether the next key is a piece of text: typed, to find or to put in. Others are commands, or the names
/// of commands, registers and marks.
fn is_text_next(vim: &Vim) -> bool {
    match vim.command_line() {
        // What comes before the name of a command says which lines it is for.
        Some((line, at)) => {
            let lines = |c: char| c.is_ascii_digit() || "%.$,;+-'<> ".contains(c);
            let name = line.get(..at).and_then(|line| line.strip_prefix(':')).map(|rest| rest.trim_start_matches(lines));
            !vim.wants_character() && !name.is_some_and(|name| name.chars().all(|c| c.is_ascii_alphabetic()))
        }
        None if inserts(vim.mode()) => !vim.wants_character(),
        None => vim.wants_character() && vim.pending().ends_with(['f', 'F', 't', 'T', 'r']),
    }
}

impl Session {
    /// Starts Vim with its key scheme, and ends it with another one.
    pub(crate) fn follow_key_scheme(&mut self) {
        match (self.prefs.key_scheme == KeyScheme::Vim, self.vim.is_some()) {
            (true, false) => self.vim = Some(Box::default()),
            (false, true) => {
                self.vim_gives_up();
                self.vim = None;
            }
            _ => {}
        }
    }

    /// Vim, while its keys are in use. It rests where a file shows as bytes.
    pub fn vim(&self) -> Option<&Vim> {
        let vim = self.vim.as_ref()?.vim.as_ref();
        vim.filter(|_| !self.active_view().is_some_and(|v| self.shows_bytes(v)))
    }

    /// The character of this view that Vim stands on in visual mode. `None` too where something else has
    /// selected since then, such as a panel that shows what it found.
    pub fn vim_cursor(&self, view: ViewId) -> Option<usize> {
        let (vim, (id, sels, _)) = self.vim().zip(self.vim.as_ref()?.seen.as_ref())?;
        let (_, doc) = self.pair(view).filter(|(v, _)| *id == view && v.sels == *sels)?;
        vim.cursor(&doc.buffer)
    }

    /// Whether what is typed into the text is text: outside insert mode letters are commands.
    pub fn types_text(&self) -> bool {
        self.vim().is_none_or(|vim| vim.mode() != Mode::Command && is_text_next(vim))
    }

    pub(crate) fn vim_mode_name(&self) -> String {
        self.vim.as_ref().map(|keys| keys.mode.title().to_lowercase().replace(' ', "_")).unwrap_or_default()
    }

    fn vim_inserts(&self) -> bool {
        self.vim.as_ref().is_some_and(|keys| inserts(keys.mode))
    }

    /// Lets Vim do something with a view, and with the one a command goes to from there.
    fn with_vim<R>(&mut self, view: Option<ViewId>, work: impl FnOnce(&mut Vim, &mut Front<'_>) -> R) -> Option<R> {
        let mut vim = self.vim.as_mut()?.vim.take()?;
        if let Some(id) = view {
            self.sync_view(id);
        }
        let done = work(&mut vim, &mut Front { s: self, view, opens: Cell::new(false), typing: false });
        // It may have chosen the keys of another editor.
        if let Some(keys) = &mut self.vim {
            (keys.mode, keys.vim) = (vim.mode(), Some(vim));
        }
        Some(done)
    }

    // ---- Keys ----

    /// The scheme has Shift with the letters that Vim uses with Ctrl. Where Vim leaves Ctrl alone, they
    /// are enough without it: Ctrl+C copies.
    pub(crate) fn freed_of_vim(&self, chord: Chord) -> Chord {
        let freed = self.vim.is_some() && !self.settings().vim_ctrl_keys && !self.prefs.platform.is_mac() && chord.mods == Mods::CTRL;
        if freed && !self.prefs.keymap.leads(chord, &|_| true, &|_, _| true) {
            return Chord { mods: Mods { shift: true, ..chord.mods }, ..chord };
        }
        chord
    }

    /// Takes a key press before the key bindings do. `None` leaves it to them.
    ///
    /// The user's own bindings come first, then Vim, then the bindings of the scheme. Once a command or
    /// the line at the bottom is begun, Vim comes first.
    pub(crate) fn press_vim(&mut self, chord: Chord) -> Option<Handled> {
        self.vim_follows(false);
        let vim = self.vim()?;
        let (mode, begun) = (vim.mode(), !vim.pending().is_empty());
        if let Some(id) = self.active_view() {
            self.know_scopes(id);
        }
        let on_line = mode == Mode::Command;
        // On a Mac every key with Command belongs to the editor.
        let for_vim = !chord.mods.super_key && (on_line || begun || !self.is_bound_before_vim(chord, mode));
        if !self.prefs.keymap.pending().is_empty() || !for_vim && !on_line {
            return None;
        }
        // With nothing left to end in Vim, Escape closes what is open in the window.
        let ended = chord.key == Key::Escape && mode == Mode::Normal && !begun;
        if for_vim && self.vim_takes(chord) && !ended {
            // With no text open there is nothing to type into.
            if self.active_view().is_none() && self.vim_inserts() {
                self.vim_leaves(None);
            }
            return Some(Handled::Ran);
        }
        if on_line {
            return Some(self.press_beside_line(chord));
        }
        // Outside insert mode a key on its own types nothing and takes nothing away.
        let changes = matches!(chord.key, Key::Char(_) | Key::Space | Key::Enter | Key::Tab | Key::Backspace | Key::Delete);
        (!inserts(mode) && changes && !chord.mods.any_command()).then_some(Handled::Ran)
    }

    /// Whether a key press belongs to a binding of the user, to the open list of suggestions, to the
    /// results of a search or to what is selected while typing. Escape goes to Vim too: it closes the list
    /// and leaves insert mode.
    fn is_bound_before_vim(&self, chord: Chord, mode: Mode) -> bool {
        let listed = inserts(mode) && self.completion.is_some() && chord.key != Key::Escape;
        let selected = || inserts(mode) && self.front().is_some_and(|(_, sels, _)| !sels.all_empty());
        if matches!(chord.key, Key::Backspace | Key::Delete) && selected() {
            return true;
        }
        self.prefs
            .keymap
            .leads(chord, &|c| self.holds(c), &|b, own| own || b.command == "find.openResult" || listed && b.command.starts_with("suggestion."))
    }

    fn vim_takes(&mut self, chord: Chord) -> bool {
        let (view, inserted) = (self.active_view(), self.vim_inserts());
        let before = view.and_then(|v| self.pair(v)).map(|(v, d)| (v.sels.clone(), d.buffer.rev(), d.history.undo_depth()));
        let taken = self.with_vim(view, |vim, host| {
            host.typing = inserts(vim.mode());
            vim.press(chord, host)
        });
        if taken != Some(Taken::Yes) {
            return false;
        }
        if let (Some(id), Some((sels, rev, depth))) = (view, before) {
            if inserted && !self.vim_inserts() {
                (self.completion, self.complete_at) = (None, None);
                self.drop_blank_indents(id, true);
                self.change_view(id, |v| v.sels = Selections::caret(v.sels.newest().head));
            }
            self.after_command("", id, sels, Some(rev), depth);
        }
        if !(inserted && self.vim_inserts()) {
            self.last_command.clear();
        }
        self.changes += 1;
        if self.active_view() == view {
            self.vim_saw()
        } else {
            self.vim_follows(false)
        }
        true
    }

    /// Whether the key goes on from a binding that led nowhere.
    pub(crate) fn alone(&self) -> bool {
        self.vim.as_ref().is_some_and(|keys| keys.alone)
    }

    /// The steps of a binding that led nowhere are keys again, as those of a mapping in Vim: the first one
    /// goes to Vim itself, the others are pressed once more. Nothing is done where Vim does not take the
    /// first one.
    pub(crate) fn vim_replays(&mut self, pending: &[Chord], chord: Chord) -> bool {
        let Some((&first, rest)) = pending.split_first() else { return false };
        if first.mods.super_key {
            return false;
        }
        self.vim.iter_mut().for_each(|keys| keys.alone = true);
        let taken = self.vim_takes(first);
        self.vim.iter_mut().for_each(|keys| keys.alone = false);
        if !taken {
            return false;
        }
        // The steps so far are still in the status bar.
        self.say("");
        for again in rest.iter().copied().chain([chord]) {
            self.press(again);
        }
        true
    }

    /// A key that the line at the bottom does not know, while it is open. Pasting goes into the line;
    /// other commands that act on the text do nothing.
    fn press_beside_line(&mut self, chord: Chord) -> Handled {
        if !self.prefs.keymap.leads(chord, &|c| self.holds(c), &|b, _| b.command.starts_with("edit.paste")) {
            return self.press_in_field(chord);
        }
        let text = self.arrived.take().unwrap_or_else(|| self.copied());
        for c in text.trim_end().chars() {
            self.vim_takes(Chord::character(if c.is_control() { ' ' } else { c }));
        }
        Handled::Ran
    }

    /// Takes typed text, where Vim is in use: one key press for each character. `place` is what the key
    /// types on a US keyboard.
    pub(crate) fn type_vim(&mut self, text: &str, place: Option<char>) -> bool {
        let letter = text.chars().next().filter(|c| c.is_alphabetic());
        if let (Some(c), Some(keys)) = (letter, &mut self.vim) {
            keys.other_letters = !is_latin(c);
        }
        let Some(vim) = self.vim() else { return false };
        // On a keyboard without Latin letters a key means what it would on a US one.
        let by_place = !is_text_next(vim) && self.vim.as_ref().is_some_and(|keys| keys.other_letters);
        let place = place.filter(|_| by_place);
        for c in text.chars().map(|c| place.unwrap_or(c)) {
            self.press(Chord::character(c));
        }
        true
    }

    // ---- Carets and tabs that something else moves ----

    /// The text in front, as Vim should know it.
    fn front(&self) -> Option<(ViewId, &Selections, u64)> {
        let id = self.active_view().filter(|v| !self.shows_bytes(*v))?;
        self.pair(id).map(|(view, doc)| (id, &view.sels, doc.buffer.rev()))
    }

    fn vim_saw(&mut self) {
        let now = self.front().map(|(id, sels, rev)| (id, sels.clone(), rev));
        let Some(keys) = &mut self.vim else { return };
        keys.seen = now;
    }

    /// Tells Vim what something else did to the carets and to the tab in front. What was `picked` by a
    /// command that selects is the selection of visual mode; of anything else that is selected, such as
    /// the place of a jump, Vim takes the start.
    pub(crate) fn vim_follows(&mut self, picked: bool) {
        let Some(keys) = self.vim.as_ref().filter(|keys| keys.vim.is_some()) else { return };
        let seen = keys.seen.as_ref().map(|(id, sels, rev)| (*id, sels, *rev));
        // A panel or a list that has the keyboard only shows its finds.
        if seen == self.front() || !picked && (self.panel_focused || self.palette.is_some()) {
            return;
        }
        let (last, now) = (seen.map(|s| s.0), self.front().map(|f| f.0));
        // Text may come in while the same is selected, such as the output of a build.
        let same = seen.map(|s| (s.0, s.1)) == self.front().map(|f| (f.0, f.1));
        if last != now {
            self.vim_leaves(last);
        }
        if let Some(id) = now.filter(|_| self.vim().is_some_and(|vim| !inserts(vim.mode()) && vim.mode() != Mode::Command)) {
            if !picked && !same {
                self.take_starts(id);
            }
            self.with_vim(now, |vim, host| vim.moved(host));
        }
        self.vim_saw();
    }

    fn take_starts(&mut self, id: ViewId) {
        self.change_view(id, |v| v.sels = v.sels.map(|x| Sel::caret(x.start())));
    }

    /// The mouse set the carets of a view. Nothing scrolls under it.
    pub(crate) fn vim_pointed(&mut self, id: ViewId) {
        if self.vim().is_none() || self.active_view() != Some(id) {
            return;
        }
        let Some(place) = self.view(id).map(|v| (v.scroll_row, v.reveal)) else { return };
        self.with_vim(Some(id), |vim, host| vim.moved(host));
        self.change_view(id, |v| (v.scroll_row, v.reveal) = place);
        self.vim_saw();
    }

    /// What Vim began in a view ends: insert and visual mode, a command, the line at the bottom.
    fn vim_leaves(&mut self, view: Option<ViewId>) {
        let begun = |vim: &Vim| vim.mode() != Mode::Normal || !vim.pending().is_empty();
        if self.vim.as_ref().and_then(|keys| keys.vim.as_ref()).is_some_and(begun) {
            self.with_vim(view.filter(|v| self.views.contains_key(v)), |vim, host| vim.leave(host));
        }
    }

    /// The text in front is left for another one.
    pub(crate) fn vim_gives_up(&mut self) {
        self.vim_leaves(self.active_view());
    }

    /// Gives up a command that is not complete, such as when the window loses the keyboard. Typing goes
    /// on later.
    pub fn vim_drops_command(&mut self) {
        if self.vim().is_some_and(|vim| vim.mode() == Mode::Command || !vim.pending().is_empty()) {
            self.vim_gives_up();
        }
    }

    /// Runs a command that Vim asks for. Its windows are the texts that show, whether they share a pane or
    /// not.
    fn run_for_vim(&mut self, command: &str, args: &Value) -> CmdResult {
        let Some(here) = self.active_view() else { return self.run(command, args) };
        let parts: Vec<ViewId> = self.groups.iter().flat_map(|group| group.shown.iter().copied()).collect();
        let shares = self.groups.get(self.focused).is_some_and(|group| group.shown.len() > 1);
        match (command, parts.iter().position(|part| *part == here)) {
            ("pane.focusNext", Some(at)) => {
                let to = if p::flag(args, "forward") { at + 1 } else { at + parts.len() - 1 };
                self.activate(parts.get(to % parts.len()).copied().unwrap_or(here));
                OK
            }
            ("pane.close" | "file.close", None) => self.run("view.closePanel", args),
            ("pane.close", _) if shares => self.run("file.close", &json!({"view": here.0})),
            ("file.close", _) => self.run(command, &json!({"view": here.0, "force": p::flag(args, "force")})),
            _ => self.run(command, args),
        }
    }

    // ---- What was found ----

    /// The places to mark in `shown`, a part of the text that is on screen. Only what is near is looked
    /// at: the text may be huge, and changes while it is typed.
    pub(crate) fn vim_marks(&self, id: ViewId, shown: Range<usize>) -> Vec<Range<usize>> {
        const AROUND: usize = 4096;
        let found = self.vim.as_ref().and_then(|keys| keys.found.as_ref());
        let Some((finder, (_, doc))) = found.zip(self.pair(id)) else { return Vec::new() };
        let b = &doc.buffer;
        let start = b.clamp(b.line_start(b.line_of(shown.start)).max(shown.start.saturating_sub(AROUND)));
        let end = b.clamp(b.line_end(b.line_of(shown.end)).min(shown.end + AROUND));
        finder.find_all(&b.slice_cow(start..end)).into_iter().map(|r| start + r.start..start + r.end).collect()
    }

    /// The text of the clipboard.
    fn copied(&mut self) -> String {
        // What was copied a moment ago may still be on its way to the system.
        let sent = self.requests.iter().rev().find_map(|r| if let Request::SetClipboard(text) = r { Some(text.clone()) } else { None });
        let read = || self.system_clipboard.clone().and_then(|read| read()).filter(|text| !text.is_empty());
        match sent.or_else(read) {
            Some(text) => self.clipboard.resolve(&text).text,
            None => self.clipboard.latest().map(|c| c.text.clone()).unwrap_or_default(),
        }
    }

    /// The file or folder that a command names: from home, from the project, or from the folder of the
    /// file in front.
    fn path_for(&self, name: &str) -> PathBuf {
        if let Some(rest) = name.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(std::path::is_separator)) {
            return std::env::home_dir().unwrap_or_default().join(rest.trim_start_matches(std::path::is_separator));
        }
        let beside = self.current().ok().and_then(|(_, doc)| Some(doc.path.as_ref()?.parent()?.to_owned()));
        let bases: Vec<PathBuf> = self.project.roots().into_iter().chain(beside).map(|base| base.join(name)).collect();
        bases.iter().find(|p| p.exists()).or(bases.first()).cloned().unwrap_or_else(|| name.into())
    }
}

/// The editor for Vim: a session, and the text it works on.
struct Front<'s> {
    s: &'s mut Session,
    view: Option<ViewId>,
    /// Vim asked how a new line is indented, so that its white space goes when nothing is typed there.
    opens: Cell<bool>,
    /// Insert mode is on. There only the editor knows what is selected and of other carets: what is typed
    /// goes to all of them.
    typing: bool,
}

static NOTHING: LazyLock<Buffer> = LazyLock::new(Buffer::default);

impl Front<'_> {
    fn pair(&self) -> Option<(&View, &Document)> {
        self.s.pair(self.view?)
    }

    /// Brings the rows up to date and the caret into view.
    fn show_caret(&mut self) {
        let Some(id) = self.view else { return };
        self.s.change_view(id, View::open_folds_at_carets);
        self.s.sync_view(id);
        let Some((view, doc)) = self.s.pair_mut(id) else { return };
        let sel = view.sels.newest();
        // A selection ends behind the character that the cursor is on.
        let head = if sel.is_empty() || sel.is_reversed() { sel.head } else { doc.buffer.prev_grapheme(sel.head) };
        view.scroll_to_edge(view.display.row_of(&doc.buffer, head), view.rows as f64);
        view.reveal = Some(Reveal::Edge);
    }

    /// Goes on with the text in front, after something that may have changed it.
    fn look_again(&mut self) {
        self.view = self.s.front().map(|f| f.0);
        if let Some(id) = self.view {
            self.s.sync_view(id);
        }
    }
}

impl Host for Front<'_> {
    fn text(&self) -> &Buffer {
        self.pair().map_or(&NOTHING, |(_, doc)| &doc.buffer)
    }

    fn text_id(&self) -> u64 {
        self.pair().map_or(0, |(_, doc)| doc.id.0)
    }

    fn path(&self) -> Option<String> {
        Some(self.pair()?.1.path.as_ref()?.to_string_lossy().into_owned())
    }

    fn options(&self) -> Options {
        let pair = self.pair();
        let set = pair.map_or(self.s.settings(), |(_, doc)| &doc.settings);
        let indent = pair.map(|(_, doc)| doc.indent).unwrap_or_default();
        Options {
            tab_width: indent.width,
            shift_width: indent.width,
            spaces: !indent.tabs,
            ctrl_keys: set.vim_ctrl_keys,
            clipboard: set.vim_clipboard,
            leave_insert: set.vim_leave_insert.clone(),
            line_comment: pair.and_then(|(view, doc)| doc.language_at(view.sels.newest().head).line_comment.clone()),
            auto_indent: set.indent_new_lines,
        }
    }

    fn carets(&self) -> Selections {
        let sels = self.pair().map_or_else(|| Selections::caret(0), |(view, _)| view.sels.clone());
        if self.typing { sels.map(|sel| Sel::caret(sel.head)) } else { sels }
    }

    fn set_carets(&mut self, carets: Selections) {
        let stays = self.typing && carets == Selections::caret(self.carets().newest().head);
        if let Some(id) = self.view.filter(|_| !stays) {
            (self.s.completion, self.s.complete_at) = (None, None);
            self.s.set_sels(id, carets, None);
            self.show_caret();
        }
    }

    fn edit(&mut self, edits: Vec<Edit>, after: Selections) -> bool {
        let Some((id, read_only)) = self.view.zip(self.pair().map(|(_, doc)| doc.read_only)) else { return false };
        if read_only {
            self.s.complain("This text cannot be changed");
            return false;
        }
        (self.s.completion, self.s.complete_at) = (None, None);
        // A text here has no carriage returns. Vim brings one from a register, as the Enter of a recorded
        // command, and it becomes a line break, as Vim's Ctrl-R types it. Both are one byte: `after` holds.
        let edits = edits.into_iter().map(|e| if e.text.contains('\r') { Edit { text: e.text.replace('\r', "\n"), ..e } } else { e }).collect();
        self.s.edit(id, edits, After::To(after), EditKind::Other);
        if self.opens.take() {
            self.s.change_view(id, |v| v.auto_blank.extend(v.sels.iter().map(|x| x.head)));
        }
        self.show_caret();
        true
    }

    fn begin(&mut self) {
        let Some((doc, depth)) = self.pair().map(|(_, doc)| (doc.id, doc.history.undo_depth())) else { return };
        self.s.change_doc(doc, |d| d.history.seal());
        let Some(keys) = &mut self.s.vim else { return };
        let open = keys.step.take().filter(|step| step.0 == doc);
        keys.step = Some(open.map_or((doc, depth, 1), |(doc, depth, times)| (doc, depth, times + 1)));
    }

    fn end(&mut self) {
        let Some(keys) = &mut self.s.vim else { return };
        let Some((doc, depth, times)) = keys.step.take() else { return };
        if times > 1 {
            keys.step = Some((doc, depth, times - 1));
        } else {
            self.s.change_doc(doc, |d| d.history.join_since(depth));
        }
    }

    fn undo(&mut self) -> Option<Range<usize>> {
        let changed = self.s.step_back(self.view?)?;
        self.show_caret();
        Some(changed)
    }

    fn redo(&mut self) -> Option<Range<usize>> {
        let changed = self.s.step_again(self.view?)?;
        self.show_caret();
        Some(changed)
    }

    fn indent_at(&self, at: usize) -> String {
        self.opens.set(true);
        let Some((_, doc)) = self.pair() else { return String::new() };
        let b = &doc.buffer;
        let line = b.line_of(at);
        if at == b.line_start(line) && doc.settings.indent_new_lines { b.slice(at..at + b.indent_len(line)) } else { indent_after(doc, at) }
    }

    fn press(&mut self, chord: Chord) {
        match chord.typed() {
            Some(c) => self.s.type_text(&c.to_string()),
            None => _ = self.s.press(chord),
        }
        self.look_again();
    }

    fn clipboard(&mut self) -> String {
        self.s.copied()
    }

    fn set_clipboard(&mut self, text: String) {
        self.s.ask(Request::SetClipboard(text.clone()));
        // It comes out of the text in front, and lists show it as that text would.
        let shown = self.pair().map(|(_, doc)| self.s.shown_when_copied_from(doc, &text));
        self.s.clipboard.push(Copied { shown: shown.unwrap_or_default(), ..Copied::new(text) });
    }

    fn shown(&self) -> Range<usize> {
        let Some((view, doc)) = self.pair() else { return 0..1 };
        let line = |row: f64| view.display.row(&doc.buffer, row as usize).line;
        let first = view.scroll_row.ceil();
        line(first)..line((view.scroll_row + view.rows as f64 - 1.0).floor().max(first)) + 1
    }

    fn height(&self) -> usize {
        self.pair().map_or(1, |(view, _)| view.rows)
    }

    fn scroll_to(&mut self, line: usize, place: Place) {
        let Some((view, doc)) = self.view.and_then(|id| self.s.pair_mut(id)) else { return };
        let (b, rows) = (&doc.buffer, view.rows as f64);
        let top = view.display.row_of(b, b.line_start(line)) as f64;
        let row = match place {
            Place::Top => top,
            Place::Middle => top - (rows / 2.0).floor(),
            Place::Bottom => view.display.row_of(b, b.line_end(line)) as f64 + 1.0 - rows,
        };
        view.scroll_row = row.clamp(0.0, view.max_scroll(doc.settings.scroll_beyond_end));
        view.reveal = None;
    }

    fn by_rows(&self, from: usize, rows: isize) -> usize {
        let Some((view, doc)) = self.pair() else { return from };
        let (b, map) = (&doc.buffer, &view.display);
        let index = map.row_of(b, from);
        let to = index.saturating_add_signed(rows).min(map.row_count() - 1);
        map.offset_at(b, &map.row(b, to), map.column(b, &map.row(b, index), from))
    }

    fn row(&self, at: usize) -> Range<usize> {
        let Some((view, doc)) = self.pair() else { return at..at };
        let row = view.display.row(&doc.buffer, view.display.row_of(&doc.buffer, at));
        row.start..row.end
    }

    fn folded(&self, line: usize) -> Range<usize> {
        let mut lines = line..line + 1;
        let Some((view, doc)) = self.pair() else { return lines };
        let b = &doc.buffer;
        // A fold may begin on the line where another one ends.
        while let Some(more) = view
            .folds
            .iter()
            .map(|f| b.line_of(f.start)..b.line_of(f.end) + 1)
            .find(|f| f.start < lines.end && lines.start < f.end && (f.start < lines.start || lines.end < f.end))
        {
            lines = lines.start.min(more.start)..lines.end.max(more.end);
        }
        lines
    }

    fn run(&mut self, command: &str, mut args: Value) -> Result<(), String> {
        if let Some(path) = args.get_mut("path")
            && let Some(name) = path.as_str()
        {
            *path = self.s.path_for(name).to_string_lossy().into();
        }
        let result = self.s.run_for_vim(command, &args);
        self.look_again();
        if let Some(id) = self.view.filter(|_| command.starts_with("go.")) {
            self.s.take_starts(id);
        }
        result.map(|_| ()).map_err(|e| sentence(&e.to_string()))
    }

    fn setting(&self, name: &str) -> Value {
        self.pair().map_or(self.s.settings(), |(_, doc)| &doc.settings).get(name).unwrap_or_default()
    }

    fn say(&mut self, text: &str) {
        self.s.say(text);
    }

    fn mark_found(&mut self, pattern: Option<&str>) {
        let options = FindOptions { regex: true, case_sensitive: true, ..FindOptions::default() };
        let Some(keys) = &mut self.s.vim else { return };
        keys.found = pattern.and_then(|p| Finder::new(p, &options).ok());
    }
}

/// The editor as Vim sees it, asked as Vim asks it.
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use notebrace_syntax::LangId;

    use super::*;
    use crate::document::DocKind;

    /// Vim in a view of ten rows on this text.
    fn session(text: &str) -> Session {
        notebrace_files::dirs::set_root(std::env::temp_dir().join(format!("notebrace-vim-{}", std::process::id())));
        let mut s = Session::new(Arc::new(|| {}));
        s.set_for_window("key_scheme", json!("vim"));
        let doc = s.new_doc(DocKind::File, text, LangId::PLAIN);
        let view = s.add_view(doc, 0);
        s.activate(view);
        s.change_view(view, |v| v.rows = 10);
        s
    }

    fn ask<R>(s: &mut Session, work: impl FnOnce(&mut dyn Host) -> R) -> R {
        s.with_vim(s.active_view(), |_, host| work(host)).expect("Vim is in use")
    }

    fn caret(s: &Session) -> usize {
        s.front().expect("a text").1.newest().head
    }

    #[test]
    fn a_step_goes_on_until_the_last_end() {
        let mut s = session("one");
        let steps = ask(&mut s, |host| {
            let mut put = |text: &str| host.edit(vec![Edit::insert(0, text)], Selections::caret(0));
            assert!(put("a "));
            host.begin();
            host.begin();
            assert!(host.edit(vec![Edit::insert(0, "b ")], Selections::caret(2)));
            host.end();
            assert!(host.edit(vec![Edit::insert(7, " c")], Selections::caret(9)));
            host.end();
            // One more means nothing.
            host.end();
            let undone = host.undo();
            let text = host.text().to_text();
            (undone, text, host.redo(), host.redo(), host.text().to_text())
        });
        assert_eq!(steps, (Some(0..5), "a one".into(), Some(0..9), None, "b a one c".into()));
        assert_eq!((ask(&mut s, |host| host.undo().zip(host.undo())), ask(&mut s, |host| host.undo())), (Some((0..5, 0..0)), None));
    }

    #[test]
    fn rows_are_parts_of_long_lines_and_folded_lines_are_one() {
        let mut s = session("ab\n0123456789abcdefghij\n{\n  x\n}\nend");
        s.set_for_window("wrap_lines", json!(true));
        s.set_for_window("wrap_column", json!(10));
        let id = s.active_view().unwrap();
        s.change_view(id, |v| v.folds.push(25..30));
        let rows = ask(&mut s, |host| {
            let down: Vec<usize> = [1, 2, 3, 4, 9].into_iter().map(|rows| host.by_rows(1, rows)).collect();
            (down, host.by_rows(14, -1), host.by_rows(1, -5), host.row(14), [0, 2, 3, 4, 5].map(|line| host.folded(line)))
        });
        assert_eq!(rows, (vec![4, 14, 25, 33, 33], 4, 1, 13..23, [0..1, 2..5, 2..5, 2..5, 5..6]));
        // One that begins where another one ends shows with it.
        s.change_view(id, |v| v.folds = vec![1..4, 14..25]);
        assert_eq!(ask(&mut s, |host| (host.folded(1), host.folded(3))), (0..3, 3..4));
    }

    #[test]
    fn lines_come_to_the_place_that_is_asked_for() {
        let text: Vec<String> = (0..100).map(|i| i.to_string()).collect();
        let mut s = session(&text.join("\n"));
        for (line, place, shown) in [(50, Place::Top, 50..60), (50, Place::Middle, 45..55), (50, Place::Bottom, 41..51), (2, Place::Bottom, 0..10)] {
            let now = ask(&mut s, |host| {
                host.scroll_to(line, place);
                host.shown()
            });
            assert_eq!(now, shown, "{line} {place:?}");
        }
    }

    #[test]
    fn a_line_that_is_opened_is_indented_until_it_is_left_empty() {
        for (at, indent, after) in [(5, "\t", "\tif {\n\t\n}"), (0, "\t", "\t\n\tif {\n}")] {
            let mut s = session("\tif {\n}");
            let white = ask(&mut s, |host| {
                let white = host.indent_at(at);
                let (text, caret) = if at == 0 { (format!("{white}\n"), white.len()) } else { (format!("\n{white}"), at + 1 + white.len()) };
                host.edit(vec![Edit::insert(at, text)], Selections::caret(caret));
                assert_eq!(host.text().to_text(), after);
                white
            });
            assert_eq!(white, indent);
            let id = s.active_view().unwrap();
            s.drop_blank_indents(id, true);
            assert_eq!(s.current().unwrap().1.buffer.to_text(), after.replace("\t\n}", "\n}").replace("\t\n\t", "\n\t"));
        }
        let mut s = session("\ta");
        s.set_for_window("indent_new_lines", json!(false));
        assert_eq!(ask(&mut s, |host| (host.indent_at(0), host.indent_at(2))), (String::new(), String::new()));
    }

    #[test]
    fn the_clipboard_is_that_of_the_system_or_what_was_copied_here() {
        let mut s = session("");
        assert_eq!(ask(&mut s, |host| host.clipboard()), "");
        s.system_clipboard = Some(Arc::new(|| Some("from elsewhere".into())));
        assert_eq!(ask(&mut s, |host| host.clipboard()), "from elsewhere");
        // It is on its way to the system.
        let put = ask(&mut s, |host| {
            host.set_clipboard("new".into());
            host.clipboard()
        });
        assert_eq!(put, "new");
        s.requests.clear();
        s.system_clipboard = None;
        assert_eq!(ask(&mut s, |host| host.clipboard()), "new");
    }

    #[test]
    fn files_are_looked_for_at_home_in_the_project_and_beside_the_file_in_front() {
        let dir = tempfile::tempdir().unwrap();
        let root = notebrace_files::canonical(dir.path()).unwrap();
        for (name, text) in [("project/a.txt", "a"), ("project/in/b.txt", "b"), ("other/c.txt", "c")] {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            std::fs::write(root.join(name), text).unwrap();
        }
        let mut s = session("");
        assert_eq!(s.path_for("new.txt"), PathBuf::from("new.txt"));
        s.open_folder(&root.join("project"), false).unwrap();
        s.run("file.open", &json!({"path": root.join("other/c.txt")})).unwrap();
        assert_eq!(s.path_for("~"), std::env::home_dir().unwrap().join(""));
        assert_eq!(s.path_for("~x"), root.join("project/~x"));
        assert!(ask(&mut s, |host| host.path()).unwrap().ends_with("c.txt"));
        assert_eq!([s.path_for("in/b.txt"), s.path_for("c.txt")], [root.join("project/in/b.txt"), root.join("other/c.txt")]);
        // Vim goes on in the text that a command opens.
        assert_eq!(ask(&mut s, |host| host.run("file.open", json!({"path": "a.txt"})).map(|()| host.text().to_text())), Ok("a".into()));
        assert_eq!(ask(&mut s, |host| host.run("no.such", json!({}))), Err("Unknown command `no.such`".into()));
    }

    #[test]
    fn commands_of_the_editor_change_settings_and_places() {
        let mut s = session("one\ntwo");
        assert_eq!(ask(&mut s, |host| host.setting("tab_width")), json!(180));
        assert_eq!(ask(&mut s, |host| (host.run("go.line", json!({"line": 2})), host.carets())), (Ok(()), Selections::caret(4)));
        // Vim itself chooses other keys. What it began ends with it.
        let rest = ask(&mut s, |host| {
            host.begin();
            host.run("settings.set", json!({"name": "key_scheme", "value": "notebrace", "window": true})).unwrap();
            host.begin();
            host.end();
            host.mark_found(Some("one"));
            host.edit(vec![Edit::delete(0..4)], Selections::caret(0))
        });
        assert!(rest && s.vim.is_none());
        assert_eq!(caret(&s), 0);
        assert!(s.marks(s.active_view().unwrap(), 0..3).is_empty());
    }

    #[test]
    fn without_a_text_there_is_an_empty_one() {
        let mut s = session("");
        s.run("file.close", &json!({"force": true})).unwrap();
        ask(&mut s, |host| {
            assert!(host.text().is_empty() && !host.edit(vec![Edit::insert(0, "a")], Selections::caret(1)));
            host.begin();
            host.set_carets(Selections::caret(3));
            host.scroll_to(3, Place::Top);
            assert_eq!((host.text_id(), host.path(), host.carets(), host.undo(), host.redo()), (0, None, Selections::caret(0), None, None));
            assert_eq!((host.shown(), host.height()), (0..1, 1));
            assert_eq!((host.row(2), host.folded(4), host.by_rows(5, 2), host.indent_at(0)), (2..2, 4..5, 5, String::new()));
            assert_eq!((host.options().tab_width, host.setting("tab_width")), (4, json!(180)));
        });
    }
}
