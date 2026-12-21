//! The Mac's choice of apps, through `NSWorkspace`.
//!
//! The bindings of these calls are safe Rust, so nothing here needs `unsafe`, and no script
//! interpreter has to be started for it. An ending without a declared type has one that macOS makes
//! up from the ending ("dyn..."), and that can be given to an app like any other.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::available;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSError, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

use crate::change::{self, Memory, System};
use crate::{Ability, Opener, Outcome, kinds, memory};

/// Recent versions of macOS ask the user about each type, who may want to think about it.
const PATIENCE: Duration = Duration::from_secs(120);

/// Whoever says no this often in a row does not want to be asked again.
const ENOUGH: usize = 3;

/// Asks macOS to give a type to an app, and says whether it did. Nothing when it did not answer.
type Ask = Box<dyn Fn(&NSURL, &UTType) -> Option<bool>>;

struct Mac {
    app: PathBuf,
    id: String,
    refused_in_a_row: Cell<usize>,
    /// [`set_app`], except in tests: macOS would ask whoever is at the screen.
    ask: Ask,
}

impl Mac {
    /// The app this runs in.
    fn new() -> Self {
        let bundle = NSBundle::mainBundle();
        let id = bundle.bundleIdentifier().map_or_else(|| crate::APP_ID.to_owned(), |id| id.to_string());
        Self { app: PathBuf::from(bundle.bundlePath().to_string()), id, refused_in_a_row: Cell::new(0), ask: Box::new(set_app) }
    }

    fn change(&self, kind: &UTType, app: &NSURL) -> Result<(), String> {
        let refused = self.refused_in_a_row.get();
        if refused >= ENOUGH {
            return Err("macOS was not asked any more after several answers were no".to_owned());
        }
        let (refused, result) = match (self.ask)(app, kind) {
            Some(true) if app_for(kind).and_then(|now| name_of(&now)) == name_of(app) => (0, Ok(())),
            Some(_) => (refused + 1, Err("It stays with the app that opens it now: macOS or your answer to its question said so".to_owned())),
            // The question is still on the screen: no more on top of it.
            None => (ENOUGH, Err("macOS did not answer".to_owned())),
        };
        self.refused_in_a_row.set(refused);
        result
    }

    fn url_of(&self, app: &str) -> Option<Retained<NSURL>> {
        if app == self.id {
            return Some(file_url(&self.app));
        }
        if app.starts_with('/') {
            return Path::new(app).exists().then(|| file_url(Path::new(app)));
        }
        NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(app))
    }
}

impl System for Mac {
    fn ours(&self) -> String {
        self.id.clone()
    }

    fn types(&self, ending: &str) -> Result<Vec<String>, String> {
        let kind = type_of(ending).ok_or("macOS has no type for this ending")?;
        Ok(vec![kind.identifier().to_string()])
    }

    fn current(&self, kind: &str) -> Option<String> {
        app_for(&*by_name(kind).ok()?).and_then(|app| name_of(&app))
    }

    fn has(&self, app: &str) -> bool {
        self.url_of(app).is_some()
    }

    fn set(&self, types: &[String], app: &str) -> Vec<Result<(), String>> {
        let url = self.url_of(app).ok_or("The app is gone");
        types.iter().map(|kind| self.change(&*by_name(kind)?, url.as_ref().map_err(|why| (*why).to_owned())?)).collect()
    }

