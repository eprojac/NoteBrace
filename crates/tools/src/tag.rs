//! Tags of HTML, XML and the languages that embed them (JSX, Vue, Svelte, PHP pages).
//!
//! The text is read once from the start, tolerantly: comments, scripts, quoted values and template
//! braces are skipped, unclosed and stray tags are put up with.

mod scan;

use std::ops::Range;

use scan::{Element, Scan};

/// The tag that closes the innermost element still open at the end of `before`, such as `</div>`.
/// Elements that never have content (`<br>`) are passed over, and so are types in TypeScript
/// (`useState<string>`). An unfinished tag at the end, such as `</`, does not count.
pub fn close_tag(before: &str) -> Option<String> {
    let scan = Scan::new(before);
    let name = scan.open.iter().rev().find(|tag| !scan.is_void(tag) && !scan.is_type(tag)).map(|tag| tag.name.clone())?;
    Some(format!("</{}>", crate::util::slice(before, name)))
}

/// The names in the opening and the closing tag of one element, as byte ranges: the element whose tag
/// `offset` is in, else the innermost one around `offset`. `None` in a tag without a partner.
pub fn matching_tag(text: &str, offset: usize) -> Option<(Range<usize>, Range<usize>)> {
    let scan = Scan::new(text);
    let inside = |tag: &Range<usize>| tag.start < offset && offset < tag.end;
    let names = |element: &Element| (element.open.name.clone(), element.close.name.clone());
    if let Some(tag) = scan.tag_at(offset) {
        return scan.elements.iter().find(|e| e.open.range == tag || e.close.range == tag).map(names);
    }
    let around = scan.elements.iter().filter(|e| inside(&(e.open.range.start..e.close.range.end)));
    around.min_by_key(|e| e.close.range.end - e.open.range.start).map(names)
}

/// The innermost element around a selection, as the range between its tags and the range with them.
/// An element that is selected exactly, with its tags, is passed over, so that asking again with
/// the result goes outwards: first the content, then the element, then what is around it.
pub fn enclosing(text: &str, sel: Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let sel = sel.start.min(sel.end)..sel.end.max(sel.start);
    let scan = Scan::new(text);
    let ranges = scan.elements.iter().map(|e| (e.open.range.end..e.close.range.start, e.open.range.start..e.close.range.end));
    let around = ranges.filter(|(_, outer)| {
        if sel.is_empty() {
            outer.start < sel.start && sel.end < outer.end
        } else {
            outer.start <= sel.start && sel.end <= outer.end && *outer != sel
        }
    });
    around.min_by_key(|(_, outer)| outer.len())
}

