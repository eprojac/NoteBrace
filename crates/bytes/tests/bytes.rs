//! Reading, finding and listing in files of all sizes.

use std::io::{Seek, SeekFrom, Write};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use notebrace_bytes::overview::{Part, part_size, sum_up};
use notebrace_bytes::search::{Needle, Sought, all, looks_like_bytes, parse_bytes, seek};
use notebrace_bytes::strings::{Piece, Readable, list};
use notebrace_bytes::{Job, Sort, Source, Wake};

const PAGE: usize = 64 * 1024;
const CHUNK: usize = 1024 * 1024;

fn file(bytes: &[u8]) -> (tempfile::NamedTempFile, Arc<Source>) {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(bytes).unwrap();
    file.flush().unwrap();
    let source = Arc::new(Source::open(file.path()).unwrap());
    (file, source)
}

fn quiet() -> Wake {
    Arc::new(|| {})
}

/// Everything a job finds.
fn finish<T: Send + 'static>(mut job: Job<T>) -> Vec<T> {
    let (mut out, start) = (Vec::new(), Instant::now());
    while !job.is_done() {
        out.extend(job.wait(Duration::from_millis(200)));
        assert!(start.elapsed() < Duration::from_secs(60), "the job does not end");
    }
    out
}

fn sought(source: &Arc<Source>, needle: &Needle, from: Range<u64>, forward: bool, wrap: bool) -> Sought {
    finish(seek(source.clone(), needle.clone(), from, forward, wrap, quiet())).pop().unwrap()
}

fn every(source: &Arc<Source>, needle: &Needle, most: usize) -> Vec<Range<u64>> {
    finish(all(source.clone(), needle.clone(), most, quiet())).concat()
}

/// A list of one range.
fn only(range: Range<u64>) -> Vec<Range<u64>> {
    std::iter::once(range).collect()
}

fn strings(source: &Arc<Source>, from: u64, most: usize) -> (Vec<Readable>, Option<u64>) {
    let (mut found, mut next) = (Vec::new(), None);
    for piece in finish(list(source.clone(), from, most, quiet())) {
        match piece {
            Piece::Found(more) => found.extend(more),
            Piece::Pause(at) => next = Some(at),
        }
    }
    (found, next)
}

fn noise(count: usize) -> Vec<u8> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 32) as u8
    };
    (0..count).map(|_| next()).collect()
}

#[test]
fn an_empty_file_and_one_byte() {
    let (_file, source) = file(b"");
    assert!(source.is_empty() && source.bytes(0..100).is_empty() && source.byte(0).is_none());
    let zero = Needle::bytes(&[0]).unwrap();
    assert_eq!(sought(&source, &zero, 0..0, true, true), Sought { range: None, wrapped: true });
    assert_eq!(sought(&source, &zero, 0..0, false, true).range, None);
    assert_eq!(strings(&source, 0, 10), (vec![], None));
    assert!(finish(sum_up(source, quiet())).concat().is_empty());

    let (_file, source) = file(b"\x07");
    assert_eq!((source.len(), source.byte(0), source.byte(1), source.bytes(0..9)), (1, Some(7), None, vec![7]));
    let parts = finish(sum_up(source, quiet())).concat();
    assert_eq!(parts, [Part { shares: [0.0, 0.0, 1.0, 0.0, 0.0], random: 0.0 }]);
}

#[test]
fn reads_are_whole_at_the_borders_of_pages() {
    for size in [PAGE - 1, PAGE, PAGE + 1, 3 * PAGE + 5] {
        let data = noise(size);
        let (_file, source) = file(&data);
        assert_eq!(source.len(), size as u64);
        for at in [0, PAGE - 3, PAGE - 1, PAGE, size - 1, size, size + 9] {
            let want = data.get(at..(at + 7).min(size)).unwrap_or_default();
            assert_eq!(source.bytes(at as u64..at as u64 + 7), want, "{size} bytes, at {at}");
            assert_eq!(source.byte(at as u64), data.get(at).copied());
        }
        assert_eq!(source.bytes(0..u64::MAX), data);
        assert!(source.is_current() && !source.has_changed());
    }
}

