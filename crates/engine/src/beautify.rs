//! Beautify: JSON, and what JavaScript and Python print that looks like it, laid out with one member
//! per line. Text that comes on one line is offered to be laid out when it is opened or pasted. Source
//! code is in [`code`].

mod code;

use std::ops::Range;

use notebrace_config::settings::BeautifyData;
use notebrace_syntax::{LangId, registry};
use notebrace_text::{Edit, EditKind, Sel, Selections, indent_len};
use notebrace_tools::transform::data::{self, Dialect, Refused};
use serde_json::Value;

use crate::document::{DocId, DocKind, Document};
use crate::jobs::Done;
use crate::many;
use crate::open::difference;
use crate::session::{After, Session};
use crate::view::ViewId;
use crate::{CmdError, CmdResult};

/// A longer text is laid out in the background.
const AT_ONCE: usize = 4 << 20;
/// How much of a text of many lines one core lays out at a time.
const PIECE: usize = 2 << 20;
/// How much of a text is looked at to see whether it is data.
const LOOK: usize = 70_000;

/// Data on one line that could be laid out. It stands until its text changes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Offer {
    pub doc: DocId,
    rev: u64,
    pub range: Range<usize>,
    pub dialect: Dialect,
}

/// What to lay out, and how.
struct Job {
    text: String,
    /// Where `text` starts in the document.
    start: usize,
    /// One level of indentation; nothing to leave out all white space.
    unit: Option<String>,
    /// What every line but the first starts with.
    base: String,
    /// The caret, counted from `start`.
    caret: usize,
    /// It was selected, and its new text will be.
    selected: bool,
    /// The whole text of the document.
    whole: bool,
}

/// What became of a text.
pub struct Made {
    /// In the text as it was.
    edits: Vec<Edit>,
    /// In the text as it will be.
    sels: Vec<Sel>,
    /// What a message calls it.
    name: String,
    /// The whole text is data of this kind.
    data: Option<Dialect>,
    minified: bool,
}

impl Job {
    fn run(&self) -> Result<Made, String> {
        let (new, dialect) = lay(&self.text, self.unit.as_deref(), &self.base).map_err(|e| {
            let place = e.message(&self.text);
            if self.whole {
                format!("Not JSON or anything like it: {place}. To beautify a part, select it. For code, choose its language first")
            } else {
                format!("In the selection, {place}")
            }
        })?;
        let sel = if self.selected {
            Sel::new(self.start, self.start + new.len())
        } else {
            Sel::caret(self.start + same_place(&self.text, &new, self.caret))
        };
        let edit = difference(&self.text, &new).map(|mut e| {
            e.range = e.range.start + self.start..e.range.end + self.start;
            e
        });
        let data = self.whole.then_some(dialect);
        Ok(Made { edits: edit.into_iter().collect(), sels: vec![sel], name: dialect.name().into(), data, minified: self.unit.is_none() })
    }
}

/// Lays out `text`, or squeezes it when there is no `unit`.
fn lay(text: &str, unit: Option<&str>, base: &str) -> Result<(String, Dialect), Refused> {
    let one = |text: &str| unit.map_or_else(|| data::squeeze(text), |unit| data::lay_out(text, unit, base));
    if text.len() > AT_ONCE
        && base.is_empty()
        && let Some(made) = lay_lines(text, PIECE, &one)
    {
        return Ok(made);
    }
    one(text)
}