/// Puts an element around the text. `tag` may carry attributes: `div class="note"`. Also returns
/// where the two names are, so that they can be edited together. A tag that was typed as `<b>`,
/// `</b>` or `<b/>` is an element `b`.
pub fn wrap(text: &str, tag: &str) -> (String, Vec<Range<usize>>) {
    let tag = tag.trim().trim_start_matches('<').trim_end_matches('>').trim_start_matches('/').trim();
    // The slash in "a href=/x/" belongs to the address.
    let closed = tag.strip_suffix('/').filter(|rest| rest.ends_with(char::is_whitespace) || !rest.contains(char::is_whitespace));
    let tag = closed.unwrap_or(tag).trim_end();
    let name = tag.split(char::is_whitespace).next().unwrap_or("");
    let out = format!("<{tag}>{text}</{name}>");
    let close = out.len() - 1 - name.len();
    let names = vec![1..1 + name.len(), close..close + name.len()];
    (out, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with `|` taken out, and where it was.
    fn caret(text: &str) -> (String, usize) {
        (text.replacen('|', "", 1), text.find('|').unwrap())
    }

    fn pair(text: &str) -> Option<(String, String)> {
        let (text, at) = caret(text);
        let (a, b) = matching_tag(&text, at)?;
        assert!(a.end < b.start && text[..b.start].ends_with("</"));
        Some((format!("{}@{}", &text[a.clone()], a.start), format!("{}@{}", &text[b.clone()], b.start)))
    }

    fn close(text: &str) -> Option<String> {
        close_tag(text)
    }

    #[test]
    fn the_innermost_open_element_is_closed() {
        assert_eq!(close("<div><p>a</p><b>x").unwrap(), "</b>");
        assert_eq!(close("<div><p>a</p>").unwrap(), "</div>");
        assert_eq!(close("<div><br><img src=x>é</").unwrap(), "</div>");
        assert_eq!(close("<div></div>"), None);
        assert_eq!(close(""), None);
        assert_eq!(close("a < b and c > d"), None);
        assert_eq!(close("<div></b>").unwrap(), "</div>", "a stray end tag closes nothing");
        assert_eq!(close("<section><div </").unwrap(), "</section>");
    }

    #[test]
    fn markup_inside_comments_values_and_scripts_does_not_count() {
        assert_eq!(close("<a title=\"<b>\" x='>'><!-- <i> -->").unwrap(), "</a>");
        assert_eq!(close("<!doctype html><script>if (a<b) x('</div>')").unwrap(), "</script>");
        assert_eq!(close("<p><script>a<b</script><style>a>b{}</style>").unwrap(), "</p>");
        assert_eq!(close("<p><?php echo '<b>'; ?><% <i> %>").unwrap(), "</p>");
        assert_eq!(close("<x><![CDATA[ <y> ]]>").unwrap(), "</x>");
    }

    #[test]
    fn xml_has_no_empty_elements_and_keeps_letter_case() {
        assert_eq!(close("<?xml version=\"1.0\"?><rss><link>").unwrap(), "</link>");
        assert_eq!(close("<?xml version=\"1.0\"?><A><a></A>"), None);
        assert_eq!(close("<svg:g><svg:path/>").unwrap(), "</svg:g>");
        assert_eq!(close("<DIV><BR></div>"), None);
    }

    #[test]
    fn jsx_attributes_components_and_fragments_are_understood() {
        assert_eq!(close("return (<List onClick={() => a > b} {...{x: '}'}}>").unwrap(), "</List>");
        assert_eq!(close("<><Link to=\"/\">").unwrap(), "</Link>", "a component is not the empty HTML element");
        assert_eq!(close("<><Foo.Bar a={1}/>").unwrap(), "</>");
        assert_eq!(close("<a href=http://x.com/>").unwrap(), "</a>", "the slash belongs to the address");
        assert_eq!(close("<A>{/* <b> */}{/* {1} */}").unwrap(), "</A>", "a comment");
        assert_eq!(close("<A>{/* <b>").unwrap(), "</b>", "a comment without an end is none");
        assert_eq!(close("const [a] = useState<string>(''); let b: Map<Foo, Bar>; f(<p></p>"), None, "types are not elements");
        assert_eq!(close("<p>text<b>bold").unwrap(), "</b>");
    }

    #[test]
    fn a_tag_finds_its_partner_from_both_ends() {
        for text in
            ["<|div a='>'><div></div></div>", "<div a=|'>'><div></div></div>", "<div a='>'><div></div></d|iv>", "|<div a='>'><div></div></div>"]
        {
            assert_eq!(pair(text), Some(("div@1".into(), "div@24".into())), "{text}");
        }
        assert_eq!(pair("<DIV>a</d|iv>"), Some(("DIV@1".into(), "div@8".into())));
        assert_eq!(pair("<Div>a</d|iv>"), Some(("Div@1".into(), "div@8".into())), "HTML does not care about letter case");
        assert_eq!(pair("<Link><link></L|ink>"), Some(("Link@1".into(), "Link@14".into())), "but the same letters go first");
        assert_eq!(pair("<?xml?><Div>a</d|iv>"), None);
    }

    #[test]
    fn away_from_tags_the_element_around_is_found() {
        assert_eq!(pair("<ul><li>é|</li></ul>").unwrap().0, "li@5");
        assert_eq!(pair("<ul>|é<li></li></ul>").unwrap().0, "ul@1");
        assert_eq!(pair("<p>a</p>| b"), None);
        assert_eq!(pair("<p><b|r></p>"), None, "a tag without a partner has none");
        assert_eq!(pair("<p><!-- | --></p>").unwrap().0, "p@1");
        assert_eq!(matching_tag("<p></p>", 1000), None);
    }

    #[test]
    fn selections_grow_from_the_content_outwards() {
        let text = "<ul><li>one</li></ul>";
        let (inner, outer) = enclosing(text, 9..9).unwrap();
        assert_eq!((&text[inner.clone()], &text[outer.clone()]), ("one", "<li>one</li>"));
        assert_eq!(enclosing(text, inner.clone()).unwrap(), (inner, outer.clone()), "the content is still inside");
        let (inner, outer) = enclosing(text, outer).unwrap();
        assert_eq!((&text[inner], &text[outer.clone()]), ("<li>one</li>", text));
        assert_eq!(enclosing(text, outer), None);
        assert_eq!(enclosing(text, 0..0), None);
        assert_eq!(enclosing("", 0..0), None);
    }

    #[test]
    fn wrapping_tells_where_the_names_are() {
        let (text, names) = wrap("a é", "div class=\"x\"");
        assert_eq!(text, "<div class=\"x\">a é</div>");
        assert_eq!(names.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(), ["div", "div"]);
        for tag in ["<b>", "b", " b ", "</b>", "<b/>", "b/", "<b />"] {
            assert_eq!(wrap("x", tag).0, "<b>x</b>", "{tag}");
        }
        assert_eq!(wrap("x", "a href=/x/").0, "<a href=/x/>x</a>");
        assert_eq!(wrap("", ""), ("<></>".to_string(), vec![1..1, 4..4]));
    }

    #[test]
    fn hostile_markup_takes_linear_time() {
        let started = std::time::Instant::now();
        let mut texts = vec![format!("{}{}", "<a>".repeat(300_000), "</b>".repeat(300_000)), "<p>x</p>\n".repeat(300_000)];
        for piece in ["<a b={", "<a b='", "<", "</", "<!--", "<a ", "<script>", "<a b=\"x\" c={{{", "<?", "<![CDATA[", "{/*", "{/**/}"] {
            texts.push(piece.repeat(300_000));
            texts.push(piece.repeat(300_000) + "<a>");
        }
        texts.push("<Aa>".repeat(150_000) + &"</aa>".repeat(150_000));
        for text in texts {
            close_tag(&text);
            matching_tag(&text, text.len() / 2);
            enclosing(&text, 10..20);
        }
        assert!(started.elapsed().as_secs() < 15, "{:?}", started.elapsed());
    }
}
