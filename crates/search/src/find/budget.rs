//! How much work one search may do. Every matcher in this module reports its work here, so a hostile
//! pattern ends in an error instead of a hang, and a background search can be cancelled in the middle.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What one search may cost and how much it may return.
#[derive(Clone, Copy, Debug)]
pub struct Limits<'a> {
    /// Stop after this many matches.
    pub matches: usize,
    /// Give up after this long.
    pub time: Duration,
    /// Give up when this becomes true.
    pub cancel: Option<&'a AtomicBool>,
}

impl Default for Limits<'_> {
    /// Every match, two seconds, not cancellable.
    fn default() -> Self {
        Limits { matches: usize::MAX, time: Duration::from_secs(2), cancel: None }
    }
}

/// Why a search ended before the end of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// The number of matches asked for was reached.
    Limit,
    /// The search was cancelled.
    Cancelled,
    /// The pattern needs too much work on this text.
    TooSlow,
}

impl Stop {
    /// The message for the user; `None` when nothing went wrong.
    pub fn problem(self) -> Option<&'static str> {
        match self {
            Stop::Limit | Stop::Cancelled => None,
            Stop::TooSlow => Some("The pattern takes too long on this text. Try a simpler pattern, or one with fewer nested repeats."),
        }
    }
}

/// Units of work between two looks at the clock. One unit is one step of the backtracking matcher
/// or a short run of bytes for the linear one, so this is a fraction of a millisecond.
const CHECK_EVERY: u64 = 1 << 16;
/// Steps the backtracking matcher may take before the size of the text counts.
const BASE_STEPS: u64 = 60_000_000;
/// Steps it may take for every byte of text on top of that.
const STEPS_PER_BYTE: u64 = 60;

pub(super) struct Budget<'a> {
    /// Work done since the last look at the clock.
    pending: u64,
    /// The part of it that was backtracking.
    stepped: u64,
    /// Steps left for the backtracking matcher.
    steps: u64,
    until: Instant,
    /// When the clock was last looked at.
    looked: Instant,
    cancel: Option<&'a AtomicBool>,
}

impl<'a> Budget<'a> {
    pub(super) fn new(limits: &Limits<'a>, text_len: usize) -> Self {
        let now = Instant::now();
        Budget {
            pending: 0,
            stepped: 0,
            steps: BASE_STEPS.saturating_add(STEPS_PER_BYTE.saturating_mul(text_len as u64)),
            until: now.checked_add(limits.time).unwrap_or(now + Duration::from_secs(3600)),
            looked: now,
            cancel: limits.cancel,
        }
    }

    /// Report one search of the linear engine: how many bytes it has read for certain, and how many lay
    /// before it. It may have read all of them to find a match near by. An error ends the search.
    #[inline]
    pub(super) fn read(&mut self, bytes: usize, ahead: usize) -> Result<(), Stop> {
        self.pending += 64 + bytes as u64 / 16 + ahead as u64 / 1024;
        if self.pending < CHECK_EVERY { Ok(()) } else { self.check() }
    }

    /// Report steps of the backtracking matcher. An error ends the search.
    #[inline]
    pub(super) fn step(&mut self, steps: usize) -> Result<(), Stop> {
        self.pending += steps as u64;
        self.stepped += steps as u64;
        if self.pending < CHECK_EVERY { Ok(()) } else { self.check() }
    }

    /// Time left.
    pub(super) fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// Look at the clock now. Returns the time since it was last looked at.
    pub(super) fn look(&mut self) -> Result<Duration, Stop> {
        let before = self.looked;
        self.check()?;
        Ok(self.looked.saturating_duration_since(before))
    }

    #[cold]
    fn check(&mut self) -> Result<(), Stop> {
        self.steps = self.steps.checked_sub(self.stepped).ok_or(Stop::TooSlow)?;
        (self.pending, self.stepped) = (0, 0);
        if self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(Stop::Cancelled);
        }
        self.looked = Instant::now();
        if self.looked >= self.until { Err(Stop::TooSlow) } else { Ok(()) }
    }
}
