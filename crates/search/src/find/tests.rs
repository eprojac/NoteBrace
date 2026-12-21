#![allow(clippy::single_range_in_vec_init)] // lists of ranges are what is compared here

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;

fn options(flags: &str) -> Options {
    Options { regex: flags.contains('r'), case_sensitive: flags.contains('c'), whole_word: flags.contains('w'), preserve_case: flags.contains('p') }
}

fn finder(pattern: &str, flags: &str) -> Finder {
    Finder::new(pattern, &options(flags)).unwrap()
}

/// Small numbers that look random, the same ones every time.
pub(super) struct Dice(pub u64);

impl Dice {
    pub(super) fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides
    }
}

/// No match at all.
const NONE: [Range<usize>; 0] = [];

/// The matched pieces of the text.
fn all<'a>(pattern: &str, flags: &str, text: &'a str) -> Vec<&'a str> {
    finder(pattern, flags).try_find_all(text).unwrap().into_iter().map(|r| &text[r]).collect()
}

fn replace(pattern: &str, flags: &str, text: &str, with: &str) -> String {
    finder(pattern, flags).replace_all(text, with).unwrap().0
}

mod plain_text {
    use super::*;

    #[test]
    fn finds_every_place_without_overlap() {
        assert_eq!(finder("aa", "c").find_all("aaaaa"), [0..2, 2..4]);
        assert_eq!(finder("x", "c").find_all("no match"), NONE);
    }

    #[test]
    fn signs_of_regular_expressions_mean_themselves() {
        assert_eq!(all("a.b(*", "c", "axb a.b(* a.b"), ["a.b(*"]);
    }

    #[test]
    fn case_counts_only_when_asked() {
        assert_eq!(all("straße", "", "Straße STRAßE"), ["Straße", "STRAßE"]);
        assert_eq!(all("ΠΡΙΩΕΤ", "", "πριωετ Πριωετ"), ["πριωετ", "Πριωετ"]);
        assert_eq!(all("Foo", "c", "foo Foo FOO"), ["Foo"]);
    }

    #[test]
    fn letters_are_the_same_in_any_case_whatever_their_length() {
        for (pattern, text, count) in [
            ("ΟΔΌΣ", "οδός οδόσ ΟΔΌΣ", 3),
            ("ß", "ß ẞ ss SS", 2),
            ("i", "i I ı İ", 2),
            ("ı", "i I ı İ", 1),
            ("İ", "i I ı İ i\u{307}", 1),
            ("k", "k K \u{212A}", 3),
            ("ſ", "s S ſ", 3),
            ("ꭰ", "Ꭰꭰ", 2),
        ] {
            let long = |text: &str| text.split(' ').map(|word| format!("{}{word}", "é-".repeat(60))).collect::<Vec<_>>().join(" ");
            assert_eq!(finder(pattern, "").find_all(text).len(), count, "{pattern}");
            assert_eq!(finder(&long(pattern), "").find_all(&long(text)).len(), count.min(text.split(' ').count()), "long {pattern}");
            assert_eq!(finder(&format!("({pattern})\\1"), "r").find_all(&text.replace(' ', "")).is_empty(), count < 2, "{pattern} twice");
        }
    }

    #[test]
    fn an_empty_pattern_or_text_finds_nothing() {
        for flags in ["", "r", "rw", "c"] {
            assert_eq!(finder("", flags).find_all("text"), NONE, "{flags}");
            assert_eq!(finder("x", flags).find_all(""), NONE, "{flags}");
        }
        assert_eq!(finder("", "").next("text", 0, true), None);
        assert_eq!(finder("", "").count("text", 10), 0);
    }

    #[test]
    fn a_pattern_may_span_lines() {
        assert_eq!(finder("b\nc", "c").find_all("a b\nc d\nb\nc"), [2..5, 8..11]);
    }

    #[test]
    fn finds_emoji_and_combining_marks_at_byte_offsets() {
        assert_eq!(finder("👩‍💻", "c").find_all("a👩‍💻b👩‍💻"), [1..12, 13..24]);
        assert_eq!(finder("e\u{301}", "c").find_all("cafe\u{301}"), [3..6]);
        assert_eq!(finder("漢字", "").find_all("漢字と漢字"), [0..6, 9..15]);
    }
}

mod whole_words {
    use super::*;

    #[test]
    fn a_match_inside_a_word_does_not_count() {
        assert_eq!(finder("foo", "w").find_all("foo foobar _foo foo_ foo1 (foo) foo"), [0..3, 27..30, 32..35]);
    }

    #[test]
    fn letters_of_every_script_belong_to_words() {
        assert_eq!(finder("cafe", "w").find_all("cafés cafe cafe\u{301}"), [7..11]);
        assert_eq!(finder("δομ", "w").find_all("δομοή δομ"), [11..17]);
        assert_eq!(finder("漢", "w").find_all("漢字 漢"), [7..10]);
    }

    #[test]
    fn a_pattern_that_starts_with_a_sign_is_found_after_anything() {
        assert_eq!(finder("->x", "w").find_all("a->x b ->x ->xy"), [1..4, 7..10]);
        assert_eq!(finder("!", "w").find_all("a!b"), [1..2]);
    }

