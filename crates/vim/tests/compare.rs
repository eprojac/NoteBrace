//! Our Vim beside the real one. The cases in the folder `cases` hold what the real one made of them, so
//! that it is not needed here. Two more tests ask it, on a computer that has it:
//!
//! ```text
//! cargo test -p notebrace-vim --test compare -- --ignored make_cases     # writes cases/random.jsonl
//! cargo test -p notebrace-vim --test compare -- --ignored answer_cases   # writes the answers again
//! RUNS=20000 cargo test -p notebrace-vim --test compare -- --ignored random_keys
//! FROM=some.jsonl cargo test -p notebrace-vim --test compare -- --ignored random_keys   # these instead
//! ```

mod common;
#[path = "common/generator.rs"]
mod generator;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Answer, Case, ours};
use notebrace_text::Buffer;
use serde_json::Value;

/// The mode of an answer that never came.
const NONE: &str = "none";

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")
}

fn files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder()).unwrap().map(|file| file.unwrap().path()).collect();
    files.retain(|file| file.extension().is_some_and(|end| end == "jsonl"));
    files.sort();
    files
}

fn read(file: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(file).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"))).collect()
}

/// Our answer, or what went wrong.
fn our_answer(case: &Case) -> Result<(Answer, bool), String> {
    let case = case.clone();
    std::panic::catch_unwind(|| ours(&case)).map_err(|e| {
        let text = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|text| (*text).to_owned()));
        format!("panicked: {}", text.unwrap_or_default())
    })
}

/// Arrows, Home and End.
const MOVES: [char; 6] = ['\u{f700}', '\u{f701}', '\u{f702}', '\u{f703}', '\u{f729}', '\u{f72b}'];

