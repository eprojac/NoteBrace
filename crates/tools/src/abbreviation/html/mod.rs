//! Short forms of markup.

mod parse;
mod render;

/// The kinds of markup, which differ in how attributes are written and which names are known.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Flavour {
    Html,
    /// HTML with components (Vue, Svelte).
    Components,
    Jsx,
    Xml,
}

/// One element, or a group of them in parentheses.
#[derive(Default, Debug)]
struct Node {
    /// Empty when it was left out.
    name: String,
    id: String,
    classes: Vec<String>,
    attributes: Vec<(String, Option<String>)>,
    text: Option<String>,
    repeat: Option<usize>,
    children: Vec<Node>,
    is_group: bool,
}

impl Node {
    /// `{text}` with nothing in front of it: no element, only its text.
    fn is_text(&self) -> bool {
        !self.is_group && self.text.is_some() && self.is_unnamed() && self.attributes.is_empty()
    }

    fn is_unnamed(&self) -> bool {
        self.name.is_empty() && self.id.is_empty() && self.classes.is_empty()
    }

    /// Whether there is any element in it.
    fn has_element(&self) -> bool {
        !self.is_group && !self.is_text() || self.children.iter().any(Node::has_element)
    }
}

const ELEMENTS: &str = " a abbr address area article aside audio b base bdi bdo blockquote body br button canvas caption \
cite code col colgroup data datalist dd del details dfn dialog div dl dt em embed fieldset figcaption figure footer form \
h1 h2 h3 h4 h5 h6 head header hgroup hr html i iframe img input ins kbd label legend li link main map mark math menu meta \
meter nav noscript object ol optgroup option output p param picture pre progress q rp rt ruby s samp script search section \
select slot small source span strong style sub summary sup svg table tbody td template textarea tfoot th thead time title tr \
track u ul var video wbr circle clipPath defs ellipse g line linearGradient mask path pattern polygon polyline radialGradient \
rect stop symbol text tspan use ";

/// Words that are hardly ever meant as anything but an element, also between JavaScript.
const SURE: &str = " div span section article aside nav ul ol li h1 h2 h3 h4 h5 h6 p img br hr tr td th thead tbody strong em svg ";

/// Elements that can be written with a type, such as `input:email`.
const TYPES: &[(&str, &str)] = &[
    (
        "input",
        " button checkbox color date datetime-local email file hidden image month number password radio range reset search submit tel text time url week ",
    ),
    ("button", " button reset submit "),
    ("script", " importmap module "),
    ("ol", " 1 a A i I "),
];

fn listed(list: &str, name: &str) -> bool {
    !name.is_empty() && !name.contains(' ') && list.contains(&format!(" {name} "))
}

pub(super) fn expand(abbr: &str, flavour: Flavour) -> Option<String> {
    if matches!(abbr, "!" | "html:5") && flavour != Flavour::Xml && flavour != Flavour::Jsx {
        let page = crate::snippet::builtin().iter().find(|s| s.trigger == "page" && s.languages.iter().any(|l| l == "html"))?;
        return Some(page.body.clone());
    }
    let nodes = parse::parse(abbr)?;
    // `{name}` alone is a part of a template or of a program.
    if !nodes.iter().any(Node::has_element) {
        return None;
    }
    let alone = match nodes.as_slice() {
        [node] => !node.is_group && node.children.is_empty() && node.repeat.is_none() && node.attributes.is_empty() && node.text.is_none(),
        _ => false,
    };
    let bare = alone && nodes.iter().all(|node| node.id.is_empty() && node.classes.is_empty());
    if !nodes.iter().all(|node| fits(node, flavour, alone, bare)) {
        return None;
    }
    render::render(&nodes, flavour)
}

/// Whether the names are elements of the language. This keeps `file.name` and `x+y` what they are.
fn fits(node: &Node, flavour: Flavour, alone: bool, bare: bool) -> bool {
    let name = node.name.as_str();
    let (base, kind) = name.split_once(':').map_or((name, None), |(base, kind)| (base, Some(kind)));
    let fits = match flavour {
        _ if node.is_group || node.is_text() => true,
        // `.5` and `#1` are numbers.
        _ if name.is_empty() && node.classes.iter().chain([&node.id]).any(|part| part.starts_with(|c: char| c.is_ascii_digit())) => false,
        Flavour::Xml => !name.is_empty() && !bare,
        Flavour::Jsx if bare => listed(SURE, name) || words_of_filler(name).is_some(),
        _ if name.is_empty() => true,
        _ if kind.is_some() => TYPES.iter().any(|(element, types)| *element == base && kind.is_some_and(|kind| listed(types, kind))),
        _ if listed(ELEMENTS, name) || words_of_filler(name).is_some() => true,
        Flavour::Html => name.contains('-') && !bare,
        // `React.useState` is no element with a class.
        Flavour::Jsx | Flavour::Components => !alone && (name.contains('-') || name.starts_with(|c: char| c.is_uppercase())),
    };
    fits && node.children.iter().all(|child| fits_inside(child, flavour))
}

