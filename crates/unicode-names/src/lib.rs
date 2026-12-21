//! Stands in for the package `unicode_names2`, the table of the names of all characters.
//!
//! The reader of Python asks it what `"\N{BULLET}"` means. Laying out code leaves the inside of texts as
//! it is, so it is enough to know that there is a name. The real table would add half a megabyte, under a
//! licence that `deny.toml` does not list.

/// A character for every text that can be the name of one.
pub fn character(name: &str) -> Option<char> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '(' | ')');
    (!name.is_empty() && name.chars().all(fits)).then_some(char::REPLACEMENT_CHARACTER)
}

#[cfg(test)]
mod tests {
    use super::character;

    #[test]
    fn names_are_told_from_nonsense() {
        assert!(character("LATIN SMALL LETTER A").is_some() && character("HYPHEN-MINUS").is_some());
        assert!(character("").is_none() && character("a\nb").is_none() && character("{").is_none());
    }
}