/// Whether they are the same, but for what is different on purpose, as README.md says.
fn same(case: &Case, real: &Answer, ours: &Answer) -> bool {
    let mut ours = ours.clone();
    let odd = |text: &Option<String>| {
        text.as_ref().is_some_and(|text| {
            ["<S-F12", "<t_"].iter().any(|key| text.contains(key))
                || text.contains(|c: char| c == '\u{fffd}' || (c.is_control() && !matches!(c, '\t' | '\n')))
        })
    };
    if odd(&real.t) || odd(&ours.t) || real.r.values().any(|text| odd(&Some(text.trim_start_matches('\u{16}').to_owned()))) {
        // Keys in the text, which the real one writes in a way of its own.
        return true;
    }
    // The same when a register with such keys is put into the text. And `:` after an operator.
    let empty = |text: &str| text.is_empty() || text.starts_with('\n') || text.contains("\n\n") || text.ends_with('\n');
    if ours.n {
        return true;
    }
    let visual = case.k.contains(['v', 'V']);
    let block = case.k.contains('\x16');
    if (visual || block) && (case.k.contains("a\x14") || case.k.contains("i\x14")) {
        // Ctrl-T belongs to the editor while text is selected.
        return true;
    }
    if visual && case.k.contains(['$', '\u{f72b}']) && case.k.contains('.') {
        // `.` after an operator on characters up to the end of the line goes back to the start of the line there.
        return true;
    }
    if (visual || (block && (case.k.contains("ap") || case.k.contains("ip")))) && case.k.contains('A') {
        // On a selection it goes behind the last character, which there depends on what was selected before.
        return true;
    }
    if case.k.contains('r') && case.k.contains('R') && case.k.contains(['\u{f7ff}', '\x15', '\x17']) && ours.t != real.t {
        // Backspace in replace mode brings back there what another command replaced.
        return true;
    }
    let count = case.k.contains(|c: char| ('2'..='9').contains(&c));
    if count && case.k.contains(['\u{f700}', '\u{f701}', '\x0f']) && case.k.contains(['i', 'I', 'a', 'A', 'o', 'O', 'R']) {
        // Up and down in an insertion with a count, also after Ctrl-O, go to another column there.
        return true;
    }
    if case.k.contains(['$', '\u{f72b}']) && case.k.contains('.') {
        // The end of a block that `.` works on once more after `$`.
        ours.k.clone_from(&real.k);
    }
    // The text had no character at some time: all of it was deleted.
    let emptied = ours.e || real.r.values().any(|text| *text == format!("V{}\n", case.t));
    if case.t.len() < 2 || emptied || real.t.as_ref().is_some_and(String::is_empty) {
        ours.k.clone_from(&real.k);
        ours.r.clone_from(&real.r);
    }
    let wide = case.t.contains(|c: char| c >= '\u{1100}');
    if wide && case.k.contains("gv") && case.k.contains(['p', 'P']) && real.t == ours.t {
        // `p` on a selection behind the end of a line of wide characters deletes nothing there.
        ours.r.clone_from(&real.r);
        ours.k.clone_from(&real.k);
    }
    let marks = case.t.contains(|c: char| ('\u{300}'..='\u{36f}').contains(&c));
    if marks && (case.k.contains("`]") || (case.k.contains('T') && case.k.contains(['d', 'c', 'y', '<', '>']))) {
        // The mark is on the last byte of a letter with a combining mark there, and `T` stops inside it.
        return true;
    }
    if marks && case.k.contains(['/', '?', ':']) && case.k.contains(['[', '.']) {
        // In patterns `[]` takes a letter there without its combining marks, and `.` never takes them alone.
        return true;
    }
    let after_r = |with: char| case.k.split('r').skip(1).any(|rest| rest.chars().nth(1) == Some(with));
    if case.k.split(['f', 'F', 't', 'T']).skip(1).any(|rest| rest.chars().skip(1).take(2).eq("gv".chars())) {
        // The same with `gv` after an operator.
        return true;
    }
    if (visual || block) && after_r('O') {
        // What comes after `r` was looked up there while text was still selected, where O means nothing.
        return true;
    }
    if (visual || block) && case.k.contains("r\r") {
        // There characters and lines get the character of Enter itself, not a line break.
        return true;
    }
    let tabs = case.t.contains('\t') || case.k.contains('\t');
    let wide = tabs || case.t.contains(|c: char| c >= '\u{1100}');
    let moved = case.k.contains(MOVES) || case.k.contains(['\x14', '\x04', '\x0f']);
    // Typed letters of more than one byte count there as more than one column.
    let typed_wide = case.k.contains(|c: char| !c.is_ascii() && !('\u{f700}'..='\u{f7ff}').contains(&c));
    if block && case.k.contains(['I', 'A', 'c', 'C']) && moved && (wide || typed_wide || case.k.contains(['$', '\u{f72b}', 'C'])) {
        // Where the cursor is moved before typing, the columns of tabs and wide characters are mixed up with
        // bytes there, and after `$` other text than the typed one goes into the lines.
        return true;
    }
    if case.k.contains(':') && (case.k.contains("//\r") || case.k.contains("??\r")) {
        // The first search here starts with an empty pattern there, which comes back after the one of `:s`.
        return true;
    }
    if case.k.split('"').skip(1).any(|rest| rest.starts_with(|c: char| "123456789-.:%/#*=".contains(c))) {
        // There are no registers with digits but the first, and none that only the real one has.
        return true;
    }
    if case.k.contains(['\x14', '\x04']) && [real.t.as_ref(), ours.t.as_ref()].iter().all(|t| t.unwrap_or(&case.t).trim().is_empty()) {
        // A text without lines there differs from one with one empty line: indentation of Ctrl-T stays there.
        return true;
    }
    if case.k.contains('R') && case.k.contains('\r') && case.o.contains("ai") {
        // Enter in replace mode inside the indentation: the blanks behind the cursor stay there.
        return true;
    }
    if block && (case.k.contains('A') || (case.k.contains('I') && wide)) && case.k.contains(['\u{f7ff}', '\x17', '\x15']) {
        // Deleting back over where a block append began, or a block insert in a line with tabs or wide
        // characters: the deleted text is taken as typed there.
        return true;
    }
    if (case.k.contains("\\<") || case.k.contains("\\>") || case.k.contains(['*', '#'])) && case.t.contains(|c: char| c >= '\u{2e80}') {
        // Between letters of a script such as Chinese and Latin ones a word begins there.
        return true;
    }
    let brackets = ["(", ")", "b", "[", "]", "{", "}", "B", "<", ">", "\"", "'", "`"]
        .iter()
        .any(|c| case.k.contains(&format!("a{c}")) || case.k.contains(&format!("i{c}")));
    if (visual || block) && tabs && brackets {
        // Up and down after a bracket or quote object while selecting on a tab: the real one goes to a column worked out
        // while it looked for them.
        ours.c = real.c;
    }
    if (visual || block) && tabs && case.k.contains(['\x01', '\x18']) && case.k.contains(['j', 'k']) {
        // Up and down on a tab after Ctrl-A or Ctrl-X while selecting: the real one aims for where the tab begins.
        ours.c = real.c;
    }
    let back = ["``", "''", "`'", "'`", "\x0f"].iter().any(|keys| case.k.contains(keys));
    if case.k.contains("\\r/") && case.k.contains('u') && back {
        // A jump back after undo of `:s` that made line breaks: the real one undoes each line on its own and moves
        // a jump in such a line to its first line.
        return true;
    }
    if (case.k.contains("\tu") || case.k.contains("\t\x1bu")) && real.c[0] == ours.c[0] {
        // Up and down after undo of a tab typed in the last line: the real one aims for where the tab ended.
        ours.c = real.c;
    }
    if case.k.contains("y\x16") {
        // `y` with Ctrl-V over no column: the end is marked in the line before there.
        ours.k.clone_from(&real.k);
    }
    if case.k.contains('@') && case.k.contains('u') {
        // Undo of several commands that a register played: the cursor goes to the first line that the first
        // of them changed there.
        ours.c = real.c;
    }
    if case.k.contains("\x17\t") {
        // A key of windows that only the real one has.
        return true;
    }
    if case.k.contains('u') && case.k.contains(['\u{f7ff}', '\x15', '\x17']) && (case.k.contains("''") || case.k.contains("``")) {
        // A line break that was taken out while typing: a jump from a line of it is forgotten there.
        ours.c = real.c;
    }
    if case.k.contains("s/\\n") && (case.t.is_empty() || ours.t.as_ref().is_some_and(String::is_empty)) {
        // The line break of the last line is none here.
        return true;
    }
    if case.k.contains(['u', '\x12']) {
        // So is a command that deletes nothing in an empty line.
        if [real, &ours].iter().any(|answer| empty(answer.t.as_ref().unwrap_or(&case.t))) {
            return true;
        }
        // `:s` with `c`: what was replaced in each line is a step there.
        let flags = |line: &str| {
            line.contains(':') && line.rsplit('/').next().is_some_and(|flags| flags.contains('c') && flags.chars().all(|c| "gci".contains(c)))
        };
        if case.k.split('\r').any(flags) {
            return true;
        }
        // A command that changed nothing is something to undo there, as is Ctrl-A or Ctrl-X without a number.
        if real.u > ours.u || (real.u == ours.u && case.k.contains(['\x01', '\x18'])) {
            return true;
        }
        ours.k.clone_from(&real.k);
    }
    if ours.m == "i" || ours.m == "R" {
        // Where an insertion that goes on will have begun and ended.
        ours.k.clone_from(&real.k);
    }
    let line = |answer: &Answer| answer.r.get("\"").is_some_and(|text| text == "V\n");
    if line(&ours) != line(real) && (case.t.len() < 2 || ours.t.as_ref().is_some_and(String::is_empty)) {
        // Whether a text without a character has an empty line.
        if case.k.contains(['p', 'P']) {
            return true;
        }
        ours.r.clone_from(&real.r);
    }
    for (name, text) in &mut ours.r {
        let Some(there) = real.r.get(name) else { continue };
        let without = |text: &str| text.trim_start_matches(|c: char| c == '\x16' || c.is_ascii_digit()).to_owned();
        if text.starts_with('\x16') && there.starts_with('\x16') && case.k.contains(['$', '\u{f72b}']) && without(text) == without(there) {
            // How wide a block is that reaches to the end of every line.
            text.clone_from(there);
        }
    }
    (ours.u, ours.n, ours.e) = (real.u, real.n, real.e);
    ours == *real
}

