//! How far every line goes in. What begins a statement is put where the brackets around it say. A line
//! that goes on with a statement keeps its distance to the line the statement began in.

use std::collections::HashSet;

use super::super::scan::{self, Condition, Kind};
use super::super::{Code, Votes};
use super::{Line, View};

/// Where a line goes.
pub(super) struct Column {
    pub new: usize,
    /// The line it keeps its distance to, and the new column of that one.
    pub follows: Option<usize>,
    pub base: usize,
}

/// A line whose place is known.
#[derive(Clone, Copy, PartialEq)]
struct Base {
    line: usize,
    old: usize,
    new: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Head {
    If,
    Do,
    Other,
}

#[derive(Clone, Copy, PartialEq)]
enum Inside {
    Code,
    /// `case` and `default` have their own column.
    Switch,
    /// Things with commas between them.
    List,
}

/// An open bracket, and how far the statements in it have come.
#[derive(Clone)]
struct Block {
    brace: bool,
    /// Something follows the bracket in its line: the lines in it are lined up with that.
    inline: bool,
    inside: Inside,
    /// The line that the bracket and all in it belongs to.
    line: Base,
    /// The column of the statements.
    inner: usize,
    /// The statement that has begun.
    statement: Option<Base>,
    first: usize,
    /// The statement before it.
    last: Option<Base>,
    /// `if (a)`, `for (b)` and others whose statement is not complete, each with the line it began in.
    heads: Vec<(Head, Base)>,
    /// The last one waits for its statement.
    waiting: bool,
    /// A `#` line came while it waited.
    unsure: bool,
    /// The last thing was a `}`, which can be the end of the statement.
    closed: bool,
    /// The piece that ends `if (a)`, and the one that ends `case a:`.
    head_end: Option<(usize, Head)>,
    label_end: Option<(usize, usize)>,
    /// The column of the last `case` as it was.
    case: usize,
}

pub(super) fn columns(view: &View) -> Vec<Column> {
    if view.frozen {
        return view.lines.iter().map(|l| Column { new: l.old, follows: None, base: 0 }).collect();
    }
    let begin = Base { line: 0, old: 0, new: 0 };
    let file = Block::new(true, begin, 0);
    let mut state = State { view, habits: Habits::of(view), blocks: vec![file], line_before: begin, saved: Vec::new() };
    let (next_code, before_directive) = (next_code(view), before_directive(view));
    let mut out = Vec::with_capacity(view.lines.len());
    for (n, line) in view.lines.iter().enumerate() {
        let next = next_code.get(n).copied().flatten().and_then(|n| view.lines.get(n));
        let lead = view.lead(line);
        let column = match lead {
            Some(lead) => state.place(line, lead),
            None if before_directive.contains(&n) => Column { new: line.old, follows: Some(n), base: 0 },
            None => state.place_comment(line, next),
        };
        let base = Base { line: n, old: line.old, new: column.new };
        out.push(column);
        if lead.is_some() {
            state.line_before = base;
        }
        for i in line.first..line.last {
            match view.kind(i) {
                Some(Kind::Comment) => {}
                Some(Kind::Directive) => state.directive(i),
                _ => state.take(i, base),
            }
        }
    }
    out
}

/// For every line the next one with code, or itself.
fn next_code(view: &View) -> Vec<Option<usize>> {
    let mut next = None;
    let mut out: Vec<_> = (0..view.lines.len())
        .rev()
        .map(|n| {
            if view.lines.get(n).is_some_and(|l| view.lead(l).is_some()) {
                next = Some(n);
            }
            next
        })
        .collect();
    out.reverse();
    out
}

/// The lines with comments right above a directive in C. They belong to it and stay where they are.
fn before_directive(view: &View) -> HashSet<usize> {
    let mut out = HashSet::new();
    let mut above = false;
    for (n, line) in view.lines.iter().enumerate().rev() {
        let directive = view.kind(line.first) == Some(Kind::Directive);
        above = view.lead(line).is_none() && (directive || above);
        if above && !directive && view.code != Code::CSharp {
            out.insert(n);
        }
    }
    out
}

/// What styles do not agree on is done as the file does it in most places.
struct Habits {
    /// `case` goes in from `switch`.
    case_in: bool,
    /// `{` goes in from the `if` before it.
    brace_in: bool,
    /// The `{` of a `namespace` whose lines go in.
    spaces_in: HashSet<usize>,
    /// How far `public:` goes in, and whether what follows it goes in further.
    access: usize,
    access_deep: bool,
}

/// A `{` whose `}` has not come, the column of its line, and which of the lines in it go in from there.
struct Opened<'t> {
    at: usize,
    column: usize,
    kind: &'t str,
    lines: Votes,
}

