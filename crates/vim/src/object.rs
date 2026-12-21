//! Text objects: a word, a paragraph, what is in brackets.

use crate::Mode;
use crate::ed::{Ed, Fail, Res, Want};
use crate::motion::starts_part;
use crate::normal::Cmd;
use crate::pairs;
use crate::text::{BLANK, Pos, Step, Text};
use crate::walk::Walk;

/// What an object covers: from the start to the end, which belongs to it when it is inclusive.
struct Object {
    start: Pos,
    end: Pos,
    inclusive: bool,
    lines: bool,
    /// In visual mode the kind that is selected stays as it is, such as whole lines.
    keep: bool,
}

impl Object {
    fn new(start: Pos, end: Pos, inclusive: bool) -> Option<Self> {
        Some(Self { start, end, inclusive, lines: false, keep: false })
    }
}

/// Where an object is looked for.
struct Place<'a> {
    text: &'a Text,
    cur: Pos,
    /// The other end of what is selected, when that is more than the cursor.
    anchor: Option<Pos>,
    visual: bool,
    /// `a` and not `i`: with the signs or the white space around it.
    all: bool,
    count: usize,
}

/// Where the cursor is, and the other end of what is selected, when there are not as many words or
/// paragraphs as the count says.
#[derive(Default)]
struct Left {
    cur: Pos,
    anchor: Option<Pos>,
}

impl Ed<'_> {
    pub fn text_object(&mut self, cmd: &Cmd) -> Res {
        let text = self.text();
        let visual = self.mode.is_visual();
        let anchor = (visual && self.anchor != self.cur).then_some(self.anchor);
        let place = Place { text: &text, cur: self.cur, anchor, visual, all: cmd.key == 'a', count: cmd.times() };
        let one_line = visual && self.mode == Mode::VisualLine;
        let mut left = Left { cur: self.cur, anchor: None };
        let found = match cmd.sub {
            'w' | 'W' => place.words(cmd.sub == 'W', &mut left),
            'p' => place.paragraphs(one_line, &mut left),
            '(' | ')' | 'b' => place.brackets('(', ')'),
            '{' | '}' | 'B' => place.brackets('{', '}'),
            '[' | ']' => place.brackets('[', ']'),
            '<' | '>' => place.brackets('<', '>'),
            't' => place.tags(),
            '"' | '\'' | '`' => place.quotes(cmd.sub),
            _ => None,
        };
        if matches!(cmd.sub, 'b' | 'B' | '(' | ')' | '{' | '}' | '[' | ']' | '<' | '>' | 't') && anchor.is_none() {
            self.leave_mark();
        }
        self.start_want = None;
        let Some(object) = found else {
            // Where there are not as many words, the cursor went over all there are.
            self.want = Want::Here;
            (self.cur, self.anchor) = (left.cur, left.anchor.filter(|_| visual).unwrap_or(self.anchor));
            return Err(Fail::Beep);
        };
        self.want = Want::Here;
        self.cur = object.end;
        if visual {
            // In the same line the column stays as it was.
            let same = object.lines && object.start.line == self.anchor.line;
            self.anchor = if same { self.anchor } else { object.start };
            if object.lines {
                self.mode = if object.keep { self.mode } else { Mode::VisualLine };
            } else if self.mode == Mode::VisualLine || (!object.keep && self.mode != Mode::Visual) {
                self.mode = Mode::Visual;
            }
        } else {
            // An operator waits for it.
            self.v.op.iter_mut().for_each(|waiting| waiting.start = object.start);
            self.moved.lines = object.lines;
            self.moved.inclusive = object.inclusive;
            self.moved.exact = cmd.sub == 't';
        }
        Ok(())
    }
}

