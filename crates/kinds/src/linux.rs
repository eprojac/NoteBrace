//! The Linux desktop's choice of apps, as freedesktop.org describes it.
//!
//! A desktop goes by types: the files `globs2` say which type an ending has, and the lists called
//! `mimeapps.list` which app a type has. They are read here, because asking `xdg-mime` about every
//! ending of the settings window takes half a minute. It writes the choice, because it knows the ways
//! of the desktops. An ending without a type gets one of its own on the user's account first.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::change::{self, Memory, System};
use crate::package::{mime_info, own_mime};
use crate::{APP_ID, Ability, Opener, Outcome, cleaned, memory, other_meaning};

const OURS: &str = "com.eprojac.notebrace.desktop";
/// The group of `mimeapps.list` with the user's choices.
const CHOICES: &str = "[Default Applications]";
/// The group of `mimeinfo.cache` with the apps that offer themselves for each type.
const OFFERS: &str = "[MIME Cache]";
/// What nearly every other type of text is a kind of.
const TEXT: &str = "text/plain";
/// Above the 50 of the system's types: the user asked for this ending.
const WEIGHT: u32 = 60;

struct Linux {
    /// The user's own folder with types and desktop entries.
    own: PathBuf,
    /// The folders with those of the system.
    shared: Vec<PathBuf>,
    /// Where the user's `mimeapps.list` is.
    config: PathBuf,
    /// Every list that can name the app for a type, the one that counts most first.
    lists: Vec<PathBuf>,
    /// The types of each ending.
    types: BTreeMap<String, Vec<String>>,
    /// What each type is a kind of.
    parents: BTreeMap<String, Vec<String>>,
}

impl Linux {
    fn new() -> Result<Self, String> {
        Self::with(|name| std::env::var_os(name)).ok_or_else(|| "This account has no home folder".to_owned())
    }

    /// The specification says to leave out relative paths.
    fn with(var: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let folder = |name: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = folder("HOME");
        let own = folder("XDG_DATA_HOME").or_else(|| Some(home.as_ref()?.join(".local/share")))?;
        let config = folder("XDG_CONFIG_HOME").or_else(|| Some(home?.join(".config")))?;
        let folders = |name: &str, usual: &str| {
            let list = var(name).filter(|list| !list.is_empty()).unwrap_or_else(|| usual.into());
            std::env::split_paths(&list).filter(|path| path.is_absolute()).collect::<Vec<_>>()
        };
        let shared = folders("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
        let settings = [config.clone()].into_iter().chain(folders("XDG_CONFIG_DIRS", "/etc/xdg"));
        let with_lists = settings.chain([&own].into_iter().chain(&shared).map(|dir| dir.join("applications")));
        let desktops = var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_string_lossy().to_lowercase();
        let names =
            || desktops.split(':').map(|desktop| format!("{desktop}-mimeapps.list")).chain(["mimeapps.list", "defaults.list"].map(str::to_owned));
        let lists = with_lists.flat_map(|folder| names().map(move |name| folder.join(name))).collect();
        let mut linux = Self { own, shared, config, lists, types: BTreeMap::new(), parents: BTreeMap::new() };
        linux.read_types();
        Some(linux)
    }

    /// The folders with types and desktop entries, the one that counts most first.
    fn data(&self) -> impl Iterator<Item = &PathBuf> {
        [&self.own].into_iter().chain(&self.shared)
    }

    fn read_types(&mut self) {
        let read = |name: &str| -> String { self.data().filter_map(|dir| std::fs::read_to_string(dir.join(name)).ok()).collect() };
        let (types, mut parents) = (types_by_ending(&read("mime/globs2")), BTreeMap::<String, Vec<String>>::new());
        for (kind, parent) in read("mime/subclasses").lines().filter_map(|line| line.split_once(' ')) {
            parents.entry(kind.to_owned()).or_default().push(parent.to_owned());
        }
        (self.types, self.parents) = (types, parents);
    }

    fn choices(&self) -> PathBuf {
        self.config.join("mimeapps.list")
    }

    fn desktop_entry(&self, app: &str) -> Option<String> {
        self.data().find_map(|dir| std::fs::read_to_string(dir.join("applications").join(app)).ok())
    }

    /// Runs a program of the desktop on the folders this was made with.
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let shared = std::env::join_paths(&self.shared).map_err(|e| e.to_string())?;
        let folders = [("XDG_CONFIG_HOME", self.config.as_os_str()), ("XDG_DATA_HOME", self.own.as_os_str()), ("XDG_DATA_DIRS", &shared)];
        let out = Command::new(program).args(args).envs(folders).output().map_err(|e| match e.kind() {
            ErrorKind::NotFound => format!("The command {program} is missing"),
            _ => format!("{program} could not be run: {e}"),
        })?;
        if out.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or_default().to_owned();
        Err(if said.is_empty() { format!("{program} failed ({})", out.status) } else { said })
    }