/// Lays out a text with a value on each line, on all cores. Nothing when it is not one.
fn lay_lines(text: &str, piece: usize, one: &(dyn Fn(&str) -> Result<(String, Dialect), Refused> + Sync)) -> Option<(String, Dialect)> {
    let first = text.split('\n').find(|l| !l.trim().is_empty())?;
    if first.len() > text.len() / 2 {
        return None;
    }
    one(first).ok()?;
    let mut parts = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.as_bytes().get(piece..).and_then(|b| b.iter().position(|b| *b == b'\n')).map_or(rest.len(), |i| piece + i + 1);
        let (part, behind) = rest.split_at_checked(end)?;
        parts.push(part);
        rest = behind;
    }
    let made = many::map(parts.len(), |i| parts.get(i).filter(|p| !p.trim().is_empty()).map_or_else(|| Some(Default::default()), |p| one(p).ok()));
    // One value over several lines may have been cut in two.
    let made: Vec<(String, Dialect)> = made.into_iter().collect::<Option<_>>()?;
    let mut out = String::with_capacity(made.iter().map(|(t, _)| t.len()).sum());
    let mut kinds = Vec::new();
    for (text, dialect) in made {
        out.push_str(&text);
        kinds.push(dialect);
    }
    let has = |d| kinds.contains(&d);
    let dialect = if has(Dialect::JavaScript) {
        Dialect::JavaScript
    } else if has(Dialect::Python) {
        Dialect::Python
    } else if has(Dialect::Loose) {
        Dialect::Loose
    } else {
        Dialect::JsonLines
    };
    Some((out, dialect))
}

/// Where `at` in `old` is in `new`, which differs in white space only.
fn same_place(old: &str, new: &str, at: usize) -> usize {
    if at >= old.len() {
        return new.len();
    }
    let black = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let Some(last) = black(old.get(..at).unwrap_or(old)).checked_sub(1) else { return 0 };
    new.char_indices().filter(|(_, c)| !c.is_whitespace()).nth(last).map_or(new.len(), |(i, c)| i + c.len_utf8())
}

impl Session {
    /// The data in `view` that is offered to be laid out.
    pub fn offer(&self, view: ViewId) -> Option<&Offer> {
        let doc = self.doc_of(view)?;
        self.offered.as_ref().filter(|o| o.doc == doc.id && o.rev == doc.buffer.rev())
    }

    /// Offers to lay out `range` when it is data on one line, or does it: as the settings say.
    pub(crate) fn offer_to_beautify(&mut self, view: ViewId, range: Range<usize>) {
        let Some(doc) = self.doc_of(view).filter(|d| d.kind == DocKind::File && !d.read_only) else { return };
        let how = doc.settings.beautify_data;
        let b = &doc.buffer;
        let head = b.slice_cow(range.start..b.clamp(range.end.min(range.start + LOOK)));
        if how == BeautifyData::Never {
            return;
        }
        let Some(dialect) = data::squeezed(&head, head.len() < range.len()) else { return };
        self.offered = Some(Offer { doc: doc.id, rev: b.rev(), range, dialect });
        if how == BeautifyData::Always {
            let done = self.beautify(view, false).map_err(|e| e.to_string());
            self.tell_failure(done);
        }
    }

    /// The offer for a file that was just opened.
    pub(crate) fn offer_for_file(&mut self, view: ViewId) {
        let Some(doc) = self.doc_of(view) else { return };
        // In these every value has to stay on its line.
        let lines = doc
            .path
            .as_deref()
            .and_then(|p| p.extension())
            .is_some_and(|e| ["jsonl", "ndjson", "geojsonl"].iter().any(|l| e.eq_ignore_ascii_case(l)));
        if is_for_data(doc) && !lines {
            self.offer_to_beautify(view, 0..doc.buffer.len());
        }
    }

