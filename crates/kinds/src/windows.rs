//! What the registry says about NoteBrace and its files, for this user only.
//!
//! Windows lets nobody but the user choose the app for an ending. A program can say what it opens,
//! which puts it under "Open with", and show the right page of the settings.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use windows_registry::{CLASSES_ROOT, CURRENT_USER, Key};

use crate::data::data;
use crate::{Ability, Opener, Outcome, cleaned, kinds};

const NAME: &str = "NoteBrace";
/// What the registry calls files that NoteBrace opens.
const PROG_ID: &str = "NoteBrace.File";
const MENU: &str = "Open with NoteBrace";
/// The menu of every file, whatever its ending, and the one of folders.
const MENUS: [&str; 2] = [r"Classes\*\shell\NoteBrace", r"Classes\Directory\shell\NoteBrace"];
const CAPABILITIES: &str = r"NoteBrace\Capabilities";
const ASSOCIATIONS: &str = r"NoteBrace\Capabilities\FileAssociations";
const SETTINGS: &str = "ms-settings:defaultapps?registeredAppUser=NoteBrace";

/// The part of the registry this writes to, and the program it writes about.
pub(crate) struct Registry {
    /// `Software`, except in tests.
    base: String,
    /// What was installed for this user and for everybody, which Windows shows as one.
    classes: &'static Key,
    exe: PathBuf,
    /// Opens a page of the Windows settings, except in tests.
    show: fn(&str) -> Result<(), String>,
}

pub(crate) type Done = windows_registry::Result<()>;

