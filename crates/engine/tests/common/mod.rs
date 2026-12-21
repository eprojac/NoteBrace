//! An editor without a window. Text is written with its selections: `|` is a caret, `«…|»` and
//! `«|…»` a selection with the caret at its end or start.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use notebrace_engine::config::Platform;
use notebrace_engine::config::keys::Chord;
use notebrace_engine::text::{Sel, Selections};
use notebrace_engine::{DocKind, Request, Session, ViewId, syntax};
use serde_json::{Value, json};

pub struct Ed {
    pub s: Session,
}

/// A folder of its own for the settings of this test program.
pub fn home() -> PathBuf {
    static ONCE: Once = Once::new();
    let temporary = notebrace_engine::files::canonical(&std::env::temp_dir()).unwrap();
    let dir = temporary.join(format!("notebrace-test-{}", std::process::id()));
    ONCE.call_once(|| {
        // An earlier program may have had the same number, and left its settings here.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        notebrace_engine::files::dirs::set_root(dir.clone());
    });
    dir
}

/// A folder of its own with these files, gone again with the first value. Its name is the one the system
/// knows it by.
pub fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = notebrace_engine::files::canonical(dir.path()).unwrap();
    for (name, text) in files {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), text).unwrap();
    }
    (dir, root)
}

pub fn parse(marked: &str) -> (String, Selections) {
    let (mut text, mut sels, mut open, mut head) = (String::new(), Vec::new(), None, None);
    for c in marked.chars() {
        match c {
            '«' => open = Some(text.len()),
            '|' if open.is_some() => head = Some(text.len()),
            '|' => sels.push(Sel::caret(text.len())),
            '»' => {
                let (start, end) = (open.take().unwrap(), text.len());
                sels.push(if head.take() == Some(start) && end > start { Sel::new(end, start) } else { Sel::new(start, end) });
            }
            c => text.push(c),
        }
    }
    (text, Selections::from_vec(sels).unwrap_or_default())
}

pub fn mark(text: &str, sels: &Selections) -> String {
    let mut marks: Vec<(usize, u8, &str)> = Vec::new();
    for s in sels.iter() {
        if s.is_empty() {
            marks.push((s.head, 1, "|"));
        } else if s.head > s.anchor {
            marks.extend([(s.anchor, 2, "«"), (s.head, 0, "|»")]);
        } else {
            marks.extend([(s.head, 2, "«|"), (s.anchor, 0, "»")]);
        }
    }
    marks.sort_by_key(|m| (m.0, m.1));
    let mut out = text.to_owned();
    for (at, _, m) in marks.into_iter().rev() {
        out.insert_str(at, m);
    }
    out
}

impl Ed {
    pub fn empty() -> Self {
        home();
        let mut s = Session::new(Arc::new(|| {}));
        // The same keys on every machine the tests run on.
        s.prefs.platform = Platform::Mac;
        // No test starts a language server that happens to be installed.
        s.servers.look_in(Vec::new());
        s.prefs.keymap = notebrace_engine::config::keys::Keymap::new(vec![
            notebrace_engine::config::keys::defaults(notebrace_engine::config::keys::KeyScheme::Sublime, Platform::Mac).to_vec(),
        ]);
        Self { s }
    }

    pub fn new(marked: &str) -> Self {
        Self::with("plain", marked)
    }

    pub fn with(language: &str, marked: &str) -> Self {
        let mut ed = Self::empty();
        let (text, sels) = parse(marked);
        let lang = if language == "plain" { syntax::LangId::PLAIN } else { syntax::registry().by_name(language).expect("language") };
        let doc = ed.s.new_doc(DocKind::File, &text, lang);
        let view = ed.s.add_view(doc, 0);
        ed.s.activate(view);
        ed.s.set_sels(view, sels, None);
        ed.s.view_mut(view).unwrap().past.clear();
        ed
    }

    pub fn view(&self) -> ViewId {
        self.s.active_view().expect("a view")
    }

    pub fn set(&mut self, name: &str, value: Value) -> &mut Self {
        self.s.set_for_window(name, value);
        self
    }

    pub fn run(&mut self, id: &str, args: Value) -> &mut Self {
        if let Err(e) = self.s.run(id, &args) {
            panic!("{id} {args}: {e}");
        }
        self
    }

    pub fn cmd(&mut self, id: &str) -> &mut Self {
        self.run(id, json!({}))
    }

    /// Presses the keys of `keys`, separated by spaces.
    pub fn keys(&mut self, keys: &str) -> &mut Self {
        for k in keys.split(' ') {
            self.s.press(Chord::parse_for(k, Platform::Mac).unwrap());
        }
        self
    }

    pub fn type_(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            match c {
                '\n' => _ = self.keys("enter"),
                '\t' => _ = self.keys("tab"),
                c => self.s.type_text(&c.to_string()),
            }
        }
        self
    }

    /// Types with a pause after each key, long enough for the suggestions to open.
    pub fn type_slowly(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            self.type_(&c.to_string());
            if self.s.complete_at.take().is_some() {
                self.s.open_completion(false);
            }
        }
        self
    }

    pub fn text(&self) -> String {
        self.s.current().unwrap().1.buffer.text().to_string()
    }

    pub fn marked(&self) -> String {
        let (view, doc) = self.s.current().unwrap();
        mark(&doc.buffer.text(), &view.sels)
    }

    #[track_caller]
    pub fn is(&mut self, marked: &str) -> &mut Self {
        assert_eq!(self.marked(), marked);
        self
    }

    /// Lets background work finish: until `done` says so, at most ten seconds.
    #[track_caller]
    pub fn wait(&mut self, done: impl Fn(&Session) -> bool) -> &mut Self {
        let start = Instant::now();
        while !done(&self.s) {
            assert!(start.elapsed() < Duration::from_secs(10), "still waiting");
            self.s.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        self
    }

    /// What the commands asked of the window since the last time. Messages and news of other settings are
    /// left out.
    pub fn asked(&mut self) -> Vec<Request> {
        self.s.requests.drain(..).filter(|r| !matches!(r, Request::Message { .. } | Request::SettingsChanged)).collect()
    }

    /// Why `id` cannot run.
    #[track_caller]
    pub fn refused(&mut self, id: &str, args: Value) -> String {
        self.s.run(id, &args).expect_err(id).to_string()
    }

    /// The names of the open tabs, pane by pane.
    pub fn tabs(&self) -> Vec<String> {
        self.s.tabs().map(|v| self.s.doc_of(v).unwrap().title()).collect()
    }

    pub fn messages(&mut self) -> Vec<String> {
        let all = self.s.requests.drain(..);
        all.filter_map(|r| if let Request::Message { text, .. } = r { Some(text) } else { None }).collect()
    }
}