    /// Lays out the selected data or lines of code, else what is offered, else the whole text. With
    /// `minify` all white space goes that means nothing, which works for data.
    pub fn beautify(&mut self, view: ViewId, minify: bool) -> CmdResult {
        let offered = self.offer(view).map(|o| o.range.clone());
        let Some((v, doc)) = self.pair(view) else { return Err(CmdError::Disabled("no file is open".into())) };
        let caret = v.sels.newest().head;
        let picked: Vec<Range<usize>> = v.sels.iter().filter(|x| !x.is_empty()).map(Sel::range).collect();
        let selected = !picked.is_empty();
        let code = if minify || offered.is_some() { None } else { code::Job::new(v, doc, &picked, self.project.roots()) };
        // What is selected in a file of another language may be data.
        let like_data = |r: &Range<usize>| doc.buffer.slice_cow(r.start..r.end.min(r.start + LOOK)).trim_start().starts_with(['{', '[']);
        let other = !minify && !is_for_data(doc) && offered.is_none() && !picked.iter().any(like_data);
        let other = other.then(|| doc.language().name.clone());
        let ranges = if selected { picked } else { vec![offered.unwrap_or(0..doc.buffer.len())] };
        let may_be_data = code.as_ref().is_none_or(code::Job::may_be_data);
        let jobs: Vec<Job> = if may_be_data { ranges.into_iter().map(|r| job(doc, r, caret, selected, minify)).collect() } else { Vec::new() };
        let slow = code.as_ref().map_or_else(|| jobs.iter().any(|j| j.text.len() > AT_ONCE), code::Job::is_slow);
        let run = move || match code.filter(|code| !code.is_data()) {
            Some(code) => Ok(vec![code.run()?]),
            None => {
                let made: Result<Vec<Made>, String> = jobs.iter().map(Job::run).collect();
                made.map_err(|why| other.map_or(why, |language| code::cannot(&language)))
            }
        };
        if !slow {
            let made = run().map_err(CmdError::Failed)?;
            self.take_beautified(view, made);
            return Ok(Value::Null);
        }
        if self.bg.beautifying {
            return Err(CmdError::Disabled("another text is being beautified".into()));
        }
        let (id, rev, sels) = (doc.id, doc.buffer.rev(), v.sels.clone());
        let (tx, wake) = (self.done.0.clone(), self.wake.clone());
        let started = std::thread::Builder::new().name("beautify".into()).spawn(move || {
            let _ = tx.send(Done::Beautified { view, doc: id, rev, sels, made: run() });
            wake();
        });
        self.bg.beautifying = started.is_ok();
        started.map(|_| Value::Null).map_err(CmdError::failed)
    }

    /// Takes what was laid out in the background, unless the text is another one by now.
    pub(crate) fn beautified(&mut self, view: ViewId, (doc, rev): (DocId, u64), sels: &Selections, made: Result<Vec<Made>, String>) {
        self.bg.beautifying = false;
        let Some((v, _)) = self.pair(view).filter(|(_, d)| d.id == doc && d.buffer.rev() == rev) else {
            return self.complain("The text changed while it was being beautified, so it stays as it is");
        };
        let moved = v.sels != *sels;
        match made {
            Ok(mut made) => {
                // Carets that went somewhere else meanwhile are not taken back.
                if moved {
                    made.iter_mut().for_each(|m| m.sels.clear());
                }
                self.take_beautified(view, made);
            }
            Err(e) => self.complain(e),
        }
    }

    /// Puts laid out text in its place.
    fn take_beautified(&mut self, view: ViewId, made: Vec<Made>) {
        let Some(first) = made.first() else { return };
        let (data, minified) = (first.data, first.minified);
        let message = format!("{} {}", if minified { "Minified" } else { "Beautified" }, first.name);
        let (mut edits, mut sels, mut shift) = (Vec::new(), Vec::new(), 0isize);
        for m in made {
            let to = |at: usize| (at as isize + shift) as usize;
            sels.extend(m.sels.iter().map(|s| Sel::new(to(s.anchor), to(s.head))));
            shift += m.edits.iter().map(|e| e.text.len() as isize - e.range.len() as isize).sum::<isize>();
            edits.extend(m.edits);
        }
        self.offered = None;
        if edits.is_empty() {
            self.say(if minified { "There is no white space to leave out" } else { "It is laid out already" });
            return;
        }
        let after = Selections::from_vec(sels).map_or(After::Follow, After::To);
        self.edit(view, edits, after, EditKind::Other);
        self.say(message);
        let Some(dialect) = data else { return };
        let Some(doc) = self.doc_of(view).map(|d| d.id).and_then(|id| self.docs.get_mut(&id)) else { return };
        if doc.lang() == LangId::PLAIN && !doc.lang_chosen && !doc.is_large() {
            let key = match dialect {
                Dialect::Json | Dialect::JsonLines => "json",
                Dialect::Python => "python",
                Dialect::JavaScript | Dialect::Loose => "javascript",
            };
            // These languages come with the program.
            let lang = registry().by_key(key).unwrap_or(LangId::PLAIN);
            doc.settings = self.prefs.for_language(lang, &self.project);
            doc.set_lang(lang);
        }
        doc.find_indent();
    }
}