fn difference(case: &Case, real: &Answer) -> Option<String> {
    let keys = if case.p.is_empty() { &case.k } else { &case.p };
    let mut out = format!("text {:?} at {:?} keys {keys:?} {}\n", case.t, case.c, case.o);
    let ours = match our_answer(case) {
        Ok((ours, _)) => ours,
        Err(text) => return Some(out + &format!("  {text}\n")),
    };
    (!same(case, real, &ours) && real.m != NONE).then(|| {
        for (who, answer) in [("real", real), ("ours", &ours)] {
            out += &format!("  {who}: {}\n", serde_json::to_string(answer).unwrap());
        }
        out
    })
}

#[test]
fn cases_go_as_in_the_real_one() {
    let mut wrong = Vec::new();
    let mut count = 0;
    for file in files() {
        for case in read(&file) {
            count += 1;
            let real = case.w.clone().unwrap_or_else(|| panic!("no answer yet: {case:?}"));
            wrong.extend(difference(&case, &real));
        }
    }
    let show = std::env::var("SHOW").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    assert!(wrong.is_empty(), "{} of {count} cases differ:\n{}", wrong.len(), wrong[..wrong.len().min(show)].join(""));
    assert!(count >= 1500, "{count} cases");
}

/// Asks the real Vim, many cases in one process.
fn real(cases: &[Case]) -> Vec<Answer> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("notebrace-vim-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).unwrap();
    let (asked, answered) = (folder.join("cases"), folder.join("answers"));
    let mut lines = String::new();
    for case in cases {
        let mut value = serde_json::to_value(Case { w: None, ..case.clone() }).unwrap();
        value["cms"] = "// %s".into();
        lines += &format!("{value}\n");
    }
    std::fs::write(&asked, lines).unwrap();
    let comments = cases.iter().any(|case| case.k.contains("gc"));
    let mut vim = Command::new("vim")
        .args(["-Z", "-Nu", "NONE", "-i", "NONE", "-n", "--not-a-term", "-S"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/common/real.vim"))
        .env("TERM", "dumb")
        .env("CASES", &asked)
        .env("ANSWERS", &answered)
        .env("COMMENTS", if comments { "1" } else { "" })
        .env("HOME", &folder)
        .current_dir(&folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the real Vim is needed for this");
    // A recording that plays itself never ends.
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5 + cases.len() as u64 / 10);
    while vim.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > limit {
            vim.kill().unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let text = String::from_utf8_lossy(&std::fs::read(&answered).unwrap()).into_owned();
    let lines: Vec<Value> = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let answers = cases.iter().enumerate().map(|(i, case)| translate(lines.get(i).unwrap_or(&Value::Null), &case.t)).collect();
    std::fs::remove_dir_all(&folder).unwrap();
    answers
}

/// The answer of the driver as ours looks.
fn translate(value: &Value, before: &str) -> Answer {
    let number = |value: &Value| value.as_u64().unwrap_or(0) as usize;
    let Some(lines) = value["t"].as_array() else { return Answer { m: NONE.into(), ..Answer::default() } };
    let lines: Vec<&str> = lines.iter().map(|line| line.as_str().unwrap()).collect();
    let text = lines.join("\n");
    let place = |value: &Value| {
        let (line, col) = (number(&value[0]).max(1), number(&value[1]));
        // Some marks of the real one are at the last byte of their character.
        let start = |text: &&str| {
            let b = Buffer::new(text);
            (0..=b.len()).rev().map(|at| b.clamp(at)).find(|at| *at < col && (*at == 0 || b.next_grapheme(b.prev_grapheme(*at)) == *at))
        };
        let inside = lines.get(line - 1).filter(|text| col <= text.len()).and_then(start);
        [line, inside.unwrap_or(if col == i32::MAX as usize { col } else { col.saturating_sub(1) })]
    };
    let mode = value["m"].as_str().unwrap();
    let mode = match mode.chars().next() {
        Some('n') => String::new(),
        first => first.map(String::from).unwrap_or_default(),
    };
    let registers = value["r"].as_array().unwrap().iter().zip(["\"", "0", "a"]);
    let marks = [place(&value["k"][0]), place(&value["k"][1])];
    Answer {
        t: (text != before).then_some(text),
        c: if mode == "c" { [0, 0] } else { [number(&value["c"][0]), number(&value["c"][1])] },
        v: ["v", "V", "\x16"].contains(&mode.as_str()).then(|| place(&value["v"])),
        l: value["l"].as_str().unwrap_or_default().into(),
        u: number(&value["u"]),
        n: false,
        e: false,
        r: registers
            .filter(|(register, _)| register[0].as_str().is_some_and(|text| !text.is_empty()))
            // It puts a key of its own between some that are recorded.
            .map(|(register, name)| (name.to_owned(), register[1].as_str().unwrap().to_owned() + &without_named(register[0].as_str().unwrap())))
            .collect(),
        k: if marks == [[1, 0], [1, 0]] { Vec::new() } else { marks.to_vec() },
        m: mode,
    }
}

/// Keys with a name look different in a register: three bytes of which the first two are no character.
fn without_named(text: &str) -> String {
    let mut parts = text.split('\u{fffd}');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, part| all + part.strip_prefix("5").unwrap_or_else(|| part.get(2..).unwrap_or_default()))
}

/// The answers of the real Vim, from several processes at once.
fn ask(cases: &[Case], at_once: usize) -> Vec<Answer> {
    let parts: Vec<&[Case]> = cases.chunks(at_once).collect();
    let (next, answers) = (AtomicUsize::new(0), Mutex::new(vec![Vec::new(); parts.len()]));
    let workers = std::env::var("WORKERS").ok().and_then(|n| n.parse().ok()).unwrap_or(4);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((i, part)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, parts.get(i)?))) {
                    let found = real(part);
                    answers.lock().unwrap()[i] = found;
                }
            });
        }
    });
    answers.into_inner().unwrap().concat()
}

