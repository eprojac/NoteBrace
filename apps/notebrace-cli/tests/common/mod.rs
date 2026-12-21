//! The app's side of the control channel, for tests that have no app.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;

use notebrace_files::control_key;
use serde_json::{Value, json};

/// Listens as an app with the settings folder `home` does, and writes its key there.
pub fn listen(home: &Path) -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let token = control_key::new_token();
    control_key::write(&control_key::key_path(home, listener.local_addr().unwrap().port()), &token).unwrap();
    (listener, token)
}

/// Talks to one client until it leaves. Once the key was right, `answer` gets every request and gives the line
/// to send back; without one the connection ends there.
pub fn talk(stream: TcpStream, token: &str, mut answer: impl FnMut(&Value) -> Option<Vec<u8>>) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let mut to = stream;
    while let Some(Ok(line)) = lines.next() {
        let request: Value = serde_json::from_str(&line).unwrap();
        let reply = if request["method"] == "auth" {
            let right = request["params"]["token"] == token;
            Some(reply(&request, if right { Ok(json!({})) } else { Err("this is not the key") }))
        } else {
            answer(&request)
        };
        let Some(reply) = reply else { return };
        to.write_all(&reply).unwrap();
    }
}

/// The answer to `request` as the app writes it.
pub fn reply(request: &Value, result: Result<Value, &str>) -> Vec<u8> {
    let answer = match result {
        Ok(result) => json!({"id": request["id"], "ok": true, "result": result}),
        Err(error) => json!({"id": request["id"], "ok": false, "error": error}),
    };
    format!("{answer}\n").into_bytes()
}