impl Place<'_> {
    fn words(&self, big: bool, left: &mut Left) -> Option<Object> {
        let mut walk = Walk::new(self.text, self.cur, big);
        let found = self.walk_words(&mut walk, &mut left.anchor);
        left.cur = walk.at;
        found
    }

    fn walk_words(&self, walk: &mut Walk, anchor: &mut Option<Pos>) -> Option<Object> {
        let (text, big) = (self.text, walk.big);
        let mut start = self.anchor.unwrap_or(self.cur);
        let (mut count, mut inclusive, mut white) = (self.count, true, false);
        if self.anchor.is_none() {
            walk.onto_line_start();
            start = walk.at;
            if (walk.class() == BLANK) == self.all {
                if !walk.word_end(1, true, true) {
                    return None;
                }
            } else {
                walk.word(1, true);
                if walk.at.col == 0 {
                    text.prev_char(&mut walk.at);
                } else {
                    walk.at.col = text.before(walk.at);
                }
                white = self.all;
            }
            *anchor = Some(start);
            count -= 1;
        }
        for left in (0..count).rev() {
            inclusive = true;
            if self.visual && walk.at < start {
                if text.prev_char(&mut walk.at) == Step::Over {
                    return None;
                }
                if self.all == (walk.class() != BLANK) {
                    if !walk.word_end_back() {
                        return None;
                    }
                    text.next_char(&mut walk.at);
                } else if !walk.word_back(1, true) {
                    return None;
                }
                continue;
            }
            if text.next_char(&mut walk.at) == Step::Over {
                return None;
            }
            if self.all == (walk.class() == BLANK) {
                if !walk.word_end(1, true, true) {
                    return None;
                }
            } else {
                if !walk.word(1, true) && left > 0 {
                    return None;
                }
                // Behind the line break the end is the start of the line, which does not belong to it.
                if walk.at.col == 0 {
                    inclusive = false;
                } else {
                    walk.at.col = text.before(walk.at);
                }
            }
        }
        if white && (walk.class() != BLANK || (walk.at.col == 0 && !inclusive)) && start.col > 0 {
            // No white space behind it: the one in front goes with it, but not the indentation.
            let mut before = Walk::new(text, Pos::new(start.line, text.before(start)), big);
            before.onto_line_start();
            if before.class() == BLANK && before.at.col > 0 {
                start = before.at;
            }
        }
        Object::new(start, walk.at, inclusive).map(|object| Object { keep: true, ..object })
    }

    fn paragraphs(&self, lines: bool, left: &mut Left) -> Option<Object> {
        let text = self.text;
        let white = |line: usize| text.is_blank(line);
        let part = |line: usize| starts_part(text, line);
        let last = text.last();
        let object =
            |start: usize, end: usize| Some(Object { start: Pos::new(start, 0), end: Pos::new(end, 0), inclusive: false, lines: true, keep: false });
        if let Some(anchor) = self.anchor.filter(|anchor| anchor.line != self.cur.line) {
            return self.more_paragraphs(anchor, left);
        }
        let mut start = self.cur.line;
        let in_white = white(start);
        while start > 0 && if in_white { white(start - 1) } else { !white(start - 1) && !part(start) } {
            start -= 1;
        }
        // The line after the last one that is taken.
        let mut end = start;
        while end <= last && white(end) {
            end += 1;
        }
        let mut count = self.count - usize::from(!self.all && in_white);
        while count > 0 {
            count -= 1;
            if end > last {
                return None;
            }
            let white_next = white(end);
            if self.all || !white_next {
                end += 1;
                while end <= last && !white(end) && !part(end) {
                    end += 1;
                }
            }
            if count == 0 && in_white && self.all {
                break;
            }
            if self.all || white_next {
                while end <= last && white(end) {
                    end += 1;
                }
            }
        }
        if !in_white && end > 0 && !white(end - 1) && self.all {
            while start > 0 && white(start - 1) {
                start -= 1;
            }
        }
        // A paragraph that would start where the selected line is counts as selected already.
        if lines && start == self.cur.line {
            let anchor = self.anchor.unwrap_or(self.cur);
            return self.more_paragraphs(anchor, left);
        }
        object(start, end.max(1) - 1)
    }

    fn more_paragraphs(&self, anchor: Pos, left: &mut Left) -> Option<Object> {
        let text = self.text;
        let back = self.cur.line < anchor.line;
        let edge = if back { 0 } else { text.last() };
        let step = |line: usize| if back { line - 1 } else { line + 1 };
        let mut line = self.cur.line;
        for _ in 0..self.count {
            if line == edge {
                left.cur = Pos::new(line, 0);
                return None;
            }
            let mut before = None;
            for _ in 0..2 {
                line = step(line);
                let white = text.is_blank(line);
                if before == Some(white) {
                    line = if back { line + 1 } else { line - 1 };
                    break;
                }
                while line != edge {
                    let next = step(line);
                    if white != text.is_blank(next) || (!white && starts_part(text, if back { line } else { next })) {
                        break;
                    }
                    line = next;
                }
                if !self.all || line == edge {
                    break;
                }
                before = Some(white);
            }
        }
        Some(Object { start: anchor, end: Pos::new(line, 0), inclusive: false, lines: true, keep: true })
    }

    /// Whether there is only white space in front of `at`, and this is white space too.
    fn in_indent(&self, at: Pos, beyond: usize) -> bool {
        self.text.indent_len(at.line) >= at.col + beyond
    }

    fn brackets(&self, open: char, close: char) -> Option<Object> {
        let text = self.text;
        let mut at = self.cur;
        let (mut first, mut last) = (self.cur, self.cur);
        match self.anchor {
            Some(anchor) if anchor < self.cur => (first, at) = (anchor, anchor),
            Some(anchor) => last = anchor,
            None => {
                while open == '{' && self.in_indent(at, 1) && text.next(&mut at) == Step::Char {}
                if text.char(at) == Some(open) {
                    at.col += 1;
                }
            }
        }
        let around = |at: Pos, forward: bool| pairs::around(text, at, open, close, forward, false);
        // Outside of all brackets the next ones are meant.
        let inside = around(at, false).is_some();
        for _ in 0..self.count {
            at = if inside { around(at, false) } else { pairs::around(text, at, close, open, true, false) }?;
        }
        let mut start = at;
        // From the opening bracket on, brackets in quotes do not count.
        let mut end = pairs::around(text, start, open, close, true, true)?;
        if self.all {
            return Object::new(start, end, true);
        }
        let mut whole;
        loop {
            text.next_char(&mut start);
            whole = end.col == 0;
            text.prev_char(&mut end);
            while open == '{' && self.in_indent(end, 1) {
                whole = true;
                if text.prev_char(&mut end) != Step::Char {
                    break;
                }
            }
            if !self.visual || start < first || last < end || start == end {
                break;
            }
            // Nothing more than what is selected: the next pair around it.
            at = first;
            text.prev_char(&mut at);
            start = around(at, false)?;
            end = around(start, true)?;
        }
        if self.visual {
            // Between brackets with nothing in them there is nothing to select.
            if start > end {
                return None;
            }
            if whole && text.char(end).is_some() {
                text.next(&mut end);
            }
            return Object::new(start, end, true);
        }
        if whole {
            text.next_char(&mut end);
            return Object::new(start, end, false);
        }
        if start <= end { Object::new(start, end, true) } else { Object::new(start, start, false) }
    }

    fn quotes(&self, quote: char) -> Option<Object> {
        let text = self.text;
        if self.anchor.is_some_and(|anchor| anchor.line != self.cur.line) {
            return None;
        }
        let line = text.line(self.cur.line);
        let line = Quoted { line: line.as_bytes(), quote: quote as u8 };
        let (from, some) = (self.cur.col, self.anchor.is_some());
        let anchor = self.anchor.map_or(from, |anchor| anchor.col);
        // The cursor is at the start of what is selected.
        let back = anchor > from;
        let (low, high) = (from.min(anchor), from.max(anchor));
        let inside = some && low > 0 && line.is_quote(low - 1) && high < line.line.len() && line.is_quote(high + 1);
        let (mut start, mut end);
        if back && line.is_quote(from) {
            // On an opening quote, it seems: what is in front of it, or else on a closing one.
            end = line.before(from, false)?;
            start = match line.before(end, true) {
                Some(start) => start,
                None => std::mem::replace(&mut end, from),
            };
        } else if some && line.is_quote(from) {
            // On a closing quote, it seems: what comes next, or else on an opening one.
            start = line.after(from + 1, false)?;
            end = match line.after(start + 1, true) {
                Some(end) => end,
                None => std::mem::replace(&mut start, from),
            };
        } else if some || line.is_quote(from) {
            let near = match some {
                false => from,
                true if back => line.before(from, false)?,
                true => line.after(from, false)?,
            };
            // Which quotes open and which close shows from the start of the line.
            (start, end) = (0, 0);
            while end <= near {
                start = line.after(end, false).filter(|col| *col <= near)?;
                end = line.after(start + 1, true)? + 1;
            }
            end -= 1;
        } else {
            start = line.before(from, true).or_else(|| line.after(0, false))?;
            end = line.after(start + 1, true)?;
        }
        if self.all {
            if line.is_blank(end + 1) {
                while line.is_blank(end + 1) {
                    end += 1;
                }
            } else {
                while start > 0 && line.is_blank(start - 1) {
                    start -= 1;
                }
            }
        }
        let with_quotes = self.all || self.count > 1 || inside;
        start += usize::from(!with_quotes);
        let pos = |col: usize| Pos::new(self.cur.line, col);
        if !self.visual {
            // Where the closing quote ends the line, the object ends with it.
            let last = with_quotes && end + 1 >= line.line.len();
            return Object::new(pos(start), pos(end + usize::from(with_quotes && !last)), last);
        }
        let last = if with_quotes { end } else { text.before(pos(end)) };
        // What is selected stays so, unless it was inside of the quotes or had nothing to do with them.
        let quoted = (low..=high).any(|col| line.is_quote(col));
        let free = if back { !line.is_quote(high + 1) } else { low == 0 || !line.is_quote(low - 1) };
        let grows = !some || !quoted && (inside || free);
        let (anchor, cur) = match (back, grows) {
            (true, true) => (last, start),
            (true, false) => (anchor, start),
            (false, true) => (start, last),
            (false, false) => (anchor, last),
        };
        Object::new(pos(anchor), pos(cur), true).map(|object| Object { keep: true, ..object })
    }

    fn tags(&self) -> Option<Object> {
        let text = self.text;
        let tags = Tags::around(text, self.cur);
        let (mut at, mut first, mut last) = (self.cur, self.cur, self.cur);
        if !self.visual {
            text.prev_char(&mut last);
        }
        match self.anchor {
            Some(anchor) if anchor < self.cur => (first, at) = (anchor, anchor),
            Some(anchor) => last = anchor,
            None => {
                while self.in_indent(at, 1) && text.next(&mut at) == Step::Char {}
                match in_tag(text, at) {
                    Some((true, lt)) => {
                        at = lt;
                        text.prev(&mut at);
                        last = at;
                    }
                    Some((false, gt)) => at = gt,
                    None => {}
                }
            }
        }
        let (mut all, mut count, mut from) = (self.all, self.count, text.offset(at));
        loop {
            let mut open = None;
            for _ in 0..count {
                let tag = tags.open_before(from)?;
                from = tag.start;
                open = Some(tag);
            }
            let open = open?;
            let Some(close) = tags.close_of(open).filter(|close| close.start >= text.offset(last)) else {
                count = 1;
                continue;
            };
            if all {
                return Object::new(text.pos(open.start), text.pos(close.end - 1), true);
            }
            let start = text.pos(tags.after_gt(open.start)?);
            let mut end = text.pos(close.start);
            let mut inclusive = true;
            if !self.visual && end.col == 0 {
                inclusive = false;
            } else {
                text.prev(&mut end);
            }
            if self.visual && start == first && end == last {
                (all, count, from) = (true, self.count, text.offset(first));
                continue;
            }
            if end < start {
                return Object::new(start, start, false);
            }
            return Object::new(start, end, inclusive);
        }
    }
}

