//! Whether a server has read the project, as far as the work it reports tells.

use std::collections::HashSet;
use std::time::{Duration, Instant};

/// A server that has reported no work for so long has read the project. Between two kinds of work there
/// are short breaks, and some only begin when they are told of the first file.
const SETTLED: Duration = Duration::from_millis(500);
/// Some servers begin to read the project only a while after they have started, and report it then. Until
/// this age, one that knows nothing may just not have begun.
const YOUNG: Duration = Duration::from_secs(5);
/// Work that nothing was heard of for so long is not waited for. Some servers leave a report open until
/// a mistake in the project is corrected.
const FORGOTTEN: Duration = Duration::from_secs(30);

pub(crate) struct Reading {
    /// When it was ready to talk.
    hello: Instant,
    /// Work it has reported and not finished.
    work: HashSet<String>,
    /// When it last reported any, or may have begun some.
    heard: Instant,
    /// It has read the project. It may read more later, when the project changes. It still knows the
    /// rest then.
    settled: bool,
}

impl Reading {
    pub fn new(now: Instant) -> Self {
        Self { hello: now, work: HashSet::new(), heard: now, settled: false }
    }

    /// Whether it has only just started.
    pub fn is_young(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.hello) < YOUNG
    }

    /// Whether it works on something, as far as it has told.
    pub fn is_working(&self) -> bool {
        !self.work.is_empty()
    }

    pub fn is_done(&mut self, now: Instant) -> bool {
        let silent = now.saturating_duration_since(self.heard) >= if self.is_working() { FORGOTTEN } else { SETTLED };
        self.settled |= silent && !self.is_young(now);
        silent || self.settled
    }

    /// It may begin with something now, or goes on with it.
    pub fn stir(&mut self, now: Instant) {
        // If it was done until now, that has to be noted first.
        self.is_done(now);
        self.heard = now;
    }

    pub fn begin(&mut self, work: String, now: Instant) {
        self.stir(now);
        self.work.insert(work);
    }

    pub fn go_on(&mut self, work: &str, now: Instant) {
        if self.work.contains(work) {
            self.stir(now);
        }
    }

    /// True when nothing is left to do.
    pub fn end(&mut self, work: &str, now: Instant) -> bool {
        self.go_on(work, now);
        self.work.remove(work) && self.work.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One that starts at 0, and times after that in milliseconds.
    fn new() -> (Reading, impl Fn(u64) -> Instant) {
        let start = Instant::now();
        (Reading::new(start), move |ms| start + Duration::from_millis(ms))
    }

    #[test]
    fn a_short_silence_means_that_it_is_done() {
        let (mut r, at) = new();
        assert!(!r.is_done(at(400)));
        r.begin("index".into(), at(450));
        r.begin("more".into(), at(500));
        assert!(!r.end("index", at(1000)) && !r.is_done(at(3000)));
        assert!(r.end("more", at(3000)) && !r.is_working());
        assert!(!r.is_done(at(3400)) && r.is_done(at(3500)));
        // It is young, so this may be what it really has to do.
        r.begin("index".into(), at(3600));
        assert!(!r.is_done(at(9000)));
        assert!(!r.end("what nobody has heard of", at(9000)));
    }

    #[test]
    fn who_has_read_the_project_still_knows_it_while_reading_on() {
        let (mut r, at) = new();
        // Nobody asked in the meantime.
        r.begin("index".into(), at(8000));
        assert!(r.is_done(at(8100)) && r.is_working());
    }

    #[test]
    fn work_that_never_ends_is_not_waited_for() {
        let (mut r, at) = new();
        r.begin("load".into(), at(100));
        assert!(!r.is_done(at(30_000)));
        r.go_on("load", at(30_000));
        r.go_on("something else", at(50_000));
        assert!(!r.is_done(at(59_900)) && r.is_done(at(60_000)));
    }
}
