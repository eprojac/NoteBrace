//! Short forms of style rules.

/// What a number without a unit means for a property.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Px,
    /// A plain number, such as a `z-index`.
    None,
    Ms,
    /// Not a number but a colour.
    Color,
}

const PROPERTIES: &[(&str, &str, Unit)] = &[
    ("m", "margin", Unit::Px),
    ("mt", "margin-top", Unit::Px),
    ("mr", "margin-right", Unit::Px),
    ("mb", "margin-bottom", Unit::Px),
    ("ml", "margin-left", Unit::Px),
    ("mi", "margin-inline", Unit::Px),
    ("mk", "margin-block", Unit::Px),
    ("p", "padding", Unit::Px),
    ("pt", "padding-top", Unit::Px),
    ("pr", "padding-right", Unit::Px),
    ("pb", "padding-bottom", Unit::Px),
    ("pl", "padding-left", Unit::Px),
    ("pi", "padding-inline", Unit::Px),
    ("pk", "padding-block", Unit::Px),
    ("w", "width", Unit::Px),
    ("h", "height", Unit::Px),
    ("mw", "max-width", Unit::Px),
    ("mh", "max-height", Unit::Px),
    ("miw", "min-width", Unit::Px),
    ("mih", "min-height", Unit::Px),
    ("t", "top", Unit::Px),
    ("r", "right", Unit::Px),
    ("b", "bottom", Unit::Px),
    ("l", "left", Unit::Px),
    ("in", "inset", Unit::Px),
    ("g", "gap", Unit::Px),
    ("rg", "row-gap", Unit::Px),
    ("cg", "column-gap", Unit::Px),
    ("bd", "border", Unit::Px),
    ("bw", "border-width", Unit::Px),
    ("br", "border-radius", Unit::Px),
    ("bc", "border-color", Unit::Color),
    ("ol", "outline", Unit::Px),
    ("oo", "outline-offset", Unit::Px),
    ("c", "color", Unit::Color),
    ("bg", "background", Unit::Color),
    ("bgc", "background-color", Unit::Color),
    ("ac", "accent-color", Unit::Color),
    ("fs", "font-size", Unit::Px),
    ("fw", "font-weight", Unit::None),
    ("ff", "font-family", Unit::None),
    ("lh", "line-height", Unit::None),
    ("ls", "letter-spacing", Unit::Px),
    ("ti", "text-indent", Unit::Px),
    ("z", "z-index", Unit::None),
    ("o", "opacity", Unit::None),
    ("or", "order", Unit::None),
    ("fg", "flex-grow", Unit::None),
    ("fsh", "flex-shrink", Unit::None),
    ("fb", "flex-basis", Unit::Px),
    ("fx", "flex", Unit::None),
    ("gtc", "grid-template-columns", Unit::Px),
    ("gtr", "grid-template-rows", Unit::Px),
    ("gc", "grid-column", Unit::None),
    ("gr", "grid-row", Unit::None),
    ("ar", "aspect-ratio", Unit::None),
    ("ts", "transition", Unit::Ms),
    ("td", "transition-duration", Unit::Ms),
];

