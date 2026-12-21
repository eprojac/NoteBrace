//! Which servers are installed, and which folder a server looks at.
//!
//! A program is looked for in the folders of the user's `PATH` and nowhere else. A folder that is not
//! absolute is left out, and so is one that lies in the project, or a link to a program there: what a
//! project brings along must not be started by looking at it. Only a full path the user wrote in the
//! own settings may lead there.
//!
//! On macOS the programs for developers in `/usr/bin` are stand-ins. When the developer tools are
//! missing they open a window that offers to install them. So such a stand-in counts only when the
//! tool it stands for is there, which is found out by looking at files. Nothing is started for it.

use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::known::{self, Known};

/// The user's own command for a language, by the key of the language.
pub type Own = BTreeMap<String, String>;

/// A server that is installed, and how it is started.
#[derive(Debug)]
pub struct Program {
    /// What the user knows it by.
    pub name: String,
    pub(crate) path: PathBuf,
    pub(crate) args: Vec<String>,
    /// Where it really is, behind all links. Nothing for one the user gave the full path of.
    found_at: Option<PathBuf>,
    /// The `PATH` it gets: the folders it was looked for in.
    pub(crate) folders: OsString,
    /// Keys of the languages it is used for, and what the protocol calls them.
    languages: BTreeMap<String, String>,
    root_files: Vec<String>,
    pub(crate) side_work: Vec<String>,
    /// It notices by itself when files change on the disk.
    pub(crate) watches: bool,
}

/// Two are the same when they start the same thing and can be asked the same.
impl PartialEq for Program {
    fn eq(&self, other: &Self) -> bool {
        self.starts_as(other) && self.languages == other.languages
    }
}

impl Program {
    /// What the protocol calls the language with this key, when the server is used for it.
    pub fn language(&self, key: &str) -> Option<&str> {
        self.languages.get(key).map(String::as_str)
    }

    /// Keys of the languages it is used for.
    pub fn languages(&self) -> impl Iterator<Item = &str> {
        self.languages.keys().map(String::as_str)
    }

    fn starts_as(&self, other: &Self) -> bool {
        (&self.path, &self.args) == (&other.path, &other.args)
    }

    /// Takes over what `other`, which starts the same thing, is used for.
    fn join(&mut self, other: Self) {
        self.languages.extend(other.languages);
        for name in other.root_files {
            if !self.root_files.contains(&name) {
                self.root_files.push(name);
            }
        }
        self.side_work.extend(other.side_work);
        self.found_at = self.found_at.take().filter(|_| other.found_at.is_some());
        self.watches |= other.watches;
    }

    /// Whether the project in `root` brought it along.
    pub fn lies_in(&self, root: &Path) -> bool {
        self.found_at.as_ref().is_some_and(|path| path.starts_with(real(root)))
    }

    /// The folder the server looks at for `file`: the topmost one in the project with a file that marks
    /// a project of its language, else the project. Outside any project it is the nearest one with such
    /// a file, else the folder of the file. Nothing when that would be the home folder or a whole disk:
    /// nobody who looks at a single file there wants a server to read everything else.
    pub fn root(&self, file: &Path, project: Option<&Path>) -> Option<PathBuf> {
        let parent = file.parent()?;
        let home = std::env::home_dir();
        let holds_all = |a: &Path| a.parent().is_none() || home.as_ref().is_some_and(|h| h.starts_with(a));
        let within = |a: &&Path| project.map_or(!holds_all(a), |p| a.starts_with(p));
        let mut marked = parent.ancestors().take_while(within).filter(|a| self.marks(a));
        let best = if project.is_some() { marked.last() } else { marked.next() };
        best.or(project).or(Some(parent).filter(|a| !holds_all(a))).map(Path::to_path_buf)
    }

    fn marks(&self, folder: &Path) -> bool {
        self.root_files.iter().any(|name| match name.strip_prefix('*') {
            Some(end) => std::fs::read_dir(folder)
                .is_ok_and(|entries| entries.flatten().take(5_000).any(|e| e.file_name().to_str().is_some_and(|n| n.ends_with(end)))),
            None => folder.join(name).exists(),
        })
    }
}