impl Registry {
    fn new() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| format!("Windows does not say where NoteBrace is: {e}"))?;
        Ok(Self { base: "Software".to_owned(), classes: CLASSES_ROOT, exe, show: craft_platform::open::open_external })
    }

    fn path(&self, path: &str) -> String {
        format!(r"{}\{path}", self.base)
    }

    fn create(&self, path: &str) -> windows_registry::Result<Key> {
        CURRENT_USER.create(self.path(path))
    }

    fn open(&self, path: &str) -> Option<Key> {
        CURRENT_USER.options().read().write().open(self.path(path)).ok()
    }

    /// Sets the text of a key itself, without the name of a value.
    fn set(&self, path: &str, text: &str) -> Done {
        self.create(path)?.set_string("", text)
    }

    /// What Windows knows the program's own entry by.
    fn application(&self) -> String {
        let name = self.exe.file_name().unwrap_or_default().to_string_lossy();
        format!(r"Classes\Applications\{name}")
    }

    pub(crate) fn register(&self) -> Done {
        let exe = self.exe.display();
        let (icon, command) = (format!("{exe},0"), format!("\"{exe}\" \"%1\""));
        let application = self.application();
        self.set(&format!(r"Classes\{PROG_ID}"), "Text or code")?;
        self.create(&application)?.set_string("FriendlyAppName", NAME)?;
        for opens in [&format!(r"Classes\{PROG_ID}"), &application] {
            self.set(&format!(r"{opens}\DefaultIcon"), &icon)?;
            self.set(&format!(r"{opens}\shell\open\command"), &command)?;
        }
        for menu in MENUS {
            self.set(menu, MENU)?;
            self.create(menu)?.set_string("Icon", &icon)?;
            self.set(&format!(r"{menu}\command"), &command)?;
        }
        let capabilities = self.create(CAPABILITIES)?;
        capabilities.set_string("ApplicationName", NAME)?;
        capabilities.set_string("ApplicationDescription", "A fast editor for code and text")?;
        capabilities.set_string("ApplicationIcon", &icon)?;
        let recommended = kinds().iter().filter(|kind| kind.recommended).flat_map(|kind| &kind.endings);
        self.associate(recommended.map(String::as_str))?;
        self.offer(known_endings().into_iter())?;
        self.create("RegisteredApplications")?.set_string(NAME, self.path(CAPABILITIES))
    }

    /// Puts NoteBrace under "Open with" for these endings.
    fn offer<'a>(&self, endings: impl Iterator<Item = &'a str>) -> Done {
        let supported = self.create(&format!(r"{}\SupportedTypes", self.application()))?;
        for ending in endings {
            supported.set_string(format!(".{ending}"), "")?;
            self.create(&open_with(ending))?.set_string(PROG_ID, "")?;
        }
        Ok(())
    }

    /// Puts these endings on NoteBrace's page in the settings.
    fn associate<'a>(&self, endings: impl Iterator<Item = &'a str>) -> Done {
        let associations = self.create(ASSOCIATIONS)?;
        endings.into_iter().try_for_each(|ending| associations.set_string(format!(".{ending}"), PROG_ID))
    }

    pub(crate) fn unregister(&self) -> Done {
        let mut endings: BTreeSet<String> = known_endings().into_iter().map(str::to_owned).collect();
        if let Some(values) = self.open(ASSOCIATIONS).as_ref().and_then(|key| key.values().ok()) {
            endings.extend(values.filter_map(|(name, _)| Some(name.strip_prefix('.')?.to_owned())));
        }
        for ending in endings {
            let Some(programs) = self.open(&open_with(&ending)) else { continue };
            // It is not there when the user took it out.
            _ = programs.remove_value(PROG_ID);
            self.remove_if_empty(&open_with(&ending))?;
            self.remove_if_empty(&format!(r"Classes\.{ending}"))?;
        }
        let own = [format!(r"Classes\{PROG_ID}"), self.application(), CAPABILITIES.to_owned()];
        for path in own.iter().map(String::as_str).chain(MENUS) {
            if self.open(path).is_some() {
                CURRENT_USER.remove_tree(self.path(path))?;
            }
        }
        self.remove_if_empty(NAME)?;
        if let Some(apps) = self.open("RegisteredApplications").filter(|apps| apps.get_string(NAME).is_ok()) {
            apps.remove_value(NAME)?;
        }
        Ok(())
    }

    fn remove_if_empty(&self, path: &str) -> Done {
        let empty = |key: &Key| Some(key.keys().ok()?.next().is_none() && key.values().ok()?.next().is_none());
        if self.open(path).as_ref().and_then(empty) == Some(true) { CURRENT_USER.remove_tree(self.path(path)) } else { Ok(()) }
    }

    fn make_default(&self, endings: &[String]) -> Result<Outcome, String> {
        let (mut outcome, others) = self.sorted(endings);
        if outcome.done.is_empty() && others.is_empty() {
            return Ok(outcome);
        }
        let new = || others.iter().map(String::as_str);
        // Also when there is nothing new: the program may have moved since.
        self.register().and_then(|()| self.offer(new())).and_then(|()| self.associate(new())).map_err(plainly)?;
        if !others.is_empty() {
            self.show_settings()?;
            outcome.next_step = Some("In the Windows settings that just opened, choose NoteBrace for each ending you want.".to_owned());
        }
        Ok(outcome)
    }

    fn give_back(&self, endings: &[String]) -> Result<Outcome, String> {
        let (mut outcome, others) = self.sorted(endings);
        let ours = std::mem::replace(&mut outcome.done, others);
        if !ours.is_empty() {
            self.show_settings()?;
            outcome.next_step = Some("In the Windows settings that just opened, choose another app for each ending.".to_owned());
        }
        Ok(outcome)
    }

    /// The endings NoteBrace opens already, as done, and the others.
    fn sorted(&self, endings: &[String]) -> (Outcome, Vec<String>) {
        let mut outcome = Outcome::default();
        let others;
        (outcome.done, others) = cleaned(endings, &mut outcome).into_iter().partition(|ending| self.opener(ending) == Opener::Ours);
        (outcome, others)
    }

    fn show_settings(&self) -> Result<(), String> {
        (self.show)(SETTINGS).map_err(|e| format!("The Windows settings did not open: {e}"))
    }

    fn opener(&self, ending: &str) -> Opener {
        let Some(program) = self.chosen(ending) else { return Opener::Nobody };
        if program == PROG_ID || self.application().ends_with(&format!(r"\{program}")) {
            return Opener::Ours;
        }
        self.name_of(&program).map_or(Opener::Unknown, Opener::Other)
    }

    /// What opens an ending, as the registry calls it: the user's choice, or what was installed for it.
    fn chosen(&self, ending: &str) -> Option<String> {
        let choices = self.path(&format!(r"Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ending}"));
        let user = |key: &str| text_of(CURRENT_USER, &format!(r"{choices}\{key}"), "ProgId");
        // Newer versions of Windows 11 keep the choice in the first place.
        user(r"UserChoiceLatest\ProgId").or_else(|| user("UserChoice")).or_else(|| text_of(self.classes, &format!(".{ending}"), ""))
    }

    /// The name of the app behind an entry of the registry.
    fn name_of(&self, program: &str) -> Option<String> {
        let from_store = text_of(self.classes, &format!(r"{program}\Application"), "ApplicationName");
        if let Some(name) = from_store.as_deref().and_then(store_name) {
            return Some(name);
        }
        let command = text_of(self.classes, &format!(r"{program}\shell\open\command"), "")?;
        let file = program_in(&command)?;
        let friendly = text_of(self.classes, &format!(r"Applications\{file}"), "FriendlyAppName").filter(|name| !name.starts_with('@'));
        friendly.or_else(|| Some(capitalised(Path::new(&file).file_stem()?.to_str()?)))
    }
}

