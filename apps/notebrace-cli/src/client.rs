//! The asking side of the control channel. One JSON object per line, over TCP to this computer;
//! the first one proves with the key file that both sides belong to the same user.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use notebrace_files::control_key;
use serde_json::{Value, json};

/// How long a local connection may take.
const CONNECT: Duration = Duration::from_secs(2);
/// What a call says when the app ended the connection instead of answering.
const CLOSED: &str = "NoteBrace closed the connection";

pub struct Client {
    reader: BufReader<TcpStream>,
    next: u64,
    gone: bool,
}

/// The key files in the settings folder with the port each one is for, newest first.
pub fn keys(settings: &Path) -> Vec<(PathBuf, u16)> {
    let Ok(entries) = std::fs::read_dir(settings) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let port = e.file_name().to_str()?.strip_prefix("control-key.local-")?.parse().ok()?;
            let written = e.metadata().and_then(|m| m.modified()).ok();
            Some((written, e.path(), port))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, path, port)| (path, port)).collect()
}

impl Client {
    /// Connects to the app that runs with this settings folder. `None` when none answers.
    pub fn connect(settings: &Path) -> Option<Client> {
        keys(settings).into_iter().find_map(|(path, port)| Client::open(port, &control_key::read(&path).ok()?).ok())
    }

    /// Connects to `port` and shows the key.
    pub fn open(port: u16, token: &str) -> Result<Client, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&address, CONNECT).map_err(|e| e.to_string())?;
        let _ = stream.set_nodelay(true);
        let mut client = Client { reader: BufReader::new(stream), next: 1, gone: false };
        let _ = client.reader.get_ref().set_read_timeout(Some(CONNECT));
        client.call("auth", json!({"token": token}))?;
        client.reader.get_ref().set_read_timeout(None).map_err(|e| e.to_string())?;
        Ok(client)
    }

    /// Whether the last call failed because the app is not there any more.
    pub fn is_gone(&self) -> bool {
        self.gone
    }

    /// Asks, and waits as long as the answer takes.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let mut line = json!({"id": id, "method": method, "params": params}).to_string();
        line.push('\n');
        self.gone = true;
        self.reader.get_mut().write_all(line.as_bytes()).map_err(gone)?;
        loop {
            let mut answer = String::new();
            if self.reader.read_line(&mut answer).map_err(gone)? == 0 {
                return Err(CLOSED.into());
            }
            self.gone = false;
            let mut answer: Value = serde_json::from_str(&answer).map_err(|e| format!("the answer makes no sense: {e}"))?;
            let own = answer.get("id").and_then(Value::as_u64);
            if own.is_some_and(|own| own != id) {
                continue;
            }
            return match answer.get("ok").and_then(Value::as_bool) {
                Some(true) => Ok(answer.get_mut("result").map(Value::take).unwrap_or_default()),
                _ => Err(answer.get("error").and_then(Value::as_str).unwrap_or("it did not work").to_owned()),
            };
        }
    }
}

/// What a failed read or write says. Where other systems see the end of the stream when the app closes its
/// end, Windows often reports the connection as reset or aborted: the same for whoever asked.
fn gone(e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => CLOSED.into(),
        _ => format!("the connection to NoteBrace broke: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_files_are_found_by_name_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        for (name, age) in [("control-key.local-4001", 60), ("control-key.local-4002", 1), ("control-key.local-x", 0), ("settings.json", 0)] {
            let file = std::fs::File::create(dir.path().join(name)).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        let ports: Vec<u16> = keys(dir.path()).into_iter().map(|k| k.1).collect();
        assert_eq!(ports, [4002, 4001]);
        assert!(keys(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn a_connection_that_windows_resets_was_closed_by_the_app() {
        for kind in [io::ErrorKind::ConnectionReset, io::ErrorKind::ConnectionAborted] {
            assert_eq!(gone(io::Error::from(kind)), CLOSED);
        }
        assert!(gone(io::Error::from(io::ErrorKind::InvalidData)).starts_with("the connection to NoteBrace broke: "));
    }

    #[test]
    fn nobody_at_the_port_of_an_old_key_is_no_app() {
        let dir = tempfile::tempdir().unwrap();
        // A port that was free a moment ago.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        control_key::write(&control_key::key_path(dir.path(), port), "key").unwrap();
        assert!(Client::connect(dir.path()).is_none());
    }
}