/// The servers that are installed.
#[derive(Debug, Default, PartialEq)]
pub struct Installed {
    by_language: HashMap<String, Arc<Program>>,
    /// The user's own commands that lead to no program, by the key of the language.
    missing: Own,
}

impl Installed {
    /// Looks in `folders` for the usual servers and for those of `own`. `projects` are the folders that
    /// are open. Reads the disk, so call it from a background thread.
    pub fn look(folders: &[PathBuf], projects: &[PathBuf], own: &Own) -> Self {
        let place = Place::new(folders, projects.iter().map(|p| real(p)).collect());
        let mut programs: Vec<Program> = Vec::new();
        // One server does for all the languages with the same command.
        let mut add = |program: Program| match programs.iter_mut().find(|p| p.starts_as(&program)) {
            Some(same) => same.join(program),
            None => programs.push(program),
        };
        for known in known::table() {
            // The user's own word counts, even when that program is not there.
            let languages: BTreeMap<String, String> =
                known.languages.iter().filter(|(key, _)| !own.contains_key(*key)).map(|(key, id)| (key.clone(), id.clone())).collect();
            if !languages.is_empty()
                && let Some(program) = known.commands.iter().find_map(|c| place.program(c, Some(known), languages.clone()))
            {
                add(program);
            }
        }
        let mut missing = Own::new();
        for (key, command) in own {
            let known = known::of(key);
            let id = known.and_then(|k| k.languages.get(key)).unwrap_or(key);
            match place.program(&words(command), known, BTreeMap::from([(key.clone(), id.clone())])) {
                Some(program) => add(program),
                None => _ = missing.insert(key.clone(), command.clone()),
            }
        }
        let by_language = |program: Program| {
            let program = Arc::new(program);
            program.languages.keys().map(|key| (key.clone(), program.clone())).collect::<Vec<_>>()
        };
        Self { by_language: programs.into_iter().flat_map(by_language).collect(), missing }
    }

    /// Whether `program` is still the one to use for some language.
    pub fn has(&self, program: &Program) -> bool {
        self.by_language.values().any(|p| **p == *program)
    }

    /// The server for the language with this key.
    pub fn of(&self, language: &str) -> Option<&Arc<Program>> {
        self.by_language.get(language)
    }

    /// The user's own commands whose programs are not there, by the key of the language.
    pub fn missing(&self) -> &Own {
        &self.missing
    }
}

/// Where programs are looked for.
struct Place {
    folders: Vec<PathBuf>,
    /// Nothing in these is taken. They are paths without links.
    projects: Vec<PathBuf>,
    path: OsString,
    /// Endings of programs on Windows. Empty elsewhere.
    endings: Vec<String>,
    /// Only a Mac has them.
    stand_ins: Option<StandIns>,
}

impl Place {
    fn new(folders: &[PathBuf], projects: Vec<PathBuf>) -> Self {
        let allowed = |f: &&PathBuf| f.is_absolute() && !is_in(f, &projects);
        let folders: Vec<PathBuf> = folders.iter().filter(allowed).cloned().collect();
        let endings = if cfg!(windows) { endings(std::env::var("PATHEXT").ok().as_deref()) } else { Vec::new() };
        let path = std::env::join_paths(&folders).unwrap_or_default();
        Self { folders, projects, path, endings, stand_ins: cfg!(target_os = "macos").then(StandIns::of_this_mac) }
    }

    fn program(&self, command: &[String], known: Option<&Known>, languages: BTreeMap<String, String>) -> Option<Program> {
        let (name, args) = command.split_first()?;
        let path = self.find(name)?;
        Some(Program {
            name: Path::new(name).file_stem().unwrap_or(OsStr::new(name)).to_string_lossy().into_owned(),
            found_at: is_name(name).then(|| real(&path)),
            path,
            args: args.to_vec(),
            folders: self.path.clone(),
            languages,
            root_files: known.map(|k| k.root_files.clone()).unwrap_or_default(),
            side_work: known.map(|k| k.side_work.clone()).unwrap_or_default(),
            watches: known.is_some_and(|k| k.watches),
        })
    }

