//! The language servers of a window: which are installed, which run, and the question that waits for an
//! answer.
//!
//! A server may run code of the project it looks at. So none is started before the user asks for
//! something that needs it, unless the user's own settings say otherwise, and nothing in a project can
//! start one or say which. Nothing is sent while typing: texts that changed go out right before a
//! question, with the news of files that changed on the disk. Files that hold secrets are never sent.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notebrace_config::settings::LanguageServers;
use notebrace_servers::{Answer, Change, Installed, Own, Program, Server, Spot, State, What, usual};
use notebrace_syntax::{LangId, registry};
use notebrace_text::Selections;
use serde_json::Value;

use crate::document::{DocId, DocKind, Document};
use crate::holes::{STARS, Veiled};
use crate::jobs::Done;
use crate::secrets::Place as Kind;
use crate::session::Session;
use crate::symbols::Place;
use crate::view::{View, ViewId};

pub use notebrace_servers::end_all;

/// A server that has read the project answers in this time, or the own table of symbols is asked.
const SOON: Duration = Duration::from_millis(1500);
/// Nobody waits longer for an answer.
const PATIENCE: Duration = Duration::from_secs(60);
/// A server that is still reading the project may only know where a name is declared, or some of its
/// implementations. After so long it is asked all the same, and asked again if it knows nothing yet.
const READING: (Duration, Duration) = (Duration::from_secs(3), Duration::from_secs(10));
/// A server may have been installed meanwhile.
const LOOK_AGAIN: Duration = Duration::from_secs(5 * 60);
/// A server that ends by itself is started so many times in so long.
const STARTS: (usize, Duration) = (3, Duration::from_secs(5 * 60));
/// Shorter waits are not worth telling.
const SHORT: Duration = Duration::from_millis(400);
/// After an answer that came too early, the question is asked again in this time.
const AGAIN: Duration = Duration::from_secs(1);
/// So often is a server asked whose answer may be about the files as they were before a change.
const TRIES: usize = 3;
/// So long after a change its answers may be.
const LATELY: Duration = Duration::from_secs(10);
/// How often a waiting question is looked after.
const STEP: Duration = Duration::from_millis(100);
/// The view may still be coming to rest when something is asked. Whoever scrolls on after this time, by
/// more than these rows, reads on.
const READS_ON: (Duration, f64) = (Duration::from_secs(1), 3.0);
/// Longer texts are never sent, whatever the settings call large.
const LONGEST_TEXT: usize = 64 << 20;

const LOOKING: &str = "still looking for a language server";

#[derive(Default)]
pub struct Servers {
    /// Looked for here, instead of in the user's `PATH`.
    folders: Option<Vec<PathBuf>>,
    /// Instead of [`PATIENCE`].
    patience: Option<Duration>,
    installed: Installed,
    /// The folders of the project when it was last looked at here. Nothing in them is ever a server.
    projects: Vec<PathBuf>,
    looking: bool,
    looked: Option<Instant>,
    /// It is time to look again.
    due: bool,
    /// The folder a server looks at, by the folder of the file and the key of its language. To find it,
    /// folders are read.
    roots: HashMap<(PathBuf, String), Option<PathBuf>>,
    running: Vec<Running>,
    /// When which server was started.
    starts: Vec<(Arc<Program>, Option<PathBuf>, Instant)>,
    /// The file that was in front when a server was last started along with the project.
    seen: Option<DocId>,
    question: Option<Question>,
}

struct Running {
    server: Server,
    /// The folder of the project it was started for.
    project: Option<PathBuf>,
    /// What happened on the disk since the last question, and what it was told with that one.
    news: BTreeMap<PathBuf, Change>,
    told_news: Option<(BTreeMap<PathBuf, Change>, Instant)>,
    /// The user knows that it is of no use.
    told: bool,
}

