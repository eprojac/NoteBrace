//! The search itself: one thread walks the folders, several read and search the files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use super::decode::No;
use super::filter::Filter;
use super::{Event, LeftOut, Request, Summary, decode, hits};
use crate::Wake;
use crate::find::{Finder, Limits, Stop};
use crate::index::{Exclude, FileEntry, Found, Passed, lock, relative, walk};

const MAX_THREADS: usize = 8;
/// Files waiting to be searched.
const QUEUE: usize = 1_024;
/// How long one file may take.
const TIME_PER_FILE: Duration = Duration::from_secs(10);
/// Files above this come last, and only as many at once as [`Room`] has place for.
const LARGE: u64 = 10_000_000;

#[derive(Default)]
struct Shared {
    events: Mutex<Vec<Event>>,
    cancelled: AtomicBool,
    /// Set by a cancel and when there are enough matches: no more work.
    stop: AtomicBool,
    truncated: AtomicBool,
    searched: AtomicUsize,
    matched: AtomicUsize,
    matches: Mutex<usize>,
    /// How many files the pattern is too slow for, and what to say about the first one.
    slow: Mutex<(usize, String)>,
    left_out: Mutex<LeftOut>,
    /// Files for later, with their sizes.
    large: Mutex<Vec<(PathBuf, u64)>>,
    room: Room,
}

/// The memory for the texts of large files, shared by the threads.
#[derive(Default)]
pub(super) struct Room {
    used: Mutex<u64>,
    freed: Condvar,
}

/// A part of [`Room`] until it is dropped.
pub(super) struct Place<'a>(&'a Room, u64);

impl Room {
    const SIZE: u64 = 500_000_000;

    /// Waits until this much is free. What is larger than all of it gets it alone.
    pub(super) fn take(&self, size: u64) -> Place<'_> {
        let mut used = self.freed.wait_while(lock(&self.used), |used| *used > 0 && *used + size > Self::SIZE).unwrap_or_else(PoisonError::into_inner);
        *used += size;
        Place(self, size)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        *lock(&self.0.used) -= self.1;
        self.0.freed.notify_all();
    }
}

/// A running search. Dropping it cancels the search.
pub struct Job {
    shared: Arc<Shared>,
}

impl Job {
    /// The news since the last call. [`Event::Done`] is always the last one.
    pub fn poll(&self) -> Vec<Event> {
        std::mem::take(&mut lock(&self.shared.events))
    }

    /// Stop the search. A [`Event::Done`] that says so follows soon.
    pub fn cancel(&self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// Files searched so far, to show progress.
    pub fn searched(&self) -> usize {
        self.shared.searched.load(Ordering::Relaxed)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Start a search. `wake` is called whenever [`Job::poll`] has something new. The error is a message
/// about the pattern for the user.
pub fn start(request: Request, wake: Wake) -> Result<Job, String> {
    start_on(Builder::new(), request, wake)
}

/// [`start`] on a thread of this kind.
pub(super) fn start_on(thread: Builder, request: Request, wake: Wake) -> Result<Job, String> {
    if request.pattern.is_empty() {
        return Err("There is nothing to search for".into());
    }
    let finder = Finder::new(&request.pattern, &request.options)?;
    let shared = Arc::new(Shared::default());
    // A web page has no threads: the search is over before this returns.
    #[cfg(target_family = "wasm")]
    {
        drop(thread);
        run(&request, &finder, &shared, &wake);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let worker = shared.clone();
        thread
            .name("find-in-files".into())
            .spawn(move || run(&request, &finder, &worker, &wake))
            .map_err(|error| format!("The search cannot start: {error}"))?;
    }
    Ok(Job { shared })
}

/// One file to search.
enum Task {
    Disk(PathBuf),
    Open(PathBuf, Arc<str>),
}

fn run(request: &Request, finder: &Finder, shared: &Shared, wake: &Wake) {
    #[cfg(target_family = "wasm")]
    {
        // First every file, then each one: the queue has no end.
        let (send, receive) = std::sync::mpsc::channel::<Task>();
        feed(request, shared, &|task| _ = send.send(task));
        drop(send);
        work(request, finder, &Mutex::new(receive), shared, wake);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let threads = std::thread::available_parallelism().map_or(2, usize::from).min(MAX_THREADS);
        let (send, receive) = sync_channel::<Task>(QUEUE);
        let receive = Mutex::new(receive);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let finder = finder.clone();
                let receive = &receive;
                scope.spawn(move || work(request, &finder, receive, shared, wake));
            }
            feed(request, shared, &|task| _ = send.send(task));
            drop(send); // the threads end when the queue is empty
        });
    }
    let cancelled = shared.cancelled.load(Ordering::Relaxed);
    let (slow, problem) = std::mem::take(&mut *lock(&shared.slow));
    let problem = match slow {
        0 => None,
        1 => Some(problem),
        _ => Some(format!("{problem} The same goes for {}.", super::format::counted(slow - 1, "more file", "more files"))),
    };
    let summary = Summary {
        files_searched: shared.searched.load(Ordering::Relaxed),
        files_matched: shared.matched.load(Ordering::Relaxed),
        matches: *lock(&shared.matches),
        cancelled,
        truncated: shared.truncated.load(Ordering::Relaxed),
        problem,
        left_out: std::mem::take(&mut *lock(&shared.left_out)),
    };
    lock(&shared.events).push(Event::Done(summary));
    wake();
}

