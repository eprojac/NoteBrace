//! Differences between two texts, line by line.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

/// After this time the rest of the texts is reported as one change. Two ways may be tried.
const TIME_LIMIT: Duration = Duration::from_millis(200);
/// Unchanged lines shown around a change.
const CONTEXT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HunkKind {
    Added,
    Modified,
    Deleted,
}

/// One change. Lines count from 0.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hunk {
    pub kind: HunkKind,
    /// Lines of the new text. Empty for deleted lines, at the line they stood above.
    pub new: Range<usize>,
    /// Lines of the old text. Empty for added lines.
    pub old: Range<usize>,
}

/// What changed from `old` to `new`, in order. A different line ending (`\r\n`) is no change.
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    changes(&split(old), &split(new), |line| match line.strip_suffix("\r\n") {
        Some(line) => (line, true),
        None => (line.strip_suffix('\n').unwrap_or(line), line.ends_with('\n')),
    })
}

/// The same as a patch in the unified format, with three lines around every change. Empty when the
/// texts are equal.
pub fn unified(old: &str, new: &str, old_name: &str, new_name: &str) -> String {
    let (old, new) = (split(old), split(new));
    let hunks = changes(&old, &new, |line| line);
    if hunks.is_empty() {
        return String::new();
    }
    let mut out = format!("--- {old_name}\n+++ {new_name}\n");
    let line = |out: &mut String, sign: char, line: Option<&&str>| {
        let Some(line) = line else { return };
        out.push(sign);
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    };
    let mut rest = hunks.as_slice();
    while let Some(first) = rest.first() {
        // Changes whose surroundings touch go into one group.
        let count = 1 + rest.windows(2).take_while(|pair| matches!(pair, [a, b] if b.old.start - a.old.end <= 2 * CONTEXT)).count();
        let (group, after) = rest.split_at_checked(count).unwrap_or((rest, &[]));
        rest = after;
        let Some(last) = group.last() else { break };
        let before = first.old.start.min(CONTEXT);
        let behind = (old.len() - last.old.end).min(CONTEXT);
        let old_range = first.old.start - before..last.old.end + behind;
        let new_range = first.new.start - before..last.new.end + behind;
        out.push_str(&format!("@@ -{} +{} @@\n", header(&old_range), header(&new_range)));
        let mut at = old_range.start;
        for hunk in group {
            (at..hunk.old.start).for_each(|i| line(&mut out, ' ', old.get(i)));
            hunk.old.clone().for_each(|i| line(&mut out, '-', old.get(i)));
            hunk.new.clone().for_each(|i| line(&mut out, '+', new.get(i)));
            at = hunk.old.end;
        }
        (at..old_range.end).for_each(|i| line(&mut out, ' ', old.get(i)));
    }
    out
}

fn header(range: &Range<usize>) -> String {
    match range.len() {
        // An empty range is named by the line before it.
        0 => format!("{},0", range.start),
        1 => format!("{}", range.start + 1),
        count => format!("{},{count}", range.start + 1),
    }
}