fn open_with(ending: &str) -> String {
    format!(r"Classes\.{ending}\OpenWithProgids")
}

/// Every ending of the list. To Windows a name such as `.bashrc` is nothing but an ending.
fn known_endings() -> BTreeSet<&'static str> {
    let names = kinds().iter().flat_map(|kind| &kind.names).filter_map(|name| name.strip_prefix('.'));
    data().endings().map(|(ending, _)| ending).chain(names.filter(|name| !name.contains(['.', '*']))).collect()
}

fn plainly(e: impl std::fmt::Display) -> String {
    format!("The Windows registry cannot be changed: {e}")
}

/// Changes what the registry says, and gives back `said` when that went well.
pub(crate) fn change(how: fn(&Registry) -> Done, said: &str) -> Result<String, String> {
    how(&Registry::new()?).map(|()| said.to_owned()).map_err(plainly)
}

pub(crate) fn ability() -> Ability {
    Ability::ThroughSystemSettings("Windows leaves this choice to you. NoteBrace opens the page of the Windows settings for it.".to_owned())
}

pub(crate) fn types_to_change(endings: &[String]) -> usize {
    Registry::new().map_or(0, |registry| registry.sorted(endings).1.len())
}

pub(crate) fn make_default(endings: &[String]) -> Result<Outcome, String> {
    Registry::new()?.make_default(endings)
}

pub(crate) fn give_back(endings: &[String]) -> Result<Outcome, String> {
    Registry::new()?.give_back(endings)
}

pub(crate) fn opener(ending: &str) -> Opener {
    Registry::new().map_or(Opener::Unknown, |registry| registry.opener(ending))
}

fn text_of(root: &Key, path: &str, name: &str) -> Option<String> {
    root.open(path).ok()?.get_string(name).ok().filter(|text| !text.is_empty())
}

/// An app from the store has its name there, or a place to look it up such as
/// `@{Maker.Notes_1.2_x64__id?ms-resource://...}`, which holds a name as well.
fn store_name(text: &str) -> Option<String> {
    let Some(place) = text.strip_prefix("@{") else { return Some(text.to_owned()) };
    let package = place.split(['_', '?']).next()?;
    Some(package.rsplit('.').next()?.to_owned()).filter(|name| !name.is_empty())
}

/// The file name of the program in a command line such as `"C:\Apps\notes.exe" "%1"`.
fn program_in(command: &str) -> Option<String> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.get(..command.to_ascii_lowercase().find(".exe")? + 4)?,
    };
    path.rsplit(['\\', '/']).next().filter(|name| !name.is_empty()).map(str::to_owned)
}