/// A line with quotes.
struct Quoted<'a> {
    line: &'a [u8],
    quote: u8,
}

impl Quoted<'_> {
    fn is_quote(&self, col: usize) -> bool {
        self.line.get(col) == Some(&self.quote)
    }

    fn is_blank(&self, col: usize) -> bool {
        matches!(self.line.get(col), Some(b' ' | b'\t'))
    }

    /// The next quote from `col` on. A backslash hides the character after it, when that counts.
    fn after(&self, mut col: usize, escapes: bool) -> Option<usize> {
        while col < self.line.len() {
            if escapes && self.line.get(col) == Some(&b'\\') {
                col += 1;
            } else if self.is_quote(col) {
                return Some(col);
            }
            col += 1;
        }
        None
    }

    /// The last quote before `col`.
    fn before(&self, mut col: usize, escapes: bool) -> Option<usize> {
        while col > 0 {
            col -= 1;
            let slashes = self.line.iter().take(col).rev().take_while(|b| **b == b'\\').count();
            if escapes && slashes % 2 == 1 {
                col -= slashes;
            } else if self.is_quote(col) {
                return Some(col);
            }
        }
        None
    }
}

/// Whether the cursor is in a tag, as its line shows: a `<` under or in front of it with no `>` between. Then for an
/// end, with a `/` after the `<`, where the `<` is; for another tag, which a `>` with no `/` in front closes in this or
/// a later line, where that `>` is.
fn in_tag(text: &Text, at: Pos) -> Option<(bool, Pos)> {
    let line = text.line(at.line);
    let mut col = at.col;
    while !line.get(col..).is_some_and(|rest| rest.starts_with('<')) {
        col = line.get(..col)?.char_indices().next_back()?.0;
        if line.get(col..).is_some_and(|rest| rest.starts_with('>')) {
            return None;
        }
    }
    let lt = Pos::new(at.line, col);
    let from = text.offset(lt) + 1;
    let rest = text.buffer().slice_cow(from..(from + Tags::REACH).min(text.buffer().len()));
    if rest.starts_with('/') {
        return Some((true, lt));
    }
    let gt = rest.find('>').filter(|gt| !rest.get(..*gt).is_some_and(|inside| inside.ends_with('/')))?;
    Some((false, text.pos(from + gt)))
}