/// Lines with their line breaks.
fn split(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn changes<'a, K: std::hash::Hash + Eq>(old_text: &[&'a str], new_text: &[&'a str], key: impl Fn(&'a str) -> K) -> Vec<Hunk> {
    // Equal lines get equal numbers, which makes every comparison cheap.
    let mut numbers: HashMap<K, u32> = HashMap::with_capacity(old_text.len());
    let mut number = |line: &&'a str| {
        let next = numbers.len() as u32;
        *numbers.entry(key(line)).or_insert(next)
    };
    let old: Vec<u32> = old_text.iter().map(&mut number).collect();
    let new: Vec<u32> = new_text.iter().map(&mut number).collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old.iter().rev().zip(new.iter().rev()).take(old.len().min(new.len()) - start).take_while(|(a, b)| a == b).count();
    // A line that the other text does not have can never be part of the common ones.
    let count = numbers.len();
    let seen = |lines: &[u32], range: &Range<usize>| {
        let mut seen = vec![false; count];
        for line in lines.get(range.clone()).unwrap_or_default() {
            let Some(seen) = seen.get_mut(*line as usize) else { continue };
            *seen = true;
        }
        seen
    };
    let (old_middle, new_middle) = (start..old.len() - end, start..new.len() - end);
    let (in_old, in_new) = (seen(&old, &old_middle), seen(&new, &new_middle));
    let shared = |lines: &[u32], range: Range<usize>, other: &[bool]| -> (Vec<usize>, Vec<u32>) {
        let kept = lines.iter().copied().enumerate().skip(range.start).take(range.len());
        kept.filter(|(_, line)| other.get(*line as usize) == Some(&true)).unzip()
    };
    let (old_at, old_shared) = shared(&old, old_middle, &in_new);
    let (new_at, new_shared) = shared(&new, new_middle, &in_old);
    let operations = compare(&old_shared, &new_shared);

    // What lies between two common lines is a change.
    let mut hunks = Vec::new();
    let (mut old_done, mut new_done) = (start, start);
    let mut common = |old_line: usize, new_line: usize| {
        if old_line > old_done || new_line > new_done {
            hunks.push(Hunk { kind: kind(old_line - old_done, new_line - new_done), new: new_done..new_line, old: old_done..old_line });
        }
        (old_done, new_done) = (old_line + 1, new_line + 1);
    };
    for operation in operations {
        if let DiffOp::Equal { old_index, new_index, len } = operation {
            for (old_line, new_line) in old_at.iter().skip(old_index).zip(new_at.iter().skip(new_index)).take(len) {
                common(*old_line, *new_line);
            }
        }
    }
    common(old.len() - end, new.len() - end);
    slide(&mut hunks, &old, &new, old_text, new_text);
    hunks
}

/// The common lines of two texts. Going by the lines that are there only once gives the changes people
/// expect, as long as most of them stayed in order. One such line that moved can make everything
/// between its two places look changed; then the shortest list of changes is better.
fn compare(old: &[u32], new: &[u32]) -> Vec<DiffOp> {
    let run = |algorithm| capture_diff_slices_deadline(algorithm, old, new, Some(Instant::now() + TIME_LIMIT));
    let changed = |operations: &[DiffOp]| {
        let common: usize = operations.iter().map(|operation| if let DiffOp::Equal { len, .. } = operation { *len } else { 0 }).sum();
        old.len() + new.len() - 2 * common
    };
    let expected = run(Algorithm::Patience);
    let count = changed(&expected);
    // Lines that the other text does not have more of can not be common: no way is better than this.
    if count <= old.len().abs_diff(new.len()) + 4 {
        return expected;
    }
    let shortest = run(Algorithm::Myers);
    if count > changed(&shortest) * 5 / 4 + 4 { shortest } else { expected }
}

fn kind(old: usize, new: usize) -> HunkKind {
    match (old, new) {
        (0, _) => HunkKind::Added,
        (_, 0) => HunkKind::Deleted,
        _ => HunkKind::Modified,
    }
}