impl Habits {
    fn of(view: &View) -> Self {
        let (mut case, mut brace, mut deep) = (Votes::default(), Votes::default(), Votes::default());
        let mut spaces_in = HashSet::new();
        let mut access = vec![0usize; view.unit + 1];
        let mut open: Vec<Opened> = Vec::new();
        // Where every line begins at the very left, nobody has thought about it.
        let laid = view.lines.iter().any(|l| l.old > 0);
        for (n, line) in view.lines.iter().enumerate() {
            let Some(lead) = view.lead(line) else { continue };
            let word = view.word(lead);
            let around = open.last().map_or(0, |o| o.column);
            let begins = matches!(view.word_before(lead), "{" | "}" | ";");
            if let Some(opened) = open.last_mut().filter(|_| word != "}" && begins && laid) {
                opened.lines.add(line.old > around);
                if opened.kind == "switch" && word == "case" {
                    case.add(line.old > around);
                }
            }
            if word == "{" && view.word_before(lead) == ")" && n > 0 {
                let head = view.before(lead).and_then(|i| view.pair(i)).and_then(|i| view.before(i));
                if head.is_some_and(|i| is_head(view.code, view.word(i))) {
                    let before = head.and_then(|i| view.lines.get(view.line_of(i))).map_or(0, |l| l.old);
                    brace.add(line.old > before);
                }
            }
            if view.is_access(lead).is_some() {
                let far = line.old.saturating_sub(around).min(view.unit);
                access.get_mut(far).into_iter().for_each(|count| *count += 1);
                if let Some(next) = view.lines.get(n + 1).filter(|l| view.lead(l).is_some()) {
                    deep.add(next.old > line.old && far == view.unit);
                }
            }
            for i in line.first..line.last {
                match view.word(i) {
                    "{" if view.is_code(i) => open.push(Opened { at: i, column: line.old, kind: view.block_kind(i), lines: Votes::default() }),
                    "}" if view.is_code(i) => {
                        let opened = open.pop().filter(|o| o.kind == "namespace" && o.lines.result(matches!(view.code, Code::CSharp | Code::QSharp)));
                        spaces_in.extend(opened.map(|o| o.at));
                    }
                    _ => {}
                }
            }
        }
        let most = access.iter().enumerate().rev().max_by_key(|(_, count)| **count).map_or(0, |(far, _)| far);
        Self {
            case_in: case.result(matches!(view.code, Code::Java | Code::CSharp)),
            brace_in: brace.result(false),
            spaces_in,
            access: if access.iter().all(|c| *c == 0) { 0 } else { most },
            access_deep: deep.result(false),
        }
    }
}

fn is_head(code: Code, word: &str) -> bool {
    match code {
        Code::C | Code::Cpp | Code::Java => matches!(word, "if" | "for" | "while" | "switch"),
        Code::CSharp => matches!(word, "if" | "for" | "while" | "switch" | "foreach" | "using" | "lock" | "fixed"),
        _ => false,
    }
}

