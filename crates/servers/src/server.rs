//! One running server.
//!
//! Four threads belong to it. One starts the process and waits for its end; one reads what it says; one
//! writes, so that a server that is slow to read holds nobody up; one reads its error output, of which
//! only the end is kept. All they share is behind one lock that is never held while reading or writing.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::{Arc, Condvar, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::answer::{self, Spot};
use crate::find::Program;
use crate::frame::{self, Broken};
use crate::process::{self, Process};
use crate::reading::Reading;
use crate::talk::{self, Abilities, Change};
use crate::{Wake, lock, uri};

/// A server that was asked to end and has not by then is ended by force.
const GRACE: Duration = Duration::from_secs(1);
/// Bytes of text that may wait to be written. A server that lets more pile up does not read any more.
const WAITING: usize = 1 << 30;
/// Bytes kept of what it writes to its error output.
const KEPT: usize = 4 << 10;

/// Numbers of the two requests that are made once.
const HELLO: u64 = 0;
const GOODBYE: u64 = 1;

/// What can be asked about a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Definition,
    Implementation,
}

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    /// Nothing can be asked yet.
    Starting,
    /// It answers, but it may not know the whole project yet.
    Reading,
    Ready,
    /// The process is gone. The text says why, for the user.
    Ended(String),
}

/// The answer to one question.
#[derive(Debug)]
pub struct Answer {
    pub id: u64,
    /// The places, or what the server said went wrong.
    pub spots: Result<Vec<Spot>, String>,
    /// Something changed while it looked, so it wants to be asked again.
    pub again: bool,
}

/// A language server. Dropping it ends the process.
pub struct Server {
    shared: Arc<Shared>,
}

struct Shared {
    program: Arc<Program>,
    root: Option<PathBuf>,
    wake: Wake,
    inner: Mutex<Inner>,
    /// There is something to write, or the server ended.
    changed: Condvar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Starting,
    Running,
    /// It was told to end.
    Ending,
    Ended,
}

struct Inner {
    phase: Phase,
    /// The process, as long as its number is surely its own.
    process: Option<u32>,
    can: Abilities,
    queue: Queue,
    next: u64,
    asked: HashSet<u64>,
    answers: Vec<Answer>,
    /// The texts it was told, as it knows them.
    texts: HashMap<PathBuf, Text>,
    reading: Reading,
    /// The end of its error output.
    said: Vec<u8>,
    /// What was wrong with it, when it was not it that ended, then why it ended.
    why: String,
}

/// Messages that are still to be written. Each is put together by the thread that writes it, because
/// a text may be long.
#[derive(Default)]
struct Queue {
    messages: VecDeque<(Message, usize)>,
    waiting: usize,
}

type Message = Box<dyn FnOnce() -> Value + Send>;

impl Queue {
    /// Adds a message with a text of `size` bytes. False when so much waits already that nobody can be
    /// reading it.
    fn add(&mut self, message: Message, size: usize) -> bool {
        let reads = self.waiting <= WAITING;
        if reads {
            let size = size + 200;
            self.messages.push_back((message, size));
            self.waiting += size;
        }
        reads
    }

    fn next(&mut self) -> Option<Message> {
        let (message, size) = self.messages.pop_front()?;
        self.waiting -= size;
        Some(message)
    }
}

struct Text {
    language: String,
    rev: u64,
    version: i64,
}

/// The servers that run, for [`end_all`].
static LIVE: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// Ends every server and waits until they are gone, at most for `patience`; what is left then is ended
/// by force. For the end of the program.
pub fn end_all(patience: Duration) {
    let until = Instant::now() + patience;
    let live: Vec<Arc<Shared>> = lock(&LIVE).iter().filter_map(Weak::upgrade).collect();
    live.iter().for_each(|s| s.say_goodbye());
    live.iter().for_each(|s| s.end_by(until));
}

