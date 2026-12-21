//! Spaces that take a look at more than the two pieces beside them: `a ? b : c`, the head of a class,
//! a block in one line. Like all others they are only put where no style does without them.

use super::super::Code;
use super::super::scan::Kind;
use super::View;

/// How far it is looked for the rest of a statement.
const FAR: usize = 400;

/// For every piece whether a space comes before it.
pub(super) fn spaces(view: &View) -> Vec<bool> {
    let mut marks = Marks { view, space: vec![false; view.pieces.len()], colons: vec![false; view.pieces.len()] };
    let mut open: Vec<usize> = Vec::new();
    for i in 0..view.pieces.len() {
        match view.kind(i) {
            Some(Kind::Word) => marks.word(i),
            Some(Kind::Sign) => {
                marks.sign(i, open.last().copied());
                match view.word(i) {
                    "(" | "[" | "{" => open.push(i),
                    ")" | "]" | "}" => _ = open.pop(),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    marks.space
}

struct Marks<'v> {
    view: &'v View<'v>,
    space: Vec<bool>,
    /// The colons that are known already.
    colons: Vec<bool>,
}

impl Marks<'_> {
    fn before(&mut self, i: usize) {
        if let Some(space) = self.space.get_mut(i) {
            *space = true;
        }
    }

    /// Before and after a colon, unless the author writes `a: b` on purpose.
    fn around_colon(&mut self, i: usize) {
        let tight = self.view.space_before(i).is_empty();
        if !tight || self.view.space_before(i + 1).is_empty() {
            self.before(i);
        }
        self.after_colon(i);
    }

    fn after_colon(&mut self, i: usize) {
        self.before(i + 1);
        self.colons.get_mut(i).into_iter().for_each(|colon| *colon = true);
    }

    fn word(&mut self, i: usize) {
        let view = self.view;
        let (word, code) = (view.word(i), view.code);
        let before = i.checked_sub(1).filter(|b| view.kind(*b) == Some(Kind::Sign)).map_or("", |b| view.word(b));
        if matches!(before, "}" | "]") || matches!(before, ")" | ">") && follows_a_bracket(code, word) || before == "..." && code == Code::Java {
            self.before(i);
        }
        if takes_a_value(code, word) && !matches!(view.word(i + 1), "" | "(" | ")" | ";" | ":" | "," | "}" | "." | "=" | "?" | "->") {
            self.before(i + 1);
        }
        match word {
            "case" | "default" => view.case_colon(i).into_iter().for_each(|colon| self.after_colon(colon)),
            "class" | "struct" | "interface" | "enum" | "union" | "record" if code != Code::Rust => self.head(i),
            "where" if code == Code::CSharp => {
                let colon = view.next(view.next(i));
                if view.word(colon) == ":" {
                    self.around_colon(colon);
                }
            }
            _ => {}
        }
    }

    fn sign(&mut self, i: usize, around: Option<usize>) {
        let view = self.view;
        match (view.word(i), view.code) {
            ("?", Code::QSharp) if i.checked_sub(1).is_some_and(|b| ends_value(view, b)) => {
                self.before(i);
                self.before(i + 1);
            }
            ("?", Code::C | Code::Cpp | Code::CSharp | Code::Java) => match choice(view, i) {
                Some(colon) => {
                    self.before(i);
                    self.before(i + 1);
                    self.before(colon);
                    self.after_colon(colon);
                }
                // `int? a` and `<? super A>`
                None if view.kind(i + 1) == Some(Kind::Word) => self.before(i + 1),
                None => {}
            },
            (":", code) if self.colons.get(i) == Some(&false) => {
                let head = around.filter(|a| view.word(*a) == "(").map_or("", |a| view.word_before(a));
                if matches!(code, Code::Cpp | Code::Java) && head == "for" || starts_members(view, i) {
                    self.around_colon(i);
                } else if matches!(code, Code::CSharp | Code::Java | Code::QSharp) {
                    self.after_colon(i);
                }
            }
            ("{", _) => self.block(i),
            ("<", Code::Cpp | Code::CSharp | Code::Java | Code::Rust) => {
                let many = around.is_some_and(|a| view.word(a) != "{");
                let end = angle_end(view, i, many).filter(|end| view.kind(end + 1) == Some(Kind::Word));
                end.into_iter().for_each(|end| self.before(end + 1));
            }
            _ => {}
        }
    }

    /// The colon before what a class is made from: `class A : B {`.
    fn head(&mut self, i: usize) {
        let view = self.view;
        let (mut at, mut colon) = (view.next(i), None);
        for _ in 0..FAR {
            at = match view.word(at) {
                ":" if colon.is_none() => {
                    colon = Some(at);
                    at
                }
                "(" | "[" => view.pair(at).unwrap_or(at),
                "<" => angle_end(view, at, false).unwrap_or(at),
                "{" => return colon.into_iter().for_each(|c| self.around_colon(c)),
                ";" if view.code == Code::CSharp => return colon.into_iter().for_each(|c| self.around_colon(c)),
                "," if colon.is_some() => at,
                "" | ";" | "=" | "," | ")" | ">" | "}" => return,
                _ => at,
            };
            at = view.next(at);
        }
    }

    /// The brackets of a block with statements.
    fn block(&mut self, i: usize) {
        let view = self.view;
        let Some(end) = view.pair(i).filter(|end| *end > i) else { return };
        let mut inside = i + 1;
        while inside < end && !(view.word(inside) == ";" && view.kind(inside) == Some(Kind::Sign)) {
            inside = view.pair(inside).filter(|p| *p > inside).unwrap_or(inside) + 1;
        }
        let statements = inside < end;
        let one_line = (i + 1..=end).all(|n| !view.space_before(n).contains('\n'));
        if statements && one_line {
            self.before(i + 1);
            self.before(end);
        }
        let Some(before) = i.checked_sub(1) else { return };
        let fits = match view.word(before) {
            ")" => end == i + 1 && !matches!(view.pair(before).map_or("", |p| view.word_before(p)), "decltype"),
            ">" => view.code != Code::Cpp && view.ends_line(i),
            "]" => view.code == Code::Rust && view.ends_line(i),
            _ => false,
        };
        let name = matches!(view.word(before), ")" | ">" | "]") || matches!(view.kind(before), Some(Kind::Word | Kind::Number | Kind::Text));
        if fits || name && (statements && (one_line || view.ends_line(i)) || names_a_kind(view, i)) {
            self.before(i);
        }
    }
}

/// Words that stand behind a bracket and never are what a cast stands before.
fn follows_a_bracket(code: Code, word: &str) -> bool {
    match code {
        Code::C => matches!(word, "return" | "else" | "goto" | "break" | "continue"),
        Code::Cpp => {
            matches!(word, "return" | "else" | "goto" | "break" | "continue" | "throw" | "const" | "noexcept" | "override" | "final" | "mutable")
        }
        Code::Java => matches!(word, "return" | "else" | "break" | "continue" | "throw" | "throws" | "implements" | "extends" | "instanceof"),
        Code::CSharp => {
            matches!(word, "return" | "else" | "goto" | "break" | "continue" | "throw" | "where" | "is" | "as" | "in" | "when" | "and" | "or")
        }
        Code::QSharp => matches!(word, "return" | "fail" | "is" | "and" | "or" | "apply" | "until" | "fixup"),
        _ => {
            matches!(word, "struct" | "fn" | "mod" | "use" | "enum" | "type" | "trait" | "static" | "const" | "unsafe" | "async" | "extern")
                || matches!(word, "where" | "as" | "in" | "else" | "return")
        }
    }
}

/// Words that a value comes after.
fn takes_a_value(code: Code, word: &str) -> bool {
    match word {
        "return" => true,
        "case" => !matches!(code, Code::Rust | Code::QSharp),
        "throw" => matches!(code, Code::Cpp | Code::CSharp | Code::Java),
        "yield" => code == Code::Java,
        "break" => code == Code::Rust,
        _ => false,
    }
}

fn ends_value(view: &View, i: usize) -> bool {
    matches!(view.kind(i), Some(Kind::Word | Kind::Number | Kind::Text)) || matches!(view.word(i), ")" | "]" | "}")
}

/// The colon of `a ? b : c` for its `?`, which in C# can also belong to a type.
fn choice(view: &View, question: usize) -> Option<usize> {
    question.checked_sub(1).filter(|b| ends_value(view, *b))?;
    let (mut i, mut questions) = (view.next(question), 0usize);
    if view.word(i) == ":" {
        return None;
    }
    for _ in 0..FAR {
        match view.word(i) {
            "(" | "[" | "{" => i = view.pair(i).filter(|p| *p > i)?,
            "?" => questions += 1,
            ":" if questions > 0 => questions -= 1,
            ":" => return (!is_in_case(view, question)).then_some(i),
            "" | ";" | "," | ")" | "]" | "}" => return None,
            _ => {}
        }
        i = view.next(i);
    }
    None
}

/// `case int? a:` has a colon too.
fn is_in_case(view: &View, i: usize) -> bool {
    let mut at = view.before(i);
    for _ in 0..FAR {
        let Some(i) = at else { return false };
        match view.word(i) {
            "case" => return true,
            ";" | "{" | "}" | ":" => return false,
            _ => at = view.before(i),
        }
    }
    true
}

/// The colon after the head of a constructor: `A(int a) : b(a) {`.
fn starts_members(view: &View, colon: usize) -> bool {
    if !matches!(view.code, Code::Cpp | Code::CSharp) || view.word_before(colon) != ")" {
        return false;
    }
    let mut i = view.next(colon);
    if view.code == Code::CSharp {
        return matches!(view.word(i), "base" | "this") && view.word(view.next(i)) == "(";
    }
    while view.kind(i) == Some(Kind::Word) && view.word(view.next(i)) == "::" {
        i = view.next(view.next(i));
    }
    let open = view.next(i);
    let end = view.pair(open).filter(|_| view.kind(i) == Some(Kind::Word) && matches!(view.word(open), "(" | "{"));
    end.is_some_and(|end| matches!(view.word(view.next(end)), "," | "{")) && !is_in_case(view, colon)
}

/// The `>` that closes the types after `<`. With a comma between it could be two comparisons.
fn angle_end(view: &View, open: usize, no_comma: bool) -> Option<usize> {
    if !view.space_before(open).is_empty() || open.checked_sub(1).is_none_or(|b| view.kind(b) != Some(Kind::Word)) {
        return None;
    }
    let (mut depth, mut i) = (1usize, open + 1);
    for _ in 0..FAR {
        match view.word(i) {
            "<" => depth += 1,
            closes @ (">" | ">>" | ">>>") => {
                depth = depth.checked_sub(closes.len())?;
                if depth == 0 {
                    return Some(i);
                }
            }
            "," if no_comma => return None,
            "," | "." | "::" | "?" | "&" | "*" | "[" | "]" | ":" | "+" => {}
            _ if view.kind(i) == Some(Kind::Word) => {}
            _ => return None,
        }
        i += 1;
    }
    None
}

/// The words before a `{` say that it belongs to a class or the like.
fn names_a_kind(view: &View, i: usize) -> bool {
    let mut at = view.before(i);
    for _ in 0..FAR {
        let Some(i) = at else { return false };
        match view.word(i) {
            "class" | "struct" | "union" | "enum" | "namespace" | "interface" | "trait" => return true,
            ")" | "]" => at = view.pair(i).and_then(|p| view.before(p)),
            ";" | "{" | "}" | "(" | "=" | "," | "return" if view.kind(i) != Some(Kind::Text) => return false,
            _ => at = view.before(i),
        }
    }
    false
}