/// A tag: where it begins and ends, and whether it is an end.
#[derive(Clone, Copy, Debug)]
struct Tag {
    start: usize,
    end: usize,
    closes: bool,
}

/// The tags around the cursor.
struct Tags {
    /// The text they are in, from the start of a line, and where it begins.
    part: String,
    from: usize,
    /// Tags of any name, as a search back for them finds them.
    any: Vec<Tag>,
}

impl Tags {
    /// How far around the cursor tags are looked for.
    const REACH: usize = 1 << 20;

    fn around(text: &Text, at: Pos) -> Self {
        let at = text.offset(at);
        let b = text.buffer();
        let from = text.start(text.pos(at.saturating_sub(Self::REACH)).line);
        let part = b.slice_cow(from..(at + Self::REACH).min(b.len())).into_owned();
        let any = scan(&part, from, any_tag);
        Self { part, from, any }
    }

    /// The tag in front that is still open.
    fn open_before(&self, offset: usize) -> Option<Tag> {
        let mut depth = 0usize;
        self.any
            .iter()
            .rev()
            .filter(|tag| tag.start < offset)
            .find(|tag| {
                match (tag.closes, depth) {
                    (true, _) => depth += 1,
                    (false, 0) => return true,
                    (false, _) => depth -= 1,
                }
                false
            })
            .copied()
    }

