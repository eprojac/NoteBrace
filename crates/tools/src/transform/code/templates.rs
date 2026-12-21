//! Code in a page that a server or a script puts something else in place of: `<?php ... ?>`, `<% ... %>`,
//! `{% ... %}`, `{{ ... }}` and `{# ... #}`. White space in it can mean anything, so nobody gets to see it:
//! while a page is laid out, every piece of it is one word of the same length, and every place stays.

use std::ops::Range;

use super::Trouble;
use super::markup::{Kind, pieces};

/// These can be anywhere.
const EVERYWHERE: &[(&str, &str)] = &[("<?", "?>"), ("<%", "%>"), ("{%", "%}")];
/// These are ordinary code in a script or a style.
const IN_TEXT: &[(&str, &str)] = &[("{{", "}}"), ("{#", "#}")];

/// A page with words in place of the code in it.
pub(super) struct Page<'t> {
    pub text: String,
    /// The code, in its order.
    pub codes: Vec<&'t str>,
    /// Every one of those words begins with this letter, which is nowhere else.
    letter: char,
}

impl<'t> Page<'t> {
    pub fn of(text: &'t str) -> Result<Self, Trouble> {
        // These have no meaning of their own, and each takes three bytes.
        let letter = ('\u{e000}'..='\u{f8ff}').find(|c| !text.contains(*c)).unwrap_or_default();
        let anywhere = places(text, EVERYWHERE);
        let page = with_words(text, &anywhere, letter);
        let scripts: Vec<Range<usize>> = pieces(&page, false)?.iter().filter(|p| p.kind == Kind::Raw).map(|p| p.at..p.at + p.raw.len()).collect();
        let mut rest = places(&page, IN_TEXT);
        rest.retain(|r| !scripts.get(..scripts.partition_point(|s| s.start <= r.start)).and_then(<[_]>::last).is_some_and(|s| r.start < s.end));
        let page = with_words(&page, &rest, letter);
        // One kind can hold the other: what is around both is one word.
        rest.extend(anywhere.into_iter().filter(|a| page.get(a.start..).is_some_and(|p| p.starts_with(letter))));
        rest.sort_by_key(|r| r.start);
        Ok(Self { codes: rest.into_iter().filter_map(|r| text.get(r)).collect(), text: page, letter })
    }

    /// Puts the code back into what was made of the page.
    pub fn put_back(&self, made: &str) -> String {
        let mut out = String::with_capacity(made.len());
        let mut codes = self.codes.iter();
        let mut rest = made;
        while let Some((before, behind)) = rest.split_once(self.letter) {
            let code = codes.next().copied().unwrap_or_default();
            out.push_str(before);
            out.push_str(code);
            rest = behind.get(code.len().saturating_sub(self.letter.len_utf8())..).unwrap_or_default();
        }
        out + rest
    }
}

/// Where code begins and ends. PHP at the end of a file needs no `?>`.
fn places(text: &str, kinds: &[(&str, &str)]) -> Vec<Range<usize>> {
    let mut kinds = kinds.to_vec();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text.get(at..).and_then(|rest| rest.find(['<', '{'])) {
        let start = at + found;
        let rest = text.get(start..).unwrap_or_default();
        at = start + 1;
        let Some(kind) = kinds.iter().position(|(open, _)| rest.starts_with(open)) else { continue };
        let (open, close) = kinds.swap_remove(kind);
        let end = rest.get(open.len()..).and_then(|inside| inside.find(close));
        if let Some(end) = end {
            at = start + open.len() + end + close.len();
            kinds.push((open, close));
        } else if rest.starts_with("<?php") || rest.starts_with("<?=") {
            at = text.trim_end().len();
        } else {
            // Without an end here there is none further on, so nobody looks for it again.
            continue;
        }
        out.push(start..at);
    }
    out
}

/// The text with a word of the same length in every place.
fn with_words(text: &str, places: &[Range<usize>], letter: char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for place in places {
        out.push_str(text.get(from..place.start).unwrap_or_default());
        out.push(letter);
        out.extend(std::iter::repeat_n('x', place.len().saturating_sub(letter.len_utf8())));
        from = place.end;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_in_a_page_is_one_word_and_comes_back() {
        let text = "<?php // a\nb(\"c  d\"); ?><p {% if a > b %}c{%endif%}>\u{e000}{{ \"\u{e9}  \" }}d<%= e %></p>{# <f> #}{{ {% g %} }}{{ h";
        let page = Page::of(text).unwrap();
        assert_eq!(page.text.len(), text.len());
        assert_eq!(
            page.codes,
            ["<?php // a\nb(\"c  d\"); ?>", "{% if a > b %}", "{%endif%}", "{{ \"\u{e9}  \" }}", "<%= e %>", "{# <f> #}", "{{ {% g %} }}"]
        );
        assert_eq!(page.text.split_whitespace().count(), 3, "{}", page.text);
        assert_eq!(page.put_back(&page.text), text);
        assert_eq!(Page::of("{%a%}<p>{#b{{c}}</p>{{d<?php e\n{%f%}\n").unwrap().codes, ["{%a%}", "{{c}}", "<?php e\n{%f%}"]);
        // In a script these are brackets.
        assert_eq!(Page::of("<script>{{a}}</script>{{a}}<style>{{b}}<%c%></style>").unwrap().codes, ["{{a}}", "<%c%>"]);
    }
}