/// Something the user wants to know, and where the caret was: whoever goes on with something else is
/// not taken away from it.
struct Question {
    what: What,
    name: String,
    beside: bool,
    view: ViewId,
    doc: DocId,
    rev: u64,
    sels: Selections,
    scroll: f64,
    /// The keyboard was outside the text.
    outside: bool,
    /// Where the name starts.
    at: usize,
    /// The server and the folder it looks at. Nothing until it is known which are installed.
    server: Option<(Arc<Program>, Option<PathBuf>)>,
    began: Instant,
    /// The request on its way.
    request: Option<Request>,
    /// The answer came too early, so the server is asked again, but not before this and not before it has
    /// read the project.
    again: Option<Instant>,
    /// How many answers may have been about the files as they were before a change.
    tries: usize,
    /// The own table does not know the name.
    unknown: bool,
}

#[derive(Clone, Copy)]
struct Request {
    id: u64,
    sent: Instant,
    /// The server may know more in a moment.
    early: bool,
}

impl Servers {
    /// Looks for servers in these folders only, for tests.
    pub fn look_in(&mut self, folders: Vec<PathBuf>) {
        self.folders = Some(folders);
        self.due = true;
    }

    /// Nobody waits longer than this for an answer, for tests.
    pub fn wait_at_most(&mut self, patience: Duration) {
        self.patience = Some(patience);
    }

    /// Whether it is known which servers are installed.
    pub fn has_looked(&self) -> bool {
        self.looked.is_some() && !self.looking && !self.due
    }

    /// Looks again before long.
    pub(crate) fn look_again(&mut self) {
        self.due = true;
    }

    /// The user's own commands whose programs were not found, by the key of the language.
    pub fn missing(&self) -> &Own {
        self.installed.missing()
    }

    /// Something happened to this file on the disk. The servers hear of it with the next question.
    pub(crate) fn file_changed(&mut self, path: &Path, change: Change) {
        if self.running.is_empty() || Kind::of(Some(path), registry().get(registry().detect(Some(path), ""))).is_secret() {
            return;
        }
        for r in &mut self.running {
            r.news.insert(path.to_owned(), change);
        }
    }

    fn find(&self, program: &Program, root: Option<&Path>) -> Option<usize> {
        self.running.iter().position(|r| **r.server.program() == *program && r.server.root() == root)
    }

    fn place_of(&self, q: &Question) -> Option<usize> {
        let (program, root) = q.server.as_ref()?;
        self.find(program, root.as_deref())
    }

    /// The server a question is for.
    fn of(&self, q: &Question) -> Option<&Server> {
        self.place_of(q).and_then(|at| self.running.get(at)).map(|r| &r.server)
    }

    /// What the user waits for, when it takes a while.
    pub fn waiting(&self) -> Option<String> {
        let q = self.question.as_ref()?;
        if q.server.is_none() {
            return Some("Looking for a language server".into());
        }
        let server = self.of(q)?;
        let name = server.name();
        match server.state() {
            State::Starting => Some(format!("Waiting for {name}, which is starting")),
            State::Reading => Some(format!("Waiting for {name}, which is still reading the project")),
            _ => (q.began.elapsed() > SHORT).then(|| format!("Waiting for {name}")),
        }
    }

    pub(crate) fn next_step(&self) -> Option<Instant> {
        self.question.as_ref().map(|_| Instant::now() + STEP)
    }
}

/// Whichever of the two lets fewer servers start.
fn rarer(a: LanguageServers, b: LanguageServers) -> LanguageServers {
    use LanguageServers::{Off, WhenAsked};
    [Off, WhenAsked].into_iter().find(|w| [a, b].contains(w)).unwrap_or(LanguageServers::WithProject)
}

/// The path of a text a server may be told about, or why there is none.
fn path_to_send(doc: &Document) -> Result<&Path, &'static str> {
    let path = doc.path.as_deref().filter(|_| doc.kind == DocKind::File).ok_or("a language server only knows files: save this text first")?;
    if doc.place().is_secret() {
        return Err("files that hold secrets are never sent to a language server");
    }
    if doc.is_large() || doc.binary || doc.buffer.len() > LONGEST_TEXT {
        return Err("this file is too large for a language server");
    }
    Ok(path)
}

