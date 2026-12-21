//! Finding bytes and text in a file.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use regex::bytes::{Regex, RegexBuilder};

use crate::job::Worker;
use crate::{Job, Source, Wake};

/// Bytes looked through at once.
const CHUNK: u64 = 1024 * 1024;
/// The longest thing to look for, in bytes or characters.
const LONGEST: usize = 4096;
/// Matches handed over at once.
const BATCH: usize = 4096;

/// What to look for.
#[derive(Clone, Debug)]
pub struct Needle {
    any: Regex,
    wide: Option<Wide>,
    /// The bytes of the longest match there can be.
    longest: usize,
}

/// Text as UTF-16. In "x.a.b." with the low byte first, ".a.b" looks like text with the high byte
/// first that starts one byte early, so a match like that is looked at twice.
#[derive(Clone, Debug)]
struct Wide {
    low_first: Regex,
    high_first: Regex,
}

/// Whether `text` is meant as bytes: pairs of hex digits with spaces between, or a number such as `0x1F8B`.
pub fn looks_like_bytes(text: &str) -> bool {
    let text = text.trim();
    match strip_0x(text) {
        Some(_) => parse_bytes(text).is_some(),
        None => parse_bytes(text).is_some() && text.contains([' ', ',']) && pieces(text).all(|p| strip_0x(p).unwrap_or(p).len() == 2),
    }
}

/// The bytes that hex digits stand for: `de ad be ef`, `DEADBEEF`, `0xde, 0xad` or `0x1F8B`.
pub fn parse_bytes(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for piece in pieces(text) {
        let digits = strip_0x(piece).unwrap_or(piece);
        // A number may leave out its first zero, a row of bytes may not.
        let digits =
            if digits.len() % 2 == 1 && (digits.len() == 1 || digits.len() < piece.len()) { format!("0{digits}") } else { digits.to_owned() };
        let nibbles = digits.chars().map(|c| c.to_digit(16)).collect::<Option<Vec<u32>>>()?;
        for pair in nibbles.chunks(2) {
            let [high, low] = pair else { return None };
            out.push((high * 16 + low) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn pieces(text: &str) -> impl Iterator<Item = &str> {
    text.split([' ', ',', '\t', '\n']).filter(|p| !p.is_empty())
}

fn strip_0x(text: &str) -> Option<&str> {
    text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).filter(|t| !t.is_empty())
}

impl Needle {
    /// Looks for exactly these bytes.
    pub fn bytes(bytes: &[u8]) -> Result<Needle, String> {
        check(bytes.len())?;
        let mut pattern = String::new();
        put(&mut pattern, bytes);
        Ok(Needle { any: build(&pattern)?, wide: None, longest: bytes.len() })
    }

    /// Looks for text as UTF-8 and, unless it is a single character of ASCII, as UTF-16.
    pub fn text(text: &str, exact_case: bool) -> Result<Needle, String> {
        let chars: Vec<char> = text.chars().take(LONGEST + 1).collect();
        check(chars.len())?;
        let in_code = |code: fn(char) -> Vec<u8>| {
            let mut pattern = String::new();
            let mut longest = 0;
            for c in &chars {
                let ways: Vec<Vec<u8>> = cases(*c, exact_case).into_iter().map(code).collect();
                longest += ways.iter().map(Vec::len).max().unwrap_or(0);
                pattern.push_str("(?:");
                for (i, way) in ways.iter().enumerate() {
                    pattern.push_str(if i > 0 { "|" } else { "" });
                    put(&mut pattern, way);
                }
                pattern.push(')');
            }
            (pattern, longest)
        };
        let (narrow, length) = in_code(utf8);
        if matches!(chars.as_slice(), [c] if c.is_ascii()) {
            return Ok(Needle { any: build(&narrow)?, wide: None, longest: length });
        }
        let ((low, wide_length), (high, _)) = (in_code(low_first), in_code(high_first));
        let wide = Wide { low_first: build(&format!("^(?:{low})"))?, high_first: build(&format!("^(?:{high})"))? };
        Ok(Needle { any: build(&format!("{narrow}|{low}|{high}"))?, wide: Some(wide), longest: length.max(wide_length) })
    }

    /// The first match in `data` that starts at `from` or after. `data` lies at `at` in the file.
    fn find(&self, data: &[u8], from: usize, at: u64) -> Option<Range<usize>> {
        let found = self.any.find_at(data, Some(from).filter(|f| *f <= data.len())?)?.range();
        let odd = (at + found.start as u64) % 2 == 1;
        let one_on = data.get(found.start + 1..).unwrap_or_default();
        match &self.wide {
            Some(wide) if odd && data.get(found.clone()).is_some_and(|m| wide.high_first.is_match(m)) => {
                let better = wide.low_first.find(one_on).map(|m| found.start + 1 + m.start()..found.start + 1 + m.end());
                Some(better.unwrap_or(found))
            }
            _ => Some(found),
        }
    }
}

/// Nothing at all would be found everywhere.
fn check(length: usize) -> Result<(), String> {
    match length {
        0 => Err("There is nothing to look for.".into()),
        1..=LONGEST => Ok(()),
        _ => Err(format!("What to find is longer than {LONGEST} characters.")),
    }
}

fn build(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern).unicode(false).size_limit(64 << 20).build().map_err(|_| "This cannot be looked for.".to_owned())
}

/// Writes bytes so that a pattern takes them as they are.
fn put(pattern: &mut String, bytes: &[u8]) {
    for b in bytes {
        let _ = write!(pattern, "\\x{b:02x}");
    }
}

fn cases(c: char, exact: bool) -> Vec<char> {
    let mut all = vec![c];
    if !exact {
        let mut add = |mut other: Box<dyn Iterator<Item = char>>| {
            if let (Some(one), None) = (other.next(), other.next())
                && !all.contains(&one)
            {
                all.push(one);
            }
        };
        add(Box::new(c.to_lowercase()));
        add(Box::new(c.to_uppercase()));
    }
    all
}

fn utf8(c: char) -> Vec<u8> {
    c.to_string().into_bytes()
}

fn low_first(c: char) -> Vec<u8> {
    c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn high_first(c: char) -> Vec<u8> {
    c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_be_bytes()).collect()
}

/// What [`seek`] found.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sought {
    /// Where the match is; `None` when the file has no match at all.
    pub range: Option<Range<u64>>,
    /// Whether the search went past the end of the file, or its start.
    pub wrapped: bool,
}

/// Looks for the match after `from`, or the one before it, and goes on at the other end of the file
/// when `wrap` is set.
pub fn seek(source: Arc<Source>, needle: Needle, from: Range<u64>, forward: bool, wrap: bool, wake: Wake) -> Job<Sought> {
    Job::start(wake, move |worker| {
        let len = source.len();
        let near = if forward { first(&source, &needle, from.end..len, worker) } else { last(&source, &needle, 0..from.start, worker) };
        let wrapped = near.is_none() && wrap;
        let range = match near {
            None if !wrap || worker.stopped() => None,
            None if forward => first(&source, &needle, 0..len, worker),
            None => last(&source, &needle, 0..len, worker),
            found => found,
        };
        worker.send(Sought { range, wrapped });
    })
}

/// Looks for all matches, from the start of the file, until there are `most`. They come in batches.
pub fn all(source: Arc<Source>, needle: Needle, most: usize, wake: Wake) -> Job<Vec<Range<u64>>> {
    Job::start(wake, move |worker| {
        let (mut batch, mut left, mut from) = (Vec::new(), most, 0);
        forwards(&source, &needle, 0..source.len(), worker, |data, at, starts| {
            while left > 0
                && let Some(found) = needle.find(data, (from.max(at) - at) as usize, at).filter(|f| f.start < starts)
            {
                batch.push(at + found.start as u64..at + found.end as u64);
                from = at + found.end as u64;
                left -= 1;
                if batch.len() >= BATCH && !worker.send(std::mem::take(&mut batch)) {
                    return false;
                }
            }
            from = from.max(at + starts as u64);
            // What was found shows up while the search goes on.
            (batch.is_empty() || worker.send(std::mem::take(&mut batch))) && left > 0
        });
    })
}

fn first<T: Send + 'static>(source: &Source, needle: &Needle, within: Range<u64>, worker: &Worker<T>) -> Option<Range<u64>> {
    let mut found = None;
    forwards(source, needle, within, worker, |data, at, starts| {
        found = needle.find(data, 0, at).filter(|f| f.start < starts).map(|f| at + f.start as u64..at + f.end as u64);
        found.is_none()
    });
    found
}

