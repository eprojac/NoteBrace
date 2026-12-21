//! The same work on many pieces, on all of the processor's cores.

use std::sync::atomic::{AtomicUsize, Ordering};

/// `f(0)` to `f(count - 1)`, in order. The caller waits, and does its part.
pub fn map<T: Send>(count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    map_on(std::thread::available_parallelism().map_or(1, usize::from), count, f)
}

fn map_on<T: Send>(cores: usize, count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = cores.min(count);
    if threads < 2 {
        return (0..count).map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut made = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count {
                return made;
            }
            made.push((i, f(i)));
        }
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..threads).filter_map(|_| std::thread::Builder::new().name("many".into()).spawn_scoped(s, work).ok()).collect();
        let mut all = work();
        for other in others {
            all.extend(other.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        all
    });
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, made)| made).collect()
}

#[cfg(test)]
mod tests {
    use super::{map, map_on};

    #[test]
    fn what_is_made_comes_in_order() {
        for count in [0, 1, 2, 1000] {
            let wanted: Vec<usize> = (0..count).map(|i| i * 3).collect();
            assert_eq!(map(count, |i| i * 3), wanted);
            for cores in [1, 2, 7] {
                assert_eq!(map_on(cores, count, |i| i * 3), wanted, "{cores} cores");
            }
        }
    }

    #[test]
    fn a_piece_that_fails_fails_the_whole_on_whatever_core() {
        for piece in 0..8 {
            assert!(std::panic::catch_unwind(|| map_on(4, 8, |i| assert!(i != piece))).is_err(), "{piece}");
        }
    }
}