    /// Behind the first `>` after a tag begins that is not between quotes, of either kind.
    fn after_gt(&self, start: usize) -> Option<usize> {
        let mut quoted = false;
        let (gt, _) = self.part.get(start - self.from..)?.char_indices().find(|(_, c)| {
            quoted ^= matches!(c, '"' | '\'');
            *c == '>' && !quoted
        })?;
        Some(start + gt + 1)
    }

    /// The end of a tag, searched for forward among those of its name, in whatever case.
    fn close_of(&self, open: Tag) -> Option<Tag> {
        let name: String = self.part.get(open.start - self.from + 1..)?.chars().take_while(|c| !matches!(c, ' ' | '\t' | '\n' | '>')).collect();
        let mut depth = 0usize;
        scan(&self.part, self.from, |rest| named_tag(rest, &name)).into_iter().filter(|tag| tag.start > open.start + 1).find(|tag| {
            match (tag.closes, depth) {
                (false, _) => depth += 1,
                (true, 0) => return true,
                (true, _) => depth -= 1,
            }
            false
        })
    }
}

/// Where a pattern of tags matches, as a search for a pair finds it: at every `<`, also inside a match before.
fn scan(part: &str, from: usize, pattern: impl Fn(&str) -> Option<(usize, bool)>) -> Vec<Tag> {
    let starts = part.match_indices('<').map(|(start, _)| start);
    starts
        .filter_map(|start| part.get(start..).and_then(&pattern).map(|(len, closes)| Tag { start: from + start, end: from + start + len, closes }))
        .collect()
}