    /// `name` is the name of a program or a full path, which may start with `~` for the home folder. Any
    /// other path means nothing here.
    fn find(&self, name: &str) -> Option<PathBuf> {
        let path = match name.strip_prefix("~/") {
            Some(rest) => std::env::home_dir()?.join(rest),
            None => PathBuf::from(name),
        };
        if !is_name(name) {
            return path.is_absolute().then(|| self.usable(path)).flatten();
        }
        self.folders.iter().find_map(|folder| self.usable(folder.join(name)).filter(|p| !is_in(p, &self.projects)))
    }

    /// `path`, or on Windows `path` with the ending of a program, when it can be started.
    fn usable(&self, path: PathBuf) -> Option<PathBuf> {
        let is_ending = |e: &str| self.endings.iter().any(|x| x.eq_ignore_ascii_case(e));
        let is_whole = self.endings.is_empty() || path.extension().and_then(OsStr::to_str).is_some_and(is_ending);
        let with = |ending: &String| {
            let mut name = path.clone().into_os_string();
            name.push(".");
            name.push(ending);
            PathBuf::from(name)
        };
        let mut names = is_whole.then(|| path.clone()).into_iter().chain(self.endings.iter().map(with));
        names.find(|p| can_run(p) && !self.stand_ins.as_ref().is_some_and(|s| s.stands_for_nothing(p)))
    }
}

/// Apple's stand-ins for the programs of developers.
struct StandIns {
    /// Where they are.
    folder: PathBuf,
    /// The folder with the developer tools, when they are installed.
    developer: Option<PathBuf>,
}