    #[test]
    fn a_regular_expression_looks_for_another_way_to_end_at_a_word_edge() {
        assert_eq!(all("a|ab", "rwc", "ab a abc"), ["ab", "a"]);
        assert_eq!(all(r"(\w)\w*?(?!\1)", "rwc", "abca xyz"), ["abca", "xyz"]);
    }

    #[test]
    fn the_second_of_two_overlapping_places_is_found() {
        assert_eq!(finder("a.a", "w").find_all("xa.a.a"), [3..6]);
    }
}

mod regular_expressions {
    use super::*;

    #[test]
    fn anchors_mean_lines() {
        assert_eq!(finder("^a", "rc").find_all("a\nba\na"), [0..1, 5..6]);
        assert_eq!(finder("a$", "rc").find_all("a\nab\nba"), [0..1, 6..7]);
        assert_eq!(finder("^", "rc").find_all("a\n\nb"), [0..0, 2..2, 3..3]);
        assert_eq!(finder("$", "rc").find_all("a\n"), [1..1, 2..2]);
        assert_eq!(finder(r"\Aa", "rc").find_all("a\na"), [0..1]);
        assert_eq!(finder(r"a\z", "rc").find_all("a\na"), [2..3]);
        assert_eq!(finder(r"a\Z", "rc").find_all("a\na\n\n"), [2..3]);
    }

    #[test]
    fn anchors_mean_the_same_beside_a_look_around() {
        for (pattern, text, found) in [
            (r"\Aa(?=b)", "ab\nab", 0..1),
            (r"(?<=a)b\z", "ab\nab", 4..5),
            (r"(?<=a)b\Z", "ab\nab\n", 4..5),
            ("^b(?!a)", "ba\nab\nbb", 6..7),
            ("(?<!b)a$", "ba\nba\naa", 7..8),
        ] {
            assert_eq!(finder(pattern, "rc").find_all(text), [found], "{pattern}");
        }
    }

    #[test]
    fn a_repeat_count_is_kept() {
        let text = "a aa aaaaa";
        for (pattern, found) in [
            ("a{2}", vec!["aa", "aa", "aa"]),
            ("a{2,}", vec!["aa", "aaaaa"]),
            ("a{2,}?", vec!["aa", "aa", "aa"]),
            ("a{1,4}", vec!["a", "aa", "aaaa", "a"]),
            ("(?:aa){2,3}", vec!["aaaa"]),
        ] {
            assert_eq!(all(pattern, "rc", text), found, "{pattern}");
            assert_eq!(all(&format!("{pattern}(?!b)"), "rc", text), found, "{pattern} with the other engine");
        }
    }

    #[test]
    fn the_dot_stops_at_a_line_break_and_s_lifts_that() {
        assert_eq!(all("a.*", "rc", "ab\nac"), ["ab", "ac"]);
        assert_eq!(all("(?s)a.*", "rc", "ab\nac"), ["ab\nac"]);
        assert_eq!(all(r"b\n\s*c", "rc", "ab\n  c"), ["b\n  c"]);
    }

    #[test]
    fn looks_around_without_taking_part() {
        assert_eq!(finder("foo(?=bar)", "rc").find_all("foobar foo"), [0..3]);
        assert_eq!(finder("foo(?!bar)", "rc").find_all("foobar foo"), [7..10]);
        assert_eq!(finder("(?<=a)b", "rc").find_all("ab bb"), [1..2]);
        assert_eq!(finder("(?<!a)b", "rc").find_all("ab bb"), [3..4, 4..5]);
        assert_eq!(finder("(?<=a{1,3}-)b", "rc").find_all("aa-b -b"), [3..4]);
        assert_eq!(finder("(?<=é|漢字)b", "rc").find_all("éb 漢字b b"), [2..3, 10..11]);
    }

