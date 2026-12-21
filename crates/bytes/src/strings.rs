//! The readable parts of a file.

use std::sync::Arc;

use crate::job::Worker;
use crate::{Job, Source, Wake};

/// Characters a part must have to be listed.
pub const LEAST: u64 = 4;
/// Characters of a long part that are kept.
const SHOWN: usize = 240;
/// Bytes looked through at once.
const CHUNK: usize = 64 * 1024;

/// A readable part of a file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Readable {
    /// Where it starts.
    pub at: u64,
    /// Its length in bytes.
    pub len: u64,
    /// Two bytes for each character: UTF-16 with the low byte first.
    pub wide: bool,
    /// Its text, or the start of a long one.
    pub text: String,
}

/// One piece of the list.
#[derive(Clone, Debug)]
pub enum Piece {
    /// Parts in the order in which they end.
    Found(Vec<Readable>),
    /// As many as were asked for were found. More may follow from here on.
    Pause(u64),
}

/// Lists the readable parts from `from` on, and pauses after `most` of them.
pub fn list(source: Arc<Source>, from: u64, most: usize, wake: Wake) -> Job<Piece> {
    Job::start(wake, move |worker| {
        if let Some(next) = run(&source, from, most, worker) {
            worker.send(Piece::Pause(next));
        }
    })
}

fn run(source: &Source, from: u64, most: usize, worker: &Worker<Piece>) -> Option<u64> {
    let (mut scan, mut data, mut at, mut listed) = (Scan::default(), Vec::new(), from, 0);
    loop {
        source.read(at, CHUNK, &mut data);
        if data.is_empty() || worker.stopped() {
            break;
        }
        scan.feed(at, &data);
        at += data.len() as u64;
        worker.went_on(data.len() as u64);
        listed += scan.found.len();
        if !scan.found.is_empty() && !worker.send(Piece::Found(std::mem::take(&mut scan.found))) {
            return None;
        }
        if listed >= most && at < source.len() {
            return Some(scan.unfinished().unwrap_or(at));
        }
    }
    scan.finish();
    if !scan.found.is_empty() {
        worker.send(Piece::Found(scan.found));
    }
    None
}

/// A part that is being read.
#[derive(Default)]
struct Run {
    at: u64,
    count: u64,
    text: String,
}

impl Run {
    fn grow(&mut self, at: u64, byte: u8) {
        if self.count == 0 {
            self.at = at;
            self.text.clear();
        }
        self.count += 1;
        if self.text.len() < SHOWN {
            self.text.push(char::from(byte));
        }
    }

    fn end(&mut self, wide: bool, found: &mut Vec<Readable>) {
        if self.count >= LEAST {
            let len = self.count * if wide { 2 } else { 1 };
            found.push(Readable { at: self.at, len, wide, text: std::mem::take(&mut self.text) });
        }
        self.count = 0;
    }
}

#[derive(Default)]
struct Scan {
    narrow: Run,
    /// Two bytes for a character can start at an even place or at an odd one.
    even: Run,
    odd: Run,
    before: u8,
    found: Vec<Readable>,
}

impl Scan {
    fn feed(&mut self, at: u64, data: &[u8]) {
        // Disk images have long stretches of nothing.
        if self.before == 0 && self.is_idle() && data.iter().all(|b| *b == 0) {
            return;
        }
        for (at, byte) in (at..).zip(data) {
            self.step(at, *byte);
        }
    }

    fn step(&mut self, at: u64, byte: u8) {
        let before = std::mem::replace(&mut self.before, byte);
        if is_readable(byte) {
            self.narrow.grow(at, byte);
        } else if self.narrow.count > 0 {
            self.narrow.end(false, &mut self.found);
        }
        let wide = if at % 2 == 1 { &mut self.even } else { &mut self.odd };
        if byte == 0 && is_readable(before) {
            wide.grow(at - 1, before);
        } else if wide.count > 0 {
            wide.end(true, &mut self.found);
        }
    }

    fn is_idle(&self) -> bool {
        self.narrow.count + self.even.count + self.odd.count == 0
    }

    /// Where the first part starts that is not over yet.
    fn unfinished(&self) -> Option<u64> {
        [&self.narrow, &self.even, &self.odd].into_iter().filter(|r| r.count > 0).map(|r| r.at).min()
    }

    fn finish(&mut self) {
        self.narrow.end(false, &mut self.found);
        self.even.end(true, &mut self.found);
        self.odd.end(true, &mut self.found);
    }
}

fn is_readable(byte: u8) -> bool {
    matches!(byte, b'\t' | 0x20..=0x7E)
}
