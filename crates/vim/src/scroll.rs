//! Scrolling, folds and windows.

use serde_json::{Value, json};

use crate::ed::{Ed, Fail, Res};
use crate::host::Place;
use crate::keys;
use crate::normal::Cmd;
use crate::text::Pos;

impl Ed<'_> {
    pub fn scroll_command(&mut self, cmd: &Cmd) -> Res {
        match cmd.key {
            '\x04' | '\x15' => self.half_pages(cmd.count, cmd.key == '\x04'),
            '\x06' | keys::PAGE_DOWN => self.pages(cmd.times(), true),
            '\x02' | keys::PAGE_UP => self.pages(cmd.times(), false),
            _ => Err(Fail::Beep),
        }
    }

    /// Ctrl-D and Ctrl-U: half a window, or as many lines as the last count said.
    fn half_pages(&mut self, count: usize, down: bool) -> Res {
        let last = self.text().last();
        let (shown, height) = (self.h.shown(), self.h.height().max(1));
        if count > 0 {
            self.half = Some(count);
        }
        if self.cur.line == if down { last } else { 0 } {
            let (text, at) = (self.text(), self.cur);
            self.onto_line(&text, at.line);
            return if self.cur == at {
                Err(Fail::Beep)
            } else {
                self.onto_first_char();
                Ok(())
            };
        }
        let lines = self.half.unwrap_or(height / 2).clamp(1, height);
        let top =
            if down { (shown.start + lines).min((last + 1).saturating_sub(height).max(shown.start)) } else { shown.start.saturating_sub(lines) };
        self.cur.line = if down { (self.cur.line + lines).min(last) } else { self.cur.line.saturating_sub(lines) };
        self.h.scroll_to(top, Place::Top);
        self.onto_first_char();
        Ok(())
    }

    /// Ctrl-F and Ctrl-B.
    fn pages(&mut self, count: usize, down: bool) -> Res {
        let last = self.text().last();
        let (shown, height) = (self.h.shown(), self.h.height().max(1));
        // Two lines stay in view, but not at the end of the text.
        let overlap = if down { if shown.end > last { 0 } else { 2 } } else { (last - shown.start.min(last)).min(2) };
        let step = height.saturating_sub(overlap).max(1) * count;
        if if down { shown.start >= last } else { shown.start == 0 } {
            return Err(Fail::Beep);
        }
        let top = if down { (shown.start + step).min(last) } else { shown.start.saturating_sub(step) };
        self.h.scroll_to(top, Place::Top);
        self.cur.line = if down { top } else { (top + height - 1).min(last) };
        self.onto_first_char();
        Ok(())
    }

    /// `z` and another key: where the line of the cursor is in the window, and folds.
    pub fn z_command(&mut self, cmd: &Cmd) -> Res {
        let place = match cmd.sub {
            't' => Place::Top,
            'z' => Place::Middle,
            'b' => Place::Bottom,
            'a' => return self.run("fold.toggleLine", json!({ "line": self.h.folded(self.cur.line).start })),
            'o' => return self.run("fold.unfold", json!({})),
            'c' => return self.run("fold.fold", json!({})),
            'R' => return self.run("fold.unfoldAll", json!({})),
            'M' => return self.run("fold.all", json!({})),
            _ => return Err(Fail::Beep),
        };
        if cmd.count > 0 && cmd.count - 1 != self.cur.line {
            self.leave_mark();
            let text = self.text();
            self.cur = text.clamp(Pos::new(cmd.count - 1, self.cur.col), self.past_end());
        }
        self.h.scroll_to(self.cur.line, place);
        Ok(())
    }

    /// Ctrl-W and another key.
    pub fn window_command(&mut self, cmd: &Cmd) -> Res {
        if matches!(cmd.sub, 's' | 'v' | 'c') && self.mode.is_visual() {
            // A new pane, or one less, ends selecting.
            self.leave_visual();
        }
        let (command, args): (&str, Value) = match cmd.sub {
            'w' if cmd.count > 0 => ("pane.focus", json!({ "index": cmd.count - 1 })),
            'w' | 'l' | 'j' => ("pane.focusNext", json!({ "forward": true })),
            'h' | 'k' => ("pane.focusNext", json!({ "forward": false })),
            's' | 'v' => ("tab.secondView", json!({})),
            'c' => ("pane.close", json!({})),
            _ => return Err(Fail::Beep),
        };
        self.run(command, args)
    }
}
