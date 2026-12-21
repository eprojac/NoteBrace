//! Abbreviations: `ul>li*3.item{$}` to markup, `m10` to a style rule. A small grammar of our own.

mod css;
mod html;

/// Longest abbreviation that is looked at.
const MAX_LENGTH: usize = 1000;

/// Expands an abbreviation to a snippet body (see [`crate::snippet`]). `None` when the text is not an
/// abbreviation in that language.
///
/// Markup (HTML, XML, JSX, Vue, Svelte, PHP pages):
///
/// | Written | Meaning |
/// |---|---|
/// | `p`, `#main`, `.note`, `p#a.b.c` | an element with id and classes; without a name one that fits |
/// | `[href=x title="a b" hidden]` | attributes |
/// | `{text}` | text, also between elements: `p>{See }+a{here}` |
/// | `a>b`, `a+b`, `a>b^c` | inside, after, one level up |
/// | `(a>b)+c` | a group |
/// | `a*3` | repeated; `$` is the number, `$$$` is `001`, `$@5` starts at 5, `$@-` counts down |
/// | `input:email`, `button:submit` | with that type |
/// | `!`, `html:5` | a whole HTML page |
/// | `lorem12` | twelve words of filler text |
///
/// A plain word is only expanded when it is an HTML element.
///
/// Styles (CSS, SCSS, Less): `m10` is `margin: 10px;`, `p1.5r-2e` is `padding: 1.5rem 2em;`, `w100%`,
/// `c#f00`, `db` is `display: block;`, `m10!` is important and `m10+p5` gives two rules.
pub fn expand(abbr: &str, language: &str) -> Option<String> {
    let abbr = abbr.trim();
    if abbr.is_empty() || abbr.len() > MAX_LENGTH {
        return None;
    }
    let language = language.to_ascii_lowercase();
    match language.as_str() {
        "css" | "scss" | "less" => css::expand(abbr),
        "html" | "php" => html::expand(abbr, html::Flavour::Html),
        "vue" | "svelte" => html::expand(abbr, html::Flavour::Components),
        "jsx" | "tsx" => html::expand(abbr, html::Flavour::Jsx),
        "xml" => html::expand(abbr, html::Flavour::Xml),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_languages_and_senseless_texts_have_no_abbreviations() {
        for (abbr, language) in [("p", "rust"), ("", "html"), ("   ", "css"), ("ul>li", "python"), ("m10", "html")] {
            assert_eq!(expand(abbr, language), None, "{abbr} {language}");
        }
        assert_eq!(expand(&"p>".repeat(10_000), "html"), None);
    }

    #[test]
    fn every_expansion_is_a_valid_snippet() {
        for abbr in ["!", "ul>li*3.item{$}", "a[title=\"a}b$\"]{x\\$y}", "form>input:email+button:submit{Go}", "lorem30", "table>tr*2>td*3"] {
            let body = expand(abbr, "html").unwrap_or_else(|| panic!("{abbr}"));
            crate::snippet::parse(&body).unwrap_or_else(|e| panic!("{abbr}: {e}\n{body}"));
        }
    }
}