const WHOLE: &[(&str, &str)] = &[
    ("db", "display: block"),
    ("dn", "display: none"),
    ("di", "display: inline"),
    ("dib", "display: inline-block"),
    ("df", "display: flex"),
    ("dif", "display: inline-flex"),
    ("dg", "display: grid"),
    ("dc", "display: contents"),
    ("pos", "position: ${1|relative,absolute,fixed,sticky,static|}"),
    ("psa", "position: absolute"),
    ("psr", "position: relative"),
    ("psf", "position: fixed"),
    ("pss", "position: sticky"),
    ("fdc", "flex-direction: column"),
    ("fdr", "flex-direction: row"),
    ("fwr", "flex-wrap: wrap"),
    ("aic", "align-items: center"),
    ("ais", "align-items: start"),
    ("aie", "align-items: end"),
    ("ait", "align-items: stretch"),
    ("jcc", "justify-content: center"),
    ("jcs", "justify-content: start"),
    ("jce", "justify-content: end"),
    ("jcb", "justify-content: space-between"),
    ("jca", "justify-content: space-around"),
    ("pic", "place-items: center"),
    ("pcc", "place-content: center"),
    ("tac", "text-align: center"),
    ("tal", "text-align: left"),
    ("tar", "text-align: right"),
    ("tas", "text-align: start"),
    ("tdn", "text-decoration: none"),
    ("tdu", "text-decoration: underline"),
    ("ttu", "text-transform: uppercase"),
    ("ttc", "text-transform: capitalize"),
    ("ttn", "text-transform: none"),
    ("toe", "text-overflow: ellipsis"),
    ("wsn", "white-space: nowrap"),
    ("wsp", "white-space: pre-wrap"),
    ("fwb", "font-weight: bold"),
    ("fwn", "font-weight: normal"),
    ("fsi", "font-style: italic"),
    ("oh", "overflow: hidden"),
    ("oa", "overflow: auto"),
    ("ov", "overflow: visible"),
    ("cup", "cursor: pointer"),
    ("pen", "pointer-events: none"),
    ("usn", "user-select: none"),
    ("bxb", "box-sizing: border-box"),
    ("lsn", "list-style: none"),
    ("vh", "visibility: hidden"),
    ("bdn", "border: none"),
    ("bs", "box-shadow: ${1:0} ${2:1px} ${3:4px} ${4:rgb(0 0 0 / 20%)}"),
];

pub(super) fn expand(abbr: &str) -> Option<String> {
    let mut lines = Vec::new();
    let mut next_stop = 1;
    for part in abbr.split('+') {
        lines.push(rule(part, &mut next_stop)?);
    }
    Some(lines.join("\n"))
}

fn rule(abbr: &str, next_stop: &mut u32) -> Option<String> {
    let (abbr, important) = match abbr.strip_suffix('!') {
        Some(abbr) => (abbr, " !important"),
        None => (abbr, ""),
    };
    if let Some((_, text)) = WHOLE.iter().find(|(short, _)| *short == abbr) {
        return Some(format!("{}{important};", numbered_from(text, next_stop)));
    }
    let end = abbr.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(abbr.len());
    let (name, value) = abbr.split_at_checked(end)?;
    // "ma" is "margin: auto": the longest name that leaves a known word.
    let found = PROPERTIES.iter().find(|(short, ..)| *short == name);
    let Some((_, property, unit)) = found else {
        let (_, property, _) = PROPERTIES.iter().find(|(short, _, unit)| *unit == Unit::Px && name.strip_suffix('a') == Some(short))?;
        return value.is_empty().then(|| format!("{property}: auto{important};"));
    };
    let value = value.strip_prefix(':').unwrap_or(value);
    if value.is_empty() {
        let stop = *next_stop;
        *next_stop += 1;
        return Some(format!("{property}: ${{{stop}}}{important};"));
    }
    let value = if value.starts_with('#') { color(value)? } else { numbers(value, *unit)? };
    Some(format!("{property}: {value}{important};"))
}

/// The stops of a rule, which count from 1, with the numbers that are free.
fn numbered_from(text: &str, next_stop: &mut u32) -> String {
    let mut pieces = text.split("${");
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        out.push_str(&format!("${{{next_stop}{}", piece.trim_start_matches(|c: char| c.is_ascii_digit())));
        *next_stop += 1;
    }
    out
}

/// `#f00`, `#f` (three times the same), `#ff000080`.
fn color(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        1 => Some(format!("#{}", digits.repeat(3))),
        2 => Some(format!("#{}", digits.repeat(3))),
        3 | 4 | 6 | 8 => Some(value.to_string()),
        _ => None,
    }
}