fn fits_inside(node: &Node, flavour: Flavour) -> bool {
    fits(node, flavour, false, false)
}

/// `lorem` and `lorem12`: how many words of filler text are wanted.
fn words_of_filler(name: &str) -> Option<usize> {
    match name.strip_prefix("lorem")? {
        "" => Some(24),
        count if count.len() <= 4 => count.parse().ok().filter(|count| (1..=1000).contains(count)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(abbr: &str) -> String {
        expand(abbr, Flavour::Html).unwrap_or_else(|| panic!("{abbr}"))
    }

    #[test]
    fn one_element_gets_a_stop_inside() {
        assert_eq!(html("div"), "<div>${1}</div>");
        assert_eq!(html("#main"), "<div id=\"main\">${1}</div>");
        assert_eq!(html("p.a.b-c"), "<p class=\"a b-c\">${1}</p>");
        assert_eq!(html("br"), "<br>");
        assert_eq!(html("h1{Über uns}"), "<h1>Über uns</h1>");
    }

    #[test]
    fn repeated_elements_are_numbered() {
        assert_eq!(html("ul>li*3.item{$}"), "<ul>\n\t<li class=\"item\">1</li>\n\t<li class=\"item\">2</li>\n\t<li class=\"item\">3</li>\n</ul>");
        assert_eq!(html("b.x$$*2{$@-}+i{$@5}*2"), "<b class=\"x01\">2</b><b class=\"x02\">1</b><i>5</i><i>6</i>");
        assert_eq!(html("p{\\$5}"), "<p>\\$5</p>");
        assert_eq!(html("ul*2>li{$}"), "<ul>\n\t<li>1</li>\n</ul>\n<ul>\n\t<li>2</li>\n</ul>");
    }

    #[test]
    fn inside_after_up_and_groups() {
        assert_eq!(html("div>p>b^p"), "<div>\n\t<p><b>${1}</b></p>\n\t<p>${2}</p>\n</div>");
        assert_eq!(html("div>p>b^^^p"), "<div>\n\t<p><b>${1}</b></p>\n</div>\n<p>${2}</p>");
        assert_eq!(html("(dl>dt+dd)*2"), "<dl>\n\t<dt>${1}</dt>\n\t<dd>${2}</dd>\n</dl>\n<dl>\n\t<dt>${3}</dt>\n\t<dd>${4}</dd>\n</dl>");
        assert_eq!(html("div>(p>b)+i"), "<div>\n\t<p><b>${1}</b></p>\n\t<i>${2}</i>\n</div>");
        assert_eq!(html("(div>p)>b"), "<div>\n\t<p>${1}</p>\n\t<b>${2}</b>\n</div>", "into the element that the group ends with");
    }

    #[test]
    fn missing_names_fit_the_element_around() {
        assert_eq!(html("ul>.a"), "<ul>\n\t<li class=\"a\">${1}</li>\n</ul>");
        assert_eq!(html("table>.r>.c"), "<table>\n\t<tr class=\"r\">\n\t\t<td class=\"c\">${1}</td>\n\t</tr>\n</table>");
        assert_eq!(html("p>.x"), "<p><span class=\"x\">${1}</span></p>");
        assert_eq!(html("dl>.x"), "<dl>\n\t<dt class=\"x\">${1}</dt>\n</dl>");
        assert_eq!(html("datalist>.x{y}"), "<datalist>\n\t<option class=\"x\" value=\"${1}\">y</option>\n</datalist>");
    }

    #[test]
    fn attributes_have_defaults_and_can_be_given() {
        assert_eq!(html("a{go}"), "<a href=\"${1}\">go</a>");
        assert_eq!(html("a[href=/x title=\"a b\" hidden download]"), "<a href=\"/x\" title=\"a b\" hidden download=\"${1}\">${2}</a>");
        assert_eq!(html("img"), "<img src=\"${1}\" alt=\"${2}\">");
        assert_eq!(html("input:email"), "<input type=\"email\" name=\"${1}\">");
        assert_eq!(html("button:submit{Go}"), "<button type=\"submit\">Go</button>");
        assert_eq!(html("a[title='say \"x\"' href=]"), "<a href=\"${1}\" title='say \"x\"'>${2}</a>");
        assert_eq!(html("td[colspan=$]*2"), "<td colspan=\"1\">${1}</td>\n<td colspan=\"2\">${2}</td>");
    }

    #[test]
    fn jsx_and_xml_write_it_their_way() {
        let jsx = |abbr: &str| expand(abbr, Flavour::Jsx);
        assert_eq!(jsx("label.a[for=x]>img").unwrap(), "<label className=\"a\" htmlFor=\"x\"><img src=\"${1}\" alt=\"${2}\" /></label>");
        assert_eq!(jsx("Card[onClick={() => go(1)}]>p").unwrap(), "<Card onClick={() => go(1)\\}>\n\t<p>${1}</p>\n</Card>");
        assert_eq!((jsx("React.useState"), jsx("data"), jsx("i")), (None, None, None));
        let xml = |abbr: &str| expand(abbr, Flavour::Xml);
        assert_eq!(xml("item*2>link{$}").unwrap(), "<item>\n\t<link>1</link>\n</item>\n<item>\n\t<link>2</link>\n</item>");
        assert_eq!(xml("svg:g[id=a]").unwrap(), "<svg:g id=\"a\">${1}</svg:g>");
        assert_eq!((xml("word"), xml(".a")), (None, None));
        assert!(expand("MyCard>p", Flavour::Components).unwrap().starts_with("<MyCard>"));
    }

    #[test]
    fn filler_text_has_the_wanted_number_of_words() {
        let text = html("p>lorem12");
        let inner = text.strip_prefix("<p>").unwrap().strip_suffix("</p>").unwrap();
        assert_eq!(inner.split(' ').count(), 12);
        assert!(inner.starts_with(char::is_uppercase) && inner.ends_with('.'));
        let two = html("p*2>lorem3");
        assert_ne!(two.lines().next(), two.lines().nth(1), "repeated text differs");
    }

    #[test]
    fn text_stands_between_elements() {
        assert_eq!(html("p>{See }+a{here}+{ or }+b{there}"), "<p>See <a href=\"${1}\">here</a> or <b>there</b></p>");
        assert_eq!(html("p{one }>b{two}"), "<p>one <b>two</b></p>");
        assert_eq!(html("ul>{x}+li"), "<ul>\n\tx\n\t<li>${1}</li>\n</ul>");
        assert_eq!(html("div{x}>p"), "<div>\n\tx\n\t<p>${1}</p>\n</div>");
        assert_eq!(html("p>({$ }+i)*2"), "<p>1 <i>${1}</i>2 <i>${2}</i></p>");
        assert_eq!(html("p>lorem2*2"), "<p>Lorem ipsum. Dolor sit.</p>");
        assert_eq!(expand("a>{x}", Flavour::Xml).unwrap(), "<a>x</a>");
    }

    #[test]
    fn a_type_is_only_for_elements_that_have_one() {
        assert_eq!(html("script:module"), "<script type=\"module\">${1}</script>");
        assert_eq!(html("ol:a"), "<ol type=\"a\">${1}</ol>");
        assert!(html("html:5").starts_with("<!doctype html>"));
    }

    #[test]
    fn ordinary_text_is_no_abbreviation() {
        for text in [
            "{user}",
            "{{user}}",
            "{a}+{b}",
            "({a})*2",
            ".5",
            "#1",
            ".5+.3",
            "a:hover",
            "input:hover",
            "html:6",
            "div:",
            "hello",
            "file.name",
            "x+y",
            "well-known",
            "a>",
            ">a",
            "a+",
            "(a",
            "a)",
            "a b",
            "a[x",
            "a{x",
            "p**2",
            "p*",
            "p.",
            "#",
            "a>b>",
            "*3",
            "é",
            "a*0",
            "{",
            "()",
            "p*2*3",
        ] {
            assert_eq!(expand(text, Flavour::Html), None, "{text}");
        }
    }

    #[test]
    fn huge_results_are_refused() {
        assert_eq!(expand("p*99999999999999999999", Flavour::Html), None);
        assert_eq!(expand("((p*900)*900)*900", Flavour::Html), None);
        assert_eq!(expand(&format!("{}p{}", "(".repeat(400), ")".repeat(400)), Flavour::Html), None);
        assert_eq!(expand(&["p"; 400].join(">"), Flavour::Html), None);
    }
}
