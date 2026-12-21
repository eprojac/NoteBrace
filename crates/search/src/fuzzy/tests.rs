use std::time::{Duration, Instant};

use super::*;

/// The candidates in the order `rank` puts them.
fn order<'a>(query: &str, items: &[&'a str]) -> Vec<&'a str> {
    rank(query, items, |item| item, 100).into_iter().map(|(i, _)| items[i]).collect()
}

fn marked(query: &str, candidate: &str) -> String {
    let found = score_path(query, candidate).unwrap();
    let mut out = String::new();
    for (i, c) in candidate.char_indices() {
        if found.positions.contains(&i) {
            out.push('*');
        }
        out.push(c);
    }
    out
}

#[test]
fn letters_have_to_occur_in_order() {
    assert!(score("abc", "xaxbxc").is_some());
    assert!(score("abc", "acb").is_none());
    assert!(score("abc", "ab").is_none());
    assert!(score("a", "").is_none());
    assert!(score("ABC", "abc").is_some());
}

#[test]
fn an_empty_query_matches_everything_with_score_zero() {
    for query in ["", "  ", "\t"] {
        assert_eq!(score(query, "abc"), Some(Match::default()));
        assert_eq!(score_path(query, ""), Some(Match::default()));
    }
    let items = ["c", "a", "b"];
    assert_eq!(rank("", &items, |i| i, 2).iter().map(|m| m.0).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn word_starts_in_the_file_name_beat_word_starts_in_folders() {
    assert_eq!(order("edvw", &["src/eddy/view_worker.rs", "src/editor_view.rs"]), ["src/editor_view.rs", "src/eddy/view_worker.rs"]);
}

#[test]
fn the_exact_file_name_comes_first() {
    let items = ["lib/main.rs", "src/library.rs", "crates/glib/calibre.rs", "src/lib.rs", "deep/down/in/the/tree/lib", "l/i/b.rs"];
    let ranked = order("lib", &items);
    assert_eq!(ranked[..3], ["deep/down/in/the/tree/lib", "src/lib.rs", "src/library.rs"]);
    assert_eq!(order("main.rs", &["src/main.rs.bak", "src/domain.rs", "a/b/c/d/e/f/main.rs"])[0], "a/b/c/d/e/f/main.rs");
}

#[test]
fn words_match_in_any_order() {
    let items = ["engine/src/cmd.rs", "cmd/engine.rs", "engine/src/view.rs"];
    assert_eq!(order("engine cmd", &items).len(), 2);
    assert_eq!(order("cmd engine", &items).len(), 2);
    assert_eq!(order("side switch", &["View: Switch the Side Bar", "Switch Comment"]), ["View: Switch the Side Bar"]);
    assert_eq!(marked("cmd eng", "engine/cmd.rs"), "*e*n*gine/*c*m*d.rs");
}

#[test]
fn words_in_the_typed_order_are_slightly_better() {
    assert_eq!(order("foo bar", &["bar foo", "foo bar"]), ["foo bar", "bar foo"]);
}

#[test]
fn a_slash_matches_folders() {
    let items = ["src/editor.rs", "ui/src/edit.rs", "srcs_editor.rs"];
    assert_eq!(order("src/ed", &items), ["src/editor.rs", "ui/src/edit.rs"]);
    assert_eq!(order(r"src\ed", &items).len(), 2, "either slash will do");
    assert!(score_path("a/b", r"a\b").is_some());
    assert_eq!(order("ui/", &["ui/a.rs", "gui.rs"]), ["ui/a.rs"]);
}

#[test]
fn the_best_alignment_is_marked_and_not_the_first_one() {
    assert_eq!(marked("view", "src/vie/wide/view.rs"), "src/vie/wide/*v*i*e*w.rs");
    assert_eq!(marked("fb", "foobaz_bar"), "*foobaz_*bar");
    assert_eq!(marked("gs", "src/getStatus.rs"), "src/*get*Status.rs");
    assert_eq!(marked("abc", "a_b_c_abc"), "a_b_c_*a*b*c");
}

#[test]
fn a_word_found_in_the_name_is_not_held_back_by_letters_in_the_folders() {
    let plain = score_path("view", "src/abcd/view.rs").unwrap().score;
    let decoy = score_path("view", "src/vixx/view.rs").unwrap().score;
    assert_eq!(plain, decoy);
}

#[test]
fn humps_runs_case_and_length_count() {
    assert_eq!(order("gs", &["gates", "getStatus"]), ["getStatus", "gates"]);
    assert_eq!(order("view", &["vxixexw", "preview"]), ["preview", "vxixexw"]);
    assert_eq!(order("Map", &["map", "Map"]), ["Map", "map"]);
    assert_eq!(order("map", &["Map", "map"]), ["map", "Map"]);
    assert_eq!(order("foo", &["a/very/deep/folder/foo.rs", "a/foo.rs"]), ["a/foo.rs", "a/very/deep/folder/foo.rs"]);
}

#[test]
fn positions_are_byte_offsets_in_ascending_order() {
    assert_eq!(score("δμ", "δομ").unwrap().positions, [0, 4]);
    assert_eq!(score("字x", "漢字é😀X").unwrap().positions, [3, 12]);
    assert_eq!(score("É", "cafe\u{301} été").unwrap().positions, [7]);
    assert_eq!(score("bar foo", "foo bar").unwrap().positions, [0, 1, 2, 4, 5, 6]);
    assert_eq!(score("aa a", "aab").unwrap().positions, [0, 1], "words may share letters");
}

#[test]
fn equal_candidates_keep_their_order() {
    let items = ["same", "other", "same", "same"];
    let ranked: Vec<usize> = rank("same", &items, |i| i, 10).into_iter().map(|m| m.0).collect();
    assert_eq!(ranked, [0, 2, 3]);
}

#[test]
fn ranking_gives_the_same_scores_as_scoring_one() {
    let items = ["src/editor_view.rs", "src/eddy/view_worker.rs", "view/ed", "Everyday Views"];
    for query in ["ed", "ed vw", "vw ed", "view", "e/v"] {
        for (i, found) in rank(query, &items, |i| i, 10) {
            assert_eq!(Some(found), score_path(query, items[i]), "{query} {}", items[i]);
        }
        for (i, found) in rank_text(query, &items, |i| i, 10) {
            assert_eq!(Some(found), score(query, items[i]), "{query} {}", items[i]);
        }
    }
}

#[test]
fn the_limit_keeps_the_best_ones() {
    let items: Vec<String> = (0..5_000).map(|i| format!("x{i}y{}.rs", "z".repeat(i % 50))).chain(["xy.rs".to_string()]).collect();
    let few = rank("xy", &items, |i| i, 3);
    let all = rank("xy", &items, |i| i, usize::MAX);
    assert_eq!(all.len(), 5_001);
    assert_eq!(few, all[..3]);
    assert_eq!(few[0].0, 5_000);
    assert!(rank("xy", &items, |i| i, 0).is_empty());
}

/// What goes wrong with long texts takes minutes. This is far from that, and far from what a busy
/// computer needs.
const LONG: Duration = Duration::from_secs(30);

#[test]
fn candidates_of_absurd_length_are_no_problem() {
    let long = "ab".repeat(500_000);
    let start = Instant::now();
    let found = score(&"ab".repeat(100), &long).unwrap();
    assert_eq!(found.positions.len(), 200);
    assert!(score(&long, &long).is_some());
    assert!(score(&long, "ab").is_none());
    assert!(start.elapsed() < LONG, "{:?}", start.elapsed());
}

#[test]
fn letters_far_apart_in_a_huge_candidate_are_found_and_count_little() {
    let apart = |gap: usize| format!("a{}b", "x".repeat(gap));
    let found = score("ab", &apart(200_000)).unwrap();
    assert_eq!(found.positions, [0, 200_001]);
    assert_eq!(score("ab", &apart(400_000)).unwrap().score, found.score, "far is far");
    let items = [apart(200_000), format!("ab{}", apart(200_000)), apart(20)];
    let ranked = rank_text("ab", &items, |item| item, 3);
    assert_eq!(ranked.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1, 2, 0]);
    assert_eq!(ranked[2].1, found);
}

#[test]
fn a_pasted_text_is_no_problem() {
    let items: Vec<String> = (0..20_000).map(|i| format!("crates/module_{i}/a_file.rs")).collect();
    let start = Instant::now();
    for (query, found) in [("a ".repeat(100_000), 10), ("a".repeat(1_000_000), 0), ("some words ".repeat(100_000), 0)] {
        assert_eq!(rank(&query, &items, |i| i, 10).len(), found);
    }
    assert!(start.elapsed() < LONG, "{:?}", start.elapsed());
}

#[test]
fn a_hundred_thousand_paths_are_ranked_at_once() {
    let folders = ["src", "crates/engine", "tests/data", "docs/guide", "apps/desktop/src", "node_modules/react/lib"];
    let names = ["editor_view", "index", "main", "commandRegistry", "syntax_highlighter", "README", "utils", "session_store"];
    let items: Vec<String> =
        (0..100_000).map(|i| format!("{}/module_{}/{}_{i}.rs", folders[i % folders.len()], i % 977, names[i % names.len()])).collect();
    for query in ["edvw", "e", "src/main", "command reg", "sssee"] {
        let start = Instant::now();
        assert_eq!(rank(query, &items, |i| i, 100).len(), 100, "{query}");
        // The goal is 50 ms, which a computer with nothing else to do keeps with ease. Here only a time
        // that has nothing to do with it any more counts as wrong.
        assert!(start.elapsed() < Duration::from_secs(10), "{query} took {:?}", start.elapsed());
    }
}

/// Against every possible way to place the letters.
mod brute_force {
    use super::align::*;
    use super::*;

    const LETTERS: &[char] = &['a', 'b', 'A', 'B', 'a', 'b', '/', '_', '.', '1', ' ', 'é', 'É', '漢', '\u{301}', '\\'];

    fn roll(dice: &mut u64, sides: usize) -> usize {
        *dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*dice >> 33) as usize % sides
    }

    fn same(a: char, b: char, path: bool) -> bool {
        a.to_lowercase().eq(b.to_lowercase()) || path && matches!((a, b), ('/', '\\') | ('\\', '/'))
    }

    /// The documented score of one word placed at `at` (character numbers), without the cost of the length.
    fn value(word: &[char], text: &[char], at: &[usize], path: bool) -> i32 {
        let part = |c: &char| path && matches!(c, '/' | '\\');
        let name = text.iter().rposition(part).map_or(0, |i| i + 1);
        let mut sum = 0;
        for (n, (&i, &typed)) in at.iter().zip(word).enumerate() {
            let (c, before) = (text[i], i.checked_sub(1).map(|i| text[i]));
            sum += MATCH;
            sum += match before {
                None => PART_START,
                Some(b) if part(&b) => PART_START,
                Some(b) if !b.is_alphanumeric() && c.is_alphanumeric() => WORD_START,
                Some(b) if c.is_uppercase() && !b.is_uppercase() => HUMP,
                Some(b) if c.is_numeric() && !b.is_numeric() => NUMBER_START,
                _ => 0,
            };
            sum += if c != typed { 0 } else { [SAME_CASE, SAME_CAPITAL][usize::from(c.is_uppercase())] };
            sum += if path && i >= name { IN_NAME } else { 0 };
            sum += match n.checked_sub(1).map(|n| i - at[n] - 1) {
                None => [0, WHOLE_IN_NAME][usize::from(path && i >= name)],
                Some(0) => CONSECUTIVE,
                Some(gap) => -GAP - GAP_MORE * (gap as i32 - 1),
            };
        }
        let wanted = if path { word.iter().rposition(part).map_or(word, |i| &word[i + 1..]) } else { word };
        let file = &text[name..];
        if !wanted.is_empty() && wanted.len() <= file.len() && wanted.iter().zip(file).all(|(a, b)| same(*a, *b, path)) {
            let stem = file.iter().rposition(|c| *c == '.').filter(|dot| *dot > 0);
            sum += if wanted.len() == file.len() {
                IS_NAME
            } else if stem == Some(wanted.len()) {
                IS_STEM
            } else {
                BEGINS_NAME
            };
        }
        sum
    }

    /// Every way to place the word.
    fn places(word: &[char], text: &[char], from: usize, path: bool) -> Vec<Vec<usize>> {
        let Some((first, rest)) = word.split_first() else { return vec![Vec::new()] };
        let here = (from..text.len()).filter(|i| same(*first, text[*i], path));
        here.flat_map(|i| {
            places(rest, text, i + 1, path).into_iter().map(move |mut tail| {
                tail.insert(0, i);
                tail
            })
        })
        .collect()
    }

    #[test]
    fn no_other_way_to_place_the_letters_is_better() {
        let mut dice = 1;
        let mut matched = 0;
        for round in 0..30_000 {
            let path = round % 2 == 0;
            let text: Vec<char> = (0..roll(&mut dice, 12)).map(|_| LETTERS[roll(&mut dice, LETTERS.len())]).collect();
            let word: Vec<char> = (0..1 + roll(&mut dice, 4)).map(|_| LETTERS[roll(&mut dice, LETTERS.len())]).filter(|c| *c != ' ').collect();
            if word.is_empty() {
                continue;
            }
            let (query, candidate): (String, String) = (word.iter().collect(), text.iter().collect());
            let best = places(&word, &text, 0, path).iter().map(|at| value(&word, &text, at, path)).max();
            let cost = (text.len() / LENGTH_STEP).min(LENGTH_LIMIT) as i32;
            let found = if path { score_path(&query, &candidate) } else { score(&query, &candidate) };
            assert_eq!(found.as_ref().map(|m| m.score), best.map(|best| best - cost), "{query:?} in {candidate:?}, path: {path}");
            let Some(found) = found else { continue };
            let at: Vec<usize> = found.positions.iter().map(|at| candidate[..*at].chars().count()).collect();
            assert!(at.is_sorted_by(|a, b| a < b) && at.len() == word.len(), "{query:?} in {candidate:?}: {:?}", found.positions);
            assert_eq!(Some(value(&word, &text, &at, path)), best, "the marked letters are the ones scored: {query:?} in {candidate:?}");
            matched += 1;
        }
        assert!(matched > 2_000, "only {matched} matched");
    }

    #[test]
    fn marks_of_several_words_are_ascending_places_of_all_their_letters() {
        let mut dice = 2;
        for _ in 0..10_000 {
            let text: String = (0..roll(&mut dice, 14)).map(|_| LETTERS[roll(&mut dice, LETTERS.len())]).collect();
            let query: String = (0..1 + roll(&mut dice, 6)).map(|_| LETTERS[roll(&mut dice, LETTERS.len())]).collect();
            let words: Vec<&str> = query.split_whitespace().collect();
            let each: Option<Vec<Match>> = words.iter().map(|word| score_path(word, &text)).collect();
            let found = score_path(&query, &text);
            assert_eq!(found.is_some(), each.is_some(), "{query:?} in {text:?}");
            let (Some(found), Some(each)) = (found, each) else { continue };
            assert!(found.positions.is_sorted_by(|a, b| a < b) && found.positions.iter().all(|at| text[*at..].chars().next().is_some()));
            assert!(each.iter().flat_map(|m| &m.positions).all(|at| found.positions.contains(at)), "{query:?} in {text:?}");
        }
    }
}