    #[test]
    fn refers_back_to_groups() {
        assert_eq!(all(r"\b(\w+) \1\b", "rc", "the the cat cats"), ["the the"]);
        assert_eq!(all(r"(\w) \1", "r", "a A É é"), ["a A", "É é"]);
        assert_eq!(all(r"(?<q>['\x22]).*?\k<q>", "rc", r#"say "it's" 'x'"#), [r#""it's""#, "'x'"]);
        assert_eq!(all(r"(?:((?:\1a)*)){1,2}", "rc", "a"), ["a"], "the second turn sees what the first one found");
        assert_eq!(all(r"(a)?b(?(1)c|d)", "rc", "abc bd abd"), ["abc", "bd", "bd"]);
    }

    #[test]
    fn keep_out_and_atomic_groups_work() {
        assert_eq!(finder(r"foo\Kbar", "rc").find_all("foobar bar"), [3..6]);
        assert_eq!(all("(?>a*)ab", "rc", "aaab"), Vec::<&str>::new());
        assert_eq!(all("a++b", "rc", "aaab"), ["aaab"]);
        assert_eq!(finder(r"(?<=\Ka)b|a", "rc").find_all("ab"), [0..1, 1..2], "a match never begins in the one before");
        assert_eq!(finder(r"(?<=\Kab)c", "rc").find_in("abc", 1..3), [1..3]);
    }

    #[test]
    fn a_pattern_with_a_mistake_says_what_and_where() {
        for (pattern, says) in [
            ("a(b", ") is missing"),
            ("ab)", "no matching ( (character 3)"),
            ("[a", "] is missing"),
            ("é\\", "backslash"),
            (r"é\y", "\\y is not a known escape (character 2)"),
            (r"(a)\2", "\\2 refers to a group"),
            (r"\k<x>", "no group named \"x\""),
            ("[b-a]", "invalid character class range"),
            (r"(?<=a+)b", "look-behind"),
            (r"(?<a>x)\1", "by name"),
            (r"(a)\g<1>", "not supported"),
            ("é??*", "nothing to repeat (character 4)"),
            (r"\x{110000}", "no character with this code"),
            ("(?-u)a", "The pattern is not valid (character 4)"),
            ("(".repeat(100).as_str(), "nested too deeply"),
            ("a".repeat(10_001).as_str(), "too long for a regular expression"),
            (format!("(?<={}b{{0,100}})", "a.".repeat(300)).as_str(), "The pattern is too large"),
            ("a{5,2}(?=b)", "A repeat counts up"),
            ("a{5,2}", "A repeat counts up"),
            (r"\p{Nope}", "Unicode property not found"),
            (r"(?:\w{900}){900}", "too large"),
        ] {
            let error = Finder::new(pattern, &options("rc")).err().unwrap_or_else(|| panic!("{pattern} is accepted"));
            assert!(error.contains(says), "{pattern}: {error}");
            assert!(!error.contains('\n'), "{pattern}: {error}");
        }
    }

    #[test]
    fn a_pattern_tells_how_a_long_text_can_be_searched_in_pieces() {
        for (pattern, flags, pieces) in [
            ("añ漢", "", Pieces::Overlap(12)),
            ("", "", Pieces::Overlap(0)),
            (r"^\w+$", "r", Pieces::Lines),
            (r"(?<!a)b", "r", Pieces::Lines),
            (r"a\sb", "r", Pieces::Whole),
            (r"\Aa", "r", Pieces::Whole),
            (r"(?=a\z)", "r", Pieces::Whole),
        ] {
            let finder = finder(pattern, flags);
            assert_eq!((finder.pattern(), finder.pieces()), (pattern, pieces));
        }
    }

    #[test]
    fn an_escaped_text_matches_itself() {
        let text = "a.b*c[d]{2}(e|f)^$+?\\ # - & ~ \" 'é\t\n";
        assert_eq!(finder(&escape(text), "rc").find_all(text), [0..text.len()]);
        assert_eq!(escape("foo-bar #1"), "foo-bar #1");
    }
}

mod ranges_and_directions {
    use super::*;

    #[test]
    fn a_match_has_to_lie_inside_the_range() {
        let text = "foo foo foo";
        assert_eq!(finder("foo", "c").find_in(text, 1..10), [4..7]);
        assert_eq!(finder("foo", "c").find_in(text, 4..7), [4..7]);
        assert_eq!(finder(r"\w+", "rc").find_in("abcdef", 2..4), [2..4]);
        assert_eq!(finder(r"\w+(?=e)", "rc").find_in("abcdef", 2..4), [2..4], "looks beyond the range");
    }

    #[test]
    fn anchors_and_word_edges_see_the_text_around_the_range() {
        assert_eq!(finder("^a", "rc").find_in("aa\na", 1..4), [3..4]);
        assert_eq!(finder("a$", "rc").find_in("aa", 0..1), NONE);
        assert_eq!(finder("foo", "wc").find_in("xfoo foo", 1..8), [5..8]);
        assert_eq!(finder(r"(?<=x)f", "rc").find_in("xfoo", 1..4), [1..2]);
    }

    #[test]
    fn a_range_outside_the_text_or_inside_a_character_is_cut() {
        assert_eq!(finder("b", "c").find_in("éb", 1..100), [2..3]);
        assert_eq!(finder(".", "rc").find_in("éé", 1..3), NONE);
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = finder("b", "c").find_in("bbb", 3..1);
        assert_eq!(backwards, NONE);
        assert_eq!(finder("b", "c").find_in("bbb", 7..9), NONE);
    }

    #[test]
    fn next_goes_on_from_the_caret_and_wraps() {
        let f = finder("ab", "c");
        let text = "ab ab ab";
        assert_eq!(f.next(text, 0, false), Some(0..2));
        assert_eq!(f.next(text, 1, false), Some(3..5));
        assert_eq!(f.next(text, 7, false), None);
        assert_eq!(f.next(text, 7, true), Some(0..2));
        assert_eq!(f.next(text, 99, true), Some(0..2));
        assert_eq!(f.next("", 0, true), None);
    }

    #[test]
    fn prev_gives_the_last_match_before_the_caret_and_wraps() {
        let f = finder("aa", "c");
        assert_eq!(f.prev("aaaa", 4, false), Some(2..4));
        assert_eq!(f.prev("aaaa", 3, false), Some(0..2), "the same matches as find_all");
        assert_eq!(f.prev("aaaa", 1, false), None);
        assert_eq!(f.prev("aaaa", 1, true), Some(2..4));
        assert_eq!(f.prev("é aa", 1, true), Some(3..5));
    }

    #[test]
    fn stepping_through_empty_matches_moves_on() {
        let f = finder("^", "rc");
        let text = "a\nb\nc";
        assert_eq!(f.next(text, 0, false), Some(2..2));
        assert_eq!(f.next(text, 2, false), Some(4..4));
        assert_eq!(f.next(text, 4, false), None);
        assert_eq!(f.next(text, 4, true), Some(0..0));
        assert_eq!(f.prev(text, 4, false), Some(2..2));
        assert_eq!(f.prev(text, 0, true), Some(4..4));
        assert_eq!(finder(r"\A", "rc").next(text, 0, true), Some(0..0), "the only match is better than none");
        assert_eq!(finder(r"\A", "rc").prev(text, 0, true), Some(0..0));
    }

    #[test]
    fn counts_up_to_a_limit() {
        let f = finder("a", "c");
        assert_eq!(f.count("aaaa", 100), 4);
        assert_eq!(f.count("aaaa", 3), 3);
        assert_eq!(f.count("aaaa", 0), 0);
        let found = f.search("aaaa", 0..4, &Limits { matches: 4, ..Limits::default() });
        assert_eq!((found.ranges.len(), found.stopped), (4, None), "nothing was left out");
        let found = f.search("aaaa", 0..4, &Limits { matches: 2, ..Limits::default() });
        assert_eq!((found.ranges.len(), found.stopped), (2, Some(Stop::Limit)));
    }
}

mod replacing {
    use super::*;

    #[test]
    fn plain_text_is_put_in_as_it_is() {
        assert_eq!(replace("a", "c", "a-a", r"$1\n"), r"$1\n-$1\n");
        assert_eq!(finder("a", "c").replace_all("bbb", "x"), Ok(("bbb".into(), 0)));
    }

    #[test]
    fn groups_can_be_used_by_number_and_name() {
        assert_eq!(replace(r"(\w+)=(\w+)", "rc", "a=1, b=2", "$2=$1"), "1=a, 2=b");
        assert_eq!(replace(r"(?<k>\w+)=(?<v>\w+)", "rc", "a=1", "${v}: ${k} ($0, $&, \\2)"), "1: a (a=1, a=1, 1)");
        assert_eq!(replace("(a)(b)?", "rc", "a", "[$2]"), "[]", "a group that took no part is empty");
        assert_eq!(replace("(a)", "rc", "a", "$10 ${1}0 $$1"), "a0 a0 $1");
        assert_eq!(replace("(a)", "rc", "a", r"$7 ${nope} \9 $"), r"$7 ${nope} \9 $", "unknown groups stay as written");
    }

    #[test]
    fn escapes_stand_for_characters() {
        assert_eq!(replace("a", "rc", "a", r"\t\n\\\x41\x{1F600}\.\d\"), "\t\n\\A😀.\\d\\");
        assert_eq!(replace("a", "rc", "a", r"\xZZ\x{110000}"), r"\xZZ\x{110000}");
    }

    #[test]
    fn every_sign_of_a_replacement_has_one_meaning() {
        for (pattern, replacement, expected) in [
            ("(a)(b)?", r"\0|$0|$&|\1|${1}|$2|\2", "a|a|a|a|a||"),
            ("(a)(b)?", r"\3|$3|${3}|${n}|${ 1 }|${}|${1", r"\3|$3|${3}|${n}|${ 1 }|${}|${1"),
            ("(a)(b)?", r"$|$$|\$|\\|\/|\-|\ |\é|\q|\", r"$|$|$|\|/|-|\ |\é|\q|\"),
            ("(?<n>a)", "$n ${n} $1 $1x $01 $00", "$n a a ax a a"),
            ("((((((((((a))))))))))", "$10 $11 $9 ${10}1", "a a1 a a1"),
            ("a", r"\x41|\x4|\x|\x{}|\x{41|\x{41}|\xé1|\n|\t|\r", "A|\\x4|\\x|\\x{}|\\x{41|A|\\xé1|\n|\t|\r"),
            ("(a)", r"\u$1b \U$1\LB\E \l\U$1b \U\u$1\E\u \E$1 \u\E$1 \u\u$1$1", "Ab Ab aB A a a Aa"),
            ("(a)(b)?", r"\u$2$1 \U$2é\Eé", "A Éé"),
            ("a", r"\Ußŉ\E \LİΣ\E \Uι", "SSʼN i\u{307}σ Ι"),
            ("a", "é$é\\é${é}漢", "é$é\\é${é}漢"),
            ("a", "", ""),
        ] {
            let f = finder(pattern, "rc");
            assert_eq!(f.expand("a", &(0..1), replacement), expected, "{replacement}");
            assert_eq!(f.replace_all("a", replacement), Ok((expected.to_string(), 1)), "{replacement}");
        }
    }

    #[test]
    fn case_switches_change_what_follows() {
        assert_eq!(replace(r"(\w+) (\w+)", "rc", "Hello world", r"\U$1\E $2 \u$2 \l$1 \u\L$1é"), "HELLO world World hello Helloé");
        assert_eq!(replace("a", "rc", "a", r"\Ustraße\E"), "STRASSE");
    }

    #[test]
    fn groups_of_look_around_and_keep_out_patterns_are_found_again() {
        assert_eq!(replace(r"(\w)(?=(\w))", "rc", "abc", "$1$2,"), "ab,bc,c");
        assert_eq!(replace(r"(fo+)\Kbar", "rc", "foobar", "<$1>"), "foo<foo>");
        assert_eq!(replace(r"(?<=(\w))-", "rc", "a-b-", "$1"), "aabb");
        assert_eq!(replace(r"(a+)\Kb", "rc", "aaab ab", "<$1>"), "aaa<aaa> a<a>");
        let text = format!("{}b", "a".repeat(5_000));
        assert_eq!(finder(r"(a+)\Kb", "rc").expand(&text, &(5_000..5_001), "$1").len(), 5_000, "far before the match");
        assert_eq!(replace(r"(\w+) \1", "rc", "go go stop", "$1"), "go stop");
    }

    #[test]
    fn line_starts_and_breaks_can_be_replaced() {
        assert_eq!(replace("^", "rc", "a\nb\n", "> "), "> a\n> b\n> ");
        assert_eq!(replace(r"\n", "rc", "a\nb\n", " "), "a b ");
        assert_eq!(replace("$", "rc", "a\nb", ";"), "a;\nb;");
        assert_eq!(replace("x*", "rc", "axb", "-"), "-a-b-");
    }

    #[test]
    fn only_the_range_is_replaced() {
        let edits = finder("a", "c").replacements("aaaa", 1..3, "é", &Limits::default()).unwrap();
        assert_eq!(edits, [(1..2, "é".to_string()), (2..3, "é".to_string())]);
        let one = finder("a", "c").replacements("aaaa", 1..3, "é", &Limits { matches: 1, ..Limits::default() });
        assert_eq!(one, Ok(vec![(1..2, "é".to_string())]), "and no more than are wanted");
    }

    #[test]
    fn expand_survives_a_range_that_is_no_match() {
        let f = finder("(a)b", "rc");
        assert_eq!(f.expand("éab", &(1..2), "[$1]"), "[]");
        assert_eq!(f.expand("ab", &(5..9), "[$0]"), "[]");
        assert_eq!(f.expand("ab", &(0..2), "[$1]"), "[a]");
        assert_eq!(f.expand("ab ab", &(0..1), "[$1]"), "[]", "only a part of a match");
        assert_eq!(f.expand("abb", &(0..3), "[$1]"), "[]", "more than a match");
        assert_eq!(finder(r"(a+)\Kb", "rc").expand("ab b", &(3..4), "[$1]"), "[]", "no match at its own place");
    }

    #[test]
    fn nothing_is_replaced_when_the_pattern_takes_too_long() {
        let text = "a".repeat(1_000);
        let limits = Limits { time: Duration::ZERO, ..Limits::default() };
        let edits = finder(r"(a+)+\1$b|a", "rc").replacements(&text, 0..text.len(), "x", &limits);
        assert!(edits.is_err_and(|e| e.contains("too long")));
    }

    #[test]
    fn replacements_take_over_the_case_when_asked() {
        assert_eq!(replace("foo", "p", "foo Foo FOO fOo", "bar"), "bar Bar BAR bar");
        assert_eq!(replace("(f)oo", "rp", "foo Foo FOO", "$1ar"), "far Far FAR");
    }
}

mod preserving_case {
    use super::preserve_case;

    #[test]
    fn simple_words_carry_over() {
        for (old, expected) in [("foo", "bar"), ("Foo", "Bar"), ("FOO", "BAR"), ("F", "Bar"), ("123", "bar"), ("", "bar")] {
            assert_eq!(preserve_case(old, "bar"), expected, "{old}");
        }
        assert_eq!(preserve_case("foo", "BAR"), "bar");
        assert_eq!(preserve_case("fOo", "bAr"), "bAr");
    }

    #[test]
    fn each_part_of_a_name_follows_the_part_at_its_place() {
        assert_eq!(preserve_case("foo_bar", "baz_qux"), "baz_qux");
        assert_eq!(preserve_case("Foo_Bar", "baz_qux"), "Baz_Qux");
        assert_eq!(preserve_case("FOO_BAR", "baz_qux"), "BAZ_QUX");
        assert_eq!(preserve_case("FOO_bar", "baz_qux"), "BAZ_qux");
        assert_eq!(preserve_case("FooBar", "bazQux"), "BazQux");
        assert_eq!(preserve_case("fooBar", "bazQux"), "bazQux");
        assert_eq!(preserve_case("Foo-bar", "baz-qux"), "Baz-qux");
        assert_eq!(preserve_case("I_O", "x_y"), "X_Y");
    }

    #[test]
    fn names_may_have_different_numbers_of_parts() {
        assert_eq!(preserve_case("foo", "barBaz"), "barBaz");
        assert_eq!(preserve_case("Foo", "barBaz"), "BarBaz");
        assert_eq!(preserve_case("FOO", "bar_baz"), "BAR_BAZ");
        assert_eq!(preserve_case("fooBar", "oneTwoThree"), "oneTwoThree");
        assert_eq!(preserve_case("Foo_Bar", "one_two_three"), "One_Two_Three");
        assert_eq!(preserve_case("FooBar", "x"), "X");
    }

    #[test]
    fn odd_names_do_something_sensible() {
        for (old, new, expected) in [
            ("FOO BAR", "baz qux", "BAZ QUX"),
            ("Foo", "bar baz", "Bar baz"),
            ("HTMLFile", "xmlNode", "XMLNode"),
            ("htmlFile", "XMLNode", "xmlNode"),
            ("foo_bar", "bazQux", "bazqux"),
            ("foo1", "BAR2", "bar2"),
            ("foo.Bar", "x.y.z", "x.Y.Z"),
            ("getX", "putY", "putY"),
            ("A", "bc", "Bc"),
            ("AB", "c", "C"),
            ("iPhone", "android", "android"),
            ("_", "X", "X"),
            ("foo", "", ""),
            ("ŒUVRE", "ß", "SS"),
            ("ß", "FOO", "foo"),
            ("Άζ", "άλκα", "Άλκα"),
        ] {
            assert_eq!(preserve_case(old, new), expected, "{new} for {old}");
        }
    }

    #[test]
    fn letters_outside_ascii_have_a_case_too() {
        assert_eq!(preserve_case("ÉTÉ", "année"), "ANNÉE");
        assert_eq!(preserve_case("Μιρ", "δομ"), "Δομ");
        assert_eq!(preserve_case("漢字", "Kanji"), "Kanji");
        assert_eq!(preserve_case("Cafe\u{301}", "the\u{301}"), "The\u{301}");
        assert_eq!(preserve_case("cafe\u{301}Bar", "the_cup"), "the_Cup", "a hump after a combining mark");
        assert_eq!(preserve_case("cafe\u{301}_BAR", "the_cup"), "the_CUP");
        assert_eq!(preserve_case("Re\u{301}sume\u{301}", "bigShop"), "BigShop", "one word, whatever marks are in it");
        assert_eq!(preserve_case("a漢B", "theCUP"), "theCUP", "a part in mixed case leaves the new one alone");
    }
}

/// What these tests look for takes minutes or hours where it goes wrong, and a fraction of a second where
/// it does not. The limits lie far from both, so a busy computer does not matter.
mod large_and_hostile_input {
    use super::*;

    const PATIENT: Limits<'static> = Limits { matches: usize::MAX, time: Duration::from_secs(60), cancel: None };

    /// All the matches of a pattern that is fast enough for this text.
    fn all_in_time(pattern: &str, flags: &str, text: &str) -> Vec<Range<usize>> {
        let found = finder(pattern, flags).search(text, 0..text.len(), &PATIENT);
        assert_eq!(found.stopped, None, "{pattern}");
        found.ranges
    }

    fn soon<T>(what: &str, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let out = run();
        assert!(start.elapsed() < Duration::from_secs(30), "{what} took {:?}", start.elapsed());
        out
    }

    #[test]
    fn a_hostile_pattern_ends_in_an_error() {
        let many = "a".repeat(5_000);
        let closed = many.clone() + "b";
        let words = "lorem ipsum ".repeat(80_000);
        for (pattern, text) in [
            (r"(a+)+\1$b", &many),
            (r"(a|a)*(?<!a)b", &closed),
            (r"(?=.*needle)m", &words),
            (r"(?:(?=.*needle|.).)*(?=x)", &words),
            (r"(?:(?!needle$)[\s\S])*\1(x)", &words),
            (r"(.*)(.*)(.*)(.*)\1x", &many),
            (r"(?:.*[^a-z ]|[a-z ])", &words), // linear, but each match reads the whole line
            (r"(?:(?:(a?){1000}){1000}){1000}\1b", &many),
        ] {
            soon(pattern, || {
                let found = finder(pattern, "rc").try_find_all(text);
                assert!(found.is_err_and(|e| e.contains("too long")), "{pattern}");
            });
        }
    }

    #[test]
    fn a_search_that_would_fill_the_memory_stops() {
        // Each turn of the loop leaves more than a thousand ways to go on.
        let pattern = format!("(?:a{})*(?=b)", "(?:xy)??".repeat(1_000));
        let text = "a".repeat(4_100) + "b";
        let found = finder(&pattern, "rc").search(&text, 0..text.len(), &PATIENT);
        assert_eq!((found.ranges, found.stopped), (vec![], Some(Stop::TooSlow)));
        let short = "a".repeat(100) + "b";
        assert_eq!(all_in_time(&pattern, "rc", &short), [0..100]);
    }

    #[test]
    fn a_slow_search_can_be_cancelled_and_timed_out() {
        let f = finder(r"(a+)+\1$b", "rc");
        let text = "a".repeat(5_000);
        let cancel = AtomicBool::new(true);
        soon("a cancelled search", || {
            let found = f.search(&text, 0..text.len(), &Limits { cancel: Some(&cancel), ..Limits::default() });
            assert_eq!(found.stopped, Some(Stop::Cancelled));
        });
        soon("a short search", || {
            let found = f.search(&text, 0..text.len(), &Limits { time: Duration::from_millis(20), ..Limits::default() });
            assert_eq!(found.stopped, Some(Stop::TooSlow));
        });
    }

    #[test]
    fn everyday_patterns_get_through_ten_megabytes() {
        let line = "let value = compute_total(items, 42); // some words here\n";
        let mut text = line.repeat(10_000_000 / line.len());
        text.push_str("needle(1) needle needle");
        for (pattern, flags, expected) in [
            ("needle", "c", 3),
            ("NEEDLE", "", 3),
            ("needle", "w", 3),
            (r"\bneedle\b", "r", 3),
            (r"needle(?!\()", "r", 2),
            (r"(?<!x)needle", "r", 3),
            (r"(?<=needle )needle", "r", 1),
            (r"\b(\w+) \1\b", "r", 1),
            (r"^(?!let).*$", "r", 1),
            (r"^(?=.*needle)(?=.*\d).*$", "r", 1),
        ] {
            assert_eq!(all_in_time(pattern, flags, &text).len(), expected, "{pattern}");
        }
    }

    #[test]
    fn a_plain_text_of_any_length_can_be_searched() {
        let long = "Lorem ipsum é dolor 漢 ".repeat(40_000);
        let text = format!("x{long}y{}z{long}", long.to_uppercase());
        for (flags, expected) in [("c", 2), ("cw", 0), ("", 3)] {
            let found = all_in_time(&long, flags, &text);
            assert_eq!(found.len(), expected, "{flags}");
            assert!(found.iter().all(|range| range.len() == long.len()));
        }
        let same = "a".repeat(5_000_000);
        for flags in ["c", "", "cw", "w"] {
            for (length, end) in [(50_000, ""), (50_000, "b"), (1_000_000, ""), (64, ""), (2, "")] {
                let expected = if end.is_empty() && !flags.contains('w') { same.len() / length } else { 0 };
                let found = all_in_time(&format!("{}{end}", "a".repeat(length)), flags, &same);
                assert_eq!(found.len(), expected, "{length} {end} {flags}");
            }
        }
        assert!(Finder::new(&long, &options("r")).is_err_and(|e| e.contains("too long")));
    }

    /// Letters without any pattern to them, behind a part in which nothing happens.
    fn noise(quiet: usize, length: usize) -> String {
        let mut dice = Dice(1);
        "x".repeat(quiet) + &(0..length).map(|_| if dice.roll(2) == 0 { 'a' } else { 'b' }).collect::<String>()
    }

    #[test]
    fn a_pattern_that_is_slow_at_every_byte_stops_in_time() {
        // Thousands of ways to go on at every character.
        let text = noise(6_000_000, 3_000_000);
        let limits = Limits { time: Duration::from_millis(500), ..Limits::default() };
        for pattern in [r"a[\s\S]{1000}c", "a.{1000}c", r"a[\s\S]{1000}c(?!d)", r"a[\s\S]{1000}c*d", r"a.{1000}c*d"] {
            let found = soon(pattern, || finder(pattern, "rc").search(&text, 0..text.len(), &limits));
            assert_eq!(found.stopped, Some(Stop::TooSlow), "{pattern}");
        }
        assert_eq!(soon("the next one", || finder("a.{1000}c", "rc").next(&text, 0, false)), None);
        let near = format!("a{}c", "b".repeat(1_000)) + &text;
        assert_eq!(finder(r"a[\s\S]{1000}c", "rc").next(&near, 0, false), Some(0..1_002), "what is near by is found all the same");
    }

    #[test]
    fn a_match_near_by_does_not_hide_how_far_the_engine_reads() {
        // Each of these finds one letter, after reading all of the text.
        let text = "a".repeat(1_000_000);
        let limits = Limits { time: Duration::from_millis(500), ..Limits::default() };
        for pattern in [r"a[\s\S]*b|a", "a.*b|a", r"a[\s\S]*b|a(?!c)"] {
            let found = soon(pattern, || finder(pattern, "rc").search(&text, 0..text.len(), &limits));
            assert!(found.stopped == Some(Stop::TooSlow) && found.ranges.first() == Some(&(0..1)), "{pattern}");
        }
        let breaks = "\n".repeat(1_000_000) + "x";
        assert_eq!(all_in_time(r"\n\Z", "rc", &breaks), NONE);
        soon("taking groups from line breaks", || {
            let f = finder(r"(\n)(?=\n)", "rc");
            (0..20_000).for_each(|at| assert_eq!(f.expand(&breaks, &(at..at + 1), "$1"), "\n"));
        });
    }

    #[test]
    fn the_linear_engine_can_be_cancelled_in_the_middle() {
        let text = noise(0, 8_000_000);
        for pattern in [r"a[\s\S]{1000}c", "a.*b|a"] {
            let f = finder(pattern, "rc");
            let cancelled = || {
                let cancel = AtomicBool::new(false);
                let limits = Limits { cancel: Some(&cancel), time: Duration::from_secs(60), ..Limits::default() };
                std::thread::scope(|scope| {
                    let search = scope.spawn(|| f.search(&text, 0..text.len(), &limits).stopped);
                    std::thread::sleep(Duration::from_millis(50));
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    soon(pattern, || search.join().unwrap() == Some(Stop::Cancelled))
                })
            };
            // On a busy computer the search can be over before this thread gets its turn.
            assert!((0..8).any(|_| cancelled()), "{pattern}");
        }
    }

    #[test]
    fn one_long_line_is_no_problem() {
        let text = "word ".repeat(400_000) + "end";
        for (pattern, flags, expected) in
            [("word", "wc", 400_000), (r"\w+$", "r", 1), ("^.*$", "r", 1), (r"^.*(?<=d)\b$", "r", 1), (r"word(?= end)", "r", 1)]
        {
            assert_eq!(all_in_time(pattern, flags, &text).len(), expected, "{pattern}");
        }
    }

    #[test]
    fn text_in_other_scripts_is_no_problem() {
        let text = "βυκτραα λικα πρυγαετ θερεη λενιωυύ κοβακυ\n".repeat(40_000) + "ιγλα";
        for pattern in [r"\bιγλα\b", r"(?<!\w)ιγλα(?!\w)", r"^\w+$"] {
            let found: Vec<&str> = all_in_time(pattern, "r", &text).into_iter().map(|range| &text[range]).collect();
            assert_eq!(found, ["ιγλα"], "{pattern}");
        }
    }
}

/// Our own matcher has to agree with `fancy-regex`, which defines the syntax.
mod agreement {
    use super::*;

    fn theirs(pattern: &str, text: &str) -> Option<Vec<Range<usize>>> {
        let regex = fancy_regex::RegexBuilder::new(pattern).multi_line(true).backtrack_limit(20_000).build().ok()?;
        regex.find_iter(text).map(|m| m.map(|m| m.range()).ok()).collect()
    }

    const TEXTS: &[&str] = &["", "a", "ab", "aab ab\nabb", "aaa", "ba\n\nab", "a b_a-b", "éaé b", "abcabc\nabc", "\n", "bb aa\nb a\n"];

    #[test]
    fn written_patterns_find_the_same() {
        for pattern in [
            r"a(?=b)",
            r"a(?!b)",
            r"(?<=a)b",
            r"(?<!a)b",
            r"(a)\1",
            r"(a|ab)\1",
            r"(?>a|ab)b",
            r"a*?(?=b)",
            r"(?:a|b)*?(?=\n)",
            r"(a*)+(?!b)",
            r"(?:a?)*(?=b)",
            r"(a?)*?(?=b)",
            r"a(b)??(?!c)",
            r"a(b)*?(?!c)",
            r"(?:(a)|b)*\1",
            r"a\Kb",
            r"(?=a\Kb)",
            r"\Ga",
            r"\G(?:a|b)",
            r"(a)?(?(1)b|a)",
            r"(?:(a)?(?(1)b|a))+(?!b)",
            r"a{1,3}?(?=b)",
            r"a{2,}(?!b)",
            r"(?s).+(?=b)",
            r"(?<=a)\>",
            r"(?<!b)\<",
            r"(?:(?!b).)*",
            r"(?:(?!b).)+?",
            r"\b(?=a)",
            r"\B(?!a)",
            r"(?<=^|\s)a",
            r"(?<=\b)a",
            r"a{2,3}(?!a)",
            r"(?:ab){1,2}(?!c)",
            r"(?:ab){0,2}?(?=a)",
            r"(\w)(\w)?(?!\2)",
            r"(?<=(a))b\1?",
            r"(?s).*(?=b)",
            r"(?s).+?(?=b)",
            r"(?i)(A)\1",
            r"(?!)",
            r"(?=)",
            r"(a)(?=.*\1)",
            r"^(?=(a*))\1",
            r"(?:a(?=b)|b(?=a))+",
        ] {
            let ours = finder(pattern, "rc");
            assert!(matches!(ours.engine, Engine::Backtrack { .. }), "{pattern}");
            for text in TEXTS {
                let expected = theirs(pattern, text).unwrap_or_else(|| panic!("{pattern} on {text:?}"));
                assert_eq!(ours.find_all(text), expected, "{pattern} on {text:?}");
            }
        }
    }

    impl Dice {
        fn pattern(&mut self, depth: usize) -> String {
            let kind = self.roll(if depth == 0 { 8 } else { 18 });
            if let Some(atom) = ["a", "a", "b", ".", r"\w", r"\b", "[^a]", r"\1"].get(kind) {
                return atom.to_string();
            }
            let inner = self.pattern(depth - 1);
            match kind {
                8 | 9 => inner + &self.pattern(depth - 1),
                10 => format!("(?:{inner}|{})", self.pattern(depth - 1)),
                11 => format!("({inner})"),
                12 => format!("(?:{inner})*"),
                13 => format!("(?:{inner})+?"),
                14 => format!("(?:{inner}){{1,2}}"),
                15 => format!("(?={inner})"),
                16 => format!("(?!{inner})"),
                _ => format!("(?>{inner})"),
            }
        }
    }

    #[test]
    fn generated_patterns_find_the_same() {
        let mut dice = Dice(7);
        let mut compared = 0;
        for _ in 0..6_000 {
            let pattern = dice.pattern(4);
            let Ok(ours) = Finder::new(&pattern, &options("rc")) else { continue };
            if !matches!(ours.engine, Engine::Backtrack { .. }) {
                continue;
            }
            for text in TEXTS {
                let Some(expected) = theirs(&pattern, text) else { continue };
                assert_eq!(ours.try_find_all(text).as_deref(), Ok(expected.as_slice()), "{pattern} on {text:?}");
                compared += 1;
            }
        }
        assert!(compared > 10_000, "only {compared} comparisons");
    }

    #[test]
    fn no_pattern_makes_the_parser_panic() {
        let pieces = [
            "(", ")", "[", "]", "{", "}", "?", "*", "+", "\\", "|", "^", "$", "é", "a", "1", ",", "<", ">", "=", "!", ":", "'", "-", "x", "p", "k",
            "P", "#", "漢", " ",
        ];
        let mut dice = Dice(11);
        for _ in 0..60_000 {
            let pattern: String = (0..1 + dice.roll(9)).map(|_| pieces[dice.roll(pieces.len())]).collect();
            if let Ok(finder) = Finder::new(&pattern, &options("r")) {
                finder.search("aé漢 (a)\nxx", 0..12, &Limits::default());
            }
        }
    }
}
