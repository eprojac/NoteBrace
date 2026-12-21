//! What is kept between runs: which windows there were, where, and what each one held.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use notebrace_engine::unsaved::{self, Saved};
use notebrace_files::{dirs, store};
use serde::{Deserialize, Serialize};

/// Where a window is, in points. Wayland tells only its size.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Place {
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub full_screen: bool,
}

impl Place {
    pub fn position(&self) -> Option<(f32, f32)> {
        self.x.zip(self.y)
    }

    /// Whether enough of the top edge is on one of `screens` (left, top, right, bottom) to take
    /// hold of the window. A system that does not tell where it is takes care of that itself.
    pub fn is_reachable(&self, screens: &[[f32; 4]]) -> bool {
        let Some((x, y)) = self.position() else { return true };
        screens.iter().any(|[left, top, right, bottom]| {
            let seen = (x + self.width).min(*right) - x.max(*left);
            seen >= 100.0 && y >= top - 1.0 && y <= bottom - 40.0
        })
    }

    fn is_sane(&self) -> bool {
        let (x, y) = self.position().unwrap_or_default();
        let all = [x, y, self.width, self.height];
        all.iter().all(|v| v.is_finite() && v.abs() < 100_000.0) && self.width >= 100.0 && self.height >= 100.0
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// The name of the file with the window's contents.
    pub slot: String,
    #[serde(default)]
    pub place: Option<Place>,
}

/// The windows in order; the first is the one everything starts with.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct List {
    pub windows: Vec<Entry>,
}

const PREFIX: &str = "window-";

fn list_file() -> PathBuf {
    dirs::session().join("windows.json")
}

/// The name for a window that is none of `used`.
pub fn free_slot<'a>(used: impl Iterator<Item = &'a str>) -> String {
    let used: BTreeSet<&str> = used.collect();
    (1usize..).map(|n| format!("{PREFIX}{n}")).find(|s| !used.contains(s.as_str())).unwrap_or_default()
}

/// The contents files in the folder, by the names of their windows.
fn slots_on_disk() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dirs::session()) else { return Vec::new() };
    let mut found: Vec<(usize, String)> = entries
        .flatten()
        .filter_map(|e| {
            let slot = e.file_name().to_str()?.strip_suffix(".json")?.to_owned();
            Some((slot.strip_prefix(PREFIX)?.parse().ok()?, slot))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, slot)| slot).collect()
}

/// What the last run left.
#[derive(Default)]
pub struct Past {
    /// Its windows with what they held.
    pub windows: Vec<(Entry, Saved)>,
    /// What could not be read, for the user.
    pub problems: Vec<String>,
}

/// What the window `slot` held. A file that cannot be read is moved out of the way of the next
/// writing.
fn contents(slot: &str) -> Result<Saved, String> {
    let file = unsaved::file(slot);
    let was_there = file.exists();
    if let Some(saved) = unsaved::read(slot) {
        return Ok(saved);
    }
    if !was_there {
        return Ok(Saved::default());
    }
    // A damaged one is read as that. This one is too big, or not ours to read now.
    let aside = (1u32..).map(|n| file.with_extension(format!("json.unread-{n}"))).find(|p| !p.exists());
    if let Some(Err(e)) = aside.map(|aside| std::fs::rename(&file, aside)) {
        log::error!("{} could not be moved aside: {e}", file.display());
    }
    Err(format!("What a window held could not be read. Its file is kept in {}", dirs::session().display()))
}

pub fn read() -> Past {
    // Without the list the contents are still there: nobody's text may be lost over it.
    let list: List = store::read(&list_file()).unwrap_or_default();
    let mut seen = BTreeSet::new();
    let mut past = Past::default();
    for mut e in list.windows {
        let named = e.slot.strip_prefix(PREFIX).is_some_and(|n| n.parse::<usize>().is_ok());
        if !named || !seen.insert(e.slot.clone()) {
            continue;
        }
        match contents(&e.slot) {
            Ok(saved) => {
                e.place = e.place.filter(Place::is_sane);
                past.windows.push((e, saved));
            }
            Err(why) => past.problems.push(why),
        }
    }
    // The contents are written before the list, so a stop in between leaves some it does not name.
    let has_text = |s: &Saved| s.docs.iter().any(|d| d.unsaved.is_some());
    let listed = !seen.is_empty();
    for slot in slots_on_disk().into_iter().filter(|s| !seen.contains(s)) {
        match contents(&slot) {
            Ok(saved) if !listed || has_text(&saved) => past.windows.push((Entry { slot, place: None }, saved)),
            Ok(_) => {}
            Err(why) => past.problems.push(why),
        }
    }
    past
}

/// One writing: the contents that changed, and the list of all windows.
pub struct Job {
    pub contents: Vec<(String, Saved)>,
    pub list: List,
}

