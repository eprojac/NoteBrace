//! Keys of Vim in large texts answer at once: the slowest press of each kind is measured.

use std::time::{Duration, Instant};

use super::*;

/// How long the slowest of these presses took.
fn slowest(ed: &mut Ed, keys: &[&str]) -> Duration {
    keys.iter()
        .map(|keys| {
            let start = Instant::now();
            ed.vi(keys);
            start.elapsed()
        })
        .max()
        .unwrap_or_default()
}

/// How long one press of `key` took, held down `times` times.
fn held(ed: &mut Ed, key: &str, times: usize) -> Duration {
    let start = Instant::now();
    for _ in 0..times {
        ed.vi(key);
    }
    start.elapsed() / times as u32
}

/// Lines of code, each of them different.
fn code(lines: usize) -> String {
    (0..lines).map(|i| format!("    let value_{i} = compute({i}, \"name {i}\");\n")).collect()
}

/// A file opened as text. Above `large` bytes it is a large one, without colours and wrapped lines.
fn opened(text: &str, name: &str, large: usize) -> (tempfile::TempDir, Ed) {
    let (dir, root) = folder(&[(name, text)]);
    let mut ed = vim("|");
    ed.set("large_file_limit", json!(large)).run("file.open", json!({"path": root.join(name)}));
    assert_eq!(ed.s.current().unwrap().1.is_large(), text.len() > large);
    (dir, ed)
}

/// What a test may take where the code is built without optimisation, and what it may take otherwise.
fn limit(debug: u64, optimised: u64) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) { debug } else { optimised })
}

fn measured(sizes: [usize; 4], print: bool) -> Vec<(&'static str, Duration)> {
    let [lines, line, file, huge] = sizes;
    let mut took = Vec::new();
    // j held down, all the way through.
    let (_dir, mut ed) = opened(&code(lines), "a.rs", huge);
    took.push(("j", held(&mut ed, "j", lines - 1)));
    ed.is(&format!("{}|{}", code(lines - 1), code(lines).lines().last().unwrap().to_owned() + "\n"));
    took.push(("k", held(&mut ed, "k", 200)));
    // A word deleted in a very long line, again, and taken back.
    let (_dir, mut ed) = opened(&"word ".repeat(line / 5), "long.txt", huge);
    took.push(("dw . u $", slowest(&mut ed, &["dw", ".", ".", "u", "$", "0"])));
    assert_eq!(ed.text().len(), line - 10);
    // Replaced everywhere in a large file, and taken back.
    let (_dir, mut ed) = opened(&code(file / 50), "b.rs", huge);
    took.push((":%s", slowest(&mut ed, &[":%s/compute/work/g<cr>"])));
    assert!(ed.text().starts_with("    let value_0 = work(0, ") && !ed.text().contains("compute"));
    took.push(("u", slowest(&mut ed, &["u"])));
    assert!(!ed.text().contains("work("));
    // The same with the editor's own Replace All, to compare.
    ed.s.find.pattern = "compute".into();
    ed.s.find.replacement = "work".into();
    ed.s.find_changed(true);
    let start = Instant::now();
    ed.cmd("find.replaceAll");
    took.push(("replace all", start.elapsed()));
    assert!(!ed.text().contains("compute"));
    // To the end of a huge file and back.
    let (_dir, mut ed) = opened(&code(huge / 50), "huge.rs", huge / 2);
    took.push(("G gg", slowest(&mut ed, &["G", "gg", "G", "gg"])));
    assert!(ed.marked().starts_with("    |let value_0"));
    if print {
        println!("{took:?}");
    }
    took
}

#[test]
fn keys_answer_at_once_in_large_texts() {
    let limits =
        [("j", 10, 3), ("k", 10, 3), ("dw . u $", 300, 60), (":%s", 3000, 800), ("u", 1500, 400), ("replace all", 3000, 800), ("G gg", 100, 20)];
    let took = measured([5000, 2_000_000, 2_000_000, 8_000_000], false);
    for ((what, took), (named, debug, optimised)) in took.into_iter().zip(limits) {
        assert_eq!(what, named);
        assert!(took < limit(debug, optimised), "{what}: {took:?}");
    }
}

/// The sizes of the promise: `cargo test -p notebrace-engine --test vim -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn speed_in_large_texts() {
    measured([20_000, 10_000_000, 10_000_000, 300_000_000], true);
}