/// An added function between two others can be read as "the function" or as "its body and the line
/// above it": both give the same text. Moves every added or deleted block, as far as that changes
/// nothing, to where it reads best: after a blank line, starting with the line indented least, and
/// as far down as possible.
fn slide(hunks: &mut [Hunk], old: &[u32], new: &[u32], old_text: &[&str], new_text: &[&str]) {
    let mut below: Option<Hunk> = None;
    for index in (0..hunks.len()).rev() {
        let above = index.checked_sub(1).and_then(|i| hunks.get(i)).cloned();
        let Some(hunk) = hunks.get_mut(index) else { break };
        let side = |hunk: &Hunk| if hunk.kind == HunkKind::Deleted { hunk.old.clone() } else { hunk.new.clone() };
        let own_side = |other: &Hunk| if hunk.kind == HunkKind::Deleted { other.old.clone() } else { other.new.clone() };
        let (lines, text) = if hunk.kind == HunkKind::Deleted { (old, old_text) } else { (new, new_text) };
        if hunk.kind != HunkKind::Modified {
            let block = side(hunk);
            // One common line has to stay between two changes.
            let up_room = above.as_ref().map_or(block.start, |other| (block.start - own_side(other).end).saturating_sub(1));
            let down_room = below.as_ref().map_or(lines.len() - block.end, |other| (own_side(other).start - block.end).saturating_sub(1));
            let up = (1..=up_room).take_while(|i| lines.get(block.start - i) == lines.get(block.end - i)).count();
            let down = (0..down_room).take_while(|i| lines.get(block.start + i) == lines.get(block.end + i)).count();
            let cost = |start: usize| {
                let blank = |at: usize| text.get(at).is_none_or(|line| line.trim().is_empty());
                let indent = text.get(start).map_or(0, |line| crate::util::leading_space(line).len());
                (start > 0 && !blank(start - 1), blank(start), indent)
            };
            let lowest = block.start + down;
            let best = (block.start - up..=lowest).rev().min_by_key(|start| cost(*start)).unwrap_or(lowest);
            for range in [&mut hunk.old, &mut hunk.new] {
                let start = range.start + best - block.start;
                *range = start..start + range.len();
            }
        }
        below = Some(hunk.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(old: &str, new: &str) -> Vec<(HunkKind, Range<usize>, Range<usize>)> {
        hunks(old, new).into_iter().map(|h| (h.kind, h.new, h.old)).collect()
    }

    use HunkKind::{Added, Deleted, Modified};

    #[test]
    fn equal_texts_have_no_changes() {
        for text in ["", "a", "a\nb\n", "日本\n"] {
            assert!(hunks(text, text).is_empty());
            assert_eq!(unified(text, text, "a", "b"), "");
        }
        assert!(hunks("a\nb\n", "a\nb\n").is_empty(), "line endings are not content");
    }

    #[test]
    fn added_modified_and_deleted_lines_are_told_apart() {
        assert_eq!(kinds("a\nb\nc\n", "a\nx\nb\nC\n"), [(Added, 1..2, 1..1), (Modified, 3..4, 2..3)]);
        assert_eq!(kinds("a\nb\nc\n", "a\nc\n"), [(Deleted, 1..1, 1..2)]);
        assert_eq!(kinds("a\nb\n", "a\n"), [(Deleted, 1..1, 1..2)]);
        assert_eq!(kinds("", "a\nb"), [(Added, 0..2, 0..0)]);
        assert_eq!(kinds("a\nb", ""), [(Deleted, 0..0, 0..2)]);
        assert_eq!(kinds("a", "a\n"), [(Modified, 0..1, 0..1)]);
    }

    #[test]
    fn an_added_block_covers_the_whole_block() {
        let old = "fn a() {\n    1\n}\n\nfn b() {\n    1\n}\n";
        let new = "fn a() {\n    1\n}\n\nfn x() {\n    1\n}\n\nfn b() {\n    1\n}\n";
        assert_eq!(kinds(old, new), [(Added, 4..8, 4..4)]);
        assert_eq!(kinds(new, old), [(Deleted, 4..4, 4..8)]);
        assert_eq!(kinds("// doc\nfn b\n", "// doc\nfn x\n\n// doc\nfn b\n"), [(Added, 0..3, 0..0)]);
        assert_eq!(kinds("{\n\tb {\n\t\t1\n\t}\n}\n", "{\n\ta {\n\t\t1\n\t}\n\tb {\n\t\t1\n\t}\n}\n"), [(Added, 1..4, 1..1)]);
    }

    /// Puts the changes into `old`; the result must be `new`.
    fn apply(old: &str, new: &str) -> String {
        let (old_lines, new_lines) = (split(old), split(new));
        let mut out = String::new();
        let mut at = 0;
        for hunk in hunks(old, new) {
            assert!(hunk.old.start >= at && !(hunk.old.is_empty() && hunk.new.is_empty()));
            out.extend(old_lines[at..hunk.old.start].iter().copied());
            assert_eq!(split(&out).len(), hunk.new.start, "{old:?} {new:?}");
            out.extend(new_lines[hunk.new.clone()].iter().copied());
            at = hunk.old.end;
        }
        out.extend(old_lines[at..].iter().copied());
        out
    }

    /// How many lines the two texts can have in common, found the slow way.
    fn most_in_common(old: &[&str], new: &[&str]) -> usize {
        let mut row = vec![0; new.len() + 1];
        for a in old {
            let mut diagonal = 0;
            for (i, b) in new.iter().enumerate() {
                let above = row[i + 1];
                row[i + 1] = if a == b { diagonal + 1 } else { above.max(row[i]) };
                diagonal = above;
            }
        }
        row[new.len()]
    }

    #[test]
    fn random_edits_give_correct_and_short_lists_of_changes() {
        let mut seed = 1u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        let lines = ["a\n", "b\n", "c\n", "\n", "  x\n", "}\n", "é\n"];
        for round in 0..6_000 {
            let mut old: Vec<&str> = (0..random(25)).map(|_| lines[random(7)]).collect();
            let mut new = old.clone();
            for _ in 0..random(5) {
                let at = random(new.len() + 1);
                match random(3) {
                    0 => new.insert(at, lines[random(7)]),
                    1 if at < new.len() => _ = new.remove(at),
                    _ if at < new.len() => new[at] = lines[random(7)],
                    _ => {}
                }
            }
            if round % 3 == 0 {
                old.push("an end without a line break");
            }
            let (before, after) = (old.concat(), new.concat());
            assert_eq!(apply(&before, &after), after);
            let found = hunks(&before, &after);
            assert!(found.windows(2).all(|pair| pair[0].old.end < pair[1].old.start && pair[0].new.end < pair[1].new.start), "{before:?} {after:?}");
            let changed: usize = found.iter().map(|hunk| hunk.old.len() + hunk.new.len()).sum();
            let least = old.len() + new.len() - 2 * most_in_common(&old, &new);
            assert!((least..=least * 5 / 4 + 4).contains(&changed), "{changed} instead of {least}: {before:?} {after:?}");
        }
    }

    #[test]
    fn a_line_that_moved_far_does_not_mark_everything_between() {
        let middle = "{\n}\n".repeat(30);
        let changed = hunks(&format!("import a\n{middle}"), &format!("{middle}import a\n"));
        assert_eq!(changed.iter().map(|h| h.old.len() + h.new.len()).sum::<usize>(), 2);
    }

    #[test]
    fn a_patch_has_context_and_line_numbers() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n10\n11\n12";
        assert_eq!(
            unified(old, new, "a/x", "b/x"),
            "--- a/x\n+++ b/x\n@@ -2,11 +2,11 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n 9\n 10\n 11\n-12\n+12\n\\ No newline at end of file\n"
        );
        assert_eq!(unified("", "a\n", "o", "n"), "--- o\n+++ n\n@@ -0,0 +1 @@\n+a\n");
        let far = unified(&old.repeat(3), &old.repeat(3).replacen("1\n", "", 1).replace("12\n1\n2", "12\n1\nX\n2"), "o", "n");
        assert!(far.matches("@@ -").count() >= 2, "{far}");
        assert!(far.starts_with("--- o\n+++ n\n@@ -1,4 +1,3 @@\n-1\n 2\n 3\n 4\n"));
    }

    #[cfg(unix)]
    #[test]
    fn patches_are_accepted_by_the_patch_tool() {
        let dir = tempfile::tempdir().unwrap();
        let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\n";
        let new = "b\nc\nd\nX\ne\nf\ng\nh\ni\nj\nk\nY\nm\nn\no\nZ";
        let file = dir.path().join("f");
        std::fs::write(&file, old).unwrap();
        std::fs::write(dir.path().join("p"), unified(old, new, "f", "f")).unwrap();
        let Ok(output) = std::process::Command::new("patch").arg("-s").arg(&file).arg(dir.path().join("p")).output() else { return };
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), new);
    }

    #[test]
    fn fifty_thousand_lines_take_a_moment() {
        let old: String = (0..50_000).map(|i| format!("line number {} of the text {}\n", i, i % 7)).collect();
        let mut new = String::new();
        for (i, line) in old.lines().enumerate() {
            match i % 100 {
                3 => new.push_str("changed\n"),
                50 => {}
                70 => new.push_str(&format!("{line}\nadded {i}\n")),
                _ => new.push_str(&format!("{line}\n")),
            }
        }
        let started = Instant::now();
        assert_eq!(hunks(&old, &new).len(), 1500);
        // The worst cases: nothing in common, the same lines in another order, all lines equal.
        let other: String = (0..50_000).map(|i| format!("other {i}\n")).collect();
        assert_eq!(hunks(&old, &other).len(), 1);
        let reversed: String = old.lines().rev().map(|l| format!("{l}\n")).collect();
        assert!(!hunks(&old, &reversed).is_empty());
        assert_eq!(hunks(&"}\n".repeat(50_000), &"}\n".repeat(40_000)).len(), 1);
        let noise: String = (0..50_000u64).map(|i| format!("{}\n", i.wrapping_mul(2_654_435_761) % 97)).collect();
        let shifted: String = (0..50_000u64).map(|i| format!("{}\n", i.wrapping_mul(2_654_435_789) % 97)).collect();
        hunks(&noise, &shifted);
        assert!(started.elapsed().as_secs_f64() < 6.0, "{:?}", started.elapsed());
    }
}
