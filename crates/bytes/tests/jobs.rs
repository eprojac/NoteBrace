//! How work in the background is followed, and how it ends early: the file changes, or nobody waits.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notebrace_bytes::overview::{Part, part_size, sum_up};
use notebrace_bytes::search::{Needle, all};
use notebrace_bytes::strings::{Piece, list};
use notebrace_bytes::{Job, Source, Wake};

const PAGE: usize = 64 * 1024;

fn file(bytes: &[u8]) -> (tempfile::TempDir, Arc<Source>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, bytes).unwrap();
    let source = Arc::new(Source::open(&path).unwrap());
    (dir, source)
}

fn quiet() -> Wake {
    Arc::new(|| {})
}

#[test]
fn a_job_can_be_asked_from_time_to_time_and_says_how_far_it_is() {
    let (_dir, source) = file(&[vec![0; 3 * PAGE], b"some text".to_vec()].concat());
    let mut job = list(source.clone(), 0, 10, quiet());
    let mut texts = Vec::new();
    while !job.is_done() {
        for piece in std::iter::from_fn(|| job.take()) {
            let Piece::Found(found) = piece else { panic!("there is no more to come") };
            texts.extend(found.into_iter().map(|one| (one.at, one.text)));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(texts, [(3 * PAGE as u64, "some text".to_string())]);
    assert_eq!(job.bytes_read(), source.len());
}

/// How often a job calls its owner when the owner drops it at the first call.
fn calls_when_dropped<T: Send + 'static>(start: impl FnOnce(Wake) -> Job<T>) -> usize {
    let (give, owned) = channel::<Job<T>>();
    let owned = Mutex::new(Some(owned));
    let (called, calls) = channel();
    let wake: Wake = Arc::new(move || {
        if let Some(owned) = owned.lock().unwrap().take() {
            drop(owned.recv().unwrap());
        }
        called.send(()).unwrap();
    });
    give.send(start(wake)).unwrap();
    // Comes to its end with the thread of the job, which is the last to have a sender.
    calls.iter().count()
}

#[test]
fn a_job_that_nobody_waits_for_stops_at_its_next_result() {
    let words: Vec<u8> = (0..60_000).flat_map(|i| format!("word {i}\0").into_bytes()).collect();
    let (_dir, source) = file(&words);
    // Once for the first result and once for the end.
    assert_eq!(calls_when_dropped(|wake| all(source.clone(), Needle::bytes(b"word").unwrap(), usize::MAX, wake)), 2, "a search");
    assert_eq!(calls_when_dropped(|wake| list(source.clone(), 0, usize::MAX, wake)), 2, "a list of texts");
    assert_eq!(calls_when_dropped(|wake| sum_up(source.clone(), wake)), 2, "an overview");
}

#[test]
fn a_file_that_goes_away_has_no_overview() {
    let (dir, source) = file(&[1; 3 * PAGE]);
    std::fs::remove_file(dir.path().join("file")).unwrap();
    let mut job = sum_up(source.clone(), quiet());
    assert_eq!(job.wait(Duration::from_secs(60)), Some(Vec::new()));
    assert!(source.has_changed());
    assert_eq!(source.path(), dir.path().join("file"), "where it was is still known");
}

#[test]
fn the_overview_of_a_huge_file_shows_its_first_part_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge");
    let len = 5u64 << 30;
    // All zeros, and on most disks these take no room.
    if std::fs::File::create(&path).unwrap().set_len(len).is_err() {
        return;
    }
    // Whoever is told of a result has a look at it before the work goes on.
    let (looked, go_on) = channel::<()>();
    let go_on = Mutex::new(go_on);
    let mut job = sum_up(Arc::new(Source::open(&path).unwrap()), Arc::new(move || _ = go_on.lock().unwrap().recv()));
    let first = job.wait(Duration::from_secs(60)).unwrap();
    assert_eq!(first, [Part { shares: [1.0, 0.0, 0.0, 0.0, 0.0], random: 0.0 }]);
    assert_eq!(job.bytes_read(), part_size(len));
    drop(job);
    drop(looked);
}

#[test]
fn bytes_stay_right_when_more_is_looked_at_than_is_kept() {
    let data: Vec<u8> = (0..70 * PAGE).map(|i| (i / PAGE) as u8).collect();
    let (_dir, source) = file(&data);
    for round in 0..2 {
        for page in 0..70 {
            assert_eq!(source.byte((page * PAGE) as u64 + 5), Some(page as u8), "round {round}");
        }
    }
}
