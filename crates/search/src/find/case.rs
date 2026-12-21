//! Carrying the case of a match over to its replacement.

use std::ops::Range;

/// The case pattern of one part of a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Lower,
    /// One capital letter and nothing else: `X` in `getX`. Read as a capitalised part unless the
    /// parts around it are all capitals.
    Letter,
    Upper,
    /// A capital, then small letters.
    Capital,
    Mixed,
}

impl Style {
    /// `None` for a part without any letters that have a case.
    fn of(part: &str) -> Option<Style> {
        let mut cased = part.chars().filter(|c| c.is_uppercase() || c.is_lowercase()).map(char::is_uppercase);
        let first = cased.next()?;
        let (mut upper, mut lower) = (false, false);
        cased.for_each(|is_upper| if is_upper { upper = true } else { lower = true });
        Some(match (first, upper, lower) {
            (true, false, false) => Style::Letter,
            (true, true, false) => Style::Upper,
            (true, false, true) => Style::Capital,
            (false, false, _) => Style::Lower,
            _ => Style::Mixed,
        })
    }

    fn apply(self, part: &str, out: &mut String) {
        match self {
            Style::Mixed => out.push_str(part),
            Style::Lower => out.push_str(&part.to_lowercase()),
            Style::Upper => out.push_str(&part.to_uppercase()),
            Style::Letter | Style::Capital => {
                let mut chars = part.chars();
                out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
                out.push_str(&chars.as_str().to_lowercase());
            }
        }
    }
}

/// `new` in the case of `old`: `foo`, `Foo` and `FOO` carry over, and in names of several parts
/// (`foo_bar`, `fooBar`, `foo-bar`) each part follows the part at the same place.
///
/// When there are more parts in `new` than in `old`, the rest follows the last one; a replacement of
/// several parts for a single small word keeps its own humps (`foo` to `barBaz`), and a match in mixed
/// case leaves the replacement as it is written.
pub fn preserve(old: &str, new: &str) -> String {
    let mut styles: Vec<Style> = parts(old).into_iter().filter_map(|range| old.get(range)).filter_map(Style::of).collect();
    let shouting = styles.contains(&Style::Upper) && styles.iter().all(|s| matches!(s, Style::Upper | Style::Letter));
    if shouting {
        return new.to_uppercase();
    }
    let new_parts = parts(new);
    // `I_O` for `x_y`: only single letters, all of them capitals.
    if styles.len() > 1 && styles.iter().all(|s| *s == Style::Letter) {
        styles.fill(Style::Upper);
    }
    let single = styles.len() == 1;
    let mut out = String::with_capacity(new.len());
    let mut at = 0;
    for (i, range) in new_parts.iter().enumerate() {
        out.push_str(new.get(at..range.start).unwrap_or_default());
        let part = new.get(range.clone()).unwrap_or_default();
        match styles.get(i).or(styles.last()) {
            Some(style) if i == 0 || !single => style.apply(part, &mut out),
            _ => out.push_str(part),
        }
        at = range.end;
    }
    out.push_str(new.get(at..).unwrap_or_default());
    out
}

/// The parts of a name: runs of letters and digits, cut before each hump (`parseHTMLFile` is `parse`,
/// `HTML`, `File`).
fn parts(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut start = None;
    let mut last = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if !c.is_alphanumeric() {
            // What is neither ASCII nor space can be a combining mark, which belongs to the letter before it.
            if c.is_ascii() || c.is_whitespace() {
                out.extend(start.take().map(|start| start..at));
            }
            continue;
        }
        let before = last.replace(c);
        let before_small = chars.peek().is_some_and(|(_, after)| after.is_lowercase());
        let hump = c.is_uppercase()
            && before.is_some_and(|before: char| before.is_lowercase() || before.is_numeric() || before.is_uppercase() && before_small);
        match start {
            Some(from) if hump => {
                out.push(from..at);
                start = Some(at);
            }
            None => start = Some(at),
            _ => {}
        }
    }
    out.extend(start.map(|start| start..text.len()));
    out
}