/// Whether it is plain text or JSON, and not code.
fn is_for_data(doc: &Document) -> bool {
    doc.lang() == LangId::PLAIN || doc.language().key.starts_with("json")
}

fn job(doc: &Document, range: Range<usize>, caret: usize, selected: bool, minify: bool) -> Job {
    let b = &doc.buffer;
    let blank = |r: Range<usize>| r.len() < LOOK && b.slice_cow(r).trim().is_empty();
    let whole = blank(0..range.start) && blank(range.end..b.len());
    let text = if whole { b.to_text() } else { b.slice(range.clone()) };
    // Most programs write JSON with two spaces, whatever the user's own code has.
    let usual = !doc.indent_chosen && is_for_data(doc);
    let unit = (!minify).then(|| if usual { data::unit_of(&b.slice_cow(0..LOOK)) } else { doc.indent.unit() });
    if whole {
        return Job { text, start: 0, unit, base: String::new(), caret, selected, whole };
    }
    // The white space around it stays, and with it the place of its first line.
    let start = range.start + text.len() - text.trim_start().len();
    let head = b.line_head(b.line_of(start));
    let base = head.get(..indent_len(&head)).unwrap_or_default().to_owned();
    Job { text: text.trim().to_owned(), start, unit, base, caret: caret.saturating_sub(start), selected, whole }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_laid_out_in_parts_as_in_one_go() {
        let line =
            |i: usize| ["{\"a\":[1,{}]}", "[\"x\\n\"]", "", "  3", "{'k': None}", "{ b: undefined }"].get(i * 7 % 6).copied().unwrap_or_default();
        for (count, piece, kinds) in [(50, 40, 3), (200, 1, 6), (3, 1000, 6), (1, 5, 1), (90, 333, 4)] {
            let text: String = (0..count).map(|i| format!("{}\n", line(i % kinds))).collect();
            for text in [text.as_str(), text.trim_end()] {
                for one in [data::squeeze as fn(&str) -> _, |t: &str| data::lay_out(t, "  ", "")] {
                    let parts = lay_lines(text, piece, &one);
                    assert!(count < 50 || parts.is_some(), "{text}");
                    if let Some((out, dialect)) = parts {
                        let whole = one(text).unwrap();
                        assert_eq!((out, dialect), whole, "{piece} {text}");
                    }
                }
            }
        }
        // Values over several lines are not cut.
        let text = "{\"a\": 1}\n{\"a\":\n[1,\n2]}\n".repeat(50);
        assert!(lay_lines(&text, 10, &data::squeeze).is_none());
        assert_eq!(lay(&text, None, "").unwrap().0, "{\"a\":1}\n{\"a\":[1,2]}\n".repeat(50));
    }

    #[test]
    fn a_place_stays_at_its_character() {
        let (old, new) = ("{\"é\":[1,  2]}", "{\n  \"é\": [\n    1,\n    2\n  ]\n}");
        for (i, c) in old.char_indices().filter(|(_, c)| !c.is_whitespace()) {
            let at = same_place(old, new, i + c.len_utf8());
            assert!(new[..at].ends_with(c), "{i} {at}");
            assert_eq!(same_place(new, old, at), i + c.len_utf8());
        }
        assert_eq!((same_place(old, new, 0), same_place(old, new, 99)), (0, new.len()));
    }
}
