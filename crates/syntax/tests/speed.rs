//! Speed, measured on demand: `cargo test -p notebrace-syntax --test speed -- --ignored --nocapture`.

use std::time::Instant;

use notebrace_syntax::{initial_state, lex_line, registry};

const RUST: &str = r##"
/// Adds the numbers of a list, and reports each `step`.
#[derive(Debug, Clone)]
pub struct Counter_@<'a, T: Clone> { name: &'a str, total: u64, items: Vec<Option<T>> }

impl<'a, T: Clone + Default> Counter_@<'a, T> {
    pub fn new(name: &'a str) -> Self { Self { name, total: 0x10_u64, items: Vec::with_capacity(16) } }

    // Loops over everything it has.
    pub(crate) fn step_@(&mut self, by: usize, text: &str) -> Result<usize, std::io::Error> {
        for (i, item) in self.items.iter().enumerate().filter(|(i, _)| i % 2 == 0) {
            match item {
                Some(value) if i > 3 => self.total += value.len() as u64 * 2,
                None => println!("nothing at {i}: {:?}\n", text.trim()),
                _ => return Err(std::io::Error::other(format!("bad {}", by))),
            }
        }
        let path = std::path::Path::new(r"C:\temp").join('x'.to_string());
        Ok(self.total as usize + path.as_os_str().len() / 1_000)
    }
}
"##;

const JAVASCRIPT: &str = r##"
import { useState, useEffect as effect } from "react";

/** Draws one row of the table. */
export class Row_@ extends Component {
  static defaults = { width: 100, height: 20.5, color: "#ff8800" };

  constructor(props, { theme = "dark", ...rest } = {}) {
    super(props);
    this.state = { items: [], open: false, count: 0x1f };
  }

  async render_@(list, done) {
    const total = list.filter((x) => x.id !== null && x.size / 2 > 3).reduce((a, b) => a + b.size, 0);
    for (const item of list) {
      if (/^[a-z]+\/\d*$/i.test(item.name)) continue;
      console.log(`item ${item.name} has ${total - item.size} left`, 'done\n');
    }
    // Nothing more to do here.
    return done ? await this.props.onFinish(total) : undefined;
  }
}
"##;

fn repeat(piece: &str, bytes: usize) -> String {
    let mut out = String::new();
    for i in 0.. {
        if out.len() >= bytes {
            break;
        }
        out.push_str(&piece.replace('@', &i.to_string()));
    }
    out
}

fn speed(key: &str, text: &str) -> f64 {
    let lang = registry().by_key(key).expect("a bundled language");
    let mut tokens = Vec::new();
    let mut best = f64::MAX;
    let mut count = 0;
    for _ in 0..5 {
        let started = Instant::now();
        let mut state = initial_state(lang);
        count = 0;
        for line in text.lines() {
            state = lex_line(&state, line, &mut tokens);
            count += tokens.len();
        }
        best = best.min(started.elapsed().as_secs_f64());
    }
    let rate = text.len() as f64 / best / 1e6;
    println!("{key}: {:.2} MB, {count} tokens, {:.1} ms, {rate:.1} MB/s", text.len() as f64 / 1e6, best * 1e3);
    rate
}

#[test]
#[ignore = "a measurement"]
fn speed_of_the_lexer_and_the_registry() {
    let started = Instant::now();
    let count = registry().languages().len();
    println!("registry: {count} languages in {:.2} ms", started.elapsed().as_secs_f64() * 1e3);
    for (key, piece) in [("rust", RUST), ("javascript", JAVASCRIPT), ("typescript", JAVASCRIPT)] {
        let started = Instant::now();
        initial_state(registry().by_key(key).expect("a bundled language"));
        println!("{key}: grammar read in {:.2} ms", started.elapsed().as_secs_f64() * 1e3);
        let started = Instant::now();
        speed_once(key, piece);
        println!("{key}: first {} bytes in {:.2} ms", piece.len(), started.elapsed().as_secs_f64() * 1e3);
        speed(key, &repeat(piece, 2_000_000));
    }
}

fn speed_once(key: &str, text: &str) {
    let mut state = initial_state(registry().by_key(key).expect("a bundled language"));
    let mut tokens = Vec::new();
    for line in text.lines() {
        state = lex_line(&state, line, &mut tokens);
    }
}
