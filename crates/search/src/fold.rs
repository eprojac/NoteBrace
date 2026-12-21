//! When two characters are the same although their case differs.

/// The character that stands for `c` and all its other cases: two characters are the same without case
/// when they fold to the same one.
///
/// This is Unicode's simple folding, one character for one character, as the regular expression
/// engine does it: `Σ`, `σ` and `ς` are one letter, so are `ß` and `ẞ`, but not `ß` and `ss`. The
/// Turkish `İ` and `ı` are letters of their own.
pub(crate) fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    match c {
        'ı' => c,
        // Two ways to write the same letter, with capitals of several characters.
        '\u{1FD3}' => '\u{390}',
        '\u{1FE3}' => '\u{3B0}',
        '\u{FB05}' => '\u{FB06}',
        _ => {
            let upper = single(c.to_uppercase()).unwrap_or(c);
            single(upper.to_lowercase()).unwrap_or(upper)
        }
    }
}

/// False when no other character is the same without case.
pub(crate) fn has_case(c: char) -> bool {
    !c.to_lowercase().eq([c]) || !c.to_uppercase().eq([c])
}

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn letters_fold_as_the_regular_expression_engine_folds_them() {
        let chars = || ('\0'..=char::MAX).filter(|c| !matches!(c, '\0'..' ') && *c != '\u{7F}');
        let cased: Vec<char> = chars().filter(|c| has_case(*c)).collect();
        assert!(cased.len() > 2_800);
        let text: String = cased.iter().collect();
        // Characters younger than the engine's tables are left out, and their partners with them.
        let unknown = regex::Regex::new(r"\p{Cn}").unwrap();
        let mut same: HashMap<char, Vec<char>> = HashMap::new();
        cased.iter().for_each(|c| same.entry(fold(*c)).or_default().push(*c));
        for c in &cased {
            let ours = &same[&fold(*c)];
            if ours.iter().any(|c| unknown.is_match(c.encode_utf8(&mut [0; 4]))) {
                continue;
            }
            let regex = regex::Regex::new(&format!("(?i:{c})")).unwrap();
            let theirs: Vec<char> = regex.find_iter(&text).flat_map(|m| m.as_str().chars()).collect();
            assert_eq!(*ours, theirs, "{c} U+{:04X}", *c as u32);
        }
        // Nothing else has a partner.
        let mut plain = String::from("(?i:[");
        chars().filter(|c| !has_case(*c) && c.is_alphanumeric()).for_each(|c| plain.push(c));
        plain.push_str("])");
        let plain = regex::RegexBuilder::new(&plain).size_limit(1 << 26).build().unwrap();
        assert_eq!(plain.find(&text).map(|m| m.as_str()), None);
    }
}
