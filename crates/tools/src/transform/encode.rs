//! Base64, percent encoding and HTML entities.

use crate::util::slice;

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The UTF-8 bytes of the text as Base64, with padding, on one line.
pub fn encode_base64(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len().div_ceil(3) * 4);
    for chunk in text.as_bytes().chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            let letter = BASE64.get((bits >> (18 - 6 * i) & 63) as usize).copied().unwrap_or(b'=');
            out.push(if i > chunk.len() { '=' } else { char::from(letter) });
        }
    }
    Ok(out)
}

/// Base64 back to text. Line breaks and missing padding are fine, and so is the URL alphabet
/// (`-` and `_`).
pub fn decode_base64(text: &str) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let (mut bits, mut count) = (0u32, 0usize);
    let mut padding = false;
    for (index, c) in text.chars().enumerate() {
        let value = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => {
                padding = true;
                continue;
            }
            c if c.is_whitespace() => continue,
            c => return Err(format!("This is not Base64: \"{c}\" at character {}.", index + 1)),
        };
        if padding {
            return Err(format!("This is not Base64: text after the \"=\" at character {}.", index + 1));
        }
        bits = bits << 6 | value;
        count += 1;
        if count.is_multiple_of(4) {
            bytes.extend([(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
            bits = 0;
        }
    }
    match count % 4 {
        1 => return Err("This is not Base64: it ends in the middle of a byte.".to_string()),
        2 => bytes.push((bits >> 4) as u8),
        3 => bytes.extend([(bits >> 10) as u8, (bits >> 2) as u8]),
        _ => {}
    }
    String::from_utf8(bytes).map_err(|_| "The decoded data is not UTF-8 text.".to_string())
}

/// Percent-encodes everything but letters, digits and `-`, `.`, `_`, `~`, as for one part of an address.
pub fn url_encode(text: &str) -> Result<String, String> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            for nibble in [byte >> 4, byte & 15] {
                out.push(HEX.get(usize::from(nibble)).map_or('0', |b| char::from(*b)));
            }
        }
    }
    Ok(out)
}

/// Turns `%C3%A9` back into characters. A `+` stays a plus sign.
pub fn url_decode(text: &str) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        if *byte != b'%' {
            out.push(*byte);
            at += 1;
            continue;
        }
        let digit = |i: usize| bytes.get(at + i).and_then(|b| char::from(*b).to_digit(16));
        match (digit(1), digit(2)) {
            (Some(high), Some(low)) => out.push((high * 16 + low) as u8),
            _ => {
                let position = slice(text, 0..at).chars().count() + 1;
                return Err(format!("The \"%\" at character {position} is not followed by two hexadecimal digits."));
            }
        }
        at += 3;
    }
    String::from_utf8(out).map_err(|_| "The decoded address is not UTF-8 text.".to_string())
}