/// Put every file that is to be searched into the queue, once: project folders can lie inside each other
/// or be the same one under two names, and there are links to files.
fn feed(request: &Request, shared: &Shared, send: &(dyn Fn(Task) + Sync)) {
    let filter = Filter::parse(&request.filter);
    let roots = filter.roots(&request.roots);
    let real_roots: Vec<PathBuf> = roots.iter().map(|root| real(root)).collect();
    let open: HashMap<PathBuf, &(PathBuf, Arc<str>)> = request.open_texts.iter().map(|text| (real(&text.0), text)).collect();
    // The files by their real places.
    let seen: Mutex<HashSet<PathBuf>> = Mutex::default();
    let send_once = |path: PathBuf, place: PathBuf| {
        let task = match open.get(&place) {
            Some((path, text)) => Task::Open(path.clone(), text.clone()),
            None => Task::Disk(path),
        };
        if lock(&seen).insert(place) {
            // The other end of the queue is there as long as this runs.
            send(task);
        }
    };
    let go_on = || !shared.stop.load(Ordering::Relaxed);
    let links = Mutex::new(Vec::new());
    let passed = |passed| match passed {
        Passed::Excluded(file) => {
            if filter.accepts(&file, roots.get(file.root).map(PathBuf::as_path)) {
                lock(&shared.left_out).excluded += 1;
            }
        }
        Passed::Unreadable => lock(&shared.left_out).unreadable += 1,
    };
    walk(&roots, &request.scan, &shared.stop, &passed, &|batch| {
        for Found { file, link } in batch {
            let root = roots.get(file.root).map(PathBuf::as_path);
            if !filter.accepts(&file, root) {
                continue;
            }
            if link {
                lock(&links).push(file.path);
                continue;
            }
            // No folder on the way is a link, as those are not followed.
            let inside = root.and_then(|root| file.path.strip_prefix(root).ok()).filter(|inside| !inside.as_os_str().is_empty());
            let place = match (real_roots.get(file.root), inside) {
                (Some(real_root), Some(inside)) => real_root.join(inside),
                _ => real(&file.path),
            };
            send_once(file.path, place);
        }
        true
    });
    // A file goes by its own name, and by that of a link only when it is not found itself.
    let mut links = std::mem::take(&mut *lock(&links));
    links.sort_unstable();
    for path in links.into_iter().take_while(|_| go_on()) {
        let place = real(&path);
        send_once(path, place);
    }
    let exclude = Exclude::new(&request.scan);
    for (path, _) in request.open_texts.iter().take_while(|_| go_on()) {
        // New files are not on the disk yet. One that is and was not found above is excluded.
        let place = real(path);
        let is_wanted = |(root, folder): (usize, &PathBuf)| {
            let Some(real_root) = real_roots.get(root).filter(|real_root| place.starts_with(real_root)) else { return false };
            let file = FileEntry { path: path.clone(), root, rel: relative(real_root, &place) };
            (place == *real_root || !exclude.file_or_its_folders(&file.rel)) && filter.accepts(&file, Some(folder))
        };
        let wanted = request.roots.is_empty() || !path.exists() && roots.iter().enumerate().any(is_wanted);
        if wanted {
            send_once(path.clone(), place);
        }
    }
}

