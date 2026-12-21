//! Reads what is typed into Open by Name: a part of a file name, then where to go in the file.

/// Where to go inside the file. Lines and columns count from 1.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Target {
    #[default]
    None,
    /// `:120` or `:120:5`.
    Line { line: usize, column: Option<usize> },
    /// `@name`; empty right after the `@`, which asks for the list of symbols.
    Symbol(String),
    /// `#text`.
    Text(String),
}

/// A taken-apart input. `file` is empty when the target is in the current file.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Query {
    pub file: String,
    pub target: Target,
}

/// Take the input apart.
///
/// The first `@` or `#` starts a symbol or a text; an `@` right after a slash belongs to the path
/// (`node_modules/@types`). `:` starts a line number only when digits follow, so `C:\x.rs` and a name
/// that contains a colon stay paths. What follows the number is ignored, so a line of compiler output
/// like `src/main.rs:12:5: error` works.
pub fn parse(input: &str) -> Query {
    let input = input.trim_start();
    let mut before = None;
    for (at, c) in input.char_indices() {
        let rest = input.get(at + c.len_utf8()..).unwrap_or_default();
        let target = match c {
            '@' if !matches!(before, Some('/' | '\\')) => Target::Symbol(rest.trim().into()),
            '#' => Target::Text(rest.into()),
            _ => {
                before = Some(c);
                continue;
            }
        };
        let (file, _) = split_line(input.get(..at).unwrap_or_default());
        return Query { file, target };
    }
    let (file, target) = split_line(input);
    Query { file, target }
}

/// Split `name:line:column`.
fn split_line(input: &str) -> (String, Target) {
    for (at, _) in input.match_indices(':') {
        let (name, rest) = input.split_at(at);
        let Some((line, rest)) = number(rest) else { continue };
        let column = number(rest).map(|(column, _)| column);
        return (without_colons(name), Target::Line { line, column });
    }
    // A colon at the end is the start of a line number that is still being typed.
    (without_colons(input), Target::None)
}

fn without_colons(name: &str) -> String {
    name.trim().trim_end_matches(':').into()
}

/// Read `:123` at the start of the text, and what follows it. The number has to end there: `12:30_notes`
/// and `a:1/b.rs` are names.
fn number(text: &str) -> Option<(usize, &str)> {
    let digits = text.strip_prefix(':')?;
    let len = digits.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, rest) = digits.split_at(len);
    let mut after = rest.chars();
    let ends = match after.next() {
        None => true,
        Some('.' | '-') => !after.next().is_some_and(char::is_alphabetic),
        Some(c) => c.is_whitespace() || c.is_ascii_punctuation() && !matches!(c, '/' | '\\' | '_'),
    };
    if len == 0 || !ends {
        return None;
    }
    // A number too long to read leads to the end of the file, and nobody adds one to it and overflows.
    let value = digits.parse::<u32>().unwrap_or(u32::MAX).max(1);
    Some((value as usize, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(file: &str, line: usize, column: Option<usize>) -> Query {
        Query { file: file.into(), target: Target::Line { line, column } }
    }

    fn file(file: &str) -> Query {
        Query { file: file.into(), target: Target::None }
    }

    fn symbol(file: &str, name: &str) -> Query {
        Query { file: file.into(), target: Target::Symbol(name.into()) }
    }

    fn text(file: &str, text: &str) -> Query {
        Query { file: file.into(), target: Target::Text(text.into()) }
    }

    #[test]
    fn a_line_and_a_column_follow_the_name() {
        assert_eq!(parse("src/ma:120:5"), line("src/ma", 120, Some(5)));
        assert_eq!(parse("src/ma:120"), line("src/ma", 120, None));
        assert_eq!(parse(":7"), line("", 7, None));
        assert_eq!(parse("a b.rs:7:"), line("a b.rs", 7, None));
        assert_eq!(parse("δομ/é.rs:3"), line("δομ/é.rs", 3, None));
    }

    #[test]
    fn lines_count_from_one_and_never_overflow() {
        assert_eq!(parse(":0:0"), line("", 1, Some(1)));
        assert_eq!(parse(":99999999999999999999999"), line("", u32::MAX as usize, None));
    }

    #[test]
    fn output_of_a_compiler_can_be_pasted() {
        assert_eq!(parse("  src/main.rs:12:5: error: no"), line("src/main.rs", 12, Some(5)));
        assert_eq!(parse("src/main.rs:12: error"), line("src/main.rs", 12, None));
        for rest in [",5", "-14", ".", ")", ":x", ":: x", " é", "\t"] {
            assert_eq!(parse(&format!("é.rs:12{rest}")), line("é.rs", 12, None), "{rest:?}");
        }
        assert_eq!(parse("a:5:6:7"), line("a", 5, Some(6)));
    }

    #[test]
    fn symbols_and_texts_follow_their_signs() {
        assert_eq!(parse("main@render"), symbol("main", "render"));
        assert_eq!(parse("@"), symbol("", ""));
        assert_eq!(parse("#todo"), text("", "todo"));
        assert_eq!(parse("main#two words "), text("main", "two words "));
        assert_eq!(parse("main#a@b:3"), text("main", "a@b:3"));
        assert_eq!(parse("main@A::b"), symbol("main", "A::b"));
        assert_eq!(parse("main:12@b"), symbol("main", "b"));
        assert_eq!(parse("main@@x"), symbol("main", "@x"));
        assert_eq!(parse(" a b @ c "), symbol("a b", "c"));
        assert_eq!(parse("node_modules/@types/a.ts@b"), symbol("node_modules/@types/a.ts", "b"));
        assert_eq!(parse(r"x\@y@z"), symbol(r"x\@y", "z"));
        assert_eq!((parse("@#"), parse("#@"), parse("##")), (symbol("", "#"), text("", "@"), text("", "#")));
    }

    #[test]
    fn paths_stay_paths() {
        assert_eq!(parse(r"C:\x.rs"), file(r"C:\x.rs"));
        assert_eq!(parse(r"C:\x.rs:12"), line(r"C:\x.rs", 12, None));
        assert_eq!(parse("node_modules/@types/node"), file("node_modules/@types/node"));
        assert_eq!(parse("a:b"), file("a:b"));
        assert_eq!(parse("a:12b"), file("a:12b"));
        assert_eq!(parse("a:b:12"), line("a:b", 12, None));
        for name in ["a:1/b.rs", r"a:1\b.rs", "a:1_b", "a:1.txt", "12:30-notes.md", "a:+5", "a:５", "a: 12", r"C:\x.rs(12)"] {
            assert_eq!(parse(name), file(name));
            assert_eq!(parse(&format!("{name}:4")), line(name, 4, None));
        }
        assert_eq!(parse(""), Query::default());
        assert_eq!(parse("  main  "), file("main"));
    }

    #[test]
    fn a_colon_still_being_typed_is_not_part_of_the_name() {
        assert_eq!(parse("main.rs:"), file("main.rs"));
        assert_eq!((parse(":"), parse("::"), parse("a::")), (file(""), file(""), file("a")));
        assert_eq!((parse("::5"), parse("a::5")), (line("", 5, None), line("a", 5, None)));
    }
}