/// Writes `&`, `<`, `>` and both quotes as entities.
pub fn html_encode(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Turns entities (`&eacute;`, `&#233;`, `&#xE9;`) into characters. Unknown ones stay as they are.
pub fn html_decode(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(slice(rest, 0..at));
        rest = slice(rest, at..rest.len());
        let name_end = rest.bytes().skip(1).take(12).position(|b| b == b';').map(|i| i + 1);
        match name_end.and_then(|end| Some((entity(slice(rest, 1..end))?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = slice(rest, end + 1..rest.len());
            }
            None => {
                out.push('&');
                rest = slice(rest, 1..rest.len());
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) if hex.bytes().all(|b| b.is_ascii_hexdigit()) => u32::from_str_radix(hex, 16).ok()?,
            None if number.bytes().all(|b| b.is_ascii_digit()) => number.parse().ok()?,
            _ => return None,
        };
        // Browsers read the numbers of control characters as the old Windows character set.
        let windows = code.checked_sub(0x80).and_then(|index| WINDOWS.chars().nth(index as usize));
        return Some(windows.or(char::from_u32(code)).filter(|c| *c != '\0').unwrap_or('\u{fffd}'));
    }
    if let Some(index) = LATIN.split_ascii_whitespace().position(|n| n == name) {
        return char::from_u32(160 + index as u32);
    }
    let mut named = NAMED.split_ascii_whitespace();
    while let (Some(known), Some(c)) = (named.next(), named.next()) {
        if known == name {
            return c.chars().next();
        }
    }
    match name {
        "ensp" => Some('\u{2002}'),
        "emsp" => Some('\u{2003}'),
        "thinsp" => Some('\u{2009}'),
        "zwnj" => Some('\u{200c}'),
        "zwj" => Some('\u{200d}'),
        "lrm" => Some('\u{200e}'),
        "rlm" => Some('\u{200f}'),
        _ => None,
    }
}

/// What `&#128;` to `&#159;` stand for.
const WINDOWS: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";

/// Entity names of U+00A0 to U+00FF, in order.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr \
deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest \
Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml \
ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig \
agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml \
eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";

const NAMED: &str = "amp & lt < gt > quot \" apos ' OElig Œ oelig œ Scaron Š scaron š Yuml Ÿ fnof ƒ circ ˆ tilde ˜ \
Alpha Α Beta Β Gamma Γ Delta Δ Epsilon Ε Zeta Ζ Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν Xi Ξ \
Omicron Ο Pi Π Rho Ρ Sigma Σ Tau Τ Upsilon Υ Phi Φ Chi Χ Psi Ψ Omega Ω alpha α beta β gamma γ delta δ \
epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ mu μ nu ν xi ξ omicron ο pi π rho ρ sigmaf ς \
sigma σ tau τ upsilon υ phi φ chi χ psi ψ omega ω thetasym ϑ upsih ϒ piv ϖ ndash – mdash — lsquo ‘ \
rsquo ’ sbquo ‚ ldquo “ rdquo ” bdquo „ dagger † Dagger ‡ bull • hellip … permil ‰ prime ′ Prime ″ \
lsaquo ‹ rsaquo › oline ‾ frasl ⁄ euro € image ℑ weierp ℘ real ℜ trade ™ alefsym ℵ larr ← uarr ↑ \
rarr → darr ↓ harr ↔ crarr ↵ lArr ⇐ uArr ⇑ rArr ⇒ dArr ⇓ hArr ⇔ forall ∀ part ∂ exist ∃ empty ∅ \
nabla ∇ isin ∈ notin ∉ ni ∋ prod ∏ sum ∑ minus − lowast ∗ radic √ prop ∝ infin ∞ ang ∠ and ∧ or ∨ \
cap ∩ cup ∪ int ∫ there4 ∴ sim ∼ cong ≅ asymp ≈ ne ≠ equiv ≡ le ≤ ge ≥ sub ⊂ sup ⊃ nsub ⊄ sube ⊆ \
supe ⊇ oplus ⊕ otimes ⊗ perp ⊥ sdot ⋅ lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ lang ⟨ rang ⟩ loz ◊ \
spades ♠ clubs ♣ hearts ♥ diams ♦ check ✓";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for (plain, coded) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj"), ("é🙂", "w6nwn5mC")] {
            assert_eq!(encode_base64(plain).unwrap(), coded);
            assert_eq!(decode_base64(coded).unwrap(), plain);
        }
        assert_eq!(decode_base64(" YW\r\nI ").unwrap(), "ab", "line breaks and missing padding are fine");
        assert_eq!(decode_base64("w6nwn5-_").unwrap(), decode_base64("w6nwn5+/").unwrap(), "both alphabets are read");
    }

    #[test]
    fn what_is_not_base64_is_refused() {
        assert!(decode_base64("YW!j").unwrap_err().contains("character 3"));
        assert!(decode_base64("YWJjY").unwrap_err().contains("middle of a byte"));
        assert!(decode_base64("YQ==YQ==").is_err());
        assert!(decode_base64("/w==").unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn percent_encoding_goes_there_and_back() {
        assert_eq!(url_encode("a b/é?~_-.").unwrap(), "a%20b%2F%C3%A9%3F~_-.");
        assert_eq!(url_decode("a%20b%2f%C3%A9+é").unwrap(), "a b/é+é");
        assert!(url_decode("é 100%").unwrap_err().contains("character 6"));
        assert!(url_decode("%zz").is_err());
        assert!(url_decode("%ff").unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn html_entities_go_there_and_back() {
        let text = "<a href=\"x\">Tom & 'Jerry'</a>";
        let coded = html_encode(text).unwrap();
        assert_eq!(coded, "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;");
        assert_eq!(html_decode(&coded).unwrap(), text);
        assert_eq!(html_decode("&eacute;&yuml;&nbsp;&copy;&hellip;&alpha;&#233;&#xE9;&#x1F642;").unwrap(), "éÿ\u{a0}©…αéé🙂");
        assert_eq!(
            html_decode("&ensp;&emsp;&thinsp;&zwnj;&zwj;&lrm;&rlm;").unwrap(),
            "\u{2002}\u{2003}\u{2009}\u{200c}\u{200d}\u{200e}\u{200f}",
            "characters that cannot be seen"
        );
    }

    #[test]
    fn unknown_or_broken_entities_stay() {
        for text in ["a & b", "&unknown;", "&", "&;", "&#;", "&#x;", "&#xZZ;", "&#+5;", "AT&T;&é;", "&amp"] {
            assert_eq!(html_decode(text).unwrap(), text);
        }
        assert_eq!(html_decode("&#xD800;&#0;&#99999999;").unwrap(), "\u{fffd}\u{fffd}\u{fffd}");
        assert_eq!(html_decode("&amp;lt;").unwrap(), "&lt;", "only one level is decoded");
        assert_eq!(html_decode("&#128;&#x96;&#159;&#160;").unwrap(), "€–Ÿ\u{a0}");
    }

    #[test]
    fn every_latin_name_has_its_place() {
        assert_eq!(LATIN.split_ascii_whitespace().count(), 96);
        assert_eq!(entity("szlig"), Some('ß'));
        assert_eq!(entity("divide"), Some('÷'));
        assert!(NAMED.split_ascii_whitespace().count().is_multiple_of(2));
    }
}
