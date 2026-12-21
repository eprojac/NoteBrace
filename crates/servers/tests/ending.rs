//! The end of the program. It ends every server there is, so it has a test program of its own.

mod fake;

use std::sync::Arc;
use std::time::{Duration, Instant};

use fake::{Fake, until};
use notebrace_servers::{Installed, Own, Server, State, end_all};
use serde_json::{Value, json};

fn start(plan: &Value) -> (Fake, Server) {
    let fake = Fake::new("rust-analyzer", plan);
    let found = Installed::look(&[fake.bin()], &[], &Own::new());
    let server = Server::start(found.of("rust").unwrap(), None, Arc::new(|| {}));
    until("the start", || server.state() != State::Starting);
    (fake, server)
}

#[test]
fn nothing_is_left_behind() {
    let long = Duration::from_secs(60);
    let started = Instant::now();
    let (polite, _server) = start(&json!({}));
    let (deaf, let_go) = start(&json!({"stays": true}));
    // This one is ended by force a second after nobody needs it any more.
    let waited = Instant::now();
    drop(let_go);
    end_all(long);
    assert!(waited.elapsed() >= Duration::from_secs(1), "one that was let go a moment ago counts as well");
    until("the end", || !polite.runs() && !deaf.runs());

    // Here somebody still holds on to it, so nothing else would ever end it.
    let (deaf, _server) = start(&json!({"stays": true}));
    end_all(Duration::from_millis(50));
    until("the end by force", || !deaf.runs());
    end_all(long);
    assert!(started.elapsed() < long, "nobody is waited for longer than it lives");
}
