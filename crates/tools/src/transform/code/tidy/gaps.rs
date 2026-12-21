//! The spaces between the pieces of a line.
//!
//! Only what every style writes the same way is changed: a space after a comma and none before it,
//! spaces around an operator that can be nothing else, and around the brackets of a block. The rest stays,
//! and so does a line whose pieces are lined up with those of the line above or below.

use super::super::Code;
use super::super::scan::Kind;
use super::{Line, View, column_of, step};

pub(super) struct Gaps<'v> {
    view: &'v View<'v>,
    /// Lines that are lined up with one beside them.
    lined_up: Vec<bool>,
    /// Pieces inside `name! { }` and `#[name()]` in Rust, where anything can mean anything.
    foreign: Vec<bool>,
    /// Pieces with a space before them for what is further away.
    certain: Vec<bool>,
}

/// Where a piece was in its line.
struct Spot {
    start: usize,
    end: usize,
    /// Columns of white space before it.
    gap: usize,
}

impl<'v> Gaps<'v> {
    pub(super) fn new(view: &'v View) -> Self {
        Self { view, lined_up: lined_up(view), foreign: foreign(view), certain: super::certain::spaces(view) }
    }

    /// Writes the line. `moved` is how far its first piece goes to the right. Gives the columns of the
    /// comment at its end, counted from the first piece, before and after.
    pub(super) fn write(&self, out: &mut String, n: usize, line: &Line, moved: isize, tabs: bool) -> Option<(usize, usize)> {
        let view = self.view;
        let keep = self.lined_up.get(n).copied().unwrap_or(false);
        // Columns from the first piece on, before and after.
        let (mut old, mut new) = (0usize, 0usize);
        let (mut angle, mut comment) = (self.angle_before(line.first), None);
        for i in line.first..line.last {
            let word = view.word(i);
            if i > line.first {
                let space = view.space_before(i);
                let wide = column_of(space, view.tab);
                old += wide;
                let gap = if view.kind(i) == Some(Kind::Comment) {
                    let tight = wide == 0 && (word.starts_with("/*") || matches!(view.word(i - 1), "(" | "[" | "{"));
                    if i + 1 < line.last || tight { wide } else { comment_gap(wide, old, new) }
                } else if keep {
                    wide
                } else {
                    self.wanted(i, angle).unwrap_or_else(|| self.usual(i, wide))
                };
                if gap == wide {
                    out.push_str(space);
                } else {
                    out.extend(std::iter::repeat_n(' ', gap));
                }
                new += gap;
                comment = (view.kind(i) == Some(Kind::Comment)).then_some((old, new));
            }
            angle |= word == "<" && !self.is_operator(i, angle);
            if i == line.first && word.starts_with("/*") && word.contains('\n') {
                write_comment(out, word, moved, view, tabs);
            } else {
                out.push_str(word);
            }
            let width = word.lines().next_back().map_or(0, |l| l.chars().count());
            old += width;
            new += width;
        }
        comment
    }

    /// The statement began in a line before, and a `<` was in it.
    fn angle_before(&self, first: usize) -> bool {
        let words = (first.saturating_sub(FAR)..first).rev().map(|i| self.view.word(i));
        words.take_while(|w| !matches!(*w, ";" | "{" | "}")).any(|w| w == "<")
    }

    /// Several spaces where one is enough.
    fn usual(&self, i: usize, wide: usize) -> usize {
        let view = self.view;
        let name = |i: usize| view.kind(i) == Some(Kind::Word);
        if wide > 1 && name(i) && i.checked_sub(1).is_some_and(|b| name(b) || matches!(view.word(b), ")" | "}" | "=")) { 1 } else { wide }
    }

