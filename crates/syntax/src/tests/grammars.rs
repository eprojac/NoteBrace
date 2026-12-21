//! What the format of a language file promises, with small languages made up for it.

use super::checks::{lex_with, registry_of};
use crate::lexer::run;
use crate::scope::Scope;
use crate::{FoldStyle, LangId};

/// A grammar that colours `if` and numbers.
const GRAMMAR: &str = "
lists.control = 'if'
contexts.main.rules = [{ words = 'control', scope = 'keyword-control' }, { match = '[0-9]+', scope = 'number' }]
";

fn if_and_ten() -> [(String, Scope); 2] {
    [("if".to_string(), Scope::KeywordControl), ("10".to_string(), Scope::Number)]
}

#[test]
fn a_mistake_is_named_and_the_other_rules_still_count() {
    let lists: String = (0..64).map(|i| format!("lists.l{i} = 'x'\n")).collect();
    for (mistake, problem) in [
        ("contexts.main.before = [{ scope = 'comment' }]", "main: a rule that matches nothing"),
        ("contexts.main.before = [{ include = 'nowhere' }]", "include of unknown context \"nowhere\""),
        ("contexts.main.before = [{ include = 'main' }]", "context \"main\" includes itself"),
        ("contexts.main.before = [{ words = 'nowhere' }]", "main: unknown list \"nowhere\""),
        ("contexts.main.before = [{ chars = '.', push = 'nowhere' }]", "main: unknown context \"nowhere\""),
        ("contexts.main.before = [{ chars = '.', push = 'nowhere:' }]", "main: unknown language \"nowhere\""),
        ("contexts.main.before = [{ match = 'x', captures = { one = 'comment' } }]", "main: capture \"one\" is not a number"),
        ("contexts.main.before = [{ match = 'x', symbol = 'sign' }]", "main: unknown symbol kind \"sign\""),
        ("contexts.main.before = [{ match = '@{nowhere}' }]", "main: no variable called \"nowhere\""),
        ("contexts.main.before = [{ match = '(.' }]", "main: error parsing"),
        ("contexts.main.before = [{ match = '(.', captures = { 1 = 'comment' } }]", "bad captures \"(.\""),
        ("contexts.main.before = [{ chars = '.', followed_by = '(.' }]", "main: error parsing"),
        ("contexts.main.until = '(.'", "main: bad until \"(.\""),
        ("extends = ['nowhere']", "cannot extend \"nowhere\""),
        ("extends = ['odd']", "cannot extend \"odd\""),
        ("initial = ['nowhere']", "initial: unknown context \"nowhere\""),
        (&lists, "more than 64 word lists"),
    ] {
        let registry = registry_of(&[("odd", &format!("\n#---\n{mistake}\n{GRAMMAR}"))]);
        let problems = registry.problems();
        assert!(problems.iter().any(|p| p.starts_with(&format!("odd: {problem}"))), "{mistake}\n{problem}\n{problems:#?}");
        assert_eq!(lex_with(registry, "odd", "a if 10"), if_and_ten(), "{mistake}");
    }
}

#[test]
fn a_part_of_a_file_that_cannot_be_read_leaves_the_other_part() {
    let odd_grammar = "name = 'Odd'\nfold_headings = true\nindent.increase = '('\n#---\ncontexts.main.rulez = []";
    let registry = registry_of(&[("grammar", odd_grammar), ("header", &format!("name = 1\n#---\n{GRAMMAR}"))]);
    let [_, grammar, header] = registry.languages() else { panic!("{:?}", registry.languages()) };
    assert_eq!((grammar.name.as_str(), grammar.fold), ("Odd", FoldStyle::Heading));
    assert!(grammar.indent.increase.is_none(), "a rule for the indentation that is no regex does not count");
    assert!(registry.problems().iter().any(|p| p.contains("unknown field `rulez`")), "{:?}", registry.problems());
    assert_eq!(lex_with(registry, "grammar", "if 10"), []);
    assert_eq!((header.key.as_str(), header.name.as_str()), ("header", "header"), "its key is all that is known of it");
    assert_eq!(lex_with(registry, "header", "if 10"), if_and_ten());
}

#[test]
fn an_unknown_word_for_a_closer_is_answered_with_the_known_ones() {
    let problems = |closer: &str| registry_of(&[("odd", &format!("\n#---\ncontexts.main.rules = [{{ closer = '{closer}' }}]"))]).problems();
    let answer = problems("somewhere").concat();
    for known in ["here", "line", "indented-line", "line-start", "fence", "opener"] {
        assert!(answer.contains(&format!("`{known}`")), "{answer}");
        assert!(problems(known).is_empty(), "{known}");
    }
}

#[test]
fn languages_that_begin_in_each_other_do_not_go_round_for_ever() {
    let begin_in = |other: &str| format!("\n#---\ninitial = ['{other}:']\n{GRAMMAR}");
    let registry = registry_of(&[("one", &begin_in("two")), ("two", &begin_in("one"))]);
    assert_eq!(registry.initial_state(LangId(1)).depth(), 1);
    assert_eq!(lex_with(registry, "one", "a if 10"), if_and_ten());
}

#[test]
fn characters_with_a_condition_count_only_where_it_holds() {
    let registry = registry_of(&[("odd", "\n#---\ncontexts.main.rules = [{ chars = '=:', after = ['a'], scope = 'operator' }]")]);
    assert_eq!(lex_with(registry, "odd", "= b= a: a"), [(":".to_string(), Scope::Operator)]);
}

#[test]
fn characters_that_open_or_close_a_context_count_one_by_one() {
    let open = "{ chars = '(', scope = 'bracket', push = 'inside' }";
    let close = "{ chars = ')', scope = 'bracket', pop = true }";
    let contexts = format!("contexts.main.rules = [{open}]\ncontexts.inside = {{ scope = 'string', rules = [{open}, {close}] }}");
    let registry = registry_of(&[("odd", &format!("\n#---\n{contexts}"))]);
    let tokens = lex_with(registry, "odd", "a((b)c)d");
    let inside: Vec<&str> = tokens.iter().filter(|(_, scope)| *scope == Scope::String).map(|(text, _)| text.as_str()).collect();
    assert_eq!(inside, ["b", "c"]);
}

#[test]
fn a_rule_cannot_close_the_outermost_context() {
    let registry = registry_of(&[("odd", "\n#---\ncontexts.main.rules = [{ chars = '}', scope = 'bracket', pop = 2 }]")]);
    let before = registry.initial_state(LangId(1));
    let mut tokens = Vec::new();
    assert_eq!(run(registry, &before, "} a }", &mut tokens, None), before);
    assert_eq!(tokens.iter().map(|t| (t.start, t.scope)).collect::<Vec<_>>(), [(0, Scope::Bracket), (4, Scope::Bracket)]);
}

#[test]
fn contexts_that_hand_a_character_to_each_other_for_ever_are_passed_by() {
    let contexts = "contexts.main = { otherwise = 'other', rules = [{ chars = ';', scope = 'punctuation' }] }\ncontexts.other.otherwise = 'main'";
    let registry = registry_of(&[("odd", &format!("\n#---\n{contexts}"))]);
    let mark = || (";".to_string(), Scope::Punctuation);
    assert_eq!(lex_with(registry, "odd", "\u{e9};x;"), [mark(), mark()]);
}