impl View<'_> {
    /// The line the piece `i` is in.
    fn line_of(&self, i: usize) -> usize {
        self.lines.partition_point(|l| l.first <= i).saturating_sub(1)
    }

    /// `public:` and the like in C++: the place of the colon.
    fn is_access(&self, i: usize) -> Option<usize> {
        if self.code != Code::Cpp || !matches!(self.word(i), "public" | "protected" | "private" | "signals" | "Q_SIGNALS") {
            return None;
        }
        let next = self.next(i);
        let colon = if self.kind(next) == Some(Kind::Word) { self.next(next) } else { next };
        (self.word(colon) == ":").then_some(colon)
    }

    /// Whether a `{` begins a `switch`, a `namespace`, a list, or none of them.
    fn block_kind(&self, i: usize) -> &'static str {
        let Some(before) = self.before(i) else { return "" };
        let word = self.word(before);
        if word == ")" {
            let head = self.pair(before).map_or("", |p| self.word_before(p));
            if head == "switch" {
                return "switch";
            }
        }
        if matches!(word, "=" | "(" | "," | "[" | "{" | "return") || word == "]" && self.code != Code::Rust {
            return "list";
        }
        if word == "switch" {
            return "list";
        }
        if word.starts_with('"') && self.word_before(before) == "extern" {
            return "namespace";
        }
        self.kind_by_header(before)
    }

    /// Looks back over the words before a `{` for the one that says what it is.
    fn kind_by_header(&self, from: usize) -> &'static str {
        let mut at = Some(from);
        let mut steps = 0;
        while let Some(i) = at {
            match self.word(i) {
                "enum" | "match" => return "list",
                "new" if self.code == Code::CSharp => return "list",
                "namespace" => return "namespace",
                ")" | "]" | "}" if self.pair(i).is_some() && (self.word(i) != "}" || self.code == Code::Rust) => {
                    at = self.pair(i).and_then(|p| self.before(p));
                    continue;
                }
                ";" | "{" | "}" | "(" | "=>" | "=" => return "",
                _ => {}
            }
            steps += 1;
            at = if steps < 60 { self.before(i) } else { None };
        }
        ""
    }
}

impl Block {
    fn new(brace: bool, line: Base, inner: usize) -> Self {
        Self {
            brace,
            inline: false,
            inside: Inside::Code,
            line,
            inner,
            statement: None,
            first: 0,
            last: None,
            heads: Vec::new(),
            waiting: false,
            unsure: false,
            closed: false,
            head_end: None,
            label_end: None,
            case: 0,
        }
    }

    fn end_statement(&mut self) {
        self.last = self.statement.take().or(self.last);
        self.waiting = false;
        self.unsure = false;
        self.closed = false;
    }
}

struct State<'v> {
    view: &'v View<'v>,
    habits: Habits,
    blocks: Vec<Block>,
    /// The last line with code.
    line_before: Base,
    /// For every `#if` around: the brackets before it, and those after its first part.
    saved: Vec<(Vec<Block>, Option<Vec<Block>>)>,
}

/// The same distance to `base` as before.
fn keep(base: Base, line: &Line) -> Column {
    Column { new: (line.old + base.new).saturating_sub(base.old), follows: Some(base.line), base: base.new }
}

fn fixed(new: usize) -> Column {
    Column { new, follows: None, base: 0 }
}

