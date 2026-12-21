//! Insert mode and replace mode. What is typed goes to the editor, which may close a bracket or offer a
//! word; the keys that Vim has there are handled here.

use notebrace_text::{Edit, Sel, indent_columns, indent_text};

use crate::Mode;
use crate::block::{Block, Cut, piece};
use crate::ed::{Ed, Res, Want};
use crate::keys::{self, ctrl};
use crate::normal::Cmd;
use crate::operate::Span;
use crate::repeat::{Item, Redo};
use crate::text::{BLANK, Pos, Text};
use crate::walk::Walk;

/// What a block does with the text that was typed in its first line.
#[derive(Clone, Debug)]
struct Spread {
    block: Block,
    first: usize,
    last: usize,
    append: bool,
    /// Instead of text that was deleted.
    change: bool,
    /// Where the text goes, and how long the first line was before it.
    at: usize,
    len: usize,
    /// The indentation of the first line before it.
    indent: usize,
    /// Where the cursor goes in the end.
    back: usize,
}

/// Spaces and tabs.
const BLANKS: [char; 2] = [' ', '\t'];

/// One insertion, from the key that began it to Escape.
#[derive(Clone, Debug, Default)]
pub struct Insertion {
    /// How often the text goes in.
    count: usize,
    /// `o`: each time in a line of its own.
    lines: bool,
    /// Where it began.
    start: Pos,
    /// Ctrl-W and Ctrl-U stop there once. It follows the start with the next key, but stays when the cursor
    /// was moved to the right after something was typed.
    edge: Pos,
    edge_stays: bool,
    /// Something was typed.
    begun: bool,
    /// What was typed since it began, or since the cursor moved.
    typed: Vec<Item>,
    /// The cursor was moved: what comes next is a new insertion.
    pub moved: bool,
    /// The line has nothing but the indentation that it got by itself.
    indented: bool,
    /// The characters that were there before, in replace mode. `None` where there was none.
    replaced: Vec<Option<String>>,
    spread: Option<Spread>,
    /// Another insertion goes on when this one is done.
    after: Option<Once>,
    /// Ctrl-R was typed.
    asks: bool,
    /// The text and the caret when it began, as long as the keys do not tell everything.
    before: Option<(notebrace_text::Buffer, usize)>,
    /// The editor did something else than to type the character.
    helped: bool,
    /// When the first key of two that leave insert mode was typed, and `indented` as it was before.
    half: Option<(std::time::Instant, bool)>,
    /// The columns of indentation that `^` and Ctrl-D took away, for the next line that Enter begins.
    restore: Option<usize>,
    /// The last key, which may be `0` or `^` before Ctrl-D.
    key: Option<char>,
}

/// Where insert mode goes on after Ctrl-O and one command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Once {
    mode: Mode,
    /// As many keys of a recording wait until the command is done.
    left: usize,
    /// The command is still to come.
    fresh: bool,
    /// The cursor was behind the last character of this line.
    end_of: Option<usize>,
}

impl Insertion {
    /// Ctrl-R waits for the name of a register.
    pub fn wants_character(&self) -> bool {
        self.asks
    }
}

