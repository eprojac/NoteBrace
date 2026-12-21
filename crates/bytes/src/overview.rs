//! What is where in a file, for a picture of the whole.

use std::sync::Arc;

use crate::{Job, Sort, Source, Wake};

/// Parts a file is cut into at most.
const PARTS: u64 = 4096;
/// The least bytes of a part, so that how random it is says something.
const LEAST: u64 = 256;
/// Parts handed over at once, at least.
const BATCH: usize = 64;
/// Bytes read at once.
const CHUNK: u64 = 1024 * 1024;

/// What is in one part of a file.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Part {
    /// How much of it is of each sort, in the order of [`Sort::ALL`], from 0 to 1.
    pub shares: [f32; 5],
    /// How random it is, from 0 to 1. Packed and encrypted data are close to 1.
    pub random: f32,
}

/// The bytes in each part of a file of `len` bytes.
pub fn part_size(len: u64) -> u64 {
    len.div_ceil(PARTS).max(LEAST)
}

/// Sums up the parts of the file one after the other. They come in batches.
pub fn sum_up(source: Arc<Source>, wake: Wake) -> Job<Vec<Part>> {
    Job::start(wake, move |worker| {
        let (len, size) = (source.len(), part_size(source.len()));
        let (mut batch, mut data, mut at) = (Vec::new(), Vec::new(), 0);
        let mut counts = [0; 256];
        while at < len && !worker.stopped() {
            // Never more than one part, and never past its end.
            let end = (at / size + 1) * size;
            source.read(at, (end - at).min(CHUNK) as usize, &mut data);
            if data.is_empty() {
                break;
            }
            count(&data, &mut counts);
            at += data.len() as u64;
            worker.went_on(data.len() as u64);
            if at == end || at >= len {
                batch.push(Part::of(&std::mem::replace(&mut counts, [0; 256])));
            }
            if (batch.len() >= BATCH || size >= CHUNK && !batch.is_empty()) && !worker.send(std::mem::take(&mut batch)) {
                return;
            }
        }
        worker.send(batch);
    })
}

fn count(data: &[u8], counts: &mut [u64; 256]) {
    for byte in data {
        let Some(n) = counts.get_mut(usize::from(*byte)) else { continue };
        *n += 1;
    }
}

impl Part {
    /// What is in a part where each byte comes as often as `counts` says.
    fn of(counts: &[u64; 256]) -> Part {
        let all = counts.iter().sum::<u64>().max(1) as f64;
        let sums = Sort::ALL.map(|sort| (0..=255u8).zip(counts).filter(|(byte, _)| Sort::of(*byte) == sort).map(|(_, n)| n).sum::<u64>());
        let bits: f64 = counts.iter().filter(|n| **n > 0).map(|n| *n as f64 / all).map(|p| -p * p.log2()).sum();
        // Few bytes cannot be as mixed as many.
        let most = all.log2().clamp(1.0, 8.0);
        // `abs` takes the sign off a zero.
        Part { shares: sums.map(|n| (n as f64 / all) as f32), random: (bits.abs() / most).min(1.0) as f32 }
    }
}
