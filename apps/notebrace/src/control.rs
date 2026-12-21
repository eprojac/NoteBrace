//! The control channel: scripts and the `notebrace` command talk to the running app over TCP on this
//! computer. One JSON object per line each way; the first one shows the key from the key file, which
//! only this user can read.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use notebrace_files::control_key;
use serde_json::{Value, json};

pub type Answer = Result<Value, String>;

/// Connections at a time.
const MOST: usize = 16;
/// A line from someone who has not shown the key, and from someone who has.
const STRANGER: usize = 4 * 1024;
/// The longest text `notebrace` sends, with every character written as `\u0000`.
const FRIEND: usize = 6 * notebrace_cli::MOST_INPUT + 1024 * 1024;
/// How long a connection may take to show the key.
const PATIENCE: Duration = Duration::from_secs(10);

/// A request for the app, answered through `reply` now or later.
pub struct Ask {
    pub method: String,
    pub params: Value,
    pub reply: Sender<Answer>,
}

pub struct Server {
    key: PathBuf,
    asks: Receiver<Ask>,
    /// Requests whose answer is not on its way yet.
    open: Arc<AtomicUsize>,
}

#[derive(Clone)]
struct Shared {
    token: Arc<str>,
    asks: Sender<Ask>,
    open: Arc<AtomicUsize>,
    connections: Arc<AtomicUsize>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// Counts up for as long as it lives.
struct Counted(Arc<AtomicUsize>);

impl Counted {
    fn new(count: &Arc<AtomicUsize>) -> (Counted, usize) {
        let before = count.fetch_add(1, Ordering::SeqCst);
        (Counted(count.clone()), before)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Server {
    /// Listens on a free port and writes its key into `settings`.
    pub fn start(settings: &Path, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Server, String> {
        Self::listen(settings, wake, control_key::takes_seconds)
    }

    /// The window does not wait for a key that `is_slow` to write.
    fn listen(settings: &Path, wake: Arc<dyn Fn() + Send + Sync>, is_slow: fn(&Path) -> bool) -> Result<Server, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = control_key::new_token();
        let key = control_key::key_path(settings, port);
        let late = is_slow(&key).then(|| key.clone());
        if late.is_none() {
            control_key::write(&key, &token).map_err(|e| e.to_string())?;
        }
        let (send, asks) = mpsc::channel();
        let shared = Shared { token: token.into(), asks: send, open: Arc::default(), connections: Arc::default(), wake };
        let open = shared.open.clone();
        let serve = move || match late.map(|key| control_key::write(&key, &shared.token)) {
            Some(Err(e)) => log::error!("no control channel: {e}"),
            _ => accept(listener.incoming(), &shared),
        };
        std::thread::Builder::new().name("control".into()).spawn(serve).map_err(|e| e.to_string())?;
        Ok(Server { key, asks, open })
    }

    pub fn take(&self) -> Vec<Ask> {
        self.asks.try_iter().collect()
    }

    /// Takes the key away and gives the last answers a moment to leave.
    pub fn stop(&self) {
        let _ = control_key::remove(&self.key);
        let end = Instant::now() + Duration::from_millis(300);
        while self.open.load(Ordering::SeqCst) > 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Removes the keys of runs that ended without doing it.
pub fn forget_old_keys(settings: &Path) {
    for (path, _) in notebrace_cli::client::keys(settings) {
        let _ = control_key::remove(&path);
    }
}

fn accept(streams: impl Iterator<Item = io::Result<TcpStream>>, shared: &Shared) {
    for stream in streams {
        let Ok(stream) = stream else {
            // Out of handles, for one: it passes, and must not keep a processor busy meanwhile.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let (counted, others) = Counted::new(&shared.connections);
        if others >= MOST {
            continue;
        }
        let shared = shared.clone();
        let _ = std::thread::Builder::new().name("control client".into()).spawn(move || {
            let _counted = counted;
            if let Err(e) = serve(&stream, &shared) {
                log::debug!("control channel: {e}");
            }
            let _ = stream.shutdown(Shutdown::Both);
        });
    }
}

/// Reads up to the next line break. `None` at the end, an error for a line above `limit`.
fn line(reader: &mut impl BufRead, limit: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    reader.take(limit as u64 + 1).read_until(b'\n', &mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the line is too long"));
    }
    String::from_utf8(bytes).map(Some).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the line is not UTF-8"))
}

/// One request: its id, method and parameters.
#[derive(PartialEq, Debug)]
struct Message {
    id: Value,
    method: String,
    params: Value,
}

fn read(text: &str) -> Result<Message, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| format!("this is not JSON: {e}"))?;
    let mut take = |name: &str| value.get_mut(name).map(Value::take);
    let method = take("method").and_then(|m| m.as_str().map(str::to_owned)).ok_or("the method is missing")?;
    let params = take("params").filter(|p| !p.is_null()).unwrap_or_else(|| json!({}));
    Ok(Message { id: take("id").unwrap_or_default(), method, params })
}

fn written(id: &Value, answer: Answer) -> String {
    let mut line = match answer {
        Ok(result) => json!({"id": id, "ok": true, "result": result}),
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
    .to_string();
    line.push('\n');
    line
}

/// Whether the other side is gone. Asked while an answer takes its time.
fn hung_up(stream: &TcpStream) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1)));
    let gone = match stream.peek(&mut [0]) {
        Ok(n) => n == 0,
        Err(e) => !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut),
    };
    let _ = stream.set_read_timeout(None);
    gone
}