impl State<'_> {
    /// At least one step further in than `base`.
    fn further(&self, base: Base, line: &Line) -> Column {
        if line.old > base.old { keep(base, line) } else { fixed(base.new + self.view.unit) }
    }

    /// The column of a line whose first code is `lead`.
    fn place(&self, line: &Line, lead: usize) -> Column {
        let Some(block) = self.blocks.last() else { return fixed(line.old) };
        let word = self.view.word(lead);
        match word {
            "}" if !block.inline => return fixed(block.line.new),
            ")" | "]" | "}" => return keep(block.line, line),
            "{" if !block.brace => return keep(block.line, line),
            "." if !block.brace && self.after_closing_line() => return keep(self.line_before, line),
            _ if !block.brace => return self.further(block.line, line),
            _ if block.inline => return keep(block.line, line),
            _ => {}
        }
        let before = self.view.word_before(lead);
        match block.statement {
            Some(base) if !self.begins_anew(block, lead) => match word {
                "{" if !matches!(before, "=" | "(" | "," | "[" | "return") => fixed(base.new),
                _ if !goes_on(before, word) => keep(base, line),
                _ if self.after_closing_line() => keep(self.line_before, line),
                _ => self.further(base, line),
            },
            _ => self.place_statement(block, line, lead),
        }
    }

    /// The line before began with the bracket that closes a list, or with a dot. What follows it may stand
    /// right below.
    fn after_closing_line(&self) -> bool {
        let lead = self.view.lines.get(self.line_before.line).and_then(|l| self.view.lead(l));
        lead.is_some_and(|i| matches!(self.view.word(i), ")" | "]" | "}" | "."))
    }

    /// After a `}`, or after something that only stands before a statement, `lead` begins the next one.
    fn begins_anew(&self, block: &Block, lead: usize) -> bool {
        if block.closed {
            return !matches!(self.view.word(lead), "." | "?" | "?." | "," | ";" | "=" | "==" | "&&" | "||" | "::" | "+" | "|");
        }
        self.view.word(lead) != "requires" && self.is_prefix(block.first, lead)
    }

    /// The pieces from `first` to before `end` are `#[a]`, `[A]`, `@A(b)` or `template <a>`.
    fn is_prefix(&self, first: usize, end: usize) -> bool {
        let view = self.view;
        let Some(last) = view.before(end).filter(|l| *l > first) else { return false };
        let next = view.next(first);
        match (view.code, view.word(first)) {
            (Code::Rust, "#") => {
                let open = if view.word(next) == "!" { view.next(next) } else { next };
                view.word(open) == "[" && view.pair(open) == Some(last)
            }
            (Code::CSharp | Code::Cpp, "[") => view.pair(first) == Some(last),
            (Code::Cpp, "template") => view.word(last).ends_with('>'),
            (Code::Java | Code::QSharp, "@") => {
                let mut at = next;
                while view.word(view.next(at)) == "." && at < last {
                    at = view.next(view.next(at));
                }
                let open = view.next(at);
                view.word(next) != "interface" && (at == last || view.word(open) == "(" && view.pair(open) == Some(last))
            }
            _ => false,
        }
    }

    fn place_statement(&self, block: &Block, line: &Line, lead: usize) -> Column {
        let (word, unit) = (self.view.word(lead), self.view.unit);
        if block.waiting
            && let Some((_, head)) = block.heads.last()
        {
            return match word {
                _ if block.unsure => keep(*head, line),
                "{" => fixed(head.new + if self.habits.brace_in { unit } else { 0 }),
                _ => fixed(head.new + unit),
            };
        }
        if let Some((_, head)) = self.partner(block, word) {
            return fixed(head.new);
        }
        if matches!(word, "else" | "catch" | "finally")
            && let Some(last) = block.last.or(block.statement)
        {
            return fixed(last.new);
        }
        if block.inside == Inside::Switch {
            if self.is_case(lead) {
                return fixed(self.case_column(block));
            }
            if word == "{" && self.view.word_before(lead) == ":" && line.old <= block.case {
                return fixed(self.case_column(block));
            }
        }
        if self.view.is_access(lead).is_some() {
            return fixed(block.line.new + self.habits.access);
        }
        if self.is_label(block, lead) {
            let inside = block.last.map_or(!self.view.ends_line(self.view.next(lead)), |last| line.old >= last.old);
            return fixed(match line.old {
                0 => 0,
                _ if inside => block.inner,
                _ => block.inner.saturating_sub(unit),
            });
        }
        // Numbers in a table stand right below each other.
        let table = block.inside == Inside::List && (self.view.kind(lead) == Some(Kind::Number) || matches!(word, "-" | "+"));
        match block.last {
            Some(last) if table => keep(last, line),
            _ => fixed(block.inner),
        }
    }

    /// The `if` an `else` belongs to, or the `do` of a `while`.
    fn partner(&self, block: &Block, word: &str) -> Option<(usize, Base)> {
        let wanted = match word {
            "else" => Head::If,
            "while" => Head::Do,
            _ => return None,
        };
        let found = block.heads.iter().rposition(|(head, _)| *head == wanted)?;
        block.heads.get(found).map(|(_, base)| (found, *base))
    }

    fn case_column(&self, block: &Block) -> usize {
        block.line.new + if self.habits.case_in { self.view.unit } else { 0 }
    }

    fn is_case(&self, i: usize) -> bool {
        match self.view.word(i) {
            "case" => true,
            "default" => matches!(self.view.word(self.view.next(i)), ":" | "->"),
            _ => false,
        }
    }

    fn is_label(&self, block: &Block, i: usize) -> bool {
        matches!(self.view.code, Code::C | Code::Cpp | Code::CSharp | Code::Java)
            && block.inside != Inside::List
            && self.view.kind(i) == Some(Kind::Word)
            && self.view.word(i) != "default"
            && self.view.word(self.view.next(i)) == ":"
    }

    /// The column of a line with nothing but comments. `next` is the next line with code.
    fn place_comment(&self, line: &Line, next: Option<&Line>) -> Column {
        let directive = self.view.kind(line.first) == Some(Kind::Directive);
        if directive && (line.old == 0 || self.view.code != Code::CSharp) {
            return Column { new: line.old, follows: Some(0), base: 0 };
        }
        let Some(block) = self.blocks.last() else { return fixed(line.old) };
        if !block.brace || block.inline {
            return keep(block.line, line);
        }
        let lead = next.and_then(|n| self.view.lead(n));
        let anew = lead.is_none_or(|lead| self.begins_anew(block, lead));
        if let Some(base) = block.statement
            && !anew
        {
            return keep(base, line);
        }
        let closes = lead.is_none_or(|lead| matches!(self.view.word(lead), "}" | ")" | "]"));
        match (next, lead) {
            // Code that somebody took out for now is often marked at the very begin of the lines.
            (Some(next), _) if line.old == 0 && next.old > 0 => fixed(0),
            (Some(next), Some(lead)) if line.old == next.old && !closes => self.place_statement(block, next, lead),
            _ => match block.heads.last() {
                Some((_, head)) if block.waiting => fixed(head.new + self.view.unit),
                _ => fixed(block.inner),
            },
        }
    }

    fn directive(&mut self, i: usize) {
        match scan::condition(self.view.word(i)) {
            Some(Condition::If(_)) => self.saved.push((self.blocks.clone(), None)),
            Some(Condition::Else) => {
                if let Some((before, first)) = self.saved.last_mut() {
                    let end = std::mem::replace(&mut self.blocks, before.clone());
                    first.get_or_insert(end);
                }
            }
            Some(Condition::End) => {
                if let Some((_, Some(first))) = self.saved.pop() {
                    self.blocks = first;
                }
            }
            None => {}
        }
        self.blocks.last_mut().into_iter().for_each(|block| block.unsure = block.waiting);
    }

    /// Goes on over the piece `i`, which is in the line `line`.
    fn take(&mut self, i: usize, line: Base) {
        let word = self.view.word(i);
        let sign = self.view.kind(i) == Some(Kind::Sign);
        if sign && matches!(word, ")" | "]" | "}") {
            self.close(i);
            return;
        }
        self.begin(i, line);
        if sign && matches!(word, "(" | "[" | "{") {
            self.open(i, line);
            return;
        }
        let Some(block) = self.blocks.last_mut().filter(|b| b.brace) else { return };
        match word {
            ";" if sign => block.end_statement(),
            "," if sign && block.inside == Inside::List => block.end_statement(),
            _ => self.pass(i),
        }
    }

    /// The piece `i` can be the end of `if (a)` or of `case a:`, after which a statement begins.
    fn pass(&mut self, i: usize) {
        let Some(block) = self.blocks.last_mut() else { return };
        if let Some((_, head)) = block.head_end.take_if(|(end, _)| *end == i) {
            block.heads.extend(block.statement.take().map(|base| (head, base)));
            block.waiting = true;
        }
        if let Some((_, inner)) = block.label_end.take_if(|(end, _)| *end == i) {
            block.inner = inner;
            block.statement = None;
        }
    }

    /// When no statement has begun, `i` begins one.
    fn begin(&mut self, i: usize, line: Base) {
        let Some(block) = self.blocks.last().filter(|b| b.brace) else { return };
        let word = self.view.word(i);
        let first_in_line = self.view.space_before(i).contains('\n');
        let anew = match block.statement {
            None => true,
            Some(_) if first_in_line => self.begins_anew(block, i),
            Some(_) => block.closed && (matches!(word, "else" | "catch" | "finally") || self.partner(block, word).is_some()),
        };
        if !anew {
            return self.blocks.last_mut().into_iter().for_each(|block| block.closed = false);
        }
        let waited = block.waiting;
        let partner = if waited { None } else { self.partner(block, word).map(|(n, _)| n) };
        let head_end = if partner.is_some() && word == "while" { None } else { self.head_end(i) };
        let label_end = self.label_end(block, i);
        let Some(block) = self.blocks.last_mut() else { return };
        block.end_statement();
        match partner {
            Some(n) => block.heads.truncate(n),
            None if !waited && !matches!(word, "catch" | "finally") => block.heads.clear(),
            None => {}
        }
        if label_end.is_some() {
            block.case = line.old;
        }
        // `if (a\n && b) {` belongs to the line of the `if`.
        let head = block.heads.last().filter(|_| waited && word == "{" && !first_in_line).map(|(_, base)| *base);
        (block.statement, block.first, block.head_end, block.label_end) = (head.or(Some(line)), i, head_end, label_end);
        self.pass(i);
    }

    fn head_end(&self, i: usize) -> Option<(usize, Head)> {
        let (view, word) = (self.view, self.view.word(i));
        if !matches!(view.code, Code::C | Code::Cpp | Code::CSharp | Code::Java) {
            return None;
        }
        match word {
            "do" => Some((i, Head::Do)),
            "else" => Some((i, Head::Other)),
            _ if is_head(view.code, word) => {
                let mut open = view.next(i);
                while matches!(view.word(open), "constexpr" | "consteval" | "!") {
                    open = view.next(open);
                }
                let end = if view.word(open) == "(" { view.pair(open)? } else { return None };
                Some((end, if word == "if" { Head::If } else { Head::Other }))
            }
            _ => None,
        }
    }

    /// Where `case a:` ends that begins at `i`, and the column of the statements after it.
    fn label_end(&self, block: &Block, i: usize) -> Option<(usize, usize)> {
        let unit = self.view.unit;
        if let Some(colon) = self.view.is_access(i) {
            let deep = self.habits.access_deep && self.habits.access == unit;
            return Some((colon, block.line.new + if deep { 2 * unit } else { unit }));
        }
        if block.inside == Inside::Switch && self.is_case(i) {
            return Some((self.view.case_colon(i)?, self.case_column(block) + unit));
        }
        self.is_label(block, i).then(|| (self.view.next(i), block.inner))
    }

    fn open(&mut self, i: usize, line: Base) {
        let view = self.view;
        let brace = view.word(i) == "{";
        let base = if brace { self.home(i, line) } else { line };
        let mut block = Block::new(brace, base, base.new + view.unit);
        if brace {
            block.inline = !view.ends_line(i);
            match view.block_kind(i) {
                "switch" => block.inside = Inside::Switch,
                "list" => block.inside = Inside::List,
                "namespace" if !self.habits.spaces_in.contains(&i) => block.inner = base.new,
                _ => {}
            }
        }
        self.blocks.push(block);
    }

    /// The line a `{` belongs to: its own, or the one its statement began in. The `}` tells which.
    fn home(&self, i: usize, line: Base) -> Base {
        let view = self.view;
        let own = view.space_before(i).contains('\n');
        let Some(statement) = self.blocks.iter().rev().find(|b| b.brace).and_then(|b| b.statement) else { return line };
        if own || statement.line == line.line {
            return line;
        }
        let close = view.pair(i).filter(|p| view.space_before(*p).contains('\n'));
        match close.and_then(|p| view.lines.get(view.line_of(p))).map(|l| l.old) {
            Some(old) if old == line.old => line,
            Some(old) if old == statement.old => statement,
            _ if self.blocks.last().is_some_and(|b| b.brace) => statement,
            _ => line,
        }
    }

    fn close(&mut self, i: usize) {
        self.blocks.pop();
        if self.view.word(i) == "}"
            && let Some(block) = self.blocks.last_mut()
        {
            block.closed = block.brace;
            return;
        }
        self.pass(i);
    }
}

/// The line that begins with `word` certainly goes on with what ended in `before`.
fn goes_on(before: &str, word: &str) -> bool {
    let open_end = ["=", "+=", "-=", "*=", "/=", "|=", "&=", "&&", "||", "+", "-", "/", "%", "|", "^", "?", "==", "!=", "<=", "=>", "->", "??"];
    let open_begin = [".", "?.", "&&", "||", "==", "!=", "?", "=>", "->", "=", "??"];
    open_end.contains(&before) || open_begin.contains(&word)
}