    /// Whether an ending needs a type of its own: it has none, or one that means something else.
    fn needs_a_type(&self, ending: &String) -> bool {
        self.types.get(ending).is_none_or(|types| other_meaning(ending).is_some() && *types != [own_mime(ending)])
    }

    /// Gives each of these endings a type of its own.
    fn declare(&mut self, endings: &[String], memory: &mut Memory) -> Result<(), String> {
        if endings.is_empty() {
            return Ok(());
        }
        memory.kept.declared.extend(endings.iter().cloned());
        memory.save()?;
        self.write_types(&memory.kept.declared)
    }

    /// Takes the types back that [`Self::declare`] gave to these endings.
    fn withdraw(&mut self, endings: &[String], memory: &mut Memory) -> Result<(), String> {
        let before = memory.kept.declared.len();
        memory.kept.declared.retain(|ending| !endings.contains(ending));
        if memory.kept.declared.len() == before {
            return Ok(());
        }
        memory.save()?;
        self.write_types(&memory.kept.declared)
    }

    fn write_types(&mut self, declared: &BTreeSet<String>) -> Result<(), String> {
        let folder = self.own.join("mime");
        let file = folder.join("packages").join(format!("{APP_ID}.user.xml"));
        let failed = |e: std::io::Error| format!("{} cannot be written: {e}", file.display());
        if declared.is_empty() {
            std::fs::remove_file(&file).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(failed)?;
        } else {
            std::fs::create_dir_all(folder.join("packages")).map_err(failed)?;
            craft_atomic::atomic_write(&file, mime_info(declared.iter().map(String::as_str), WEIGHT).as_bytes()).map_err(failed)?;
        }
        self.run("update-mime-database", &[&folder.to_string_lossy()])?;
        self.read_types();
        Ok(())
    }

    fn opener(&self, ending: &str) -> Opener {
        match self.lineage(ending).iter().find_map(|kind| self.app_for(kind)).as_deref() {
            Some(OURS) => Opener::Ours,
            Some(app) => Opener::Other(self.name_of(app)),
            None => Opener::Nobody,
        }
    }

    /// The types of an ending and what those are kinds of, the nearest first. A desktop looks for an
    /// app in this order, and takes a file without a type for text when it has text in it.
    fn lineage(&self, ending: &str) -> Vec<String> {
        let mut kinds = self.types.get(ending).cloned().unwrap_or_else(|| vec![TEXT.to_owned()]);
        let mut next = 0;
        while let Some(kind) = kinds.get(next) {
            let parents = self.parents.get(kind).map_or(&[][..], Vec::as_slice);
            let new: Vec<String> = parents.iter().filter(|parent| !kinds.contains(parent)).cloned().collect();
            kinds.extend(new);
            next += 1;
        }
        kinds
    }