/// `10-20` is two values, `10--20` the second of them negative.
fn numbers(value: &str, unit: Unit) -> Option<String> {
    if unit == Unit::Color {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut rest = value;
    while !rest.is_empty() {
        if out.len() >= 4 {
            return None;
        }
        if !out.is_empty() {
            rest = rest.strip_prefix('-')?;
        }
        let (minus, digits) = match rest.strip_prefix('-') {
            Some(digits) => ("-", digits),
            None => ("", rest),
        };
        let mut dot = false;
        let end = digits.find(|c: char| !(c.is_ascii_digit() || (c == '.' && !std::mem::replace(&mut dot, true)))).unwrap_or(digits.len());
        let (number, after) = digits.split_at_checked(end)?;
        if !number.bytes().any(|b| b.is_ascii_digit()) || number.ends_with('.') {
            return None;
        }
        let end = after.find('-').unwrap_or(after.len());
        let (suffix, after) = after.split_at_checked(end)?;
        let is_zero = number.bytes().all(|b| matches!(b, b'0' | b'.'));
        let suffix = match suffix {
            "" if is_zero => "",
            "" => match unit {
                Unit::Px => "px",
                Unit::Ms => "ms",
                Unit::None | Unit::Color => "",
            },
            "p" | "%" => "%",
            "r" | "rem" => "rem",
            "e" | "em" => "em",
            "x" | "px" => "px",
            "f" | "fr" => "fr",
            "s" => "s",
            "vw" | "vh" | "dvh" | "dvw" | "svh" | "lvh" | "ch" | "ex" | "pt" | "cm" | "mm" | "ms" | "deg" | "cqw" | "cqi" => suffix,
            _ => return None,
        };
        let lead = if number.starts_with('.') { "0" } else { "" };
        out.push(format!("{minus}{lead}{number}{suffix}"));
        rest = after;
    }
    Some(out.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn css(abbr: &str) -> String {
        expand(abbr).unwrap_or_else(|| panic!("{abbr}"))
    }

    #[test]
    fn numbers_get_the_unit_that_fits() {
        assert_eq!(css("m10"), "margin: 10px;");
        assert_eq!(css("p1.5r-2e"), "padding: 1.5rem 2em;");
        assert_eq!(css("w100%"), "width: 100%;");
        assert_eq!(css("w50p"), "width: 50%;");
        assert_eq!(css("m0-5"), "margin: 0 5px;");
        assert_eq!(css("mt-10"), "margin-top: -10px;");
        assert_eq!(css("m10--20"), "margin: 10px -20px;");
        assert_eq!(css("z5"), "z-index: 5;");
        assert_eq!(css("o.5"), "opacity: 0.5;");
        assert_eq!(css("fw700"), "font-weight: 700;");
        assert_eq!(css("td200"), "transition-duration: 200ms;");
        assert_eq!(css("h100dvh"), "height: 100dvh;");
        assert_eq!(css("lh20x"), "line-height: 20px;");
        assert_eq!(css("gtc1f-2fr"), "grid-template-columns: 1fr 2fr;");
        assert_eq!(css("td2s"), "transition-duration: 2s;");
    }

    #[test]
    fn colours_keywords_and_important_rules() {
        assert_eq!(css("c#f00"), "color: #f00;");
        assert_eq!(css("bgc#e"), "background-color: #eee;");
        assert_eq!(css("bd:1"), "border: 1px;");
        assert_eq!(css("db"), "display: block;");
        assert_eq!(css("ma"), "margin: auto;");
        assert_eq!(css("m10!"), "margin: 10px !important;");
    }

    #[test]
    fn a_name_alone_leaves_a_stop_and_rules_can_be_joined() {
        assert_eq!(css("m"), "margin: ${1};");
        assert_eq!(css("m10+p+c"), "margin: 10px;\npadding: ${1};\ncolor: ${2};");
        let shadow = "box-shadow: ${2:0} ${3:1px} ${4:4px} ${5:rgb(0 0 0 / 20%)};";
        assert_eq!(css("m+bs+p"), format!("margin: ${{1}};\n{shadow}\npadding: ${{6}};"));
        assert_eq!(css("pos+t!"), "position: ${1|relative,absolute,fixed,sticky,static|};\ntop: ${2} !important;");
    }

    #[test]
    fn other_words_are_left_alone() {
        for abbr in ["margin", "x10", "m10q", "m1.2.3", "m1.", "m-", "m10-", "c10", "c#ggg", "c#12345", "m1-2-3-4-5", "+", "m10+", "é", "!", "M10"] {
            assert_eq!(expand(abbr), None, "{abbr}");
        }
    }

    #[test]
    fn no_short_form_is_listed_twice() {
        let mut seen = std::collections::HashSet::new();
        for short in PROPERTIES.iter().map(|p| p.0).chain(WHOLE.iter().map(|w| w.0)) {
            assert!(seen.insert(short), "{short}");
        }
        for (_, text) in WHOLE {
            crate::snippet::parse(text).unwrap();
        }
    }
}