    /// The spaces before the piece `i`, when all styles agree. `angle` says that a `<` came before in the line.
    fn wanted(&self, i: usize, angle: bool) -> Option<usize> {
        let view = self.view;
        let before = i.checked_sub(1)?;
        let (a, b) = (view.word(before), view.word(i));
        let names_operator = |i: Option<usize>| i.is_some_and(|i| view.word(i) == "operator");
        if names_operator(Some(before)) || names_operator(before.checked_sub(1)) {
            return None;
        }
        let foreign = self.foreign.get(i) == Some(&true);
        let certain = self.certain.get(i) == Some(&true);
        if [a, b].iter().any(|w| matches!(*w, "," | ";")) {
            // `$(a),*` in a macro.
            return if foreign && matches!(b, "*" | "+") { None } else { around_comma(a, b).or(certain.then_some(1)) };
        }
        if foreign {
            return None;
        }
        if certain || self.is_operator(before, angle) || self.is_operator(i, angle) || self.is_block_edge(before, i, a, b) {
            return Some(1);
        }
        // `x: u8`, but not `$x:expr`.
        let typed = view.code == Code::Rust && a == ":" && before.checked_sub(2).is_none_or(|d| view.word(d) != "$");
        typed.then_some(1)
    }

    /// The brackets of a block and the words before and after it.
    fn is_block_edge(&self, before: usize, i: usize, a: &str, b: &str) -> bool {
        let view = self.view;
        let word = view.kind(before) == Some(Kind::Word);
        match b {
            "(" => word && is_control(view.code, a) && before.checked_sub(1).is_none_or(|b| !matches!(view.word(b), "." | "->" | "::" | "fn")),
            "{" if a == ")" => {
                let head = view.pair(before).map_or("", |p| view.word_before(p));
                view.ends_line(i) || is_control(view.code, head)
            }
            "{" => word && view.code != Code::Cpp && view.ends_line(i) || word && matches!(a, "else" | "do" | "try" | "finally"),
            _ => false,
        }
    }

    /// Something a value can end with stands at `i`.
    fn is_value(&self, i: usize) -> bool {
        match self.view.kind(i) {
            // `&'a *const T`
            Some(Kind::Word) => !is_keyword(self.view.word(i)) && !self.view.word(i).starts_with('\''),
            Some(Kind::Number | Kind::Text) => true,
            _ => matches!(self.view.word(i), ")" | "]"),
        }
    }

    /// A value can begin at `i`.
    fn begins_value(&self, i: usize) -> bool {
        match self.view.kind(i) {
            Some(Kind::Word | Kind::Number | Kind::Text) => true,
            _ => self.view.word(i) == "(",
        }
    }

    /// The sign at `i` is certainly an operator between two values.
    fn is_operator(&self, i: usize, angle: bool) -> bool {
        use Code::{C, CSharp, Cpp, Java, QSharp, Rust};
        let view = self.view;
        if view.kind(i) != Some(Kind::Sign) {
            return false;
        }
        let (word, code) = (view.word(i), view.code);
        let Some(left) = view.before(i) else { return false };
        let right = view.next(i);
        let between = || self.is_value(left) && self.begins_value(right);
        let left_word = view.word(left);
        match word {
            "=" => !matches!(left_word, "[" | "(" | "," | "<" | "operator") && !matches!(view.word(right), "]" | "," | ")"),
            "==" | "!=" | "<=" | "+=" | "-=" | "*=" | "/=" | "%=" | "|=" | "^=" | "&=" | "<<=" | "??=" | "=>" | "&&&=" | "|||=" | "^^^=" | "<<<=" => {
                true
            }
            ">=" | ">>=" | ">>>=" => !angle && !matches!(code, Rust if !self.is_value(left)),
            "&&" => code != Cpp && self.is_value(left),
            "||" | "??" | "<-" => self.is_value(left),
            "->" => matches!(code, Java | Rust | QSharp),
            "<=>" => code == Cpp,
            "&&&" | "|||" | "^^^" | "<<<" => between(),
            ">>" | ">>>" => between() && !angle && code != Rust,
            "-" if code == Java && view.word(right) == "sealed" => false,
            "+" | "-" => between() && !(left_word == ")" && code != QSharp),
            "/" | "%" => between(),
            "*" => between() && (code == Java || code == QSharp || code == Rust && left_word != ")" || view.kind(left) == Some(Kind::Number)),
            "<<" => between() && code != Rust,
            "|" => between() && code != Rust,
            "^" => between() && matches!(code, C | CSharp | Java),
            "<" | ">" => between() && !(angle && word == ">" && code != C) && !view.space_before(right).contains('\n') && self.compares(right),
            _ => false,
        }
    }