/// Why Go to Implementation has nothing to offer here.
pub(crate) fn no_implementation(s: &Session) -> Option<&'static str> {
    let Ok((_, doc)) = s.current() else { return Some("no file is open") };
    if !crate::cmd::on_a_name(s) {
        return Some("there is no name at the caret");
    }
    let program = match s.program_for(doc) {
        Ok(program) => program,
        // The question waits until it is known.
        Err(LOOKING) => return None,
        Err(why) => return Some(why),
    };
    let cannot = |r: &Running| r.server.program() == program && r.server.can(What::Implementation) == Some(false);
    s.servers.running.iter().any(cannot).then_some("the language server for this language cannot find implementations")
}

impl Session {
    /// When a server may start for texts in this language. The user's own word counts; a project can
    /// only make it rarer.
    fn servers_start(&self, lang: LangId) -> LanguageServers {
        let own = self.prefs.own("language_servers", lang).and_then(|word| serde_json::from_value(word.clone()).ok());
        rarer(own.unwrap_or(LanguageServers::WhenAsked), self.prefs.for_language(lang, &self.project).language_servers)
    }

    /// Whether what the project says about `setting` wins over what the user says.
    pub(crate) fn project_wins(&self, setting: &str, value: &Value) -> bool {
        let read = |value: &Value| serde_json::from_value(value.clone()).ok();
        match setting {
            "language_servers" => {
                let own = self.prefs.window.get(setting).or_else(|| self.prefs.user.get(setting)).and_then(read);
                let own = own.unwrap_or(LanguageServers::WhenAsked);
                read(value).is_some_and(|theirs| rarer(own, theirs) != own)
            }
            "language_server_commands" => false,
            _ => true,
        }
    }

    /// The user's own commands, by the key of the language.
    fn own_servers(&self) -> Own {
        let own = self.prefs.user.get("language_server_commands").and_then(Value::as_object);
        let entry = |(name, command): (&String, &Value)| Some((registry().get(registry().by_name(name)?).key.clone(), command.as_str()?.to_owned()));
        own.into_iter().flatten().filter_map(entry).collect()
    }