    /// The app a type has: the first one that is installed in the lists, else in what apps offer.
    fn app_for(&self, kind: &str) -> Option<String> {
        let first = |file: &Path, group: &str| {
            let text = std::fs::read_to_string(file).ok()?;
            apps_of(&text, group, kind).find(|app| self.has(app)).map(str::to_owned)
        };
        let offers = || self.data().find_map(|dir| first(&dir.join("applications/mimeinfo.cache"), OFFERS));
        self.lists.iter().find_map(|file| first(file, CHOICES)).or_else(offers)
    }

    fn name_of(&self, app: &str) -> String {
        let entry = self.desktop_entry(app);
        let name = entry.as_deref().and_then(|entry| entry.lines().find_map(|line| line.strip_prefix("Name=")));
        name.unwrap_or_else(|| app.trim_end_matches(".desktop")).trim().to_owned()
    }

    fn types_to_change(&self, endings: &[String]) -> usize {
        let (new, known): (Vec<_>, Vec<_>) = cleaned(endings, &mut Outcome::default()).into_iter().partition(|ending| self.needs_a_type(ending));
        new.len() + change::types_to_change(self, &known)
    }

    fn ability(&self, sandboxed: bool, has_xdg_mime: bool) -> Ability {
        let no = |why: &str| Ability::No(why.to_owned());
        if sandboxed {
            return no("NoteBrace runs in a sandbox, which cannot change the apps of the desktop. Choose it under Open With in the file manager.");
        }
        if self.desktop_entry(OURS).is_none() {
            return no("NoteBrace has to be installed from its package first, so that the desktop knows it.");
        }
        if !has_xdg_mime {
            return no("The command xdg-mime is missing. It comes with the package xdg-utils.");
        }
        Ability::Direct
    }
}

impl System for Linux {
    fn ours(&self) -> String {
        OURS.to_owned()
    }

    fn types(&self, ending: &str) -> Result<Vec<String>, String> {
        self.types.get(ending).cloned().ok_or_else(|| "The desktop has no type for this ending".to_owned())
    }

    fn current(&self, kind: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.choices()).ok()?;
        apps_of(&text, CHOICES, kind).next().map(str::to_owned)
    }

    fn has(&self, app: &str) -> bool {
        self.desktop_entry(app).is_some()
    }

    fn set(&self, types: &[String], app: &str) -> Vec<Result<(), String>> {
        if types.is_empty() {
            return Vec::new();
        }
        let args: Vec<&str> = ["default", app].into_iter().chain(types.iter().map(String::as_str)).collect();
        let answer = self.run("xdg-mime", &args);
        // After a failure some of the types can have the app nevertheless.
        let check = |kind: &String| match &answer {
            _ if self.current(kind).as_deref() == Some(app) => Ok(()),
            Err(why) => Err(why.clone()),
            Ok(_) => Err("The desktop did not keep the choice".to_owned()),
        };
        types.iter().map(check).collect()
    }

    fn release(&self, kind: &str) -> Result<(), String> {
        let file = self.choices();
        let failed = |e: std::io::Error| format!("{} cannot be changed: {e}", file.display());
        let text = std::fs::read_to_string(&file).map_err(failed)?;
        craft_atomic::atomic_write(&file, without_choice(&text, kind).as_bytes()).map_err(failed)
    }
}