    /// What begins behind a `<` or a `>` ends as nothing with types does: `i < a.size();`
    fn compares(&self, from: usize) -> bool {
        let view = self.view;
        if view.code == Code::C {
            return true;
        }
        let (mut i, mut names) = (from, 0);
        for _ in 0..20 {
            names = if view.kind(i) == Some(Kind::Word) { names + 1 } else { 0 };
            if names > 1 {
                return false;
            }
            match view.word(i) {
                "(" => match view.pair(i) {
                    Some(end) => i = end,
                    None => return false,
                },
                "&&" | "||" if view.code != Code::Cpp => return true,
                ":" if matches!(view.code, Code::CSharp | Code::Java) => return true,
                "?" if self.certain.get(i) == Some(&true) => return true,
                "." | "&&" | "||" | "+" | "-" | "*" | "/" | "%" | "==" => {}
                ";" | ")" => return true,
                // `A<B{}>`
                "{" => return view.code != Code::Cpp,
                word if !matches!(view.kind(i), Some(Kind::Word | Kind::Number)) || matches!(word, "dyn" | "impl" | "extends") => return false,
                _ => {}
            }
            i = view.next(i);
        }
        false
    }
}

/// The spaces between `a` and `b`, of which one is a comma or a semicolon.
fn around_comma(a: &str, b: &str) -> Option<usize> {
    match (a, b) {
        (_, ",") => (!matches!(a, "(" | "[" | "<" | "," | "{")).then_some(0),
        (_, ";") => (!matches!(a, "(" | ")" | ";" | ":" | "{" | ",")).then_some(0),
        (",", _) => (!matches!(b, ")" | "]" | ">" | "}")).then_some(1),
        _ => (!matches!(b, ")" | "}")).then_some(1),
    }
}

/// A comment at the end of a line keeps its column when there is room for it.
fn comment_gap(wide: usize, old: usize, new: usize) -> usize {
    if wide < 2 { 1 } else { old.saturating_sub(new).max(1) }
}

/// Words after which a bracket has a space before it.
fn is_control(code: Code, word: &str) -> bool {
    match code {
        Code::Rust => matches!(word, "if" | "while" | "for" | "match" | "in"),
        Code::QSharp => matches!(word, "if" | "elif" | "for" | "while" | "until"),
        Code::CSharp => matches!(word, "if" | "for" | "while" | "switch" | "foreach" | "using" | "lock" | "fixed" | "catch" | "when"),
        Code::Java => matches!(word, "if" | "for" | "while" | "switch" | "catch" | "synchronized" | "try"),
        Code::Cpp => matches!(word, "if" | "for" | "while" | "switch" | "catch"),
        _ => matches!(word, "if" | "for" | "while" | "switch"),
    }
}

/// Words that no value ends with, so that the sign after them belongs to what follows.
fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "return"
            | "case"
            | "in"
            | "else"
            | "do"
            | "throw"
            | "yield"
            | "await"
            | "co_return"
            | "co_yield"
            | "co_await"
            | "delete"
            | "new"
            | "sizeof"
            | "typeof"
            | "alignof"
            | "goto"
            | "if"
            | "while"
            | "for"
            | "match"
            | "let"
            | "mut"
            | "ref"
            | "move"
            | "const"
            | "as"
            | "break"
            | "box"
            | "dyn"
            | "impl"
            | "where"
            | "is"
            | "not"
            | "and"
            | "or"
            | "out"
            | "typename"
            | "class"
            | "struct"
            | "operator"
            | "int"
            | "char"
            | "void"
            | "long"
            | "short"
            | "unsigned"
            | "signed"
            | "float"
            | "double"
            | "bool"
            | "auto"
            | "default"
            | "static"
            | "extern"
            | "volatile"
            | "restrict"
            | "register"
            | "inline"
            | "enum"
            | "union"
            | "import"
            | "when"
            | "assert"
            | "fixup"
            | "until"
            | "pub"
    )
}

/// The first line of a comment has moved: the stars below it go along. Any other comment stays as it is.
fn write_comment(out: &mut String, comment: &str, moved: isize, view: &View, tabs: bool) {
    let starred = comment.lines().skip(1).all(|l| l.trim_start_matches([' ', '\t']).starts_with('*'));
    if moved == 0 || !starred {
        out.push_str(comment);
        return;
    }
    for (n, line) in comment.split('\n').enumerate() {
        if n == 0 {
            out.push_str(line);
            continue;
        }
        let text = line.trim_start_matches([' ', '\t']);
        let old = column_of(line.get(..line.len() - text.len()).unwrap_or_default(), view.tab);
        out.push('\n');
        super::blanks(out, old.saturating_add_signed(moved), view.unit, tabs);
        out.push_str(text);
    }
}