/// "NOTES" and "notes" are both "Notes"; what has capitals inside keeps them.
fn capitalised(name: &str) -> String {
    let mixed = name.contains(|c: char| c.is_lowercase()) && name.contains(|c: char| c.is_uppercase());
    let mut letters = name.chars();
    match letters.next() {
        Some(first) if !mixed => first.to_uppercase().chain(letters.flat_map(char::to_lowercase)).collect(),
        _ => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part of the registry for one test, which is removed at the end.
    struct Corner(Registry);

    impl Corner {
        fn new(name: &str) -> Self {
            let base = format!(r"Software\NoteBraceTest-{name}-{}", std::process::id());
            let classes = Box::leak(Box::new(CURRENT_USER.create(format!(r"{base}\Classes")).unwrap()));
            let show = |page: &str| if page == SETTINGS { Ok(()) } else { Err(page.to_owned()) };
            Self(Registry { base, classes, exe: r"C:\Program Files\NoteBrace\notebrace-app.exe".into(), show })
        }
        /// What the user chooses in the settings for an ending. Newer versions of Windows keep it in two places.
        fn choose(&self, ending: &str, program: &str, newer: bool) {
            let key = if newer { r"UserChoiceLatest\ProgId" } else { "UserChoice" };
            let path = format!(r"Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ending}\{key}");
            self.0.create(&path).unwrap().set_string("ProgId", program).unwrap();
        }
        fn text(&self, path: &str, name: &str) -> Option<String> {
            CURRENT_USER.open(self.0.path(path)).ok()?.get_string(name).ok()
        }
    }

    impl Drop for Corner {
        fn drop(&mut self) {
            _ = CURRENT_USER.remove_tree(&self.0.base);
        }
    }

    #[test]
    fn it_is_offered_for_every_ending_and_takes_none() {
        let corner = Corner::new("offer");
        corner.0.register().unwrap();
        corner.0.register().unwrap();
        for ending in [".env", ".rs", ".bashrc", ".html"] {
            assert_eq!(corner.text(&format!(r"Classes\{ending}\OpenWithProgids"), PROG_ID).as_deref(), Some(""), "{ending}");
            assert_eq!(corner.text(&format!(r"Classes\{ending}"), ""), None, "{ending} keeps its app");
            assert!(corner.text(r"Classes\Applications\notebrace-app.exe\SupportedTypes", ending).is_some(), "{ending}");
        }
        let command = Some(r#""C:\Program Files\NoteBrace\notebrace-app.exe" "%1""#);
        for path in [r"Classes\NoteBrace.File\shell\open", r"Classes\Applications\notebrace-app.exe\shell\open", MENUS[0], MENUS[1]] {
            assert_eq!(corner.text(&format!(r"{path}\command"), "").as_deref(), command, "{path}");
        }
        assert_eq!(corner.text(MENUS[0], "").as_deref(), Some("Open with NoteBrace"));
        assert_eq!(corner.text(ASSOCIATIONS, ".rs").as_deref(), Some(PROG_ID));
        assert_eq!(corner.text(ASSOCIATIONS, ".html"), None, "only what is recommended");
        let capabilities = corner.text("RegisteredApplications", NAME).unwrap();
        assert!(CURRENT_USER.open(capabilities).unwrap().get_string("ApplicationName").is_ok());
    }

    #[test]
    fn unregistering_leaves_only_what_belongs_to_others() {
        let corner = Corner::new("remove");
        let own = &corner.0;
        own.create(r"Classes\.rs\OpenWithProgids").unwrap().set_string("Notes.File", "").unwrap();
        own.set(r"Classes\.md", "Notes.File").unwrap();
        own.create("RegisteredApplications").unwrap().set_string("Notes", "x").unwrap();
        own.register().unwrap();
        own.offer(["notebracetest"].into_iter()).unwrap();
        own.associate(["notebracetest"].into_iter()).unwrap();
        own.create(r"NoteBrace\Installer").unwrap().set_string("Folder", "x").unwrap();

        own.unregister().unwrap();
        own.unregister().unwrap();
        let keys = |path: &str| own.open(path).unwrap().keys().unwrap().collect::<Vec<_>>();
        assert_eq!(keys("Classes"), ["*", ".md", ".rs", "Applications", "Directory"].map(str::to_owned));
        assert_eq!(corner.text(r"Classes\.rs\OpenWithProgids", "Notes.File").as_deref(), Some(""));
        assert_eq!(corner.text(r"Classes\.rs\OpenWithProgids", PROG_ID), None);
        assert_eq!(corner.text(r"Classes\.md", "").as_deref(), Some("Notes.File"));
        assert!(keys(r"Classes\*\shell").is_empty() && keys(r"Classes\Applications").is_empty());
        assert_eq!(keys("NoteBrace"), ["Installer"], "the installer's own part stays");
        assert_eq!((corner.text("RegisteredApplications", NAME), corner.text("RegisteredApplications", "Notes")), (None, Some("x".to_owned())));
    }

    #[test]
    fn an_app_is_called_what_people_call_it() {
        assert_eq!(program_in(r#""C:\Some Apps\notes.exe" "%1""#).as_deref(), Some("notes.exe"));
        assert_eq!(program_in(r"C:\Some Apps\NOTES.EXE %1").as_deref(), Some("NOTES.EXE"));
        assert_eq!((program_in(""), program_in("notes %1")), (None, None));
        assert_eq!([capitalised("NOTES"), capitalised("notes"), capitalised("WinNotes")], ["Notes", "Notes", "WinNotes"]);
        assert_eq!(store_name("@{Maker.Notes_1.2_x64__id?ms-resource://Maker.Notes/Name}").as_deref(), Some("Notes"));
        assert_eq!(store_name("Notes").as_deref(), Some("Notes"));
    }

    #[test]
    fn what_the_user_chose_counts_before_what_was_installed() {
        let corner = Corner::new("chosen");
        let (own, other) = (&corner.0, |name: &str| Opener::Other(name.to_owned()));
        own.set(r"Classes\.rs", "Notes.File").unwrap();
        assert_eq!((own.opener("md"), own.opener("rs")), (Opener::Nobody, Opener::Unknown), "nothing tells its name");
        own.set(r"Classes\Notes.File\shell\open\command", r#""C:\Apps\notes.exe" "%1""#).unwrap();
        assert_eq!(own.opener("rs"), other("Notes"));
        let application = own.create(r"Classes\Applications\notes.exe").unwrap();
        application.set_string("FriendlyAppName", "@notes.dll,-1").unwrap();
        assert_eq!(own.opener("rs"), other("Notes"), "a place to look a name up is no name");
        application.set_string("FriendlyAppName", "Notes for Everybody").unwrap();
        assert_eq!(own.opener("rs"), other("Notes for Everybody"));

        own.create(r"Classes\Store.App\Application").unwrap().set_string("ApplicationName", "Reader").unwrap();
        corner.choose("rs", "Store.App", false);
        assert_eq!(own.opener("rs"), other("Reader"));
        corner.choose("rs", r"Applications\notebrace-app.exe", true);
        assert_eq!(own.opener("rs"), Opener::Ours);
    }

    #[test]
    fn the_settings_open_only_for_what_has_to_change() {
        let mut corner = Corner::new("settings");
        corner.choose("rs", PROG_ID, false);
        let (rust, both) = (vec!["rs".to_owned()], ["rs", "notebracetest"].map(str::to_owned));
        let new = vec!["notebracetest".to_owned()];
        let step = |outcome: &Outcome, words: &str| outcome.next_step.as_ref().is_some_and(|step| step.contains(words));

        let taken = corner.0.make_default(&both).unwrap();
        assert!(taken.done == rust && step(&taken, "choose NoteBrace"), "{taken:?}");
        assert_eq!(corner.text(ASSOCIATIONS, ".notebracetest").as_deref(), Some(PROG_ID), "or the settings would not list it");
        assert_eq!(corner.text(&open_with("notebracetest"), PROG_ID).as_deref(), Some(""), "and Windows would not offer it");
        let given = corner.0.give_back(&both).unwrap();
        assert!(given.done == new && step(&given, "choose another app"), "{given:?}");

        corner.0.show = |_| Err("no".to_owned());
        assert_eq!(corner.0.make_default(&rust), Ok(Outcome { done: rust.clone(), ..Outcome::default() }));
        assert_eq!(corner.0.give_back(&new), Ok(Outcome { done: new.clone(), ..Outcome::default() }));
        let failed = Err("The Windows settings did not open: no".to_owned());
        assert_eq!((corner.0.make_default(&new), corner.0.give_back(&rust)), (failed.clone(), failed));
    }

    #[test]
    fn windows_is_asked_who_opens_an_ending() {
        assert_eq!(opener("notebracetest"), Opener::Nobody);
        assert!(matches!(opener("txt"), Opener::Other(_) | Opener::Nobody), "{:?}", opener("txt"));
        assert!(matches!(ability(), Ability::ThroughSystemSettings(_)));
        assert_eq!(types_to_change(&["notebracetest".to_owned(), "a b".to_owned()]), 1);
    }

    #[test]
    fn nothing_is_written_when_there_is_nothing_to_change() {
        let (wrong, unknown) = (["a b".to_owned()], ["notebracetest".to_owned()]);
        let refused = vec![("a b".to_owned(), "It is not an ending".to_owned())];
        assert_eq!(make_default(&wrong), Ok(Outcome { refused, ..Outcome::default() }));
        assert_eq!(give_back(&unknown), Ok(Outcome { done: unknown.to_vec(), ..Outcome::default() }));
        let here = Registry::new().unwrap();
        assert!(here.open(&here.application()).is_none(), "this program is not listed");
    }

    #[test]
    fn a_change_says_what_it_did_or_why_not() {
        assert_eq!(change(|_| Ok(()), "It is done."), Ok("It is done.".to_owned()));
        let missing = |own: &Registry| own.classes.open("NoteBrace.NoSuchKey").map(|_| ());
        assert!(change(missing, "It is done.").unwrap_err().starts_with("The Windows registry cannot be changed: "));
    }
}