/// Reads `globs2`: lines of weight, type and pattern. Only the types with the greatest weight count
/// for an ending. A pattern has capitals only where they matter, such as `*.C` for C++, and there
/// it is not the ending in small letters.
fn types_by_ending(globs: &str) -> BTreeMap<String, Vec<String>> {
    let mut best: BTreeMap<String, (u32, Vec<String>)> = BTreeMap::new();
    for line in globs.lines().filter(|line| !line.starts_with('#')) {
        let mut parts = line.splitn(4, ':');
        let (Some(weight), Some(kind), Some(pattern)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let (Ok(weight), Some(ending)) = (weight.parse(), pattern.strip_prefix("*.")) else { continue };
        if ending.contains(|c: char| matches!(c, '*' | '?' | '[') || c.is_uppercase()) {
            continue;
        }
        let (known, types) = best.entry(ending.to_owned()).or_insert((weight, Vec::new()));
        if weight > *known {
            *known = weight;
            types.clear();
        }
        if weight == *known && !types.iter().any(|t| t == kind) {
            types.push(kind.to_owned());
        }
    }
    best.into_iter().map(|(ending, (_, types))| (ending, types)).collect()
}

/// The apps that a group of a list such as `mimeapps.list` has for a type: "type=one.desktop;two.desktop;".
fn apps_of<'a>(text: &'a str, group: &str, kind: &str) -> impl Iterator<Item = &'a str> {
    let lines = text.lines().map(str::trim).skip_while(move |line| *line != group).skip(1).take_while(|line| !line.starts_with('['));
    let apps = lines.filter_map(|line| line.split_once('=')).find(|(name, _)| name.trim() == kind).map(|(_, apps)| apps);
    apps.into_iter().flat_map(|apps| apps.split(';')).map(str::trim).filter(|app| !app.is_empty())
}

/// The text of `mimeapps.list` without the choice for a type.
fn without_choice(text: &str, kind: &str) -> String {
    let mut inside = false;
    let keeps = |line: &&str| {
        if line.trim().starts_with('[') {
            inside = line.trim() == CHOICES;
        }
        !(inside && line.split_once('=').is_some_and(|(name, _)| name.trim() == kind))
    };
    text.split_inclusive('\n').filter(keeps).collect()
}

pub(crate) fn opener(ending: &str) -> Opener {
    Linux::new().map_or(Opener::Unknown, |linux| linux.opener(ending))
}

pub(crate) fn types_to_change(endings: &[String]) -> usize {
    Linux::new().map_or(0, |linux| linux.types_to_change(endings))
}

pub(crate) fn ability() -> Ability {
    // What a program in a sandbox starts outside of it can still have its variables, so they prove nothing.
    let snap = std::env::var_os("SNAP").is_some_and(|snap| !snap.is_empty() && std::env::current_exe().is_ok_and(|exe| exe.starts_with(snap)));
    let sandboxed = snap || Path::new("/.flatpak-info").exists();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let has_xdg_mime = std::env::split_paths(&path).any(|folder| folder.join("xdg-mime").is_file());
    Linux::new().map_or_else(Ability::No, |linux| linux.ability(sandboxed, has_xdg_mime))
}

fn able() -> Result<Linux, String> {
    ability().direct()?;
    Linux::new()
}

pub(crate) fn make_default(endings: &[String]) -> Result<Outcome, String> {
    take(&mut able()?, &mut memory()?, endings)
}

pub(crate) fn give_back(endings: &[String]) -> Result<Outcome, String> {
    hand_back(&mut able()?, &mut memory()?, endings)
}

fn take(linux: &mut Linux, memory: &mut Memory, endings: &[String]) -> Result<Outcome, String> {
    let mut new = cleaned(endings, &mut Outcome::default());
    new.retain(|ending| linux.needs_a_type(ending));
    let outcome = linux.declare(&new, memory).and_then(|()| change::make_default(linux, memory, endings));
    // An ending that stays with its app keeps the type it had as well: videos are still videos.
    new.retain(|ending| !outcome.as_ref().is_ok_and(|outcome| outcome.done.contains(ending)));
    let withdrawn = linux.withdraw(&new, memory);
    outcome.and_then(|outcome| withdrawn.map(|()| outcome))
}