fn foreign(view: &View) -> Vec<bool> {
    let mut out = vec![false; if view.code == Code::Rust { view.pieces.len() } else { 0 }];
    let mut i = 0;
    while i < out.len() {
        let end = match view.word(i) {
            "!" if view.space_before(i).is_empty() => match view.word(i + 1) {
                "{" | "[" => view.pair(i + 1),
                "(" if !i.checked_sub(1).is_some_and(|name| takes_values(view.word(name))) => view.pair(i + 1),
                _ => None,
            },
            // `#[a(b:c)]` is for a macro too.
            "#" if view.word(i + 1) == "[" => view.pair(i + 1),
            // `macro_rules! name {`
            "macro_rules" => view.pair(i + 3),
            _ => None,
        };
        match end.filter(|end| *end > i).and_then(|end| out.get_mut(i..=end)) {
            Some(inside) => {
                i += inside.len();
                inside.fill(true);
            }
            None => i += 1,
        }
    }
    out
}

/// Macros whose brackets hold code like those of a function.
fn takes_values(name: &str) -> bool {
    let known = ["print", "println", "eprint", "eprintln", "format", "write", "writeln", "panic", "todo", "dbg", "matches", "unreachable"];
    known.contains(&name) || name.starts_with("assert") || name.starts_with("debug_assert")
}

/// Lines whose pieces are lined up with the ones of a line near by. What a tab stands for nobody says, so
/// the widths that are common are tried.
fn lined_up(view: &View) -> Vec<bool> {
    let mut out = vec![false; view.lines.len()];
    let tabs = view.text.contains('\t');
    for tab in [view.tab, 8, 4].into_iter().take(if tabs { 3 } else { 1 }) {
        let spots: Vec<Vec<Spot>> = view.lines.iter().map(|l| line_spots(view, l, tab)).collect();
        for (n, here) in spots.iter().enumerate().filter(|(_, s)| s.iter().any(|s| s.gap > 1)) {
            let first = n.saturating_sub(NEAR);
            for (m, other) in spots.iter().enumerate().skip(first).take(2 * NEAR + 1) {
                if m != n && meet(here, other) {
                    // The one right beside it is what the other is lined up with.
                    for line in [n, if m.abs_diff(n) == 1 { m } else { n }] {
                        out.get_mut(line).into_iter().for_each(|o| *o = true);
                    }
                }
            }
        }
    }
    for (n, line) in view.lines.iter().enumerate() {
        let tabs = (line.first + 1..line.last).any(|i| view.is_code(i) && view.space_before(i).contains('\t'));
        out.get_mut(n).into_iter().for_each(|o| *o |= tabs);
    }
    out
}

/// How many lines above and below one are looked at.
const NEAR: usize = 8;
/// How many pieces are looked at for the begin of a statement.
const FAR: usize = 400;

/// A piece of `a` with more than a space before it begins or ends in the column of one of `b`.
fn meet(a: &[Spot], b: &[Spot]) -> bool {
    a.iter().filter(|s| s.gap > 1).any(|s| {
        let begins = b.binary_search_by_key(&s.start, |o| o.start).ok().and_then(|i| b.get(i)).is_some_and(|o| o.gap > 0);
        begins || b.binary_search_by_key(&s.end, |o| o.end).ok().and_then(|i| b.get(i)).is_some_and(|o| o.gap > 0)
    })
}

/// The pieces of a line but for the first one and the comments. A piece of several lines ends the list.
fn line_spots(view: &View, line: &Line, tab: usize) -> Vec<Spot> {
    let mut out = Vec::new();
    let mut column = column_of(view.old_space(line), tab);
    for i in line.first..line.last {
        let word = view.word(i);
        let start = if i > line.first { view.space_before(i).chars().fold(column, |c, s| step(c, s, tab)) } else { column };
        let gap = start - column;
        column = start + word.chars().count();
        if word.contains('\n') {
            break;
        }
        if i > line.first && view.is_code(i) {
            out.push(Spot { start, end: column, gap });
        }
    }
    out
}