impl StandIns {
    fn of_this_mac() -> Self {
        // As `xcode-select` has it: what the user chose, else the app in its usual place, else the small
        // package with only the tools.
        let chosen = std::env::var_os("DEVELOPER_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
        let chosen = chosen.or_else(|| std::fs::read_link("/var/db/xcode_select_link").ok());
        let usual = ["/Applications/Xcode.app/Contents/Developer", "/Library/Developer/CommandLineTools"];
        Self::new("/usr/bin".into(), chosen.into_iter().chain(usual.map(PathBuf::from)))
    }

    /// The first of `places` with tools in it counts.
    fn new(folder: PathBuf, mut places: impl Iterator<Item = PathBuf>) -> Self {
        Self { folder, developer: places.find(|p| tool_folders(p).iter().any(|f| f.is_dir())) }
    }

    /// Whether `path` is one without the tool it stands for.
    fn stands_for_nothing(&self, path: &Path) -> bool {
        let Ok(name) = path.strip_prefix(&self.folder) else { return false };
        is_stand_in(path) && !self.developer.iter().flat_map(|d| tool_folders(d)).any(|f| f.join(name).is_file())
    }
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Whether `path` really is in one of the `projects`, whatever links lead there.
fn is_in(path: &Path, projects: &[PathBuf]) -> bool {
    !projects.is_empty() && projects.iter().any(|p| real(path).starts_with(p))
}

/// The name of a program, and not a path to one.
fn is_name(name: &str) -> bool {
    Path::new(name).components().count() == 1
}

#[cfg(unix)]
fn can_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// A browser page runs no programs.
#[cfg(not(any(unix, windows)))]
fn can_run(_path: &Path) -> bool {
    false
}

#[cfg(windows)]
fn can_run(path: &Path) -> bool {
    path.is_file()
}

/// The endings of programs out of `PATHEXT`, without the dot. Only those that can be started without a
/// program that opens them.
fn endings(listed: Option<&str>) -> Vec<String> {
    let known = |e: &&str| ["com", "exe", "bat", "cmd"].contains(e);
    let listed = listed.unwrap_or_default().to_lowercase();
    let found: Vec<String> = listed.split(';').map(|e| e.trim().trim_start_matches('.')).filter(known).map(str::to_owned).collect();
    if found.is_empty() { vec!["exe".into(), "cmd".into(), "bat".into()] } else { found }
}

/// A stand-in asks the library of `xcode-select` which tool it stands for, and the name of that library
/// is in the program.
fn is_stand_in(path: &Path) -> bool {
    const LIBRARY: &[u8] = b"libxcselect";
    std::fs::read(path).is_ok_and(|bytes| bytes.windows(LIBRARY.len()).any(|part| part == LIBRARY))
}

fn tool_folders(developer: &Path) -> [PathBuf; 2] {
    [developer.join("usr/bin"), developer.join("Toolchains/XcodeDefault.xctoolchain/usr/bin")]
}

/// The words of a command line. Blanks divide them, except in double or single quotes.
pub fn words(line: &str) -> Vec<String> {
    let (mut all, mut word, mut quote) = (Vec::new(), None::<String>, None);
    for c in line.chars() {
        match (c, quote) {
            (c, Some(q)) if c == q => quote = None,
            ('"' | '\'', None) => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (c, None) if c.is_whitespace() => all.extend(word.take()),
            (c, _) => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_is_split_into_words() {
        assert_eq!(words(r#"  "/a b/server"  --stdio 'x y' z"w" "" "#), ["/a b/server", "--stdio", "x y", "zw", ""]);
        assert_eq!(words(r"C:\tools\x.exe -a"), [r"C:\tools\x.exe", "-a"]);
        assert!(words(" ").is_empty());
    }

    /// Looks in `folder` only.
    fn place(folder: &Path) -> Place {
        Place { folders: vec![folder.into()], projects: Vec::new(), path: OsString::new(), endings: Vec::new(), stand_ins: None }
    }

    /// Makes a file that can be started, as far as that can be told by looking at it.
    fn program(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    #[test]
    fn windows_has_endings_for_programs() {
        assert_eq!(endings(Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS;.PY")), ["com", "exe", "bat", "cmd"]);
        assert_eq!(endings(None), ["exe", "cmd", "bat"]);
        let dir = tempfile::tempdir().unwrap();
        program(&dir.path().join("pyright-langserver"), "a script for other systems");
        program(&dir.path().join("pyright-langserver.cmd"), "");
        program(&dir.path().join("gopls.exe"), "");
        let place = Place { endings: endings(None), ..place(dir.path()) };
        assert_eq!(place.find("pyright-langserver"), Some(dir.path().join("pyright-langserver.cmd")));
        assert_eq!(place.find("gopls"), Some(dir.path().join("gopls.exe")));
        assert_eq!(place.find("gopls.exe"), Some(dir.path().join("gopls.exe")));
        assert_eq!(place.find("nothing"), None);
    }

    /// Windows has two ways to write where the same folder really is.
    #[cfg(windows)]
    #[test]
    fn a_server_of_the_project_is_known_for_what_it_is() {
        let (project, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(project.path().join("gopls.exe"), "").unwrap();
        let found = Installed::look(&[project.path().into()], &[], &Own::new());
        for root in [project.path().to_path_buf(), project.path().canonicalize().unwrap()] {
            assert!(found.of("go").unwrap().lies_in(&root), "{}", root.display());
        }
        assert!(!found.of("go").unwrap().lies_in(other.path()));
    }

    /// Starting one without its tool opens a window that offers to install the tools.
    #[test]
    fn a_stand_in_of_a_mac_counts_with_the_tool_it_stands_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        program(&path("bin/clangd"), "asks /usr/lib/libxcselect.dylib which tool it is");
        program(&path("bin/gopls"), "a program of its own");
        std::fs::create_dir_all(path("empty")).unwrap();
        let find = |places: &[&str], name: &str| {
            let stand_ins = StandIns::new(path("bin"), places.iter().map(|p| path(p)));
            Place { stand_ins: Some(stand_ins), ..place(&path("bin")) }.find(name)
        };
        assert_eq!(find(&["empty", "Xcode"], "clangd"), None, "no tools are installed");
        assert_eq!(find(&[], "gopls"), Some(path("bin/gopls")), "what is no stand-in needs none");
        program(&path("Xcode/Toolchains/XcodeDefault.xctoolchain/usr/bin/clangd"), "");
        assert_eq!(find(&["empty", "Xcode"], "clangd"), Some(path("bin/clangd")));
        // The first folder with tools is the one that counts, and these do not have this one.
        program(&path("Tools/usr/bin/git"), "");
        assert_eq!(find(&["Tools", "Xcode"], "clangd"), None);
        // A program with the same words elsewhere is nobody's stand-in.
        program(&path("other/clangd"), "reads libxcselect");
        let stand_ins = Some(StandIns::new(path("bin"), std::iter::empty()));
        assert_eq!(Place { stand_ins, ..place(&path("other")) }.find("clangd"), Some(path("other/clangd")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_mac_has_stand_ins_that_are_known() {
        let here = StandIns::of_this_mac();
        assert!(is_stand_in(Path::new("/usr/bin/clang")) && !is_stand_in(Path::new("/usr/bin/env")));
        // These are in every package of the tools.
        assert_eq!(here.stands_for_nothing(Path::new("/usr/bin/clang")), here.developer.is_none());
    }

    #[cfg(unix)]
    mod unix {
        use super::*;

        fn program(path: &Path) {
            super::program(path, "#!/bin/sh\n");
        }

        #[test]
        fn the_preferred_server_is_found_in_the_folders_given() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            program(&bin.join("pylsp"));
            let found = Installed::look(std::slice::from_ref(&bin), &[], &Own::new());
            assert_eq!(found.of("python").unwrap().name, "pylsp");
            assert!(found.of("rust").is_none() && found.of("plain").is_none());
            program(&bin.join("pyright-langserver"));
            let found = Installed::look(std::slice::from_ref(&bin), &[], &Own::new());
            let python = found.of("python").unwrap();
            assert_eq!((python.name.as_str(), python.args.as_slice()), ("pyright-langserver", ["--stdio".to_owned()].as_slice()));
            assert_eq!((python.language("python"), python.language("ruby")), (Some("python"), None));
            // A file that is no program does not count.
            std::fs::write(bin.join("gopls"), "").unwrap();
            assert!(Installed::look(&[bin], &[], &Own::new()).of("go").is_none());
        }

        #[test]
        fn nothing_in_the_project_is_ever_used() {
            let dir = tempfile::tempdir().unwrap();
            let project = dir.path().join("project");
            let inside = project.join("node_modules/.bin");
            program(&inside.join("rust-analyzer"));
            let look = |folders: &[PathBuf]| Installed::look(folders, std::slice::from_ref(&project), &Own::new());
            assert!(look(std::slice::from_ref(&inside)).of("rust").is_none());
            // Nor through a link from elsewhere, nor with a path that depends on where one is.
            std::os::unix::fs::symlink(&inside, dir.path().join("link")).unwrap();
            assert!(look(&[dir.path().join("link"), "node_modules/.bin".into(), ".".into(), "".into()]).of("rust").is_none());
            // Nor through a link to the program itself.
            let bin = dir.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            std::os::unix::fs::symlink(inside.join("rust-analyzer"), bin.join("rust-analyzer")).unwrap();
            assert!(look(std::slice::from_ref(&bin)).of("rust").is_none());
            // Without the folder open it is found, but known for what it is.
            let lone = Installed::look(std::slice::from_ref(&bin), &[], &Own::new());
            let root = project.canonicalize().unwrap();
            assert!(lone.of("rust").unwrap().lies_in(&root));
            std::fs::remove_file(bin.join("rust-analyzer")).unwrap();
            program(&bin.join("rust-analyzer"));
            assert!(!look(std::slice::from_ref(&bin)).of("rust").unwrap().lies_in(&root));
            let found = look(&[inside, bin]);
            let rust = found.of("rust").unwrap();
            assert_eq!(rust.path, dir.path().join("bin/rust-analyzer"));
            assert_eq!(rust.folders, dir.path().join("bin").into_os_string(), "what the server itself starts is looked for there too");
        }

        #[test]
        fn the_users_own_command_comes_first() {
            let dir = tempfile::tempdir().unwrap();
            program(&dir.path().join("rust-analyzer"));
            program(&dir.path().join("my server"));
            let own = |command: &str| Own::from([("rust".to_owned(), command.to_owned()), ("toml".to_owned(), "rust-analyzer -x".to_owned())]);
            let full = format!("\"{}\" --log", dir.path().join("my server").display());
            let found = Installed::look(&[dir.path().into()], &[], &own(&full));
            assert_eq!((found.of("rust").unwrap().name.as_str(), found.of("rust").unwrap().args.len()), ("my server", 1));
            assert_eq!(found.of("toml").unwrap().language("toml"), Some("toml"));
            assert!(found.missing().is_empty() && !found.of("rust").unwrap().lies_in(dir.path()), "the user wrote that path");
            for wrong in ["not-there", "./rust-analyzer", "bin/rust-analyzer", ""] {
                let found = Installed::look(&[dir.path().into()], &[], &own(wrong));
                assert!(found.of("rust").is_none(), "{wrong}");
                assert_eq!(found.missing(), &Own::from([("rust".to_owned(), wrong.to_owned())]));
            }
        }

        #[test]
        fn one_program_serves_all_the_languages_it_is_used_for() {
            let dir = tempfile::tempdir().unwrap();
            program(&dir.path().join("clangd"));
            let look = |own: &Own| Installed::look(&[dir.path().into()], &[], own);
            let usual = look(&Own::new());
            let own = Own::from([("c".to_owned(), "clangd".to_owned()), ("cuda".to_owned(), "clangd".to_owned())]);
            let found = look(&own);
            let (c, cpp) = (found.of("c").unwrap(), found.of("cpp").unwrap());
            assert!(Arc::ptr_eq(c, cpp) && Arc::ptr_eq(c, found.of("cuda").unwrap()));
            assert_eq!(c.languages().collect::<Vec<_>>(), ["c", "cpp", "cuda", "objective-c"]);
            assert!(c.root_files.iter().filter(|f| *f == "compile_commands.json").count() == 1);
            // One that runs already does not know the new language, so it is not the one to use.
            assert!(!found.has(usual.of("cpp").unwrap()) && found.has(cpp));
            // It finds the top of a project in the new language too.
            let own = Own::from([("go".to_owned(), "clangd".to_owned())]);
            for file in ["a/go.mod", "b/compile_flags.txt"] {
                program(&dir.path().join(file));
                let root = dir.path().join(file).parent().unwrap().to_owned();
                std::fs::create_dir(root.join("deep")).unwrap();
                assert_eq!(look(&own).of("go").unwrap().root(&root.join("deep/x.go"), Some(dir.path())), Some(root));
            }
            // With an argument more it is another one.
            let other = look(&Own::from([("c".to_owned(), "clangd --log=verbose".to_owned())]));
            assert!(!Arc::ptr_eq(other.of("c").unwrap(), other.of("cpp").unwrap()));
        }

        #[test]
        fn the_root_is_the_top_of_the_project_in_that_language() {
            let dir = tempfile::tempdir().unwrap();
            let project = dir.path().join("project");
            let deep = project.join("server/crates/a/src");
            std::fs::create_dir_all(&deep).unwrap();
            std::fs::write(project.join("server/Cargo.toml"), "").unwrap();
            std::fs::write(project.join("server/crates/a/Cargo.toml"), "").unwrap();
            std::fs::write(dir.path().join("Cargo.toml"), "outside the project").unwrap();
            std::fs::write(project.join("server/App.csproj"), "").unwrap();
            program(&dir.path().join("bin/rust-analyzer"));
            program(&dir.path().join("bin/csharp-ls"));
            let found = Installed::look(&[dir.path().join("bin")], &[], &Own::new());
            let (rust, csharp) = (found.of("rust").unwrap(), found.of("csharp").unwrap());
            assert_eq!(rust.root(&deep.join("lib.rs"), Some(&project)), Some(project.join("server")));
            assert_eq!(rust.root(&project.join("x.rs"), Some(&project)), Some(project.clone()));
            assert_eq!(rust.root(&deep.join("lib.rs"), None), Some(project.join("server/crates/a")));
            assert_eq!(csharp.root(&deep.join("x.cs"), Some(&project)), Some(project.join("server")));
            let home = std::env::home_dir().unwrap();
            let loose = home.join("a folder that is not there");
            assert_eq!(rust.root(&loose.join("x.rs"), None), Some(loose));
            // Nobody who opens one file there wants all the rest to be read.
            for everything in [home.as_path(), home.parent().unwrap(), Path::new("/")] {
                assert_eq!(rust.root(&everything.join("x.rs"), None), None, "{}", everything.display());
            }
            assert_eq!(rust.root(&home.join("x.rs"), Some(&home)), Some(home), "it was opened as a project");
        }
    }
}