fn hand_back(linux: &mut Linux, memory: &mut Memory, endings: &[String]) -> Result<Outcome, String> {
    let outcome = change::give_back(linux, memory, endings)?;
    // Another app that the user chose for such a type in the meantime needs it.
    let unused = |ending: &&String| linux.current(&own_mime(ending)).is_none();
    let unused: Vec<String> = outcome.done.iter().filter(unused).cloned().collect();
    linux.withdraw(&unused, memory)?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "org.example.Notes.desktop";

    const GLOBS: &str = "# made by a program\n\
        50:text/x-c++src:*.C:cs\n50:text/x-c++src:*.C\n50:text/x-csrc:*.c\n50:text/x-csrc:*.c:cs\n50:video/mp2t:*.ts\n50:text/vnd.trolltech.linguist:*.ts\n\
        40:text/x-notebrace-toml:*.toml\n50:application/toml:*.toml\n10:text/x-makefile:makefile.*\n50:text/x-readme:readme*\n50:application/x-tarz:*.tar.Z\nnonsense\n";

    fn chosen<'a>(text: &'a str, kind: &str) -> Option<&'a str> {
        apps_of(text, CHOICES, kind).next()
    }

    fn types(ending: &str) -> Vec<String> {
        types_by_ending(GLOBS).remove(ending).unwrap_or_default()
    }

    #[test]
    fn an_ending_has_the_types_with_the_greatest_weight() {
        assert_eq!(types("c"), ["text/x-csrc"], "the capital C is another ending");
        assert_eq!(types("ts"), ["video/mp2t", "text/vnd.trolltech.linguist"]);
        assert_eq!(types("toml"), ["application/toml"], "the type of the system wins");
        assert!(types("makefile").is_empty() && types("rs").is_empty());
    }

    #[test]
    fn choices_are_read_and_taken_back_where_they_are() {
        let text = "[Added Associations]\ntext/rust=ours.desktop;\n\n[Default Applications]\ntext/rust = ours.desktop;other.desktop\ntext/plain=other.desktop\n[More]\ntext/rust=x\n";
        assert_eq!(apps_of(text, CHOICES, "text/rust").collect::<Vec<_>>(), ["ours.desktop", "other.desktop"]);
        assert_eq!((chosen(text, "text/x-go"), chosen("", "text/rust")), (None, None));
        let left = without_choice(text, "text/rust");
        assert_eq!(left, text.replace("text/rust = ours.desktop;other.desktop\n", ""));
        assert_eq!(without_choice(&left, "text/rust"), left);
    }

    /// A desktop of its own in a temporary folder, with the programs of the real one.
    fn desktop(folder: &Path) -> Linux {
        let at = |name: &str| folder.join(name);
        std::fs::create_dir_all(at("config")).unwrap();
        std::fs::create_dir_all(at("share/applications")).unwrap();
        for (file, name) in [(OURS, "NoteBrace"), (NOTES, "Notes")] {
            let entry = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true %F\nMimeType=text/plain;\n");
            std::fs::write(at("share/applications").join(file), entry).unwrap();
        }
        let vars = [
            ("HOME", folder.into()),
            ("XDG_DATA_HOME", at("own")),
            ("XDG_CONFIG_HOME", at("config")),
            ("XDG_CONFIG_DIRS", at("settings")),
            ("XDG_CURRENT_DESKTOP", "Some:GNOME".into()),
        ];
        // What types there are comes from this computer, and which apps it has does not.
        std::fs::create_dir(at("types")).unwrap();
        std::os::unix::fs::symlink("/usr/share/mime", at("types/mime")).unwrap();
        let shared = std::env::join_paths([at("share"), at("types")]).unwrap();
        Linux::with(|name| match name {
            "XDG_DATA_DIRS" => Some(shared.clone()),
            _ => vars.iter().find(|(key, _)| *key == name).map(|(_, path)| path.clone().into_os_string()),
        })
        .unwrap()
    }

    fn list(endings: &[&str]) -> Vec<String> {
        endings.iter().map(|e| (*e).to_owned()).collect()
    }

    #[test]
    fn the_first_list_with_an_installed_app_counts() {
        let folder = tempfile::tempdir().unwrap();
        let linux = desktop(folder.path());
        let write = |file: &str, text: &str| {
            let file = folder.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let choice = |apps: &str| format!("[Default Applications]\ntext/x-go={apps}\n");
        let app = || linux.app_for("text/x-go");
        write("share/applications/mimeinfo.cache", "[MIME Cache]\ntext/x-go=gone.desktop;org.example.Notes.desktop;\n");
        assert_eq!(app().as_deref(), Some(NOTES), "it offers itself");
        write("share/applications/gnome-mimeapps.list", &choice(OURS));
        assert_eq!(app().as_deref(), Some(OURS), "the desktop chose");
        write("settings/mimeapps.list", &choice(NOTES));
        assert_eq!(app().as_deref(), Some(NOTES), "whoever runs the computer chose");
        write("config/mimeapps.list", &choice(&format!("gone.desktop;{OURS}")));
        assert_eq!(app().as_deref(), Some(OURS), "the user chose");
        assert_eq!(linux.opener("go"), Opener::Ours);

        write("config/mimeapps.list", &format!("[Default Applications]\napplication/xml={NOTES}\ntext/plain={OURS}\n"));
        assert_eq!(linux.opener("rss"), Opener::Other("Notes".to_owned()), "a feed is a kind of XML");
        assert_eq!((linux.opener("tex"), linux.opener("notebracetest")), (Opener::Ours, Opener::Ours), "and these are text");
        assert_eq!(linux.opener("mod"), Opener::Nobody, "which music is not");
    }

    #[test]
    fn it_says_what_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        let linux = desktop(folder.path());
        assert_eq!(linux.ability(false, true), Ability::Direct);
        let why = |ability| if let Ability::No(why) = ability { why } else { panic!("{ability:?}") };
        assert!(why(linux.ability(true, true)).contains("sandbox"));
        assert!(why(linux.ability(false, false)).contains("xdg-utils"));
        std::fs::remove_file(folder.path().join("share/applications").join(OURS)).unwrap();
        assert!(why(linux.ability(false, true)).contains("installed from its package"));
    }

    #[test]
    fn an_ending_that_stays_with_its_app_keeps_its_type() {
        let folder = tempfile::tempdir().unwrap();
        let mut linux = desktop(folder.path());
        let mut memory = Memory::read(folder.path().join("file-kinds.json"));
        let asked = list(&["ts", "notebracetest"]);
        let types = linux.types("ts").unwrap();
        assert_eq!(linux.types_to_change(&asked), 2, "each gets a type of its own");

        // The desktop cannot write down a choice where a folder has the place of its file.
        std::fs::create_dir(linux.choices()).unwrap();
        let outcome = take(&mut linux, &mut memory, &asked).unwrap();
        assert_eq!((outcome.done.len(), outcome.refused.len()), (0, 2), "{outcome:?}");
        assert_eq!(linux.types("ts").unwrap(), types);
        assert!(linux.types("notebracetest").is_err());
        assert!(Memory::read(folder.path().join("file-kinds.json")).kept.declared.is_empty());
    }

    #[test]
    fn a_program_of_the_desktop_that_fails_says_why() {
        let folder = tempfile::tempdir().unwrap();
        let linux = desktop(folder.path());
        let why = |program: &str, args: &[&str]| linux.run(program, args).unwrap_err();
        assert_eq!(why("notebrace-no-such-program", &[]), "The command notebrace-no-such-program is missing");
        assert!(why(&folder.path().to_string_lossy(), &[]).contains("could not be run"), "a folder is no program");
        assert_eq!(why("sh", &["-c", "echo no room >&2; echo at all >&2; exit 1"]), "no room");
        assert!(why("sh", &["-c", "exit 3"]).starts_with("sh failed ("));
        let folders = format!("{} {}", linux.own.display(), linux.config.display());
        assert_eq!(why("sh", &["-c", "echo \"$XDG_DATA_HOME $XDG_CONFIG_HOME\" >&2; exit 1"]), folders, "it works on the same folders");
    }

    #[test]
    fn folders_that_are_not_named_from_the_root_do_not_count() {
        let with = |vars: &'static [(&str, &str)]| Linux::with(|name| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| value.into()));
        assert!(with(&[]).is_none() && with(&[("HOME", "me")]).is_none());
        let usual = with(&[("HOME", "/no/home"), ("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", ""), ("XDG_DATA_DIRS", "")]).unwrap();
        assert_eq!((usual.own, usual.config), ("/no/home/.local/share".into(), "/no/home/.config".into()));
        assert_eq!(usual.shared, [Path::new("/usr/local/share"), Path::new("/usr/share")]);
        assert_eq!(with(&[("HOME", "/no/home"), ("XDG_DATA_DIRS", "share:/no/share")]).unwrap().shared, [Path::new("/no/share")]);
    }

    #[test]
    fn a_file_that_cannot_be_changed_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let mut linux = desktop(folder.path());
        let why = linux.release("text/rust").unwrap_err();
        assert!(why.contains("mimeapps.list cannot be changed"), "{why}");
        // A file is where the folder of the user's types has to be.
        std::fs::write(folder.path().join("own"), "x").unwrap();
        let mut memory = Memory::read(folder.path().join("file-kinds.json"));
        let why = take(&mut linux, &mut memory, &list(&["notebracetest"])).unwrap_err();
        assert!(why.contains("notebrace.user.xml cannot be written"), "{why}");
    }

    #[test]
    fn a_type_stays_for_the_app_that_the_user_chose_since() {
        let folder = tempfile::tempdir().unwrap();
        let mut linux = desktop(folder.path());
        let mut memory = Memory::read(folder.path().join("file-kinds.json"));
        let asked = list(&["notebracetest"]);
        assert_eq!(take(&mut linux, &mut memory, &asked).unwrap().done, asked);
        assert_eq!(linux.set(&linux.types("notebracetest").unwrap(), NOTES), [Ok(())]);

        assert_eq!(hand_back(&mut linux, &mut memory, &asked).unwrap().done, asked);
        assert_eq!(linux.opener("notebracetest"), Opener::Other("Notes".to_owned()));
    }

    #[test]
    fn endings_go_to_notebrace_and_back() {
        let folder = tempfile::tempdir().unwrap();
        let mut linux = desktop(folder.path());
        let before = "[Default Applications]\ntext/rust=org.example.Notes.desktop\ntext/html=browser.desktop\n";
        std::fs::write(linux.choices(), before).unwrap();
        let mut memory = Memory::read(folder.path().join("file-kinds.json"));
        assert_eq!(linux.opener("rs"), Opener::Other("Notes".to_owned()));

        // One with a type, one that Linux thinks is a video, one nobody knows.
        let asked = list(&["rs", "ts", "notebracetest"]);
        let outcome = take(&mut linux, &mut memory, &asked).unwrap();
        assert_eq!((&outcome.done, &outcome.refused), (&asked, &Vec::new()));
        for ending in &asked {
            assert_eq!(linux.opener(ending), Opener::Ours, "{ending}");
        }
        assert_eq!(linux.types("ts").unwrap(), ["text/x-notebrace-ts"]);
        let choices = std::fs::read_to_string(linux.choices()).unwrap();
        assert_eq!(chosen(&choices, "video/mp2t"), None, "videos stay where they were");
        assert_eq!(chosen(&choices, "text/html"), Some("browser.desktop"));

        let outcome = hand_back(&mut linux, &mut memory, &asked).unwrap();
        assert_eq!(outcome.done, asked);
        assert_eq!(linux.opener("rs"), Opener::Other("Notes".to_owned()));
        assert!(linux.types("ts").unwrap().contains(&"video/mp2t".to_owned()));
        assert!(linux.types("notebracetest").is_err());
        let choices = std::fs::read_to_string(linux.choices()).unwrap();
        assert!(!choices.contains("notebrace"), "{choices}");
        assert_eq!(chosen(&choices, "text/html"), Some("browser.desktop"));
    }
}