impl Ed<'_> {
    /// `i`, `a`, `I` and `A`
    pub fn start_insert(&mut self, cmd: &Cmd) -> Res {
        self.set_redo(cmd);
        let text = self.text();
        self.cur.col = match cmd.key {
            'a' => text.after(self.cur),
            'A' => text.len(self.cur.line),
            'I' => text.indent_len(self.cur.line),
            _ => self.cur.col,
        };
        self.want = Want::Here;
        self.insert(Mode::Insert, cmd.times());
        Ok(())
    }

    pub fn start_replace(&mut self, cmd: &Cmd) -> Res {
        self.set_redo(cmd);
        self.insert(Mode::Replace, cmd.times());
        Ok(())
    }

    fn insert(&mut self, mode: Mode, count: usize) {
        self.mode = mode;
        // After Ctrl-O typing goes on when this is done, if `.` does it.
        let after = self.once.take().filter(|_| self.repeating.is_some());
        let start = self.cur;
        self.insertion = Insertion { count, start, edge: start, after, ..Insertion::default() };
    }

    /// `o` and `O`
    pub fn open_line(&mut self, cmd: &Cmd) -> Res {
        self.set_redo(cmd);
        let text = self.text();
        let below = cmd.key == 'o';
        let fold = self.h.folded(self.cur.line);
        let line = if below { fold.end.saturating_sub(1).min(text.last()).max(self.cur.line) } else { fold.start.min(self.cur.line) };
        let at = if below { text.offset(Pos::new(line, text.len(line))) } else { text.start(line) };
        let indent = self.h.indent_at(at);
        let new = if below { line + 1 } else { line };
        self.insert_lines(new, &format!("{indent}\n"))?;
        self.touched(Pos::new(new, 0));
        self.cur = Pos::new(new, indent.len());
        self.want = Want::Here;
        self.insert(Mode::Insert, cmd.times());
        self.insertion.lines = true;
        self.insertion.start.col = 0;
        self.insertion.indented = self.h.options().auto_indent;
        Ok(())
    }

    /// `r` and Enter: the characters give way to a line break.
    pub fn replace_with_line(&mut self, range: std::ops::Range<usize>) -> Res {
        self.replace(range, "")?;
        let (redo, once) = (self.redo.clone(), self.once.take());
        self.sync_out();
        self.insert(Mode::Insert, 1);
        self.insert_key(keys::ENTER)?;
        self.leave_insert(true)?;
        (self.redo, self.once) = (redo, once);
        Ok(())
    }

    /// `c`: what is there goes, and typing goes on in its place.
    pub fn op_change(&mut self, mut span: Span) -> Res {
        let old = span.start.col;
        if span.lines && span.count() > 1 {
            // Undo comes back to the second line, and so does the mark of the change.
            self.cur.line += 1;
            let text = self.text();
            self.begin(&text);
            let second = Pos::new(self.cur.line, 0);
            self.v.place.steps.done.last_mut().into_iter().for_each(|marks| marks.change = Some(second));
        }
        if !(span.is_empty() && !span.lines) {
            self.op_delete(&mut span, crate::operate::Op::Change)?;
        }
        let text = self.text();
        if !span.lines {
            self.cur = text.clamp(self.cur, false);
            if old > self.cur.col {
                self.cur.col = text.after(self.cur);
            }
        }
        self.insert(Mode::Insert, 1);
        // A change repeated after Ctrl-O ends typing too.
        self.insertion.after = None;
        self.insertion.indented = span.lines && self.h.options().auto_indent;
        if let Some(block) = span.block {
            let (first, last, at) = (span.start.line, span.end.line, self.cur.col);
            self.insertion.spread =
                Some(Spread { block, first, last, append: false, change: true, at, len: text.len(first), indent: text.indent_len(first), back: 0 });
        }
        Ok(())
    }

    /// `I` and `A` on what is selected.
    pub fn op_insert(&mut self, span: Span, append: bool, count: usize) -> Res {
        let text = self.text();
        let Some(block) = span.block else {
            self.cur = span.start;
            if append {
                self.cur = text.clamp(span.end, false);
                self.cur.col = text.after(self.cur);
            }
            let after = self.once;
            self.insert(Mode::Insert, count);
            self.insertion.after = after;
            return Ok(());
        };
        let line = span.start.line;
        let cut = piece(&text, line, &block, if append { Cut::Append } else { Cut::Insert });
        let mut at = if append { cut.end_byte() } else { span.start.col };
        self.cur = Pos::new(line, at);
        if append && cut.short && !block.to_end {
            self.replace_in_line(line, at..at, " ".repeat(cut.after))?;
            at += cut.after;
            self.cur.col = at;
        }
        let after = self.once;
        self.insert(Mode::Insert, count);
        self.insertion.after = after;
        let (text, back) = (self.text(), span.start.col);
        let (len, indent) = (text.len(line), text.indent_len(line));
        // Where the block begins inside a tab of its first line, the text goes in front of the tab there, and
        // nowhere else.
        let inside = !append && text.columns(span.start).0 < block.first;
        self.insertion.spread = (!inside).then_some(Spread { block, first: line, last: span.end.line, append, change: false, at, len, indent, back });
        Ok(())
    }

    /// The text that was typed in the first line of a block goes to the others too.
    fn spread(&mut self, mut spread: Spread) -> Res {
        let text = self.text();
        let first = text.line(spread.first);
        // Where the cursor was moved before anything was typed, the text goes there in the other lines too.
        let Pos { line, col: start } = self.insertion.edge;
        let deeper = text.indent_len(spread.first).saturating_sub(spread.indent);
        // The block moves with the indentation only where it began behind it.
        let behind = if spread.change { spread.indent < spread.at } else { spread.indent < self.insertion.start.col && spread.indent < spread.back };
        if deeper > 0 && behind {
            // Only the indentation grew.
            spread.at += deeper;
            spread.len += deeper;
        }
        let moved = if spread.append { start <= spread.back } else { start != spread.at };
        if line == spread.first {
            spread.back = spread.back.min(start);
        }
        if moved && deeper == 0 && line == spread.first && !spread.change && !spread.block.to_end {
            let column = text.columns(Pos::new(spread.first, start)).0;
            spread = Spread { block: Block { first: column, last: column, to_end: false }, append: false, at: start, back: start, ..spread };
        }
        let end = (spread.at + first.len()).saturating_sub(spread.len);
        if end <= spread.at {
            return Ok(());
        }
        // Where the line grew by part of a character, as after Delete, whole characters go to the other lines.
        let typed = first.get(spread.at..first.floor_char_boundary(end)).unwrap_or_default().to_owned();
        let cut_for = if spread.change {
            Cut::Delete
        } else if spread.append {
            Cut::Append
        } else {
            Cut::Insert
        };
        let mut edits = Vec::new();
        let mut end = None;
        for line in spread.first + 1..=spread.last.min(text.last()) {
            let cut = piece(&text, line, &spread.block, cut_for);
            if cut.short && !spread.append {
                continue;
            }
            let start = text.start(line);
            let split = !spread.change && !spread.append && cut.before > 0;
            let edit = if spread.change {
                Edit::insert(start + cut.start, typed.clone())
            } else if spread.append {
                append_to(start, &cut, &typed, &spread.block)
            } else if split {
                split_tab(&text, line, cut.start, cut.before, cut.first_width, &typed)
            } else {
                Edit::insert(start + cut.start, typed.clone())
            };
            // The change ends behind the spaces that stand for a tab, too.
            let len = if cut.short || split { edit.text.len() } else { typed.len() };
            end = Some(Pos::new(line, edit.range.start - start + len));
            edits.push(edit);
        }
        if !edits.is_empty() {
            self.change(edits)?;
            self.touched(Pos::new(spread.first + 1, 0));
        }
        if !spread.change {
            self.touched(Pos::new(spread.first + 1, 0));
            self.cur = Pos::new(spread.first, spread.back);
            if let Some(end) = end {
                self.place.end = Some(end);
            }
        }
        Ok(())
    }

    pub fn insert_key(&mut self, key: char) -> Res {
        self.sync_out();
        if !self.insertion.edge_stays {
            self.insertion.edge = self.insertion.start;
        }
        // The name of a register after Ctrl-R is no key that was typed.
        let asks = std::mem::take(&mut self.insertion.asks);
        let before = self.insertion.key.replace(if asks { ctrl('R') } else { key });
        if asks {
            return self.insert_register(key);
        }
        if self.leaves_by_letters(key)? {
            return Ok(());
        }
        match key {
            keys::ESC => self.leave_insert(true),
            '\x0f' => self.leave_once(),
            '\x12' => {
                self.insertion.asks = true;
                Ok(())
            }
            keys::UP | keys::DOWN | keys::LEFT | keys::RIGHT | keys::HOME | keys::END | keys::PAGE_UP | keys::PAGE_DOWN => self.move_in_insert(key),
            '\x17' | '\x15' => self.delete_back(key),
            '\x14' | '\x04' => self.shift_line(key, before),
            keys::BACKSPACE => self.backspace(),
            keys::DELETE => self.delete_next(),
            '\n' => self.typed_key(keys::ENTER),
            // A recording that was made of text may have such keys.
            key if key.is_ascii_control() && !matches!(key, keys::ENTER | keys::TAB) => Ok(()),
            key => self.typed_key(key),
        }
    }

    /// Two letters typed one after the other may stand for Escape.
    fn leaves_by_letters(&mut self, key: char) -> Res<bool> {
        let letters: Vec<char> = self.h.options().leave_insert.chars().collect();
        let [first, second] = letters.as_slice() else { return Ok(false) };
        let half = self.insertion.half.take();
        if let Some((_, indented)) = half.filter(|(at, _)| key == *second && at.elapsed().as_millis() < 1000) {
            self.backspace()?;
            self.insertion.indented = indented;
            let len = self.insertion.typed.len().saturating_sub(2);
            self.insertion.typed.truncate(len);
            self.leave_insert(true)?;
            return Ok(true);
        }
        if key == *first {
            let indented = self.insertion.indented;
            self.typed_key(key)?;
            self.insertion.half = Some((std::time::Instant::now(), indented));
            return Ok(true);
        }
        Ok(false)
    }

    /// Ctrl-R and the name of a register. The text goes in as it is.
    fn insert_register(&mut self, name: char) -> Res {
        match self.register(Some(name)) {
            Some(register) => self.type_text(0, &register.text, 0),
            None => Ok(()),
        }
    }

    /// After the cursor was moved, typing begins something new.
    fn begin_typing(&mut self) {
        self.want = Want::Here;
        if std::mem::take(&mut self.insertion.moved) {
            let start = self.cur;
            let insertion = &mut self.v.insertion;
            insertion.edge_stays |= insertion.begun && start.col > insertion.edge.col;
            (insertion.start, insertion.helped, insertion.before) = (start, false, None);
            // The count was for what was typed before.
            insertion.count = 1;
            insertion.typed.clear();
            insertion.replaced.clear();
            self.new_redo(Redo { count: 1, keys: vec!['i'], ..Redo::default() });
        }
        self.insertion.begun = true;
        if self.insertion.before.is_none() {
            let text = self.text();
            let at = text.offset(self.cur);
            self.insertion.before = Some((text.buffer().clone(), at));
        }
    }

    /// The cursor goes somewhere else: what was typed until now is complete.
    pub fn stop_typing(&mut self) {
        if !self.insertion.moved {
            self.keep_typed();
            let (start, end) = (self.insertion.start, self.cur);
            self.set_changed(start, end);
            self.insertion.moved = true;
        }
        self.insertion.indented = false;
        if !self.playing {
            self.finish_step();
        }
    }

    /// Takes over what was typed, for `.`.
    fn keep_typed(&mut self) {
        let mut typed = std::mem::take(&mut self.insertion.typed);
        if self.insertion.helped
            && let Some((before, at)) = self.insertion.before.take()
        {
            // Where typing ended: the mouse may have put the carets elsewhere already.
            let end = self.text().offset(self.cur);
            // Where the editor changed the text in front of where typing began, as when what was typed took the
            // place of a selection, `.` types the same keys again.
            typed = difference(&before, at, self.h.text(), end).map_or(typed, |item| vec![item]);
        }
        self.redo_typed(&typed);
        self.insertion.typed = typed;
    }

    /// A key that the editor takes, such as a letter.
    fn typed_key(&mut self, key: char) -> Res {
        self.begin_typing();
        self.insertion.typed.push(Item::Key(key));
        if self.mode == Mode::Replace {
            return match key {
                keys::ENTER => self.replace_enter(),
                keys::TAB if self.h.options().spaces => {
                    let width = self.text().tab();
                    self.replace_char(&" ".repeat(width - self.text().columns(self.cur).0 % width))
                }
                key => self.replace_char(key.encode_utf8(&mut [0; 4])),
            };
        }
        let (text, at) = (self.text(), self.cur);
        let indented = key == keys::ENTER && self.insertion.indented && text.indent_len(at.line) >= at.col;
        let (before, carets) = (text.offset(at), self.h.carets());
        let one = carets.len() == 1 && carets.all_empty();
        self.begin(&text);
        self.h.press(keys::to_chord(key));
        self.v.place.seen(self.h.text());
        let after = self.h.carets().newest().head;
        self.cur = Text::new(self.h.text(), true, 1).pos(after);
        let b = self.h.text();
        let grown = b.len() as isize - text.buffer().len() as isize;
        let new = b.slice_cow(before.min(after)..after).into_owned();
        let plain = match key {
            keys::ENTER => new.starts_with('\n') && new[1..].trim().is_empty() && !new[1..].contains('\n'),
            keys::TAB => new.trim().is_empty(),
            key => new.chars().eq([key]),
        };
        let added = b.line_count().saturating_sub(text.buffer().line_count());
        // With autoindent Enter takes the blanks after the cursor away, as the real one does.
        let rest = text.slice(at, Pos::new(at.line, text.len(at.line)));
        let blanks = if key == keys::ENTER && self.h.options().auto_indent { rest.len() - rest.trim_start_matches(BLANKS).len() } else { 0 };
        if one && !(plain && [0, blanks as isize].contains(&(new.len() as isize - grown))) {
            self.insertion.helped = true;
        }
        if added > 0 {
            let line = text.pos(before).line;
            self.v.shift_marks(line + 1, usize::MAX, Some(added as isize), 0);
        }
        // Where the editor took Enter for something else, such as a suggestion, or the text cannot change, no
        // line came.
        self.insertion.indented = key == keys::ENTER && self.h.options().auto_indent && added > 0;
        self.touched(if added > 0 { at } else { Pos::new(self.cur.line, self.text().before(self.cur)) });
        if let Some(indent) = self.restored(key, &text, at.line).filter(|_| added > 0) {
            let line = self.cur.line;
            let len = self.text().indent_len(line);
            self.replace_in_line(line, 0..len, indent.clone())?;
            self.cur.col = (self.cur.col + indent.len()).saturating_sub(len);
            self.touched(self.cur);
            self.sync_out();
        }
        if indented && one && added > 0 { self.drop_above() } else { Ok(()) }
    }

    /// The indentation that `^` and Ctrl-D took away, which Enter brings back where the line has none.
    fn restored(&mut self, key: char, text: &Text, line: usize) -> Option<String> {
        let options = self.h.options();
        let columns = self.insertion.restore.take_if(|_| key == keys::ENTER)?;
        (options.auto_indent && text.indent_len(line) == 0).then(|| indent_text(columns, options.tab_width, !options.spaces))
    }

    /// The line before the one of the cursor has only the indentation that it got by itself, and loses it.
    fn drop_above(&mut self) -> Res {
        let (text, line) = (self.text(), self.cur.line - 1);
        if !text.is_empty(line) {
            self.replace_in_line(line, 0..text.len(line), "")?;
            self.touched(Pos::new(line, 0));
            self.sync_out();
        }
        Ok(())
    }

    /// Enter in replace mode takes nothing away, but the white space behind it when lines are indented.
    fn replace_enter(&mut self) -> Res {
        let (text, at) = (self.text(), self.cur);
        let indent_new = self.h.options().auto_indent;
        let indented = std::mem::replace(&mut self.insertion.indented, indent_new) && text.indent_len(at.line) >= at.col;
        let (mut indent, mut blank) = (String::new(), String::new());
        if indent_new {
            let end = Pos::new(at.line, text.len(at.line));
            let rest = text.slice(at, end);
            blank = rest.get(..rest.len() - rest.trim_start_matches(BLANKS).len()).unwrap_or_default().to_owned();
            indent = if at.col < text.indent_len(at.line) { text.slice(Pos::new(at.line, 0), at) } else { self.h.indent_at(text.offset(end)) };
        }
        if let Some(restored) = self.restored(keys::ENTER, &text, at.line) {
            indent = restored;
        }
        let start = text.offset(at);
        self.replace(start..start + blank.len(), format!("\n{indent}"))?;
        self.insertion.replaced.push(Some(blank));
        self.insertion.replaced.extend(indent.chars().map(|_| None));
        self.v.shift_marks(at.line + 1, usize::MAX, Some(1), 0);
        self.cur = Pos::new(at.line + 1, indent.len());
        self.touched(at);
        self.sync_out();
        if indented { self.drop_above() } else { Ok(()) }
    }

    /// Puts text at each caret as if it was typed: `back` characters in front of it go, and the caret ends up
    /// in front of the last `behind` bytes.
    pub fn type_text(&mut self, back: usize, new: &str, behind: usize) -> Res {
        self.begin_typing();
        self.insertion.typed.push(Item::Text { back, text: new.to_owned(), behind });
        if self.mode == Mode::Replace {
            return new.chars().try_for_each(|c| if c == '\n' { self.replace_enter() } else { self.replace_char(c.encode_utf8(&mut [0; 4])) });
        }
        let (text, at) = (self.text(), self.cur);
        self.begin(&text);
        let carets = self.h.carets();
        let start = |end: usize| (0..back).fold(end, |at, _| text.buffer().prev_grapheme(at));
        let edits: Vec<Edit> = carets.iter().map(|sel| Edit::replace(start(sel.head)..sel.head, new)).collect();
        let after = carets.after(&edits).map(|sel| Sel::caret(sel.head - behind));
        self.change(edits)?;
        self.cur = self.text().pos(after.newest().head);
        self.h.set_carets(after);
        let lines = new.matches('\n').count();
        if lines > 0 {
            self.v.shift_marks(at.line + 1, usize::MAX, Some(lines as isize), 0);
        }
        self.insertion.indented = false;
        let mut last = self.cur;
        self.text().prev(&mut last);
        self.touched(last);
        Ok(())
    }

    /// One character over another, which Backspace brings back. Only the first one of several takes a place.
    fn replace_char(&mut self, new: &str) -> Res {
        let (text, at) = (self.text(), self.cur);
        let old = Some(text.cluster(at)).filter(|old| !old.is_empty());
        let end = at.col + old.as_ref().map_or(0, String::len);
        self.replace(text.offset(at)..text.offset(Pos::new(at.line, end)), new)?;
        self.insertion.indented = false;
        self.insertion.replaced.push(old);
        self.insertion.replaced.extend(new.chars().skip(1).map(|_| None));
        self.cur.col += new.len();
        // Spaces for a tab go in one by one there: the mark is at the last one.
        self.touched(Pos::new(at.line, self.cur.col - new.chars().next_back().map_or(0, char::len_utf8)));
        self.sync_out();
        Ok(())
    }

    /// The key Delete.
    fn delete_next(&mut self) -> Res {
        let (text, at) = (self.text(), self.cur);
        let end = text.len(at.line);
        self.begin_typing();
        self.insertion.typed.push(Item::Key(keys::DELETE));
        self.insertion.indented = false;
        if at.line == text.last() && at.col >= end {
            return Ok(());
        }
        self.begin(&text);
        self.h.press(keys::to_chord(keys::DELETE));
        self.v.place.seen(self.h.text());
        self.touched(at);
        if at.col >= end {
            self.joined_back(&text, Pos::new(at.line + 1, 0));
        }
        Ok(())
    }

    fn backspace(&mut self) -> Res {
        let (text, at) = (self.text(), self.cur);
        if at == Pos::default() {
            return Ok(());
        }
        self.begin_typing();
        self.insertion.typed.push(Item::Key(keys::BACKSPACE));
        if self.mode == Mode::Replace {
            // Undo comes back to where the first Backspace was typed.
            if !self.step {
                self.v.step_at.get_or_insert(at);
            }
            return self.bring_back(&text);
        }
        let carets = self.h.carets();
        self.begin(&text);
        self.h.press(keys::to_chord(keys::BACKSPACE));
        let after = self.h.carets().newest().head;
        self.v.place.seen(self.h.text());
        self.cur = Text::new(self.h.text(), true, 1).pos(after);
        let (shrunk, moved) = (text.buffer().len() - self.h.text().len(), text.offset(at).saturating_sub(after));
        self.insertion.helped |= carets.len() == 1 && shrunk != moved;
        self.touched(self.cur);
        if at.line > self.cur.line {
            self.joined_back(&text, at);
        }
        self.lower_edge();
        Ok(())
    }

    /// After something was deleted in front of the cursor: there is no reason to stop there any more. An
    /// indentation of which nearly nothing is left was meant to be so.
    fn lower_edge(&mut self) {
        let cur = self.cur;
        self.insertion.indented &= cur.col > 1;
        let edge = &mut self.v.insertion.edge;
        if edge.line == cur.line {
            edge.col = edge.col.min(cur.col);
        }
    }

    /// The line of `at` became part of the one before.
    fn joined_back(&mut self, text: &Text, at: Pos) {
        let len = text.len(at.line - 1);
        self.start_above(text, at.line);
        self.v.shift_columns(at.line, at.line - 1, len as isize);
        self.v.shift_marks(at.line, at.line, None, -1);
        self.touched(Pos::new(at.line, 0));
        // The white space of the line above was not put there by typing.
        self.insertion.indented = false;
    }

    /// The insertion that began in this line begins at the end of the one before now.
    fn start_above(&mut self, text: &Text, line: usize) {
        if self.insertion.start.line == line {
            self.insertion.start = Pos::new(line - 1, text.len(line - 1));
        }
    }

    /// Backspace in replace mode.
    fn bring_back(&mut self, text: &Text) -> Res {
        let at = self.cur;
        let mut before = at;
        text.prev(&mut before);
        self.cur = before;
        match self.insertion.replaced.pop() {
            Some(old) => {
                let range = text.offset(before)..text.offset(at);
                self.replace(range, old.unwrap_or_default())?;
                self.touched(before);
                if at.line > before.line {
                    self.joined_back(text, at);
                }
            }
            None if before.line < at.line => {
                let line = before.line;
                self.cur = Pos::new(line, text.len(line));
                self.start_above(text, at.line);
            }
            None => {}
        }
        self.sync_out();
        Ok(())
    }

    /// Ctrl-W and Ctrl-U: a word, or all that was typed in the line.
    fn delete_back(&mut self, key: char) -> Res {
        let (text, at) = (self.text(), self.cur);
        if at == Pos::default() {
            return Ok(());
        }
        self.begin_typing();
        self.insertion.typed.push(Item::Key(key));
        if at.col == 0 && self.mode == Mode::Replace {
            return self.bring_back(&text);
        }
        self.begin(&text);
        if at.col == 0 {
            let line_break = text.offset(at) - 1..text.offset(at);
            self.cur = text.pos(line_break.start);
            self.replace(line_break, "")?;
            self.joined_back(&text, at);
            self.sync_out();
            return Ok(());
        }
        // Deleting stops once where the insertion began, and at the indentation.
        let start = self.insertion.edge;
        let indent = if self.h.options().auto_indent && key == ctrl('U') { text.indent_len(at.line) } else { 0 };
        let mut to = if start.line == at.line && start.col < at.col { start } else { Pos::new(at.line, 0) };
        if text.buffer().clamp(text.offset(to)) != text.offset(to) {
            // Where typing began is in the middle of a character that was typed after deleting more: it is passed.
            to.col = 0;
        }
        if indent < at.col {
            to.col = to.col.max(indent);
        }
        if key == ctrl('W') {
            to.col = to.col.max(word_before(&text, at).col);
        }
        if self.mode == Mode::Replace {
            while self.cur > to {
                let text = self.text();
                self.bring_back(&text)?;
            }
            return Ok(());
        }
        let (carets, newest) = (self.h.carets(), text.offset(at));
        let line_start = |at: Pos| if key == ctrl('W') { word_before(&text, at) } else { Pos::new(at.line, 0) };
        let from = |at: usize| if at == newest { text.offset(to) } else { text.offset(line_start(text.pos(at))) };
        // Carets come in order. Where two are in one line, each deletes back to the one before it.
        let mut passed = 0;
        let mut back = |head: usize| from(head).max(std::mem::replace(&mut passed, head))..head;
        let edits: Vec<Edit> = carets.iter().map(|sel| back(sel.head)).filter(|range| !range.is_empty()).map(Edit::delete).collect();
        let after = carets.after(&edits);
        self.change(edits)?;
        self.h.set_carets(after);
        self.cur = to;
        self.touched(to);
        self.lower_edge();
        Ok(())
    }

    /// Ctrl-T and Ctrl-D: the indentation of the line by one step. Right after `0` or `^` Ctrl-D takes that
    /// character and all of the indentation away.
    fn shift_line(&mut self, key: char, before: Option<char>) -> Res {
        let all = key == ctrl('D') && self.cur.col > 0 && matches!(before, Some('0' | '^'));
        let restore = all && before == Some('^');
        self.begin_typing();
        if all {
            let (text, at) = (self.text(), self.cur);
            if self.mode == Mode::Replace {
                self.bring_back(&text)?;
            } else {
                self.begin(&text);
                self.replace_in_line(at.line, at.col - 1..at.col, "")?;
                self.cur.col -= 1;
            }
        }
        self.insertion.typed.push(Item::Key(key));
        let (text, options, at) = (self.text(), self.h.options(), self.cur);
        // Undo comes back to where the cursor is now.
        self.begin(&text);
        let by = options.shift_width.max(1);
        let len = text.indent_len(at.line);
        let columns = indent_columns(&text.buffer().line_head(at.line), options.tab_width);
        if restore {
            self.insertion.restore = Some(columns);
        }
        let want = match key {
            _ if all => 0,
            '\x14' => (columns / by + 1) * by,
            _ => columns.saturating_sub(1) / by * by,
        };
        let mut indent = indent_text(want, options.tab_width, !options.spaces);
        let mut changed = 0;
        if at.col >= len {
            self.cur.col = at.col - len + indent.len();
        } else {
            // In the white space the cursor stays as far from the text as it is. A tab may need spaces there.
            let column = want.saturating_sub(columns - text.columns(at).0);
            let tabs = (column / options.tab_width).min(indent.matches('\t').count());
            let spaces = column - tabs * options.tab_width;
            if indent.get(tabs..).is_some_and(|rest| rest.starts_with('\t')) {
                indent.insert_str(tabs, &" ".repeat(spaces));
            }
            self.cur.col = tabs + spaces;
            changed = if spaces > 0 { tabs } else { 0 };
        }
        if text.slice(Pos::new(at.line, 0), Pos::new(at.line, len)) != indent {
            self.replace_in_line(at.line, 0..len, indent.clone())?;
            self.touched(Pos::new(at.line, changed));
        }
        // What began in the white space or right behind it begins with the line now.
        let start = &mut self.v.insertion.start;
        if start.line == at.line && start.col > 0 {
            start.col = if at.col > len { (start.col + indent.len()).saturating_sub(len) } else { 0 };
        }
        if self.mode == Mode::Replace && at.col <= len {
            // Backspace takes the new white space away.
            let more = self.cur.col.saturating_sub(at.col);
            let left = (self.insertion.replaced.len() + self.cur.col).saturating_sub(at.col);
            self.insertion.replaced.truncate(left);
            self.insertion.replaced.extend(std::iter::repeat_n(None, more));
        }
        self.insertion.indented &= self.text().is_blank(at.line);
        self.sync_out();
        Ok(())
    }

    /// The keys that move the cursor. What was typed until then is complete, unless there is nowhere to go.
    fn move_in_insert(&mut self, key: char) -> Res {
        let (text, before, wanted) = (self.text(), self.cur, self.want);
        self.want = Want::Here;
        match key {
            keys::LEFT if before.col > 0 => self.cur.col = text.before(before),
            keys::RIGHT if before.col < text.len(before.line) => self.cur.col = text.after(before),
            keys::LEFT | keys::RIGHT => {
                self.want = wanted;
                return Ok(());
            }
            keys::HOME => self.cur.col = 0,
            keys::END => {
                self.want = Want::End;
                self.cur.col = text.len(before.line);
            }
            _ => {
                self.want = wanted;
                let up_or_down = matches!(key, keys::UP | keys::DOWN);
                let gone = if up_or_down { self.lines_by(1, key == keys::DOWN) } else { self.scroll_command(&Cmd::new(key)) };
                if gone.is_err() {
                    return Ok(());
                }
            }
        }
        let to = std::mem::replace(&mut self.cur, before);
        let start = self.insertion.start;
        let dropped = to.line != before.line && self.drop_indent()?;
        self.stop_typing();
        if dropped {
            self.set_changed(start, before);
        }
        self.cur = to;
        self.sync_out();
        Ok(())
    }

    /// Ctrl-O: one command, then typing goes on.
    fn leave_once(&mut self) -> Res {
        let at_end = self.cur.col >= self.text().len(self.cur.line);
        let mode = self.mode;
        self.insertion.count = 0;
        let end_of = at_end.then_some(self.cur.line);
        self.once = Some(Once { mode, left: self.queue.len().max(1), fresh: true, end_of });
        let (want, column) = (self.want, self.text().columns(self.cur).0);
        self.leave_insert(false)?;
        // Up and down still aim for where typing was.
        if self.want == Want::Here {
            self.want = if want == Want::Here { Want::Column(column) } else { want };
        }
        Ok(())
    }

    /// Back to insert mode after the command that Ctrl-O allowed.
    pub fn go_on_inserting(&mut self) {
        if self.mode != Mode::Normal || self.op.is_some() || self.reg.is_some() || !self.typed.is_empty() {
            return;
        }
        let Some(once) = self.once.take() else { return };
        if once.fresh || self.queue.len() >= once.left {
            self.once = Some(Once { fresh: false, ..once });
            return;
        }
        let text = self.text();
        let on_last = !text.is_empty(self.cur.line) && text.after(self.cur) == text.len(self.cur.line);
        let further = match self.want {
            Want::End => true,
            Want::Column(column) => column > text.columns(self.cur).0,
            Want::Here => false,
        };
        let edge = self.cur;
        // A command to the start of the line keeps the cursor there, also in a line of one character.
        let to_start = matches!(self.last_cmd.key, '0' | '^' | keys::HOME);
        if on_last && (once.end_of == Some(self.cur.line) && !to_start || further) {
            // Up and down aim for where the command left the cursor.
            if self.want == Want::Here {
                self.want = Want::Column(text.columns(self.cur).0);
            }
            self.cur.col = text.len(self.cur.line);
        }
        // What the command changed is undone by itself, unless a register plays it.
        if !self.playing {
            self.finish_step();
        }
        self.insert(once.mode, 1);
        // Ctrl-W stops in front of the character that the cursor was put behind.
        self.insertion.start = edge;
        self.insertion.moved = true;
    }

    /// Escape. The text that was typed goes in again as often as the count says.
    pub fn leave_insert(&mut self, repeat: bool) -> Res {
        // Up and down still aim for where the cursor was behind the indentation that goes.
        let mut dropped = None;
        if self.insertion.moved {
            self.insertion.replaced.clear();
        } else {
            if repeat && self.insertion.count > 1 && !self.insertion.typed.is_empty() | self.insertion.lines {
                self.type_more()?;
            }
            self.keep_typed();
            let column = self.text().columns(self.cur).0;
            dropped = self.drop_indent()?.then_some(Want::Column(column));
            let (text, mut start, end) = (self.text(), self.insertion.start, self.cur);
            if start.col < text.len(start.line) {
                // Not in the middle of a character that was typed since.
                start = text.pos(text.buffer().clamp(text.offset(start)));
            }
            self.set_changed(start, end);
        }
        let spread = self.insertion.spread.take().filter(|_| repeat || self.once.is_some());
        let line = self.cur.line;
        let at_end = self.cur.col >= self.text().len(self.cur.line);
        if self.cur.col > 0 && (self.once.is_none() || at_end) {
            self.cur.col = self.text().before(self.cur);
        }
        self.mode = Mode::Normal;
        self.want = dropped.unwrap_or(Want::Here);
        self.settle_mark();
        self.insertion.count = 0;
        if let Some(spread) = spread.filter(|spread| spread.change || spread.first == line) {
            self.spread(spread)?;
        }
        self.sync_out();
        // All that a register plays is one step, as in the real one.
        if !self.playing {
            self.finish_step();
        }
        if repeat {
            self.once = self.insertion.after.take();
        }
        Ok(())
    }

    /// The text as often again as the count asks for.
    fn type_more(&mut self) -> Res {
        let typed = self.insertion.typed.clone();
        let (times, lines) = (std::mem::take(&mut self.insertion.count) - 1, self.insertion.lines);
        for _ in 0..times {
            if lines {
                self.sync_out();
                self.typed_key(keys::ENTER)?;
            }
            for item in &typed {
                self.type_item(item)?;
            }
        }
        self.insertion.typed = typed;
        Ok(())
    }

    fn type_item(&mut self, item: &Item) -> Res {
        if let Item::Text { back, text, behind } = item {
            return self.type_text(*back, text, *behind);
        }
        // What was typed holds no end of a repeat.
        let Item::Key(key) = item else { return Ok(()) };
        self.insert_key(*key)
    }

    /// A new line where nothing was typed loses the indentation it got. Returns whether it did.
    fn drop_indent(&mut self) -> Res<bool> {
        let text = self.text();
        let line = self.cur.line;
        if !std::mem::take(&mut self.insertion.indented) || text.is_empty(line) || !text.is_blank(line) {
            return Ok(false);
        }
        self.replace_in_line(line, 0..text.len(line), "")?;
        self.cur.col = 0;
        self.touched(self.cur);
        Ok(true)
    }
}