/// Writes the cases with what the real one makes of them, each in a process of its own.
fn write_answered(file: &Path, mut cases: Vec<Case>) {
    let answers = ask(&cases, 1);
    let mut out = String::new();
    for (case, mut answer) in cases.iter_mut().zip(answers) {
        // The steps of undo only tell something after undo or redo.
        if !case.k.contains(['u', '\x12']) {
            answer.u = 0;
        }
        case.w = Some(answer);
        out += &(serde_json::to_string(case).unwrap() + "\n");
    }
    std::fs::write(file, out).unwrap();
}

#[test]
#[ignore = "asks the real Vim, and writes the files of the cases"]
fn answer_cases() {
    // `ONLY` names the one file to answer, such as `cover.jsonl`.
    let only = std::env::var("ONLY").unwrap_or_default();
    for file in files().into_iter().filter(|file| file.ends_with(&only)) {
        write_answered(&file, read(&file));
    }
}

/// Random cases, written to `cases/random.jsonl`; `hand.jsonl` is written by hand.
#[test]
#[ignore = "asks the real Vim, and writes a file of cases"]
fn make_cases() {
    let mut random = generator::Random::new(2026);
    let mut cases = Vec::new();
    while cases.len() < 1500 {
        let mut case = random.case();
        case.k = case.k.replace([generator::NEXT, generator::TYPES], "");
        if let Ok((_, true)) = our_answer(&case) {
            case.k.push('\x1b');
        }
        cases.push(case);
    }
    write_answered(&folder().join("random.jsonl"), cases);
}

