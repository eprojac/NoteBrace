//! The closing tags that HTML lets a page leave out. They are put in for the library, which cannot read a
//! page without them, and taken out again afterwards.

use super::markup::{Kind, Piece, is_space, is_void, pieces};

/// Puts the closing tags in. Gives the page and which of all its closing tags are new, or nothing when it has
/// all of them, or when others are missing.
pub(super) fn put(text: &str) -> Option<(String, Vec<usize>)> {
    let mut page = Page { out: String::with_capacity(text.len() + text.len() / 16), open: Vec::new(), closed: 0, new: Vec::new() };
    for piece in pieces(text, false).ok()? {
        let name = piece.name();
        match piece.kind {
            Kind::Open => {
                while page.open.last().is_some_and(|last| is_closed_by(last, name)) {
                    page.close_last()?;
                }
                if !is_void(name) && !piece.is_empty_element() {
                    page.open.push(name);
                }
            }
            Kind::Close => {
                let n = page.open.iter().rposition(|n| n.eq_ignore_ascii_case(name))?;
                while page.open.len() > n + 1 {
                    page.close_last()?;
                }
                page.open.pop();
                page.closed += 1;
            }
            _ => {}
        }
        page.out.push_str(piece.raw);
    }
    while !page.open.is_empty() {
        page.close_last()?;
    }
    (!page.new.is_empty()).then_some((page.out, page.new))
}

/// Takes the closing tags out that [`put`] has put in, and a line that has nothing else.
pub(super) fn take_out(page: &str, new: &[usize]) -> Option<String> {
    let mut out = String::with_capacity(page.len());
    let tags: Vec<Piece> = pieces(page, false).ok()?.into_iter().filter(|p| p.kind == Kind::Close).collect();
    let mut from = 0;
    for tag in new.iter().filter_map(|n| tags.get(*n)) {
        let before = page.get(from..tag.at)?;
        let blanks = before.trim_end_matches([' ', '\t']);
        from = tag.at + tag.raw.len();
        let alone = blanks.ends_with('\n') && page.get(from..)?.starts_with('\n');
        out.push_str(if alone { blanks.strip_suffix('\n')? } else { before });
    }
    out.push_str(page.get(from..)?);
    Some(out)
}

struct Page<'t> {
    out: String,
    open: Vec<&'t str>,
    closed: usize,
    /// Which of the closing tags were not there.
    new: Vec<usize>,
}

impl Page<'_> {
    /// Closes the innermost element, if a page need not do so itself.
    fn close_last(&mut self) -> Option<()> {
        let name = self.open.pop().filter(|name| may_stay_open(name))?;
        let end = self.out.trim_end_matches(is_space).len();
        self.out.insert_str(end, &format!("</{name}>"));
        self.new.push(self.closed);
        self.closed += 1;
        Some(())
    }
}

fn is_one_of(name: &str, names: &str) -> bool {
    names.split(' ').any(|n| name.eq_ignore_ascii_case(n))
}

fn may_stay_open(name: &str) -> bool {
    is_one_of(name, "html head body p li dt dd option optgroup tr td th thead tbody tfoot caption colgroup rt rp")
}

/// Whether the tag `next` says that the element `open` is over.
pub(super) fn is_closed_by(open: &str, next: &str) -> bool {
    const AFTER_P: &str = "address article aside blockquote center details dialog dir div dl fieldset figcaption figure footer form \
        h1 h2 h3 h4 h5 h6 header hgroup hr main menu nav ol p pre search section summary table ul li dt dd";
    let by = match open.to_ascii_lowercase().as_str() {
        "p" => AFTER_P,
        "li" => "li",
        "dt" | "dd" => "dt dd",
        "option" => "option optgroup hr",
        "optgroup" => "optgroup hr",
        "td" | "th" => "td th tr tbody tfoot",
        "tr" => "tr tbody tfoot",
        "thead" | "tbody" | "tfoot" => "thead tbody tfoot",
        "caption" | "colgroup" => "colgroup thead tbody tfoot tr",
        "rt" | "rp" => "rt rp",
        "head" => "body",
        _ => return false,
    };
    is_one_of(next, by)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_tags_are_put_in_and_taken_out() {
        let page = "<ul><li>a <b>c</b>\n<LI>b</ul><table><tr><td>1<td>2<tr><th>3</table><p>x<p>y\n";
        let (full, new) = put(page).unwrap();
        assert_eq!(full, "<ul><li>a <b>c</b></li>\n<LI>b</LI></ul><table><tr><td>1</td><td>2</td></tr><tr><th>3</th></tr></table><p>x</p><p>y</p>\n");
        assert_eq!(take_out(&full, &new).as_deref(), Some(page));
        assert_eq!(take_out("<p>\n  a\n</p>\n<p>b</p>", &[0, 1]).as_deref(), Some("<p>\n  a\n<p>b"));
        for (page, wanted) in [
            ("<dl><dt>a<dd>b<dt>c</dl>", "<dl><dt>a</dt><dd>b</dd><dt>c</dt></dl>"),
            (
                "<select><optgroup><option>a<option>b<optgroup><option>c</select>",
                "<select><optgroup><option>a</option><option>b</option></optgroup><optgroup><option>c</option></optgroup></select>",
            ),
            (
                "<table><caption>a<colgroup><col><thead><tr><th>b<tbody><tr><td>c<tfoot><tr><td>d</table>",
                "<table><caption>a</caption><colgroup><col></colgroup><thead><tr><th>b</th></tr></thead><tbody><tr><td>c</td></tr></tbody><tfoot><tr><td>d</td></tr></tfoot></table>",
            ),
            ("<ruby>a<rp>(<rt>b<rp>)</ruby>", "<ruby>a<rp>(</rp><rt>b</rt><rp>)</rp></ruby>"),
            ("<html><head><title>a</title><body>b", "<html><head><title>a</title></head><body>b</body></html>"),
        ] {
            let (full, new) = put(page).unwrap();
            assert_eq!(full, wanted);
            assert_eq!(take_out(&full, &new).as_deref(), Some(page));
        }
        // Nothing is missing, or what must not be missing.
        for page in ["<p>a</p>", "<p><b>a<p>b", "<div><p>a", "a</p>", "<img src=a><br>"] {
            assert_eq!(put(page), None, "{page}");
        }
    }
}
