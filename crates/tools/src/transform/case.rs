//! Letter case and identifier styles.

use crate::util::slice;

/// All capital letters.
pub fn upper(text: &str) -> String {
    text.to_uppercase()
}

/// All small letters.
pub fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// Every word starts with a capital letter, the rest of it is small.
pub fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_alphanumeric() {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                push_capital(&mut out, c);
            }
            in_word = true;
        } else {
            // "don't" is one word; a quote at the end of a word is not part of it.
            let joins = matches!(c, '\'' | '’') && chars.peek().is_some_and(|next| next.is_alphabetic());
            in_word = in_word && (joins || is_mark(c));
            out.push(c);
        }
    }
    out
}

/// Capital letters become small ones and the other way round.
pub fn swap(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_uppercase() {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
    }
    out
}

/// `someName` to `some_name`. Works on every name in the text: spaces, `-` and `_` between words
/// are joined, other characters and the line structure stay.
pub fn snake(text: &str) -> String {
    rewrite(text, "_", |_| Style::Lower)
}

/// `some_name` to `some-name`.
pub fn kebab(text: &str) -> String {
    rewrite(text, "-", |_| Style::Lower)
}

/// `some_name` to `someName`.
pub fn camel(text: &str) -> String {
    rewrite(text, "", |index| if index == 0 { Style::Lower } else { Style::Capital })
}

/// `some_name` to `SomeName`.
pub fn pascal(text: &str) -> String {
    rewrite(text, "", |_| Style::Capital)
}

#[derive(Clone, Copy)]
enum Style {
    Lower,
    Capital,
}

/// Combining marks and joiners belong to the character before them.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}' | '\u{200c}' | '\u{200d}')
}

fn push_capital(out: &mut String, c: char) {
    // Some letters turn into several: "ß" starts a word as "Ss".
    let mut capital = c.to_uppercase();
    out.extend(capital.next());
    out.extend(capital.flat_map(char::to_lowercase));
}

fn rewrite(text: &str, joiner: &str, style: impl Fn(usize) -> Style) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    // Words of the name so far, and the separators seen since its last word.
    let mut words = 0;
    let mut gap = 0..0;
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if !c.is_alphanumeric() {
            match c {
                ' ' | '\t' | '-' | '_' if words > 0 => {
                    if gap.is_empty() {
                        gap = start..start;
                    }
                    gap.end = start + 1;
                }
                _ => {
                    out.push_str(slice(text, std::mem::take(&mut gap)));
                    out.push(c);
                    words = 0;
                }
            }
            continue;
        }
        gap = 0..0;
        // One word: up to a separator, a small letter before a capital, or the last capital of a
        // run when a small letter follows ("HTTPServer" is "HTTP" and "Server").
        let mut end = start + c.len_utf8();
        let mut last = c;
        while let Some(&(at, next)) = chars.peek() {
            if is_mark(next) {
                chars.next();
                end = at + next.len_utf8();
                continue;
            }
            if !next.is_alphanumeric() || (next.is_uppercase() && !last.is_uppercase()) {
                break;
            }
            if next.is_uppercase() && last.is_uppercase() {
                let after = slice(text, at + next.len_utf8()..text.len()).chars().next();
                if after.is_some_and(char::is_lowercase) {
                    break;
                }
            }
            chars.next();
            end = at + next.len_utf8();
            last = next;
        }
        if words > 0 {
            out.push_str(joiner);
        }
        let word = slice(text, start..end);
        match style(words) {
            Style::Lower => out.push_str(&word.to_lowercase()),
            Style::Capital => {
                push_capital(&mut out, c);
                out.push_str(&slice(word, c.len_utf8()..word.len()).to_lowercase());
            }
        }
        words += 1;
    }
    out.push_str(slice(text, gap));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upper_lower_and_swap_know_more_than_ascii() {
        assert_eq!(upper("straße é α"), "STRASSE É Α");
        assert_eq!(lower("ΟΔΟΣ ÉA"), "οδος éa");
        assert_eq!(swap("Hello Μιρ 日本"), "hELLO μΙΡ 日本");
        assert_eq!(upper(""), "");
    }

    #[test]
    fn title_case_starts_every_word_with_a_capital() {
        assert_eq!(title("the QUICK brown-fox don't 'stop' it’s"), "The Quick Brown-Fox Don't 'Stop' It’s");
        assert_eq!(title("élan ßa\n2nd e\u{301}clair"), "Élan Ssa\n2nd E\u{301}clair");
    }

    #[test]
    fn names_change_style_and_back() {
        for name in ["parseHttpRequest", "ParseHTTPRequest", "parse_http_request", "parse-http-request", "Parse HTTP  request"] {
            assert_eq!(snake(name), "parse_http_request", "{name}");
            assert_eq!(kebab(name), "parse-http-request", "{name}");
            assert_eq!(camel(name), "parseHttpRequest", "{name}");
            assert_eq!(pascal(name), "ParseHttpRequest", "{name}");
        }
    }

    #[test]
    fn digits_stay_with_the_word_before_them() {
        assert_eq!(snake("utf8Decoder"), "utf8_decoder");
        assert_eq!(snake("HTML5Parser"), "html5_parser");
        assert_eq!(camel("row_2_col"), "row2Col");
    }

    #[test]
    fn other_characters_lines_and_outer_separators_stay() {
        assert_eq!(snake("  fooBar, bazQux\n\tlastOne \n"), "  foo_bar, baz_qux\n\tlast_one \n");
        assert_eq!(camel("self.some_name(other_name)"), "self.someName(otherName)");
        assert_eq!(snake("_privateName_ __x"), "_private_name_x");
        assert_eq!(kebab("--fooBar"), "--foo-bar");
        assert_eq!(camel(""), "");
        assert_eq!(snake("日本Go éCole"), "日本_go_é_cole");
        assert_eq!(snake("e\u{301}cole🙂AbC"), "e\u{301}cole🙂ab_c");
    }

    #[test]
    fn one_long_line_takes_linear_time() {
        let started = std::time::Instant::now();
        assert!(snake(&"fooBar_".repeat(300_000)).len() > 2_000_000);
        snake(&"_".repeat(1_000_000));
        snake(&"A".repeat(1_000_000));
        assert!(started.elapsed().as_secs() < 5);
    }
}