/// Reads until `end`, however slowly the bytes come.
struct Until<'a> {
    stream: &'a TcpStream,
    end: Option<Instant>,
}

impl Read for Until<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buffer)
    }
}

fn serve(stream: &TcpStream, shared: &Shared) -> io::Result<()> {
    let _ = stream.set_nodelay(true);
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut out = stream;
    let mut reader = BufReader::new(Until { stream, end: Some(Instant::now() + PATIENCE) });
    let Some(first) = line(&mut reader, STRANGER)? else { return Ok(()) };
    let first = match read(&first) {
        Ok(first) => first,
        Err(e) => return out.write_all(written(&Value::Null, Err(e)).as_bytes()),
    };
    let offered = first.params.get("token").and_then(Value::as_str).unwrap_or_default();
    if first.method != "auth" || !control_key::matches(&shared.token, offered) {
        return out.write_all(written(&first.id, Err("the first message has to show the key of the key file".into())).as_bytes());
    }
    out.write_all(written(&first.id, Ok(json!({"app": "NoteBrace", "version": env!("CARGO_PKG_VERSION")}))).as_bytes())?;
    reader.get_mut().end = None;
    stream.set_read_timeout(None)?;
    loop {
        let text = match line(&mut reader, FRIEND) {
            Ok(Some(text)) => text,
            Ok(None) => return Ok(()),
            Err(e) => return out.write_all(written(&Value::Null, Err(e.to_string())).as_bytes()),
        };
        if text.trim().is_empty() {
            continue;
        }
        let _open = Counted::new(&shared.open);
        let (id, answer) = match read(&text) {
            Err(e) => (Value::Null, Err(e)),
            Ok(message) => {
                let (reply, wait) = mpsc::channel();
                if shared.asks.send(Ask { method: message.method, params: message.params, reply }).is_err() {
                    return Ok(());
                }
                (shared.wake)();
                let Some(answer) = wait_for(&wait, stream) else { return Ok(()) };
                (message.id, answer)
            }
        };
        out.write_all(written(&id, answer).as_bytes())?;
    }
}