#[test]
fn a_file_that_shrinks_grows_or_goes_is_noticed() {
    let (mut file, source) = file(&noise(5 * PAGE));
    assert_eq!(source.bytes(0..4).len(), 4);
    file.as_file_mut().set_len(PAGE as u64 + 10).unwrap();
    assert!(!source.is_current());
    assert_eq!(source.bytes(PAGE as u64..3 * PAGE as u64).len(), 10);
    assert!(source.has_changed());
    assert_eq!(source.len(), PAGE as u64 + 10);
    assert!(source.bytes(4 * PAGE as u64..5 * PAGE as u64).is_empty());
    assert_eq!(strings(&source, 4 * PAGE as u64, 10).0, vec![]);

    let again = Source::open(file.path()).unwrap();
    file.as_file_mut().seek(SeekFrom::End(0)).unwrap();
    file.write_all(b"more").unwrap();
    file.flush().unwrap();
    assert!(!again.is_current());
    assert_eq!(again.bytes(0..4).len(), 4);
    assert!(again.has_changed());

    let last = Source::open(file.path()).unwrap();
    let path = file.path().to_owned();
    drop(file);
    assert!(!last.is_current() && last.bytes(0..10).is_empty() && last.has_changed());
    assert!(Source::open(&path).is_err());
    assert!(Source::open(path.parent().unwrap()).is_err(), "a folder has no bytes");
}

#[test]
fn a_file_cut_while_it_is_searched_ends_the_search() {
    let (mut file, source) = file(&noise(40 * CHUNK));
    let mut jobs = vec![
        all(source.clone(), Needle::bytes(b"not in there").unwrap(), 10, quiet()),
        all(source.clone(), Needle::bytes(&[1, 2]).unwrap(), usize::MAX, quiet()),
    ];
    let back = seek(source.clone(), Needle::bytes(b"not in there").unwrap(), 0..40 << 20, false, true, quiet());
    file.as_file_mut().set_len(100).unwrap();
    for job in jobs.drain(..) {
        finish(job);
    }
    assert_eq!(finish(back).pop().unwrap().range, None);
}