impl Job {
    /// The contents go first, then the list that names them, then what no window names any more: a
    /// stop in between loses nothing. One window that cannot be written does not stop the others.
    fn write(&self) -> Result<(), String> {
        let mut result = Ok(());
        for (slot, saved) in &self.contents {
            result = result.and(unsaved::write(&unsaved::file(slot), saved));
        }
        result = result.and(store::write(&list_file(), &self.list).map_err(|e| e.to_string()));
        result.as_ref().map_err(String::clone)?;
        for slot in slots_on_disk() {
            if !self.list.windows.iter().any(|e| e.slot == slot) {
                let _ = std::fs::remove_file(unsaved::file(&slot));
            }
        }
        Ok(())
    }
}

/// Writes on a thread of its own: a write waits for the disk, which typing must not.
pub struct Saver {
    jobs: Sender<(Job, Option<Sender<Result<(), String>>>)>,
    failures: Receiver<String>,
}

impl Saver {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<Saver> {
        let (jobs, work) = mpsc::channel::<(Job, Option<Sender<Result<(), String>>>)>();
        let (report, failures) = mpsc::channel();
        std::thread::Builder::new().name("state".into()).spawn(move || {
            // What a crash in the middle of a writing left.
            notebrace_files::sweep_leftovers(&dirs::session());
            for (job, done) in work {
                let result = job.write();
                if let Err(e) = &result {
                    log::error!("the state for the next start was not written: {e}");
                }
                match (done, result) {
                    (Some(done), result) => {
                        let _ = done.send(result);
                    }
                    (None, Err(e)) => {
                        let _ = report.send(e);
                        wake();
                    }
                    (None, Ok(())) => {}
                }
            }
        })?;
        Ok(Saver { jobs, failures })
    }

    pub fn write(&self, job: Job) {
        let _ = self.jobs.send((job, None));
    }

    /// Writes, and returns when it is on the disk, or why it is not.
    pub fn write_now(&self, job: Job) -> Result<(), String> {
        let (done, wait) = mpsc::channel();
        self.jobs.send((job, Some(done))).map_err(|_| "the thread that writes has stopped")?;
        wait.recv_timeout(Duration::from_secs(20)).map_err(|_| "the disk does not answer")?
    }

    /// Why the last writing failed, once.
    pub fn failure(&self) -> Option<String> {
        self.failures.try_iter().last()
    }
}

/// Says when to write: some time after the last change, and not much later while changes go on.
#[derive(Default, Debug)]
pub struct Timer {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Timer {
    const QUIET: Duration = Duration::from_secs(2);
    const LATEST: Duration = Duration::from_secs(8);
    const AGAIN: Duration = Duration::from_secs(30);

    pub fn changed(&mut self, now: Instant) {
        self.first = Some(self.first.map_or(now, |f| f.min(now)));
        self.last = Some(now);
    }

    /// How long until writing is due. `None` when nothing changed.
    pub fn due_in(&self, now: Instant) -> Option<Duration> {
        let at = (self.last? + Self::QUIET).min(self.first? + Self::LATEST);
        Some(at.saturating_duration_since(now))
    }

    pub fn done(&mut self) {
        *self = Timer::default();
    }