/// Goes through `within` in windows. `look` gets the bytes, where they lie, and how many of them a
/// match may start at; the rest is there so that matches over the edge are whole. It returns whether to go on.
fn forwards<T: Send + 'static>(
    source: &Source,
    needle: &Needle,
    within: Range<u64>,
    worker: &Worker<T>,
    mut look: impl FnMut(&[u8], u64, usize) -> bool,
) {
    let (mut at, mut data) = (within.start, Vec::new());
    while at < within.end && !worker.stopped() {
        let window = (within.end - at).min(CHUNK + needle.longest as u64);
        source.read(at, window as usize, &mut data);
        let starts = data.len().min(CHUNK as usize);
        if starts == 0 || !look(&data, at, starts) {
            return;
        }
        at += starts as u64;
        worker.went_on(starts as u64);
    }
}

/// The last match that lies in `within`.
fn last<T: Send + 'static>(source: &Source, needle: &Needle, within: Range<u64>, worker: &Worker<T>) -> Option<Range<u64>> {
    let (mut end, mut data) = (within.end.min(source.len()), Vec::new());
    while end > within.start && !worker.stopped() {
        let at = end.saturating_sub(CHUNK).max(within.start);
        let window = (within.end - at).min(end - at + needle.longest as u64);
        source.read(at, window as usize, &mut data);
        let starts = (end - at) as usize;
        let mut best: Option<Range<usize>> = None;
        // Once none follows, there may still be matches that start inside the last one.
        let (mut from, mut inside) = (0, false);
        while let Some(found) = needle.find(&data, from, at).filter(|f| f.start < starts) {
            inside = inside || needle.find(&data, found.end, at).is_none_or(|f| f.start >= starts);
            from = if inside { found.start + 1 } else { found.end };
            best = Some(found);
        }
        if let Some(found) = best {
            return Some(at + found.start as u64..at + found.end as u64);
        }
        worker.went_on(end - at);
        end = at;
    }
    None
}