    /// The server that is installed for `doc`, or why there is none.
    fn program_for(&self, doc: &Document) -> Result<&Arc<Program>, &'static str> {
        path_to_send(doc)?;
        if self.servers_start(doc.lang()) == LanguageServers::Off {
            return Err("language servers are switched off in the settings");
        }
        let key = &doc.language().key;
        self.servers.installed.of(key).ok_or_else(|| {
            if usual(key).is_empty() && !self.own_servers().contains_key(key) {
                "no language server is known for this language"
            } else if self.servers.looked.is_none() {
                LOOKING
            } else if self.servers.missing().contains_key(key) {
                "the language server your settings name for this language was not found"
            } else {
                "no language server for this language is installed"
            }
        })
    }

    // ---- Which are installed ----

    /// Finds out in the background which servers are installed, once a text is in front that could use
    /// one, or the settings are and tell whether the user's own were found.
    fn look_for_servers(&mut self, now: Instant) {
        let old = self.servers.looked.is_none_or(|at| now.saturating_duration_since(at) > LOOK_AGAIN);
        if self.servers.looking || !(old || self.servers.due) {
            return;
        }
        let own = self.own_servers();
        let uses_one = |doc: &Document| {
            let key = &doc.language().key;
            let is_known = own.contains_key(key) || !usual(key).is_empty();
            is_known && path_to_send(doc).is_ok() && self.servers_start(doc.lang()) != LanguageServers::Off
        };
        let in_settings = self.settings_window.is_some() && !own.is_empty();
        if !in_settings && !self.current().is_ok_and(|(_, doc)| uses_one(doc)) {
            return;
        }
        self.servers.due = false;
        let (tx, wake, folders, projects) = (self.done.0.clone(), self.wake.clone(), self.servers.folders.clone(), self.project.roots());
        let thread = std::thread::Builder::new().name("find servers".into()).spawn(move || {
            let folders = folders.unwrap_or_else(|| std::env::split_paths(&notebrace_tools::build::search_path()).collect());
            let installed = Installed::look(&folders, &projects, &own);
            _ = tx.send(Done::Servers { projects, installed });
            wake();
        });
        self.servers.looking = thread.is_ok();
    }

    pub(crate) fn take_servers(&mut self, projects: &[PathBuf], installed: Installed) {
        self.servers.looking = false;
        if *projects != self.project.roots() {
            // A folder that is part of the project now may have been looked in.
            self.servers.due = true;
            return;
        }
        self.servers.looked = Some(Instant::now());
        self.servers.roots.clear();
        // One the user has put another in place of is not needed any more.
        self.servers.running.retain(|r| installed.has(r.server.program()));
        // Menus offer something else now.
        self.changes += u64::from(installed != self.servers.installed);
        (self.servers.installed, self.servers.seen) = (installed, None);
    }

    /// The folders of the project are others now.
    pub(crate) fn servers_follow_project(&mut self) {
        let projects = self.project.roots();
        let servers = &mut self.servers;
        if servers.projects != projects {
            servers.running.retain(|r| r.project.as_ref().is_none_or(|p| projects.contains(p)));
            (servers.installed, servers.looked, servers.seen) = (Installed::default(), None, None);
            servers.roots.clear();
            servers.projects = projects;
        }
    }

    /// The settings may be others now.
    pub(crate) fn servers_follow_settings(&mut self) {
        self.servers.due = true;
        self.servers.seen = None;
        let running = std::mem::take(&mut self.servers.running);
        // One whose files are all in languages that are switched off now. Without a file it goes by all
        // the languages it could have.
        let off = |r: &Running| {
            let program = r.server.program();
            let mut open = self.docs.values().filter(|d| program.language(&d.language().key).is_some()).map(Document::lang).peekable();
            let is_off = |lang: LangId| self.servers_start(lang) == LanguageServers::Off;
            if open.peek().is_some() { open.all(is_off) } else { program.languages().filter_map(|key| registry().by_key(key)).all(is_off) }
        };
        let kept = running.into_iter().filter(|r| !off(r)).collect();
        self.servers.running = kept;
    }

    /// Closes the texts that are not open here any more on the servers that know them.
    pub(crate) fn servers_follow_tabs(&self) {
        let open = |path: &Path| self.docs.values().any(|d| path_to_send(d) == Ok(path));
        self.servers.running.iter().for_each(|r| r.server.keep_only(open));
    }

    // ---- Which run ----

    /// The place in the list of the server for `doc`, started when there is none. Otherwise why it is
    /// of no use.
    fn server_for(&mut self, doc: DocId) -> Result<usize, String> {
        let doc = self.docs.get(&doc).ok_or("the file is closed")?;
        let program = self.program_for(doc)?.clone();
        let path = path_to_send(doc)?;
        let project = self.project.roots().into_iter().filter(|r| path.starts_with(r)).max_by_key(|r| r.as_os_str().len());
        let servers = &mut self.servers;
        // A file of a library belongs to the project it was reached from.
        let same = servers.running.iter().find(|r| project.is_none() && *r.server.program() == program);
        let root = match same {
            Some(r) => r.server.root().map(Path::to_path_buf),
            None => {
                let place = (path.parent().unwrap_or(path).to_path_buf(), doc.language().key.clone());
                servers.roots.entry(place).or_insert_with(|| program.root(path, project.as_deref())).clone()
            }
        };
        // With the folder of the project open it would not have been found at all.
        if root.as_ref().is_some_and(|root| program.lies_in(root)) {
            return Err(format!("{} is not started, because it is a part of the project", program.name));
        }
        servers.starts.retain(|(_, _, at)| at.elapsed() < STARTS.1);
        if let Some(at) = servers.find(&program, root.as_deref()) {
            let State::Ended(why) = servers.running.get(at).map_or(State::Starting, |r| r.server.state()) else { return Ok(at) };
            if servers.starts.iter().filter(|(p, r, _)| *p == program && *r == root).count() >= STARTS.0 {
                return Err(format!("{why}. It was started {} times and is left alone for a few minutes", STARTS.0));
            }
            servers.running.remove(at);
        }
        // What changed before it starts is no news to it.
        self.spread_news();
        let server = Server::start(&program, root.as_deref(), self.wake.clone());
        self.servers.starts.push((program, root, Instant::now()));
        self.servers.running.push(Running { server, project, news: BTreeMap::new(), told_news: None, told: false });
        Ok(self.servers.running.len() - 1)
    }

    /// Takes over what was found changed on the disk while the files were read for their symbols.
    fn spread_news(&mut self) {
        for (path, change) in self.bg.symbols.take_news() {
            self.servers.file_changed(&path, change);
        }
    }

    /// Starts the server for the file in front when the user wants that without being asked.
    fn start_with_project(&mut self) {
        let Ok((_, doc)) = self.current() else { return };
        let id = doc.id;
        if self.servers.looked.is_some() && self.servers.seen != Some(id) {
            let wanted = self.servers_start(doc.lang()) == LanguageServers::WithProject && self.program_for(doc).is_ok();
            self.servers.seen = Some(id);
            if wanted && let Err(why) = self.server_for(id) {
                log::warn!("{why}");
            }
        }
    }

    // ---- Questions ----

    /// Whether the server for the file in front has read the project; it is started when there is
    /// none. Nothing without one. An error when it is of no use and the user was not told yet.
    pub(crate) fn server_is_ready(&mut self) -> Result<Option<bool>, String> {
        let Ok((_, doc)) = self.current() else { return Ok(None) };
        let id = doc.id;
        if let Err(why) = self.program_for(doc) {
            self.servers.look_again();
            return Ok((why == LOOKING).then_some(false));
        }
        match self.server_for(id) {
            Ok(at) => Ok(self.servers.running.get(at).map(|r| r.server.state() == State::Ready)),
            Err(why) => {
                let new =
                    self.servers.running.iter_mut().any(|r| matches!(r.server.state(), State::Ended(_)) && !std::mem::replace(&mut r.told, true));
                if new { Err(why) } else { Ok(None) }
            }
        }
    }

    /// Asks the server about `name`, which starts at `at` in the text in front. What comes of it is
    /// picked up later. `unknown`: the own table does not know the name.
    pub(crate) fn ask_server(&mut self, what: What, name: String, at: usize, beside: bool, unknown: bool) -> Result<(), String> {
        let (view, doc) = self.current().map_err(|e| e.to_string())?;
        let began = Instant::now();
        let mut question = Question {
            what,
            name,
            beside,
            view: view.id,
            doc: doc.id,
            rev: doc.buffer.rev(),
            sels: view.sels.clone(),
            scroll: view.scroll_row,
            outside: self.panel_focused || self.side_focused,
            at,
            server: None,
            began,
            request: None,
            again: None,
            tries: 0,
            unknown,
        };
        question.server = self.server_of(&question)?;
        self.drop_question();
        // An older message would hide that something is waited for.
        self.say("");
        self.servers.question = self.follow_question(question, began);
        Ok(())
    }

    /// The server to ask, started when there is none. Nothing while it is not known which there are.
    fn server_of(&mut self, q: &Question) -> Result<Option<(Arc<Program>, Option<PathBuf>)>, String> {
        if self.docs.get(&q.doc).is_some_and(|doc| self.program_for(doc) == Err(LOOKING)) {
            return Ok(None);
        }
        let at = self.server_for(q.doc)?;
        Ok(self.servers.running.get(at).map(|r| (r.server.program().clone(), r.server.root().map(Path::to_path_buf))))
    }

    fn drop_question(&mut self) {
        if let Some(q) = self.servers.question.take() {
            self.take_back(&q);
        }
    }

    /// Looks after everything here. True when something on screen may look different.
    pub(crate) fn follow_servers(&mut self, now: Instant) -> bool {
        self.look_for_servers(now);
        self.start_with_project();
        if self.servers.question.as_ref().is_some_and(|q| self.went_on(q, now)) {
            self.drop_question();
            return true;
        }
        let before = self.servers.waiting();
        let Some(mut question) = self.servers.question.take() else { return false };
        if now.saturating_duration_since(question.began) < READS_ON.0 {
            question.scroll = self.view(question.view).map_or(0.0, |v| v.scroll_row);
        }
        self.servers.question = self.follow_question(question, now);
        self.servers.question.is_none() || self.servers.waiting() != before
    }

    /// Whether the user has gone on with something else.
    fn went_on(&self, q: &Question, now: Instant) -> bool {
        let reads_on = |view: &View| now.saturating_duration_since(q.began) >= READS_ON.0 && (view.scroll_row - q.scroll).abs() > READS_ON.1;
        let same = |(view, doc): (&View, &Document)| view.id == q.view && view.sels == q.sels && doc.buffer.rev() == q.rev && !reads_on(view);
        let elsewhere = (self.panel_focused || self.side_focused) && !q.outside;
        !self.current().is_ok_and(same) || self.palette.is_some() || self.settings_window.is_some() || self.questioned || elsewhere
    }

    /// Takes the next step with a question. Returns it when it still waits.
    fn follow_question(&mut self, mut q: Question, now: Instant) -> Option<Question> {
        let waited = now.saturating_duration_since(q.began);
        let patience = self.servers.patience.unwrap_or(PATIENCE);
        if q.server.is_none() {
            q.server = match self.server_of(&q) {
                Ok(None) if waited < patience => return Some(q),
                Ok(server) => server,
                Err(why) => return self.without_server(q, why, false),
            };
        }
        if q.request.is_none() {
            self.tell_changes(&q);
        }
        // Without its server there is nobody to ask: the project was closed.
        let server = self.servers.of(&q)?;
        let (state, can) = (server.state(), server.can(q.what));
        let answer = server.answers().into_iter().find(|a| q.request.is_some_and(|r| r.id == a.id));
        let (who, young) = (server.name().to_owned(), server.is_young());
        let found = answer.as_ref().and_then(|a| a.spots.as_deref().ok()).map(|spots| self.places(spots)).unwrap_or_default();
        let again = answer.as_ref().is_some_and(|a| a.again || self.may_be_old(&q, &found));
        q.tries += usize::from(again);
        let again = again && q.tries < TRIES;
        if !found.is_empty() {
            if !again {
                self.arrive(&q, found);
                return None;
            }
            // It knows the name, and which one of several is meant. The own table does not.
            q.unknown = true;
        }
        if let State::Ended(why) = state {
            return self.without_server(q, why, true);
        }
        if can == Some(false) {
            let what = if q.what == What::Definition { "definitions" } else { "implementations" };
            return self.without_server(q, format!("{who} cannot find {what}"), false);
        }
        let ready = state == State::Ready;
        if answer.is_none() && now.saturating_duration_since(q.request.map_or(q.began, |r| r.sent)) > SOON && self.own_table_knows(&mut q) {
            return None;
        }
        match (answer, q.request) {
            (Some(_), Some(request)) if request.early || again => {
                if self.own_table_knows(&mut q) {
                    return None;
                }
                (q.request, q.again) = (None, Some(now + AGAIN));
            }
            (Some(Answer { spots: Err(why), .. }), _) => return self.without_server(q, format!("{who} could not answer: {why}"), false),
            (Some(_), _) => {
                self.servers.look_again();
                let why = format!("{who} found no implementation of {}", q.name);
                return self.without_server(q, why, false);
            }
            (None, None) if can.is_some() => {
                let enough = if q.what == What::Definition { READING.0 } else { READING.1 };
                if q.again.map_or(ready || waited > enough, |at| ready && now >= at) {
                    q.request = self.send(&q).map(|id| Request { id, sent: now, early: young || !ready });
                }
            }
            _ => {}
        }
        if waited > patience { self.stop_waiting(q, now, patience) } else { Some(q) }
    }

    /// The answer does not come. A server that has nothing to do and still says nothing hangs: it is
    /// ended, and the next question gets a new one.
    fn stop_waiting(&mut self, q: Question, now: Instant, patience: Duration) -> Option<Question> {
        let server = self.servers.of(&q)?;
        let ready = server.state() == State::Ready;
        let long_ago = |r: Request| now.saturating_duration_since(r.sent) > patience / 2;
        let why = if ready { "did not answer" } else { "is still busy with the project" };
        let why = format!("{} {why}, so {} was not found", server.name(), q.name);
        if ready && !server.is_working() && q.request.is_some_and(long_ago) {
            server.give_up();
        } else {
            self.take_back(&q);
        }
        self.without_server(q, why, true)
    }

    /// Goes where the own table says, if it knows the name.
    fn own_table_knows(&mut self, q: &mut Question) -> bool {
        if !q.unknown {
            let places = self.known_definitions(&q.name);
            q.unknown = places.is_empty();
            if !q.unknown {
                self.take_back(q);
                self.show_places(q, places);
                return true;
            }
        }
        false
    }

    /// Nobody waits for the answer any more.
    fn take_back(&self, q: &Question) {
        if let (Some(request), Some(server)) = (q.request, self.servers.of(q)) {
            server.cancel(request.id);
        }
    }

    /// Tells the server of `q` what changed since the last question: first the texts that are open, then
    /// the files on the disk.
    fn tell_changes(&mut self, q: &Question) {
        self.servers_follow_tabs();
        self.spread_news();
        let Some(running) = self.servers.place_of(q).and_then(|at| self.servers.running.get_mut(at)) else { return };
        if running.server.can(q.what).is_none() {
            return;
        }
        let news = std::mem::take(&mut running.news);
        if !news.is_empty() {
            running.told_news = Some((news.clone(), Instant::now()));
        }
        let Some(server) = self.servers.of(q) else { return };
        for doc in self.docs.values() {
            // One it knows has to stay as it is here, wherever it is: the disk does not count then.
            if let Ok(path) = path_to_send(doc)
                && (doc.id == q.doc || server.knows(path) || server.root().is_some_and(|root| path.starts_with(root)))
                && self.servers_start(doc.lang()) != LanguageServers::Off
            {
                let text = doc.buffer.clone();
                server.show(path, &doc.language().key, text.rev(), text.len(), move || text.to_text());
            }
        }
        if news.is_empty() {
            return;
        }
        server.files_changed(news.iter().map(|(path, change)| (path.as_path(), *change)));
        // Some servers read the files that a text includes again only when one was saved. When it was none
        // of those they know, the text in question has to do.
        let saved = || self.docs.values().filter(|d| !d.is_dirty()).filter_map(|d| Some((d.id, d.path.as_deref()?))).filter(|(_, p)| server.knows(p));
        let mut new = saved().filter(|(_, path)| news.contains_key(*path)).peekable();
        let one = if new.peek().is_none() { saved().max_by_key(|(id, _)| *id == q.doc) } else { None };
        new.chain(one).for_each(|(_, path)| server.saved(path));
    }

    fn send(&self, q: &Question) -> Option<u64> {
        let doc = self.docs.get(&q.doc)?;
        let line = doc.buffer.line_of(q.at);
        self.servers.of(q)?.ask(q.what, path_to_send(doc).ok()?, line, &doc.buffer.slice(doc.buffer.line_start(line)..q.at))
    }

    /// The server was no help. For a definition there is the own table; `why` is said when that does
    /// not know the name either and something went wrong.
    fn without_server(&mut self, mut q: Question, why: String, wrong: bool) -> Option<Question> {
        if self.own_table_knows(&mut q) {
            return None;
        }
        // The menus follow when it turned out that the server cannot do this.
        self.changes += 1;
        self.complain(if q.what == What::Definition && !wrong { format!("{} was not found", q.name) } else { why });
        None
    }

    /// Whether an answer may be about the files as they were before they changed a moment ago: a server
    /// may go on with what it knows while it reads them again. Then nothing is found, or a place in one of
    /// them where the name is not.
    fn may_be_old(&self, q: &Question, places: &[Place]) -> bool {
        let running = self.servers.place_of(q).and_then(|at| self.servers.running.get(at));
        let Some((changed, _)) = running.and_then(|r| r.told_news.as_ref()).filter(|(_, at)| at.elapsed() < LATELY) else { return false };
        // The start of a file stands for all of it, and stays where it is.
        let fits = |p: &Place| !changed.contains_key(&p.path) || (p.line, p.column) == (0, 0) || p.label.contains(&q.name) || p.label.contains(STARS);
        !places.iter().all(fits) || places.is_empty()
    }

    /// What a server found, as it is shown here. Places without a text keep an empty label.
    fn places(&self, spots: &[Spot]) -> Vec<Place> {
        // Servers write paths in other ways than documents are known by here.
        let mut known: HashMap<PathBuf, PathBuf> = HashMap::new();
        let mut files: HashMap<PathBuf, (String, Vec<Range<usize>>)> = HashMap::new();
        let place = |spot: &Spot| {
            let path = known.entry(spot.path.clone()).or_insert_with(|| crate::open::absolute(&spot.path)).clone();
            let open = self.docs.values().find(|d| d.path.as_ref() == Some(&path)).filter(|d| spot.line < d.buffer.line_count());
            let (text, shown) = if let Some(doc) = open {
                let b = &doc.buffer;
                (b.line(spot.line).into_owned(), self.reader(doc).shown(b.line_start(spot.line)..b.line_end(spot.line)))
            } else {
                let (text, secrets) = files.entry(path.clone()).or_insert_with(|| self.read_secrets(&path));
                let start = text.split_inclusive('\n').take(spot.line).map(str::len).sum();
                (spot.text.clone(), Veiled::of_part(&spot.text, start, secrets))
            };
            let label = shown.excerpt(160).text;
            Place { line: spot.line, column: spot.column(&text), label, detail: format!("{}:{}", self.project.relative(&path), spot.line + 1), path }
        };
        spots.iter().map(place).collect()
    }

    /// Goes to what was found.
    fn arrive(&mut self, q: &Question, mut places: Vec<Place>) {
        for empty in places.iter_mut().filter(|p| p.label.is_empty()) {
            empty.label.clone_from(&q.name);
        }
        let here = self.docs.get(&q.doc).map(|d| (d.path.clone(), d.buffer.line_of(q.at), q.at - d.buffer.line_start(d.buffer.line_of(q.at))));
        if let ([one], Some((Some(path), line, column))) = (places.as_slice(), here)
            && one.path == path
            && one.line == line
            && (column..=column + q.name.len()).contains(&one.column)
        {
            let what = if q.what == What::Definition { "This is where" } else { "There is no other place where" };
            let done = if q.what == What::Definition { "defined" } else { "implemented" };
            return self.say(format!("{what} {} is {done}", q.name));
        }
        self.show_places(q, places);
    }

    fn show_places(&mut self, q: &Question, places: Vec<Place>) {
        let what = if q.what == What::Definition { "Definitions" } else { "Implementations" };
        if let Err(e) = crate::cmd::offer(self, format!("{what} of {}", q.name), places, &q.name, q.beside) {
            self.complain(e.to_string());
        }
        // No command did this, so nothing else tells that the window is another.
        self.changes += 1;
    }
}