    /// Writing failed: it is tried again after a while, or after the next change.
    pub fn failed(&mut self, now: Instant) {
        self.first.get_or_insert(now + Self::AGAIN);
        self.last.get_or_insert(now + Self::AGAIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place { x: Some(100.0), y: Some(50.0), width: 800.0, height: 600.0, maximized: false, full_screen: false };

    #[test]
    fn a_window_off_every_screen_is_noticed() {
        let screens = [[0.0, 0.0, 1440.0, 900.0], [1440.0, -200.0, 3360.0, 880.0]];
        assert!(PLACE.is_reachable(&screens));
        let at = |x, y| Place { x: Some(x), y: Some(y), ..PLACE };
        assert!(at(3000.0, -150.0).is_reachable(&screens));
        assert!(at(-650.0, 50.0).is_reachable(&screens), "some of it is enough");
        for lost in [at(5000.0, 50.0), at(100.0, -700.0), at(100.0, 890.0), at(-780.0, 50.0)] {
            assert!(!lost.is_reachable(&screens), "{lost:?}");
        }
        assert!(Place { x: None, y: None, ..PLACE }.is_reachable(&screens), "the system knows");
    }

    #[test]
    fn a_place_without_a_position_comes_back() {
        for place in [PLACE, Place { x: None, y: None, ..PLACE }] {
            assert!(place.is_sane());
            assert_eq!(serde_json::from_value::<Place>(serde_json::to_value(place).unwrap()).unwrap(), place);
        }
    }

    #[test]
    fn new_windows_get_the_first_free_name() {
        assert_eq!(free_slot([].into_iter()), "window-1");
        assert_eq!(free_slot(["window-1", "window-3"].into_iter()), "window-2");
    }

    #[test]
    fn writing_waits_for_quiet_but_not_for_ever() {
        let (mut timer, start) = (Timer::default(), Instant::now());
        assert_eq!(timer.due_in(start), None);
        timer.changed(start);
        assert_eq!(timer.due_in(start), Some(Timer::QUIET));
        for s in 1..=20 {
            timer.changed(start + Duration::from_secs(s));
        }
        assert_eq!(timer.due_in(start + Duration::from_secs(5)), Some(Duration::from_secs(3)));
        assert_eq!(timer.due_in(start + Duration::from_secs(20)), Some(Duration::ZERO));
        timer.done();
        assert_eq!(timer.due_in(start), None);
    }

    #[test]
    fn a_failed_writing_is_tried_again() {
        let (mut timer, start) = (Timer::default(), Instant::now());
        timer.failed(start);
        assert_eq!(timer.due_in(start), Some(Timer::AGAIN + Timer::QUIET));
        timer.changed(start);
        assert_eq!(timer.due_in(start), Some(Timer::QUIET), "sooner when something changes");
        timer.failed(start);
        assert_eq!(timer.due_in(start), Some(Timer::QUIET));
    }

    #[test]
    fn windows_come_back_with_their_contents() {
        let _home = crate::tests::Home::new();
        let read = || {
            let past = read();
            assert_eq!(past.problems, Vec::<String>::new());
            past.windows
        };
        assert!(read().is_empty());

        let saved = |name: &str| Saved { find_history: vec![name.into()], ..Saved::default() };
        let with_text = |text: &str| Saved { docs: vec![unsaved::SavedDoc { unsaved: Some(text.into()), ..Default::default() }], ..Saved::default() };
        let entry = |slot: &str| Entry { slot: slot.into(), place: Some(PLACE) };
        let list = |slots: &[&str]| List { windows: slots.iter().map(|s| entry(s)).collect() };
        let saver = Saver::start(Arc::new(|| {})).unwrap();
        let contents = vec![("window-1".into(), saved("one")), ("window-2".into(), saved("two"))];
        saver.write_now(Job { contents, list: list(&["window-2", "window-1"]) }).unwrap();
        let back: Vec<_> = read().into_iter().map(|(e, s)| (e.slot, s.find_history, e.place)).collect();
        assert_eq!(back, [("window-2".into(), vec!["two".into()], Some(PLACE)), ("window-1".into(), vec!["one".into()], Some(PLACE))]);

        // A window that is gone takes its file along; the others stay as they were.
        saver.write_now(Job { contents: vec![], list: list(&["window-1"]) }).unwrap();
        assert!(!unsaved::file("window-2").exists());
        assert_eq!(read().len(), 1);

        // A damaged list does not cost the contents.
        std::fs::write(list_file(), "{").unwrap();
        assert_eq!(read()[0].1.find_history, ["one"]);

        // A list naming other files than window contents is not followed.
        store::write(&list_file(), &list(&["../settings", "window-1", "window-1"])).unwrap();
        assert_eq!(read().len(), 1);

        // A stop before the list was written: only a window with text comes back without it.
        unsaved::write(&unsaved::file("window-3"), &with_text("new")).unwrap();
        unsaved::write(&unsaved::file("window-4"), &saved("closed")).unwrap();
        assert_eq!(read().iter().map(|(e, _)| e.slot.as_str()).collect::<Vec<_>>(), ["window-1", "window-3"]);

        // A window that cannot be written is reported, costs the others nothing, and removes nothing.
        let contents = vec![("window-\0".into(), saved("bad")), ("window-1".into(), saved("one again"))];
        assert!(saver.write_now(Job { contents, list: list(&["window-1"]) }).is_err());
        assert_eq!(read()[0].1.find_history, ["one again"]);
        assert!(unsaved::file("window-4").exists());
        saver.write(Job { contents: vec![("window-\0".into(), saved("bad"))], list: list(&["window-1", "window-3"]) });
        saver.write_now(Job { contents: vec![], list: list(&["window-1", "window-3"]) }).unwrap();
        assert!(saver.failure().is_some() && saver.failure().is_none());

        // Contents that cannot be read are set aside, out of reach of the next writing, and told:
        // damaged ones by their window, one that is too big or refused as a problem.
        std::fs::write(unsaved::file("window-1"), "{\"docs\": 5}").unwrap();
        std::fs::File::create(unsaved::file("window-3")).unwrap().set_len(notebrace_files::MAX_FILE_SIZE + 1).unwrap();
        let past = super::read();
        assert_eq!(past.windows.iter().map(|(_, s)| s.damaged.is_some()).collect::<Vec<_>>(), [true]);
        assert_eq!(past.problems.len(), 1);
        saver.write_now(Job { contents: vec![("window-1".into(), saved("empty"))], list: list(&["window-1"]) }).unwrap();
        let aside = |name: &str| std::fs::metadata(dirs::session().join(name)).is_ok_and(|m| m.len() > 0);
        assert!(aside("window-1.json.damaged-1") && aside("window-3.json.unread-1"));
        assert_eq!(read().len(), 1);
    }

    #[test]
    #[cfg(unix)]
    fn contents_that_cannot_be_read_are_told_even_when_they_cannot_be_moved() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::tests::Home::new();
        // No list names it, as after a stop before that was written.
        std::fs::File::create(unsaved::file("window-1")).unwrap().set_len(notebrace_files::MAX_FILE_SIZE + 1).unwrap();
        let allow = |mode| std::fs::set_permissions(dirs::session(), std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        let past = read();
        allow(0o700);
        assert_eq!((past.windows.len(), past.problems.len()), (0, 1));
    }
}