/// The answer, or `None` when nobody waits for it any more or the app ends without one. The closed
/// connection tells the other side that it can ask again.
fn wait_for(answer: &Receiver<Answer>, stream: &TcpStream) -> Option<Answer> {
    loop {
        match answer.recv_timeout(Duration::from_millis(500)) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if hung_up(stream) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use notebrace_cli::client::Client;

    use super::*;

    #[test]
    fn requests_need_a_method_and_nothing_else() {
        let read = |text: &str| read(text);
        assert_eq!(read(r#"{"id": 7, "method": "state"}"#), Ok(Message { id: json!(7), method: "state".into(), params: json!({}) }));
        assert_eq!(read(r#"{"method": "text", "params": null}"#).unwrap().params, json!({}));
        for bad in ["", "{", "[]", "7", r#"{"id": 1}"#, r#"{"method": 5}"#] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lines_have_a_limit() {
        let mut reader = io::Cursor::new(b"one\ntwo\nlonger than that\n".to_vec());
        assert_eq!(line(&mut reader, 8).unwrap().unwrap(), "one\n");
        assert_eq!(line(&mut reader, 8).unwrap().unwrap(), "two\n");
        assert!(line(&mut reader, 8).is_err());
        assert_eq!(line(&mut io::Cursor::new(b""), 8).unwrap(), None);
        assert!(line(&mut io::Cursor::new([0xFF, b'\n']), 8).is_err());
    }

    #[test]
    fn a_stranger_has_one_deadline_for_the_whole_line() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut slow = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let typing = std::thread::spawn(move || {
            while slow.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(5))
            }
        });
        let start = Instant::now();
        let end = start + Duration::from_millis(100);
        let mut until = Until { stream: &stream, end: Some(end) };
        assert!(line(&mut BufReader::new(&mut until), STRANGER).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        assert_eq!(until.read(&mut [0]).unwrap_err().kind(), io::ErrorKind::TimedOut, "nothing more is read after it");
        drop(stream);
        typing.join().unwrap();
    }

    impl Server {
        /// One that takes requests from a test instead of from the network.
        pub fn pretend() -> (Sender<Ask>, Server) {
            let (send, asks) = mpsc::channel();
            (send, Server { key: notebrace_files::dirs::settings().join("no key"), asks, open: Arc::default() })
        }
    }

    /// One that has written its key, which outside of the user's profile takes a while on Windows.
    fn server(dir: &Path) -> Server {
        let server = Server::start(dir, Arc::new(|| {})).unwrap();
        let end = Instant::now() + Duration::from_secs(60);
        while !control_key::read(&server.key).is_ok_and(|key| !key.is_empty()) {
            assert!(Instant::now() < end, "there is no key");
            std::thread::sleep(Duration::from_millis(10));
        }
        server
    }

    /// A connection of somebody who writes the messages by hand.
    struct Hand(BufReader<TcpStream>);

    impl Hand {
        fn connect(port: u16) -> Hand {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            Hand(BufReader::new(stream))
        }

        /// One that has shown the key of the server in `dir`.
        fn with_key(dir: &Path) -> Hand {
            let (path, port) = notebrace_cli::client::keys(dir).remove(0);
            let mut hand = Hand::connect(port);
            hand.write(json!({"method": "auth", "params": {"token": control_key::read(&path).unwrap()}}).to_string().as_bytes());
            assert_eq!(hand.answer()["ok"], json!(true));
            hand
        }

        fn write(&mut self, line: &[u8]) {
            self.0.get_mut().write_all(&[line, b"\n"].concat()).unwrap();
        }

        fn answer(&mut self) -> Value {
            let mut line = String::new();
            self.0.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        }

        /// Whether the server ended the connection, which can look like a fault here.
        fn is_closed(&mut self) -> bool {
            !matches!(self.0.read(&mut [0]), Ok(1..))
        }
    }

    /// Waits for what another thread is about to do.
    fn until(what: &str, done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Answers `count` requests the way the app does: from another thread.
    fn answer(server: Server, count: usize) -> std::thread::JoinHandle<Server> {
        std::thread::spawn(move || {
            for ask in server.asks.iter().take(count) {
                let _ = ask.reply.send(match ask.method.as_str() {
                    "echo" => Ok(ask.params),
                    other => Err(format!("no {other}")),
                });
            }
            server
        })
    }

    #[test]
    fn a_client_with_the_key_gets_its_answers() {
        let dir = tempfile::tempdir().unwrap();
        let app = answer(server(dir.path()), 3);
        let mut client = Client::connect(dir.path()).unwrap();
        assert_eq!(client.call("echo", json!({"a": ["ü", 1]})), Ok(json!({"a": ["ü", 1]})));
        assert_eq!(client.call("oops", json!({})), Err("no oops".into()));
        assert_eq!(client.call("echo", json!({"long": "x".repeat(STRANGER * 2)})).unwrap()["long"].as_str().unwrap().len(), STRANGER * 2);
        let server = app.join().unwrap();
        server.stop();
        assert!(notebrace_cli::client::keys(dir.path()).is_empty());
    }

    #[test]
    fn without_the_key_nothing_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let server = server(dir.path());
        let (path, port) = notebrace_cli::client::keys(dir.path()).remove(0);
        assert!(Client::open(port, "wrong").is_err());
        let token = control_key::read(&path).unwrap();
        for first in [json!({"method": "state"}), json!({"method": "auth"}), json!({"method": "state", "params": {"token": token}})] {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(format!("{first}\n{}\n", json!({"method": "state"})).as_bytes()).unwrap();
            let mut all = String::new();
            let _ = stream.read_to_string(&mut all);
            assert!(all.contains("\"ok\":false") && all.lines().count() == 1, "{all}");
        }
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let _ = stream.write_all(&vec![b'x'; STRANGER + 10]);
        let _ = stream.read_to_end(&mut Vec::new());
        assert!(server.take().is_empty());
    }

    #[test]
    fn a_client_that_leaves_frees_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let server = server(dir.path());
        // One that takes the answer it got along, and one that leaves it behind: the system tells the two apart.
        for reads_first in [true, false] {
            let mut hand = Hand::with_key(dir.path());
            hand.write(b"{}");
            if reads_first {
                assert_eq!(hand.answer()["ok"], json!(false));
            }
            hand.write(br#"{"method": "open"}"#);
            let ask = server.asks.recv_timeout(Duration::from_secs(20)).unwrap();
            assert_eq!(server.open.load(Ordering::SeqCst), 1);
            drop(hand);
            until("it still waits for the answer", || server.open.load(Ordering::SeqCst) == 0);
            drop(ask);
        }
    }

    #[test]
    fn the_next_request_may_come_before_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let server = server(dir.path());
        let mut hand = Hand::with_key(dir.path());
        hand.write(br#"{"id": 1, "method": "slow"}"#);
        hand.write(br#"{"id": 2, "method": "quick"}"#);
        let slow = server.asks.recv_timeout(Duration::from_secs(20)).unwrap();
        // Longer than it takes the server to look whether somebody is still there.
        std::thread::sleep(Duration::from_millis(600));
        slow.reply.send(Ok(json!("slow"))).unwrap();
        server.asks.recv_timeout(Duration::from_secs(20)).unwrap().reply.send(Ok(json!("quick"))).unwrap();
        assert_eq!([hand.answer(), hand.answer()], [(1, "slow"), (2, "quick")].map(|(id, result)| json!({"id": id, "ok": true, "result": result})));
    }

    #[test]
    fn a_line_that_is_no_request_is_told_why() {
        let dir = tempfile::tempdir().unwrap();
        let server = server(dir.path());
        let port = notebrace_cli::client::keys(dir.path()).remove(0).1;
        let mut stranger = Hand::connect(port);
        stranger.write(b"GET / HTTP/1.1");
        assert!(stranger.answer()["error"].as_str().unwrap().starts_with("this is not JSON"));
        assert!(stranger.is_closed());

        let mut friend = Hand::with_key(dir.path());
        friend.write(b"");
        friend.write(b"{");
        assert!(friend.answer()["error"].as_str().unwrap().starts_with("this is not JSON"), "the empty line has no answer");
        friend.write(b"\xFF");
        assert_eq!(friend.answer()["error"], json!("the line is not UTF-8"));
        assert!(friend.is_closed(), "nobody knows where the next message would begin");
        assert!(server.take().is_empty());
    }

    #[test]
    fn an_answer_that_can_never_come_is_not_waited_for() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let _asker = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let (app, answer) = mpsc::channel::<Answer>();
        drop(app);
        assert!(wait_for(&answer, &stream).is_none());
    }

    #[test]
    fn whoever_asks_an_app_that_is_gone_sees_the_connection_end() {
        let dir = tempfile::tempdir().unwrap();
        let app = server(dir.path());
        let mut hand = Hand::with_key(dir.path());
        drop(app);
        hand.write(br#"{"method": "state"}"#);
        assert!(hand.is_closed());
    }

    #[test]
    fn there_is_room_for_some_connections_and_again_when_they_end() {
        let dir = tempfile::tempdir().unwrap();
        let _server = server(dir.path());
        let (path, port) = notebrace_cli::client::keys(dir.path()).remove(0);
        let mut strangers: Vec<Hand> = (0..MOST).map(|_| Hand::connect(port)).collect();
        assert!(Hand::connect(port).is_closed());
        strangers[0].write(b"{}");
        assert_eq!(strangers[0].answer()["ok"], json!(false), "those who came first still have their time");
        drop(strangers);
        let token = control_key::read(&path).unwrap();
        until("there is no room for another one", || Client::open(port, &token).is_ok());
    }

    #[test]
    fn a_connection_that_fails_does_not_end_the_others() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut hand = Hand::connect(listener.local_addr().unwrap().port());
        let (asks, _) = mpsc::channel();
        let shared = Shared { token: "key".into(), asks, open: Arc::default(), connections: Arc::default(), wake: Arc::new(|| {}) };
        accept([Err(io::ErrorKind::ConnectionAborted.into()), listener.accept().map(|(stream, _)| stream)].into_iter(), &shared);
        hand.write(br#"{"method": "auth", "params": {"token": "key"}}"#);
        assert_eq!(hand.answer()["ok"], json!(true));
    }

    #[test]
    fn the_key_may_take_its_time_but_without_one_nobody_is_served() {
        let dir = tempfile::tempdir().unwrap();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let slow = answer(Server::listen(dir.path(), wake.clone(), |_| true).unwrap(), 1);
        until("the key never came", || Client::connect(dir.path()).is_some_and(|mut c| c.call("echo", json!({})).is_ok()));
        slow.join().unwrap();

        let no_folder = dir.path().join("a file");
        std::fs::write(&no_folder, "").unwrap();
        assert!(Server::listen(&no_folder, wake.clone(), |_| false).is_err());
        let server = Server::listen(&no_folder, wake, |_| true).unwrap();
        assert_eq!(server.asks.recv_timeout(Duration::from_secs(20)).err(), Some(RecvTimeoutError::Disconnected));
    }
}