/// A tag of any name at the start: `<[^ \t>/!]\+\%(\_s\_[^>]\{-}[^/]>\|$\|\_s\=>\)` or `</[^>]*>`. Gives its length
/// and whether it is an end.
fn any_tag(rest: &str) -> Option<(usize, bool)> {
    let after = rest.strip_prefix('<')?;
    if let Some(inside) = after.strip_prefix('/') {
        let len = inside.find(['>', '\n'])?;
        return inside.get(len..)?.starts_with('>').then_some((len + 3, true));
    }
    let name = after.find([' ', '\t', '>', '/', '!', '\n']).unwrap_or(after.len());
    let tail = after.get(name..).filter(|_| name > 0)?;
    Some((1 + name + after_name(tail, false)?, false))
}

/// A tag of this name at the start, in any case: `<name\>\%(\_s\_[^>]\{-}\_[^/]>\|\_s\?>\)` or `</name>`.
fn named_tag(rest: &str, name: &str) -> Option<(usize, bool)> {
    let after = rest.strip_prefix('<')?;
    let (closes, after) = after.strip_prefix('/').map_or((false, after), |after| (true, after));
    let mut len = 0;
    for want in name.chars() {
        let got = after.get(len..)?.chars().next().filter(|got| got.to_lowercase().eq(want.to_lowercase()))?;
        len += got.len_utf8();
    }
    let tail = after.get(len..)?;
    if closes {
        return tail.starts_with('>').then_some((len + 3, true));
    }
    // The name ends a word.
    name.chars().next_back().filter(|c| c.is_alphanumeric() || *c == '_')?;
    Some((1 + len + after_name(tail, true)?, false))
}

/// What may follow the name of a tag that is no end: white space, any text and a `>` with no `/` in front, where a line
/// break may stand only for a tag of a given name; for a tag of any name the end of a line; or a `>` after one white
/// space at most. Gives its length.
fn after_name(tail: &str, named: bool) -> Option<usize> {
    let white = |c: char| matches!(c, ' ' | '\t' | '\n');
    if tail.starts_with(white) {
        let mut at = 1;
        while let Some(c) = tail.get(at..).and_then(|rest| rest.chars().next()) {
            let next = at + c.len_utf8();
            if c != '/' && (named || c != '\n') && tail.get(next..).is_some_and(|rest| rest.starts_with('>')) {
                return Some(next + 1);
            }
            if c == '>' {
                break;
            }
            at = next;
        }
    }
    if !named && (tail.is_empty() || tail.starts_with('\n')) {
        return Some(0);
    }
    let gt = tail.strip_prefix(white).unwrap_or(tail);
    gt.starts_with('>').then(|| tail.len() - gt.len() + 1)
}