impl Server {
    /// Starts `program` for the project in `root`, or for single files. Returns at once.
    pub fn start(program: &Arc<Program>, root: Option<&Path>, wake: Wake) -> Self {
        let shared = Arc::new(Shared::new(program, root, wake));
        let mut live = lock(&LIVE);
        live.retain(|s| s.strong_count() > 0);
        live.push(Arc::downgrade(&shared));
        drop(live);
        shared.tell(talk::request(HELLO, "initialize", talk::hello(root, program.watches)));
        let keeper = shared.clone();
        if let Err(error) = thread(move || keeper.keep()) {
            shared.over(Err(error));
        }
        Self { shared }
    }

    pub fn name(&self) -> &str {
        &self.shared.program.name
    }

    pub fn program(&self) -> &Arc<Program> {
        &self.shared.program
    }

    /// The folder of its project. Nothing for one that looks at single files only.
    pub fn root(&self) -> Option<&Path> {
        self.shared.root.as_deref()
    }

    pub fn state(&self) -> State {
        let mut inner = lock(&self.shared.inner);
        match inner.phase {
            Phase::Starting => State::Starting,
            Phase::Ending | Phase::Ended => State::Ended(inner.why.clone()),
            Phase::Running => {
                if inner.reading.is_done(Instant::now()) {
                    State::Ready
                } else {
                    State::Reading
                }
            }
        }
    }

    /// Whether it has only just started, so that it may know more in a moment.
    pub fn is_young(&self) -> bool {
        lock(&self.shared.inner).reading.is_young(Instant::now())
    }

    /// Whether it has told of work that it has not finished.
    pub fn is_working(&self) -> bool {
        lock(&self.shared.inner).reading.is_working()
    }

    /// Whether it can answer such a question. Nothing until it has said so.
    pub fn can(&self, what: What) -> Option<bool> {
        let inner = lock(&self.shared.inner);
        (inner.phase == Phase::Running).then_some(match what {
            What::Definition => inner.can.definition,
            What::Implementation => inner.can.implementation,
        })
    }

    /// Tells it the text of a file in the language with the key `language`, unless it has this `rev`
    /// already. `size` is about how many bytes the text has. Does nothing before it has started.
    pub fn show(&self, path: &Path, language: &str, rev: u64, size: usize, text: impl FnOnce() -> String + Send + 'static) {
        let (Some(uri), Some(language)) = (uri::of_path(path), self.shared.program.language(language)) else { return };
        let mut inner = lock(&self.shared.inner);
        if inner.phase != Phase::Running {
            return;
        }
        let known = inner.texts.get(path);
        if known.is_some_and(|t| t.rev == rev && t.language == language) {
            return;
        }
        let known = known.map(|t| (t.version, t.language == language));
        let version = known.map_or(1, |(version, _)| version + 1);
        if known.is_none() {
            inner.reading.stir(Instant::now());
        }
        inner.texts.insert(path.to_owned(), Text { language: language.to_owned(), rev, version });
        drop(inner);
        if known.is_some_and(|(_, same)| !same) {
            self.shared.tell(closed(&uri));
        }
        let language = language.to_owned();
        let message = move || {
            // For the protocol a lone carriage return ends a line, here it does not.
            let text = text();
            let text = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', " ") } else { text };
            if let Some((_, true)) = known {
                let file = json!({"uri": uri, "version": version});
                talk::notice("textDocument/didChange", json!({"textDocument": file, "contentChanges": [{"text": text}]}))
            } else {
                let file = json!({"uri": uri, "languageId": language, "version": version, "text": text});
                talk::notice("textDocument/didOpen", json!({ "textDocument": file }))
            }
        };
        self.shared.put(Box::new(message), size);
    }

    /// Whether it was told the text of this file, and not yet that it was closed.
    pub fn knows(&self, path: &Path) -> bool {
        lock(&self.shared.inner).texts.contains_key(path)
    }

    /// The text it knows of this file is on the disk now. Some servers look only then at the files that
    /// a text includes.
    pub fn saved(&self, path: &Path) {
        if lock(&self.shared.inner).can.hear_saves
            && self.knows(path)
            && let Some(uri) = uri::of_path(path)
        {
            self.shared.tell(talk::notice("textDocument/didSave", json!({"textDocument": {"uri": uri}})));
        }
    }

