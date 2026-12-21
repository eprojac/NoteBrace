//! Prints how a file is read: `cargo run -p notebrace-syntax --example tokens -- FILE [LANGUAGE]`.

use std::path::Path;
use std::time::Duration;

use notebrace_syntax::{Highlighter, registry, symbols};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(file) = args.next() else {
        eprintln!("usage: tokens FILE [LANGUAGE]");
        return;
    };
    let text = match std::fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => {
            eprintln!("{file}: {error}");
            return;
        }
    };
    let lines: Vec<&str> = text.lines().collect();
    let named = args.next().and_then(|name| registry().by_key(&name).or_else(|| registry().by_name(&name)));
    let lang = named.unwrap_or_else(|| registry().detect(Some(Path::new(&file)), lines.first().copied().unwrap_or("")));
    println!("{}", registry().get(lang).name);

    let mut highlighter = Highlighter::new(lang);
    highlighter.advance(&lines, lines.len(), Duration::MAX);
    for (number, line) in lines.iter().enumerate() {
        let parts: Vec<String> =
            highlighter.tokens(number).iter().map(|t| format!("{}<{}>", &line[t.start as usize..t.end as usize], t.scope.name())).collect();
        println!("{:>4}  {}", number + 1, parts.join(" "));
    }
    for symbol in symbols(lang, &lines) {
        println!("{:>4}  {}{} {}", symbol.line + 1, "  ".repeat(symbol.depth), symbol.kind.label(), symbol.name);
    }
}