#[test]
fn finds_across_the_borders_of_what_is_read_at_once() {
    for at in [0, 5, PAGE - 2, CHUNK - 3, CHUNK - 1, CHUNK, 2 * CHUNK - 4, 2 * CHUNK + 7] {
        let mut data = vec![b'.'; 2 * CHUNK + 20];
        data[at..at + 4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        let (_file, source) = file(&data);
        let needle = Needle::bytes(&[0xDE, 0xAD, 0xBE, 0xEF]).unwrap();
        let want = at as u64..at as u64 + 4;
        let end = data.len() as u64;
        assert_eq!(sought(&source, &needle, 0..0, true, false).range, Some(want.clone()), "forwards to {at}");
        assert_eq!(sought(&source, &needle, end..end, false, false).range, Some(want.clone()), "backwards to {at}");
        assert_eq!(every(&source, &needle, 10), only(want.clone()));
        // From the match itself, round the file and back to it.
        let round = Sought { range: Some(want.clone()), wrapped: true };
        assert_eq!(sought(&source, &needle, want.clone(), true, true), round);
        assert_eq!(sought(&source, &needle, want.clone(), false, true), round);
        assert_eq!(sought(&source, &needle, want, true, false).range, None);
    }
}

#[test]
fn forwards_and_backwards_agree_with_a_plain_search() {
    let mut data = noise(CHUNK + 500_000);
    data.iter_mut().for_each(|b| *b &= 3);
    let want: Vec<u64> = (0..data.len() - 7).filter(|i| data[*i..*i + 7] == [1, 2, 3, 0, 1, 2, 3]).map(|i| i as u64).collect();
    assert!(want.len() > 20, "{}", want.len());
    let (_file, source) = file(&data);
    let needle = Needle::bytes(&[1, 2, 3, 0, 1, 2, 3]).unwrap();
    let mut at = 0..0;
    for w in want.iter().take(40) {
        at = sought(&source, &needle, 0..at.start + u64::from(at.end > 0), true, false).range.unwrap();
        assert_eq!(at, *w..w + 7);
    }
    let mut end = data.len() as u64;
    for w in want.iter().rev().take(40) {
        if *w + 7 > end {
            continue;
        }
        let found = sought(&source, &needle, end..end, false, false).range.unwrap();
        assert_eq!(found, *w..w + 7);
        end = found.start;
    }
}

#[test]
fn a_run_of_zeros_is_stepped_through_from_both_sides() {
    let (_file, source) = file(&[&[1][..], &[0; 9], &[1]].concat());
    let two = Needle::bytes(&[0, 0]).unwrap();
    assert_eq!(every(&source, &two, 100), [1..3, 3..5, 5..7, 7..9]);
    assert_eq!(sought(&source, &two, 11..11, false, false).range, Some(8..10));
    assert_eq!(sought(&source, &two, 8..10, false, false).range, Some(6..8));
    assert_eq!(every(&source, &two, 3).len(), 3, "no more than asked for");
}

#[test]
fn text_is_found_in_utf8_and_both_orders_of_utf16() {
    let wide = |text: &str, low: bool| -> Vec<u8> {
        text.encode_utf16().flat_map(|u| if low { u.to_le_bytes() } else { u.to_be_bytes() }).collect::<Vec<u8>>()
    };
    let data = [b"Caf\xc3\xa9 ".to_vec(), wide("a caf\u{e9}!", true), wide("a CAF\u{c9}!", false)].concat();
    let (_file, source) = file(&data);
    let low = 6 + 4;
    let high = 6 + 14 + 4;
    let any = Needle::text("caf\u{e9}", false).unwrap();
    assert_eq!(every(&source, &any, 10), [0..5, low..low + 8, high..high + 8]);
    let exact = Needle::text("caf\u{e9}", true).unwrap();
    assert_eq!(every(&source, &exact, 10), only(low..low + 8));
    // One character of ASCII would be found in every zero beside it.
    assert_eq!(every(&source, &Needle::text("!", false).unwrap(), 10).iter().map(|r| r.end - r.start).max(), Some(1));
    // Across a border, and with signs that mean something in patterns.
    let mut data = vec![b' '; 2 * CHUNK];
    data[CHUNK - 5..CHUNK + 5].copy_from_slice(&wide("(a.b)", true));
    let (_file, source) = file(&data);
    let odd = Needle::text("(a.b)", true).unwrap();
    assert_eq!(every(&source, &odd, 10), only(CHUNK as u64 - 5..CHUNK as u64 + 5));
    let end = data.len() as u64;
    assert_eq!(sought(&source, &odd, end..end, false, false).range, Some(CHUNK as u64 - 5..CHUNK as u64 + 5));
}

#[test]
fn what_is_typed_is_bytes_or_text() {
    for yes in ["de ad be ef", "DE AD", "0x1F8B", "0xde, 0xad, 0xbe", "00 00", "0x0"] {
        assert!(looks_like_bytes(yes), "{yes}");
    }
    for no in ["", "dead", "deadbeef", "de", "a b", "be add", "0x", "0xzz", "hello", "12 345", "de ad x"] {
        assert!(!looks_like_bytes(no), "{no}");
    }
    assert_eq!(parse_bytes("de ad be ef"), Some(vec![0xDE, 0xAD, 0xBE, 0xEF]));
    assert_eq!(parse_bytes("deadbeef"), Some(vec![0xDE, 0xAD, 0xBE, 0xEF]));
    assert_eq!(parse_bytes("0x123"), Some(vec![1, 0x23]));
    assert_eq!(parse_bytes("7"), Some(vec![7]));
    for no in ["", "xyz", "abc", "0x", "\u{e9}\u{e9}", "+1"] {
        assert_eq!(parse_bytes(no), None, "{no}");
    }
    assert!(Needle::bytes(&[]).is_err() && Needle::text("", false).is_err());
    assert!(Needle::bytes(&[0; 5000]).is_err() && Needle::text(&"a".repeat(5000), true).is_err());
    assert!(Needle::text(&"\u{e9}".repeat(4096), false).is_ok() && Needle::bytes(&[0; 4096]).is_ok());
}

#[test]
fn strings_cross_borders_and_come_in_pages() {
    let mut data = vec![0xAAu8; 3 * PAGE];
    data[PAGE - 3..PAGE + 3].copy_from_slice(b"narrow");
    let wide: Vec<u8> = "wide one".encode_utf16().flat_map(u16::to_le_bytes).collect();
    data[2 * PAGE - 7..2 * PAGE + 9].copy_from_slice(&wide);
    data[10..13].copy_from_slice(b"abc");
    let end = data.len();
    data[end - 5..].copy_from_slice(b"a\tend");
    let (_file, source) = file(&data);
    let (found, next) = strings(&source, 0, 1000);
    let want = [(PAGE - 3, 6, false, "narrow"), (2 * PAGE - 7, 16, true, "wide one"), (end - 5, 5, false, "a\tend")];
    let want: Vec<Readable> =
        want.iter().map(|(at, len, wide, text)| Readable { at: *at as u64, len: *len as u64, wide: *wide, text: (*text).into() }).collect();
    assert_eq!((found, next), (want, None));

    // Page by page gives what one go gives.
    let words: Vec<u8> = (0..60_000).flat_map(|i| format!("word {i}\0").into_bytes()).collect();
    let (_file, source) = file(&words);
    let (whole, _) = strings(&source, 0, usize::MAX);
    assert_eq!(whole.len(), 60_000);
    let (mut pages, mut from, mut count) = (Vec::new(), Some(0), 0);
    while let Some(at) = from {
        let (more, next) = strings(&source, at, 1000);
        pages.extend(more);
        (from, count) = (next, count + 1);
    }
    assert!(pages == whole && count > 3, "{} in {count} pages", pages.len());
    // A part as long as the file is one, with the start of its text.
    let (_file, source) = file(&vec![b'x'; 2 * CHUNK]);
    let (found, _) = strings(&source, 0, 1);
    assert_eq!((found.len(), found[0].len, found[0].text.len()), (1, 2 * CHUNK as u64, 240));
}

#[test]
fn the_overview_tells_zeros_from_text_and_noise() {
    let part = part_size(3 * CHUNK as u64) as usize;
    let text = b"What is in here can be read. ".repeat(CHUNK / 29 + 1);
    let data = [vec![0; CHUNK], text[..CHUNK].to_vec(), noise(CHUNK)].concat();
    let (_file, source) = file(&data);
    let parts = finish(sum_up(source, quiet())).concat();
    assert_eq!(parts.len(), data.len().div_ceil(part));
    let share = |p: &Part, sort: Sort| p.shares[Sort::ALL.iter().position(|s| *s == sort).unwrap()];
    let (a, b, c) = (parts[10], parts[parts.len() / 2], parts[parts.len() - 10]);
    assert_eq!((share(&a, Sort::Zero), a.random), (1.0, 0.0));
    assert!(share(&b, Sort::Readable) == 1.0 && b.random < 0.6, "{b:?}");
    assert!(share(&c, Sort::High) > 0.3 && c.random > 0.9, "{c:?}");
    for p in &parts {
        assert!((p.shares.iter().sum::<f32>() - 1.0).abs() < 1e-3);
    }
    for len in [1, 255, 256, 257, 5000] {
        let (_file, source) = file(&vec![0xFF; len]);
        let parts = finish(sum_up(source, quiet())).concat();
        assert_eq!(parts.len(), len.div_ceil(256));
        assert!(parts.iter().all(|p| p.shares[4] == 1.0));
    }
}

#[test]
fn a_file_of_gigabytes_opens_at_once() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let len = 5u64 << 30;
    if file.as_file().set_len(len).is_err() {
        return;
    }
    file.as_file_mut().seek(SeekFrom::Start(len - 20)).unwrap();
    file.write_all(b"the end of it").unwrap();
    file.flush().unwrap();
    let start = Instant::now();
    let source = Arc::new(Source::open(file.path()).unwrap());
    assert_eq!(source.len(), len);
    assert_eq!(source.bytes(len - 20..len - 7), b"the end of it");
    assert_eq!(source.bytes(3 << 30..(3 << 30) + 4), [0; 4]);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    assert_eq!(sought(&source, &Needle::text("The End", false).unwrap(), len..len, false, false).range, Some(len - 20..len - 13));
}

#[test]
fn a_job_that_is_dropped_ends_long_before_its_file_does() {
    let file = tempfile::NamedTempFile::new().unwrap();
    // Nobody waits for the end of this one. All zeros, and on most disks these take no room.
    let len = 1u64 << 40;
    if file.as_file().set_len(len).is_err() {
        return;
    }
    let source = Arc::new(Source::open(file.path()).unwrap());
    let absent = Needle::bytes(b"not in it").unwrap();
    let dropped: [(&str, &dyn Fn()); 3] = [
        ("all", &|| drop(all(source.clone(), absent.clone(), 10, quiet()))),
        ("the one before", &|| drop(seek(source.clone(), absent.clone(), len..len, false, false, quiet()))),
        ("texts", &|| drop(list(source.clone(), 0, 10, quiet()))),
    ];
    for (what, start_and_drop) in dropped {
        let start = Instant::now();
        start_and_drop();
        // Once the job is over nobody else has the file any more.
        while Arc::strong_count(&source) > 1 {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: the job goes on");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