    /// Tells it what happened to files on the disk, if it wants to know.
    pub fn files_changed<'a>(&self, changes: impl Iterator<Item = (&'a Path, Change)>) {
        if lock(&self.shared.inner).can.hear_changes {
            let changes: Vec<Value> = changes.filter_map(|(path, c)| Some(json!({"uri": uri::of_path(path)?, "type": c as u8}))).collect();
            self.shared.tell(talk::notice("workspace/didChangeWatchedFiles", json!({ "changes": changes })));
        }
    }

    /// Closes the texts it was told that `open` says are not open any more.
    pub fn keep_only(&self, open: impl Fn(&Path) -> bool) {
        let mut inner = lock(&self.shared.inner);
        let gone: Vec<PathBuf> = inner.texts.keys().filter(|path| !open(path)).cloned().collect();
        for path in &gone {
            inner.texts.remove(path);
        }
        drop(inner);
        gone.iter().filter_map(|path| uri::of_path(path)).for_each(|uri| self.shared.tell(closed(&uri)));
    }

    /// Asks about the name in `path` at `line`, counted from 0, after the text `before` in that line.
    /// Returns the number the answer will have. The text must have been shown to it.
    pub fn ask(&self, what: What, path: &Path, line: usize, before: &str) -> Option<u64> {
        let uri = uri::of_path(path)?;
        let mut inner = lock(&self.shared.inner);
        if inner.phase != Phase::Running {
            return None;
        }
        let id = inner.next;
        inner.next += 1;
        inner.asked.insert(id);
        let place = json!({"line": line, "character": inner.can.units.count(before)});
        drop(inner);
        let method = match what {
            What::Definition => talk::DEFINITION,
            What::Implementation => talk::IMPLEMENTATION,
        };
        self.shared.tell(talk::request(id, method, json!({"textDocument": {"uri": uri}, "position": place})));
        Some(id)
    }

    /// Nobody waits for this answer any more.
    pub fn cancel(&self, id: u64) {
        if lock(&self.shared.inner).asked.remove(&id) {
            self.shared.tell(talk::notice("$/cancelRequest", json!({"id": id})));
        }
    }

    /// Ends it, because it answers nothing any more. The caller does not wait for that.
    pub fn give_up(&self) {
        self.shared.end_soon("it did not answer any more");
    }

    /// The answers that have come since the last call.
    pub fn answers(&self) -> Vec<Answer> {
        std::mem::take(&mut lock(&self.shared.inner).answers)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.say_goodbye();
        let shared = self.shared.clone();
        if thread(move || shared.end_by(Instant::now() + GRACE)).is_err() {
            self.shared.end_by(Instant::now());
        }
    }
}

fn closed(uri: &str) -> Value {
    talk::notice("textDocument/didClose", json!({"textDocument": {"uri": uri}}))
}

fn thread(work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name("language server".into()).spawn(work).map(drop)
}

impl Shared {
    fn new(program: &Arc<Program>, root: Option<&Path>, wake: Wake) -> Self {
        let inner = Inner {
            phase: Phase::Starting,
            process: None,
            can: Abilities::default(),
            queue: Queue::default(),
            next: GOODBYE + 1,
            asked: HashSet::new(),
            answers: Vec::new(),
            texts: HashMap::new(),
            reading: Reading::new(Instant::now()),
            said: Vec::new(),
            why: String::new(),
        };
        Self { program: program.clone(), root: root.map(Path::to_owned), wake, inner: Mutex::new(inner), changed: Condvar::new() }
    }

    fn tell(self: &Arc<Self>, message: Value) {
        self.put(Box::new(move || message), 0);
    }

    /// Puts a message with a text of `size` bytes in the line.
    fn put(self: &Arc<Self>, message: Message, size: usize) {
        let mut inner = lock(&self.inner);
        if inner.phase == Phase::Ended {
            return;
        }
        if !inner.queue.add(message, size) {
            inner.queue = Queue::default();
            drop(inner);
            return self.end_soon("it no longer read what it was sent");
        }
        self.changed.notify_all();
    }