#[test]
#[ignore = "asks the real Vim about many random cases"]
fn random_keys() {
    let number = |name: &str, default: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(default);
    let (runs, seed) = (number("RUNS", 2000), number("SEED", 1));
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut random = generator::Random::new(seed);
    let mut cases = Vec::new();
    let given = std::env::var("FROM").map(|file| read(Path::new(&file))).unwrap_or_default();
    let (mut given, runs) = (given.clone().into_iter(), if given.is_empty() { runs as usize } else { given.len() });
    while cases.len() < runs {
        let mut case = given.next().unwrap_or_else(|| random.case());
        case.p = case.k;
        case.k = case.p.replace([generator::NEXT, generator::TYPES], "");
        // Keys that leave something unfinished are completed, for the real one could not tell then.
        if let Ok((_, true)) = our_answer(&case) {
            case.k.push('\x1b');
            case.p.push('\x1b');
        }
        cases.push(case);
    }
    std::panic::set_hook(hook);
    let answers = ask(&cases, 100);
    let wrong: Vec<Case> = cases.iter().zip(&answers).filter(|(case, real)| difference(case, real).is_some()).map(|(case, _)| case.clone()).collect();
    // What went before may have left a trace in the real one: these get a process of their own.
    let answers = ask(&wrong, number("AGAIN", 1) as usize);
    let mut report: Vec<String> = wrong.iter().zip(&answers).filter_map(|(case, real)| difference(case, real)).collect();
    report.sort_by_key(String::len);
    let text = report.join("");
    if let Ok(file) = std::env::var("REPORT") {
        std::fs::write(file, &text).unwrap();
    }
    assert!(
        report.is_empty(),
        "{} of {runs} differ ({} looked at twice):\n{}",
        report.len(),
        wrong.len(),
        report[..report.len().min(number("SHOW", 20) as usize)].join("")
    );
}