/// Where a file really is, whatever links lead to it. A file that does not exist yet is in its folder.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| match (path.parent().map(Path::canonicalize), path.file_name()) {
        (Some(Ok(folder)), Some(name)) => folder.join(name),
        _ => path.into(),
    })
}

fn work(request: &Request, finder: &Finder, receive: &Mutex<Receiver<Task>>, shared: &Shared, wake: &Wake) {
    let limit = if request.max_file_size == 0 { u64::MAX } else { request.max_file_size };
    let read = |path: PathBuf, at_once: u64| match decode::read(&path, at_once, request.older.as_ref()) {
        Ok(text) => search(request, finder, path, &text, shared, wake),
        Err(No::Large(size)) if size <= limit => lock(&shared.large).push((path, size)),
        Err(why) => why.count(&mut lock(&shared.left_out)),
    };
    loop {
        let task = lock(receive).recv();
        let Ok(task) = task else { break };
        if shared.stop.load(Ordering::Relaxed) {
            continue; // keep emptying the queue, or the walk would wait for room in it for ever
        }
        match task {
            Task::Open(path, text) => search(request, finder, path, &text, shared, wake),
            Task::Disk(path) => read(path, limit.min(LARGE)),
        }
    }
    while !shared.stop.load(Ordering::Relaxed) {
        let Some((path, size)) = lock(&shared.large).pop() else { break };
        let _place = shared.room.take(size);
        read(path, limit);
    }
}

fn search(request: &Request, finder: &Finder, path: PathBuf, text: &str, shared: &Shared, wake: &Wake) {
    let limit = if request.max_matches == 0 { usize::MAX } else { request.max_matches };
    let limits = Limits { matches: limit - (*lock(&shared.matches)).min(limit), time: TIME_PER_FILE, cancel: Some(&shared.stop) };
    let mut found = finder.search(text, 0..text.len(), &limits);
    if found.stopped == Some(Stop::Cancelled) {
        return;
    }
    shared.searched.fetch_add(1, Ordering::Relaxed);
    if let Some(problem) = found.stopped.and_then(Stop::problem) {
        let mut slow = lock(&shared.slow);
        slow.0 += 1;
        if slow.0 == 1 {
            slow.1 = format!("{}: {problem}", path.display());
        }
    }
    // Other threads may have found something in the meantime.
    let count = found.ranges.len();
    let (room, so_far) = {
        let mut sum = lock(&shared.matches);
        let room = limit - (*sum).min(limit);
        *sum += count.min(room);
        (room, *sum)
    };
    if count > room || found.stopped == Some(Stop::Limit) {
        shared.truncated.store(true, Ordering::Relaxed);
        shared.stop.store(true, Ordering::Relaxed);
        found.ranges.truncate(room);
    }
    if found.ranges.is_empty() {
        return;
    }
    shared.matched.fetch_add(1, Ordering::Relaxed);
    let mut hits = hits::collect(path, text, &found.ranges, hits::longest_line(so_far));
    if let Some(super::Marks(marks)) = &request.marks {
        hits.mark(text, &marks(&hits.path, text));
    }
    lock(&shared.events).push(Event::File(hits));
    wake();
}