    /// [`Self::end_for`] without waiting for the end. It is of no use any more from now on.
    fn end_soon(self: &Arc<Self>, why: &str) {
        self.write_off(why);
        let shared = self.clone();
        _ = thread(move || shared.end_by(Instant::now()));
    }

    /// Asks the server to end.
    fn say_goodbye(self: &Arc<Self>) {
        let mut inner = lock(&self.inner);
        let message = match inner.phase {
            Phase::Starting => talk::notice("exit", Value::Null),
            Phase::Running => talk::request(GOODBYE, "shutdown", Value::Null),
            Phase::Ending | Phase::Ended => return,
        };
        inner.phase = Phase::Ending;
        // What still waits is not worth reading.
        inner.queue = Queue::default();
        inner.asked.clear();
        drop(inner);
        self.tell(message);
    }

    /// Waits for the end until `until`, then makes it.
    fn end_by(&self, until: Instant) {
        let mut inner = lock(&self.inner);
        while inner.phase != Phase::Ended {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            inner = self.changed.wait_timeout(inner, left).map_or_else(|e| e.into_inner().0, |r| r.0);
        }
        if let Some(process) = inner.process {
            process::kill_group(process);
        }
    }

    /// Ends a server nothing can be done with.
    fn end_for(&self, why: &str) {
        self.write_off(why);
        self.end_by(Instant::now());
    }

    /// Nobody asks it anything from now on.
    fn write_off(&self, why: &str) {
        let mut inner = lock(&self.inner);
        if inner.phase != Phase::Ended {
            inner.phase = Phase::Ending;
            inner.why = format!("{} was ended, because {why}", self.program.name);
        }
    }

    /// The process has ended, or never began. `end` says why.
    fn over(&self, end: std::io::Result<String>) {
        let why = end.unwrap_or_else(|error| format!("{} could not be started: {error}", self.program.name));
        let mut inner = lock(&self.inner);
        (inner.phase, inner.process) = (Phase::Ended, None);
        inner.queue = Queue::default();
        inner.texts.clear();
        let asked = std::mem::take(&mut inner.asked);
        inner.answers.extend(asked.into_iter().map(|id| Answer { id, spots: Err(why.clone()), again: false }));
        inner.why = why;
        drop(inner);
        self.changed.notify_all();
        (self.wake)();
    }

    fn keep(self: &Arc<Self>) {
        self.over(self.live());
    }

    /// Starts the process and stays with it to its end. Returns why it ended.
    fn live(self: &Arc<Self>) -> std::io::Result<String> {
        if lock(&self.inner).phase != Phase::Starting {
            // It was told to end before it began.
            return Ok(String::new());
        }
        let mut process = process::start(&self.program, self.root.as_deref())?;
        lock(&self.inner).process = Some(process.child.id());
        let heard = self.talk_with(&mut process)?;
        _ = process.child.wait();
        lock(&self.inner).process = None;
        // What it started and left behind ends with it, and holds its output open no longer.
        drop(process);
        // The last words may still be on their way.
        _ = heard.recv_timeout(Duration::from_millis(300));
        let inner = lock(&self.inner);
        let why = if inner.why.is_empty() { format!("{} ended by itself", self.program.name) } else { inner.why.clone() };
        let words = last_words(&inner.said);
        Ok(if words.is_empty() { why } else { format!("{why}: {words}") })
    }

    /// Starts the threads that talk with the process. What is returned breaks off once all it said was
    /// read.
    fn talk_with(self: &Arc<Self>, process: &mut Process) -> std::io::Result<mpsc::Receiver<()>> {
        let child = &mut process.child;
        let input = child.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        let output = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        let errors = child.stderr.take().ok_or(ErrorKind::BrokenPipe)?;
        let (open, heard) = mpsc::channel();
        let (writer, reader, listener, still_open) = (self.clone(), self.clone(), self.clone(), open.clone());
        thread(move || writer.write(input))?;
        thread(move || reader.read(output, open))?;
        thread(move || listener.keep_errors(errors, still_open))?;
        Ok(heard)
    }