    /// macOS cannot forget a choice, so the first other app it offers for the type gets it.
    fn release(&self, kind: &str) -> Result<(), String> {
        let kind = by_name(kind)?;
        let offered = NSWorkspace::sharedWorkspace().URLsForApplicationsToOpenContentType(&kind);
        let other = offered.iter().find(|app| name_of(app).is_some_and(|name| name != self.id));
        let other = other.ok_or("No other app here opens it. Choose one in Finder: File > Get Info > Open with")?;
        self.change(&kind, &other)
    }
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn type_of(ending: &str) -> Option<Retained<UTType>> {
    UTType::typeWithFilenameExtension(&NSString::from_str(ending))
}

fn by_name(kind: &str) -> Result<Retained<UTType>, String> {
    UTType::typeWithIdentifier(&NSString::from_str(kind)).ok_or_else(|| "macOS has no such type".to_owned())
}

fn app_for(kind: &UTType) -> Option<Retained<NSURL>> {
    NSWorkspace::sharedWorkspace().URLForApplicationToOpenContentType(kind)
}

/// The id of the app at `url`, which stays when the app is moved, or its path when it has none.
fn name_of(url: &NSURL) -> Option<String> {
    let id = NSBundle::bundleWithURL(url).and_then(|bundle| bundle.bundleIdentifier());
    id.or_else(|| url.path()).map(|name| name.to_string())
}

/// Nothing but the call.
// Not run by the tests: macOS would ask whoever is at the screen to change which app opens the files
fn set_app(app: &NSURL, kind: &UTType) -> Option<bool> {
    let workspace = NSWorkspace::sharedWorkspace();
    answer(PATIENCE, |done| workspace.setDefaultApplicationAtURL_toOpenContentType_completionHandler(app, kind, Some(done)))
}

/// Starts something that says at its end whether it failed, and waits for that: true when all went
/// well, nothing when it took too long.
fn answer(patience: Duration, start: impl FnOnce(&RcBlock<dyn Fn(*mut NSError)>)) -> Option<bool> {
    let (sender, answer) = mpsc::channel();
    // Nobody listens any more when the answer comes too late.
    let done = RcBlock::new(move |error: *mut NSError| _ = sender.send(error.is_null()));
    start(&done);
    answer.recv_timeout(patience).ok()
}

/// The calls that go by a type came with macOS 12.
fn knows_types() -> bool {
    available!(macos = 12.0)
}

pub(crate) fn opener(ending: &str) -> Opener {
    let app = || type_of(ending).and_then(|kind| app_for(&kind));
    if knows_types() { opener_of(app().as_deref(), &Mac::new().id) } else { Opener::Unknown }
}

/// What the app at this place is to the app with the id `ours`.
fn opener_of(app: Option<&NSURL>, ours: &str) -> Opener {
    let Some(app) = app else { return Opener::Nobody };
    if name_of(app).as_deref() == Some(ours) {
        return Opener::Ours;
    }
    let path = app.path().map(|path| PathBuf::from(path.to_string()));
    path.as_deref().and_then(Path::file_stem).map_or(Opener::Unknown, |name| Opener::Other(name.to_string_lossy().into_owned()))
}

pub(crate) fn types_to_change(endings: &[String]) -> usize {
    if knows_types() { change::types_to_change(&Mac::new(), endings) } else { 0 }
}

pub(crate) fn ability() -> Ability {
    ability_of(&Mac::new().app, knows_types())
}

fn ability_of(app: &Path, knows_types: bool) -> Ability {
    let no = |why: &str| Ability::No(why.to_owned());
    if !knows_types {
        return no(
            "This needs macOS 12 or later. In Finder, select a file, choose File > Get Info, pick NoteBrace under Open with and click Change All.",
        );
    }
    if app.extension().is_none_or(|e| e != "app") {
        return no("NoteBrace has to be started as an app for this.");
    }
    // A copy on a disk image or in a temporary folder is gone soon, and the choice with it.
    if app.parent().is_none_or(|folder| !folder.iter().any(|part| part == "Applications")) {
        return no("NoteBrace has to be in the Applications folder first.");
    }
    Ability::Direct
}

fn able() -> Result<Mac, String> {
    ability().direct().map(|()| Mac::new())
}

pub(crate) fn make_default(endings: &[String]) -> Result<Outcome, String> {
    take(&able()?, &mut memory()?, endings)
}

fn take(mac: &Mac, memory: &mut Memory, endings: &[String]) -> Result<Outcome, String> {
    let mut outcome = change::make_default(mac, memory, endings)?;
    outcome.next_step = dot_files(&outcome.done);
    Ok(outcome)
}

pub(crate) fn give_back(endings: &[String]) -> Result<Outcome, String> {
    change::give_back(&able()?, &mut memory()?, endings)
}

/// For macOS ".env" is a file without an ending, so the choice for "env" does not reach it.
fn dot_files(endings: &[String]) -> Option<String> {
    let name = endings.iter().map(|e| format!(".{e}")).find(|name| kinds().iter().any(|k| k.names.contains(name)))?;
    Some(format!(
        "To macOS a name such as {name} has no ending, so a double click on such a file opens the same app as before. To open it with NoteBrace, right-click it and choose Open With."
    ))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn the_app_has_to_be_where_it_stays() {
        for app in ["/Applications/NoteBrace.app", "/Users/me/Applications/NoteBrace.app", "/Applications/Tools/NoteBrace.app"] {
            assert_eq!(ability_of(Path::new(app), true), Ability::Direct, "{app}");
        }
        let why = |app: &str, knows_types| match ability_of(Path::new(app), knows_types) {
            Ability::No(why) => why,
            other => panic!("{app}: {other:?}"),
        };
        for app in ["/Volumes/NoteBrace/NoteBrace.app", "/private/var/folders/x/AppTranslocation/y/d/NoteBrace.app"] {
            assert!(why(app, true).contains("Applications folder"), "{app}");
        }
        assert!(why("/Users/me/target/debug", true).contains("started as an app"));
        assert!(why("/Applications/NoteBrace.app", false).contains("macOS 12"));
    }

    #[test]
    fn a_test_program_is_no_app_and_changes_nothing() {
        let Ability::No(why) = ability() else { panic!("{:?}", ability()) };
        assert!(why.contains("started as an app"), "{why}");
        assert_eq!(make_default(&["notebracetest".to_owned()]), Err(why.clone()));
        assert_eq!(give_back(&["notebracetest".to_owned()]), Err(why));
    }

    #[test]
    fn an_ending_nobody_declared_has_a_type_too() {
        let mac = Mac::new();
        let types = mac.types("notebracetest").unwrap();
        assert!(types.iter().all(|kind| kind.starts_with("dyn.")), "{types:?}");
        assert!(types.iter().all(|kind| by_name(kind).is_ok()), "found again by its name");
        assert_eq!(mac.types("yml"), mac.types("yaml"));
    }

    #[test]
    fn every_mac_opens_text_with_something() {
        assert!(matches!(opener("txt"), Opener::Ours | Opener::Other(_)));
        assert!(types_to_change(&["txt".to_owned(), "a b".to_owned()]) <= 1);
    }

    const TEXT: &str = "public.plain-text";

    /// The app that opens text on this Mac in the place of NoteBrace, with these answers in the place
    /// of macOS, which is never asked. The list says which apps it was asked for.
    fn pretend<const N: usize>(answers: [Option<bool>; N]) -> (Mac, Rc<RefCell<Vec<String>>>) {
        let app = app_for(&by_name(TEXT).unwrap()).unwrap();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let ask: Ask = Box::new(move |app, _| {
            let mut log = log.borrow_mut();
            log.push(name_of(app).unwrap());
            answers[log.len() - 1]
        });
        let path = PathBuf::from(app.path().unwrap().to_string());
        (Mac { app: path, id: name_of(&app).unwrap(), refused_in_a_row: Cell::new(0), ask }, asked)
    }

    #[test]
    fn after_three_times_no_it_is_not_asked_again() {
        let no = Some(false);
        let (mac, asked) = pretend([no, no, Some(true), no, no, no]);
        let kinds = vec![TEXT.to_owned(); 8];
        let results = mac.set(&kinds, &mac.id);
        let said = |why: &str| results.iter().map(|result| result.as_ref().is_err_and(|e| e.contains(why))).collect::<Vec<_>>();
        assert_eq!(said("It stays with the app"), [true, true, false, true, true, true, false, false]);
        assert_eq!(said("not asked any more"), [false, false, false, false, false, false, true, true]);
        assert_eq!((results[2].clone(), asked.borrow().len()), (Ok(()), 6), "a yes starts the count again");
    }

    #[test]
    fn a_question_without_an_answer_is_the_last_one() {
        let (mac, asked) = pretend([None]);
        let results = mac.set(&[TEXT.to_owned(), TEXT.to_owned()], &mac.id);
        assert!(results[0].as_ref().is_err_and(|e| e.contains("did not answer")));
        assert!(results[1].as_ref().is_err_and(|e| e.contains("not asked any more")));
        assert_eq!(asked.borrow().len(), 1);
    }

    #[test]
    fn a_yes_that_changed_nothing_is_a_no() {
        let (mac, _) = pretend([Some(true)]);
        let results = mac.set(&["public.folder".to_owned()], "/System/Applications/Utilities/Console.app");
        assert!(results[0].as_ref().is_err_and(|e| e.contains("It stays with the app")), "Finder keeps the folders");
    }

    #[test]
    fn apps_are_found_by_their_id_and_by_their_place() {
        let (mac, asked) = pretend([]);
        assert!(mac.has(&mac.id) && mac.has("com.apple.finder") && mac.has("/System/Library/CoreServices/Finder.app"));
        assert!(!mac.has("com.example.no-such-app") && !mac.has("/no/such.app"));
        assert_eq!(mac.set(&[TEXT.to_owned()], "com.example.no-such-app"), [Err("The app is gone".to_owned())]);
        assert_eq!(mac.set(&["no such type".to_owned()], &mac.id), [Err("macOS has no such type".to_owned())]);
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn a_type_is_left_to_another_app_that_macos_offers() {
        let (mut mac, asked) = pretend([Some(false), Some(false)]);
        assert_eq!(mac.current(TEXT), Some(mac.id.clone()));
        mac.id = "com.example.ours".to_owned();
        assert!(mac.release(TEXT).is_err(), "the answer was no");
        // Now the first app that macOS offers is the one that gives the type back.
        mac.id = asked.borrow()[0].clone();
        assert!(mac.release(TEXT).is_err(), "no again, or there is no other app on this Mac");
        let asked = asked.borrow();
        assert!(mac.has(&asked[0]) && asked[1..].iter().all(|app| *app != asked[0]), "{asked:?}");
    }

    #[test]
    fn what_notebrace_has_already_needs_no_question() {
        let (mac, asked) = pretend([]);
        let folder = tempfile::tempdir().unwrap();
        let mut memory = Memory::read(folder.path().join("kinds.json"));
        let text = ["txt".to_owned()];
        assert_eq!(take(&mac, &mut memory, &text), Ok(Outcome { done: text.to_vec(), ..Outcome::default() }));
        assert!(asked.borrow().is_empty() && memory.kept.before.is_empty());
    }

    #[test]
    fn an_app_goes_by_the_name_of_its_file() {
        let finder = file_url(Path::new("/System/Library/CoreServices/Finder.app"));
        assert_eq!(opener_of(Some(&finder), "com.apple.finder"), Opener::Ours);
        assert_eq!(opener_of(Some(&finder), "com.example.other"), Opener::Other("Finder".to_owned()));
        assert_eq!(opener_of(None, "com.example.other"), Opener::Nobody);
    }

    #[test]
    fn an_answer_is_waited_for_but_not_for_ever() {
        assert_eq!(answer(PATIENCE, |done| done.call((std::ptr::null_mut(),))), Some(true));
        assert_eq!(answer(PATIENCE, |done| done.call((std::ptr::dangling_mut(),))), Some(false), "there was an error");
        assert_eq!(answer(Duration::from_millis(1), |_| ()), None);
    }

    #[test]
    fn files_that_are_only_a_dot_and_an_ending_are_mentioned() {
        let next = |endings: &[&str]| dot_files(&endings.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>());
        assert_eq!(next(&["rs", "toml"]), None);
        assert!(next(&["rs", "env", "npmrc"]).unwrap().contains("a name such as .env has no ending"));
    }

    /// Really changes this Mac's choice, for an ending nobody has. macOS 26 asks each time, and the
    /// answer has to be yes. It cannot forget a choice, so Preview keeps it.
    #[test]
    #[ignore = "macOS asks whoever is at the screen"]
    fn an_ending_goes_to_an_app_and_back() {
        let app = PathBuf::from("/System/Applications/Utilities/Console.app");
        let ours = Mac { app, id: "com.apple.Console".to_owned(), ..Mac::new() };
        let folder = tempfile::tempdir().unwrap();
        let mut memory = change::Memory::read(folder.path().join("kinds.json"));
        let ending = ["notebracetest".to_owned()];
        let kind = ours.types("notebracetest").unwrap();
        assert_eq!(ours.set(&kind, "com.apple.Preview"), [Ok(())]);

        assert_eq!(change::make_default(&ours, &mut memory, &ending).unwrap().done, ending);
        assert_eq!(opener("notebracetest"), Opener::Other("Console".to_owned()));
        assert_eq!(change::give_back(&ours, &mut memory, &ending).unwrap().done, ending);
        assert_eq!(opener("notebracetest"), Opener::Other("Preview".to_owned()));
        assert!(ours.set(&kind, "com.example.no-such-app").iter().all(Result::is_err));
    }
}