/// Where the word in front of a caret starts, but no further than its line.
fn word_before(text: &Text, at: Pos) -> Pos {
    let mut walk = Walk::new(text, Pos::new(at.line, text.before(at)), false);
    while walk.at.col > 0 && walk.class() == BLANK {
        walk.at.col = text.before(walk.at);
    }
    walk.onto_line_start();
    walk.at
}

/// What makes the text after typing out of the one before, around the caret.
fn difference(before: &notebrace_text::Buffer, at: usize, after: &notebrace_text::Buffer, caret: usize) -> Option<Item> {
    let start = before.line_start(before.line_of(at));
    if caret < start {
        return None;
    }
    let (old, new) = (before.slice_cow(start..at), after.slice_cow(start..caret));
    let same: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    let behind = (after.len() - caret).saturating_sub(before.len() - at);
    let text = after.slice(start + same..caret + behind);
    // Never more than the text, wherever the text in front changed.
    Some(Item::Text { back: old.get(same..).unwrap_or_default().chars().count(), behind: behind.min(text.len()), text })
}

/// Text put behind the block in one of its lines.
fn append_to(start: usize, cut: &crate::block::Piece, typed: &str, block: &Block) -> Edit {
    let at = start + cut.end_byte();
    if cut.short {
        let fill = if block.to_end { 0 } else { block.last + 1 - cut.end.min(block.last + 1) };
        return Edit::insert(at, format!("{:fill$}{typed}", ""));
    }
    if cut.after > 0 {
        // The edge of the block is inside of a tab.
        let before = cut.last_width.max(cut.first_width).saturating_sub(cut.after);
        return Edit::replace(at - 1..at, format!("{:before$}{typed}{:2$}", "", "", cut.after));
    }
    Edit::insert(at, typed)
}

/// Text put into a tab, which spaces stand for on both sides of it.
fn split_tab(text: &Text, line: usize, at: usize, before: usize, width: usize, typed: &str) -> Edit {
    let start = text.start(line) + at;
    if text.char(Pos::new(line, at)) == Some('\t') {
        return Edit::replace(start..start + 1, format!("{:before$}{typed}{:2$}", "", "", width - before));
    }
    Edit::insert(start, format!("{:before$}{typed}", ""))
}