    /// Takes what the process says, until that breaks off, and lets go of `open` then.
    fn read(self: &Arc<Self>, output: ChildStdout, open: mpsc::Sender<()>) {
        let mut output = BufReader::new(output);
        let why = loop {
            match frame::read(&mut output) {
                Ok(message) => match serde_json::from_slice(&message) {
                    Ok(message) => self.take(&message),
                    Err(error) => log::debug!("{}: {error}", self.program.name),
                },
                Err(why) => break why,
            }
        };
        drop(open);
        match why {
            // One that closes its output gets as long as one that was asked to end.
            Broken::End => self.end_by(Instant::now() + GRACE),
            Broken::TooLong => self.end_for("it sent a message that was too long"),
            Broken::Rubbish => self.end_for("what it sent made no sense"),
        }
    }

    fn write(&self, mut input: ChildStdin) {
        loop {
            let mut inner = lock(&self.inner);
            let message = loop {
                if let Some(message) = inner.queue.next() {
                    break message;
                }
                if inner.phase == Phase::Ended {
                    return;
                }
                inner = self.changed.wait(inner).unwrap_or_else(std::sync::PoisonError::into_inner);
            };
            drop(inner);
            let message = message();
            let bytes = serde_json::to_vec(&message).unwrap_or_default();
            let last = message.get("method").and_then(Value::as_str) == Some("exit");
            if frame::write(&mut input, &bytes).is_err() {
                // It ends, or it has closed its input and is of no use any more.
                return self.end_by(Instant::now() + GRACE);
            }
            if last {
                return;
            }
        }
    }

    /// Keeps the end of what it writes to its error output. `_open` is let go with the last of it.
    fn keep_errors(&self, mut errors: ChildStderr, _open: mpsc::Sender<()>) {
        let mut part = [0; 1024];
        while let Ok(count @ 1..) = errors.read(&mut part) {
            let said = &mut lock(&self.inner).said;
            said.extend(part.iter().take(count));
            let surplus = said.len().saturating_sub(KEPT);
            said.drain(..surplus);
        }
    }

    /// Something the server said: a question, a notice or an answer.
    fn take(self: &Arc<Self>, message: &Value) {
        let params = message.get("params").unwrap_or(&Value::Null);
        let (method, id) = (message.get("method").and_then(Value::as_str), message.get("id"));
        match (method, id, id.and_then(Value::as_u64)) {
            (Some(method), Some(id), _) => {
                if method == "client/registerCapability" {
                    lock(&self.inner).can.registered(params);
                }
                self.tell(talk::reply(id, method, params, self.root.as_deref()));
            }
            (Some("$/progress"), None, _) => self.progress(params),
            (None, _, Some(HELLO)) => self.said_hello(message),
            (None, _, Some(GOODBYE)) => self.tell(talk::notice("exit", Value::Null)),
            (None, _, Some(id)) => self.answered(id, message),
            // Notices nobody here needs, and answers to what nobody asked.
            _ => {}
        }
    }

    fn said_hello(self: &Arc<Self>, message: &Value) {
        if let Some(error) = error_of(message) {
            return self.end_for(&format!("it could not begin: {error}"));
        }
        let mut inner = lock(&self.inner);
        if inner.phase != Phase::Starting {
            return;
        }
        inner.can = talk::abilities(message.get("result").unwrap_or(&Value::Null));
        (inner.phase, inner.reading) = (Phase::Running, Reading::new(Instant::now()));
        drop(inner);
        self.tell(talk::notice("initialized", json!({})));
        (self.wake)();
    }

    fn answered(&self, id: u64, message: &Value) {
        let mut inner = lock(&self.inner);
        if !inner.asked.remove(&id) {
            return;
        }
        let units = inner.can.units;
        // This reads the lines of the places from the disk.
        drop(inner);
        let spots = match error_of(message) {
            Some(error) => Err(error),
            None => Ok(answer::spots(message.get("result").unwrap_or(&Value::Null), units)),
        };
        lock(&self.inner).answers.push(Answer { id, spots, again: talk::is_passing(message) });
        (self.wake)();
    }

    /// Work it reports. Some of it is not about reading the project.
    fn progress(&self, params: &Value) {
        let (Some(token), Some(value)) = (params.get("token"), params.get("value")) else { return };
        let text = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default();
        let token = token.to_string();
        let names = format!("{token} {}", text("title")).to_lowercase();
        let aside = self.program.side_work.iter().any(|word| names.contains(word.as_str()));
        let (mut inner, now) = (lock(&self.inner), Instant::now());
        match text("kind") {
            "begin" if !aside => inner.reading.begin(token, now),
            "report" => inner.reading.go_on(&token, now),
            "end" if inner.reading.end(&token, now) => {
                drop(inner);
                (self.wake)();
            }
            _ => {}
        }
    }
}

fn error_of(message: &Value) -> Option<String> {
    let error = message.get("error").filter(|e| !e.is_null())?;
    Some(error.get("message").and_then(Value::as_str).unwrap_or("no reason was given").to_owned())
}

/// The last lines of the error output, in one line and without colours.
fn last_words(said: &[u8]) -> String {
    let text = String::from_utf8_lossy(said);
    let mut plain = String::new();
    for (i, part) in text.split('\u{1b}').enumerate() {
        let rest = if i == 0 { Some(part) } else { part.split_once(|c: char| c.is_ascii_alphabetic()).map(|(_, rest)| rest) };
        plain.push_str(rest.unwrap_or_default());
    }
    let lines: Vec<&str> = plain.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let last = lines.get(lines.len().saturating_sub(3)..).unwrap_or_default().join(" / ");
    let surplus = last.chars().count().saturating_sub(300);
    last.chars().skip(surplus).filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_that_does_not_read_has_too_much_waiting() {
        let mut queue = Queue::default();
        let add = |queue: &mut Queue, size: usize| queue.add(Box::new(|| Value::Null), size);
        // One long text is nobody's fault, but nothing more is added while it waits.
        assert!(add(&mut queue, WAITING + 1) && !add(&mut queue, 0));
        assert!(queue.next().is_some() && add(&mut queue, 1));
        assert!(queue.next().is_some() && queue.next().is_none());
        assert_eq!(queue.waiting, 0);
    }

    #[test]
    fn the_last_words_are_short_and_plain() {
        assert_eq!(last_words(b"one\ntwo\n\n  \x1b[1;31mthree\x1b[0m\x07 \nfour\n"), "two / three / four");
        assert_eq!(last_words(b""), "");
        assert_eq!(last_words("\u{e9}".repeat(3000).as_bytes()).chars().count(), 300);
    }

    /// A server that was not started yet, and cannot be: its program is gone again.
    fn not_started() -> Arc<Shared> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("rust-analyzer{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&path, "").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let found = crate::Installed::look(&[dir.path().into()], &[], &crate::Own::new());
        Arc::new(Shared::new(found.of("rust").unwrap(), None, Arc::new(|| {})))
    }

    #[test]
    fn one_that_is_told_to_end_before_it_began_is_never_started() {
        for (is_told, why) in [(false, "rust-analyzer could not be started: "), (true, "")] {
            let shared = not_started();
            if is_told {
                shared.say_goodbye();
            }
            shared.keep();
            let inner = lock(&shared.inner);
            assert_eq!(inner.phase, Phase::Ended);
            assert!(inner.why.starts_with(why) && inner.why.is_empty() == is_told, "{}", inner.why);
        }
    }

    #[test]
    fn a_first_answer_after_the_goodbye_changes_nothing() {
        let hello = json!({"jsonrpc": "2.0", "id": HELLO, "result": {"capabilities": {}}});
        for (is_told, phase, said) in [(false, Phase::Running, "initialized"), (true, Phase::Ending, "exit")] {
            let shared = not_started();
            if is_told {
                shared.say_goodbye();
            }
            shared.take(&hello);
            let mut inner = lock(&shared.inner);
            let waits: Vec<Value> = std::iter::from_fn(|| inner.queue.next()).map(|message| message()["method"].clone()).collect();
            assert_eq!((inner.phase, waits), (phase, vec![json!(said)]));
        }
    }
}
