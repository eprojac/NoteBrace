//! HTML and what lives in it, XML, Markdown, LaTeX.

use super::checks::{expect, expect_none, lang, outline};
use crate::registry::registry;
use crate::scope::Scope::*;
use crate::{initial_state, lex_line};

#[test]
fn html_tags_attributes_entities_and_comments() {
    let text = "<!DOCTYPE html>\n<!-- c\n-->\n<body id=\"main\" data-x='1' disabled>\nText &amp; a < b\n<my-el href=a.css/>\n</body>";
    expect(
        "html",
        text,
        &[
            ("<!DOCTYPE", Keyword),
            ("html", Constant),
            ("<!-- c", Comment),
            ("-->", Comment),
            ("<", Punctuation),
            ("body", Tag),
            ("id", TagAttribute),
            ("=", Operator),
            ("\"main\"", String),
            ("data-x", TagAttribute),
            ("'1'", String),
            ("disabled", TagAttribute),
            ("&amp;", Constant),
            ("my-el", Tag),
            ("body", Tag),
        ],
    );
    assert_eq!(outline("html", text), ["tag main 0"]);
}

#[test]
fn html_scripts_and_styles_end_at_their_tag_whatever_is_open() {
    let text = "<style>\na:hover { color: red\n</style>\n<script>\nconst s = `x </scr ${f(\n  </script>\n<b>x</b>";
    expect(
        "html",
        text,
        &[
            ("style", Tag),
            (":hover", Attribute),
            ("color", Property),
            ("red", Constant),
            ("style", Tag),
            ("script", Tag),
            ("const", Storage),
            ("`x </scr", String),
            ("${", StringInterpolation),
            ("f", Function),
            ("script", Tag),
            ("b", Tag),
            ("b", Tag),
        ],
    );
}

#[test]
fn html_chooses_the_language_of_a_script_by_its_type() {
    expect("html", "<script type=\"application/json\">{\"a\": 1}</script>", &[("\"a\"", Property), ("1", Number), ("script", Tag)]);
    expect("html", "<script lang=\"ts\">let a: number = 1;</script>", &[("let", Storage), ("number", Type), ("1", Number), ("script", Tag)]);
    expect("html", "<script type=\"text/template\"><b>x</b></script>", &[("b", Tag), ("b", Tag), ("script", Tag)]);
    expect("html", "<style lang=\"scss\">$a: 1px; // c\n</style>", &[("$a", Variable), ("// c", Comment), ("style", Tag)]);
    expect(
        "html",
        "<p onclick=\"go('x')\" style=\"margin: 0\" class=\"c\">",
        &[("go", Function), ("'x'", String), ("margin", Property), ("0", Number), ("\"c\"", String)],
    );
}

#[test]
fn the_state_names_the_innermost_language() {
    let mut out = Vec::new();
    let name = |lines: &[&str], key: &str| {
        let mut state = initial_state(lang(key));
        lines.iter().for_each(|line| state = lex_line(&state, line, &mut out));
        registry().get(state.language()).key.clone()
    };
    let mut name = name;
    assert_eq!(name(&["<p>"], "html"), "html");
    assert_eq!(name(&["<script>", "let a;"], "html"), "javascript");
    assert_eq!(name(&["<script>", "let a;", "</script>"], "html"), "html");
    assert_eq!(name(&["<style>"], "html"), "css");
    assert_eq!(name(&["text", "```rust", "fn a() {"], "markdown"), "rust");
    assert_eq!(name(&["text", "```rust", "fn a() {", "```"], "markdown"), "markdown");
    assert_eq!(name(&["a:", "\techo \\"], "makefile"), "shell");
}

#[test]
fn vue_directives_and_mustaches_hold_code() {
    let text = "<template>\n<div v-if=\"a && b\" :class=\"{ x: y }\" @click=\"go('x')\" id=\"q\">{{ name | upper }} x</div>\n</template>\n<script setup lang=\"ts\">\nconst a: number = 1\n</script>\n<style lang=\"scss\" scoped>\n.a { .b { color: $c } }\n</style>";
    expect(
        "vue",
        text,
        &[
            ("v-if", KeywordControl),
            ("&&", Operator),
            (":class", KeywordControl),
            ("@click", KeywordControl),
            ("go", Function),
            ("\"q\"", String),
            ("{{", StringInterpolation),
            ("|", Operator),
            ("}}", StringInterpolation),
            ("div", Tag),
            ("setup", TagAttribute),
            ("const", Storage),
            ("scoped", TagAttribute),
            (".b", TagAttribute),
            ("$c", Variable),
            ("style", Tag),
        ],
    );
}

#[test]
fn svelte_blocks_and_expressions() {
    let text = "<script>let x = 1;</script>\n{#if x > 1}<p on:click={go} class=\"a {b}\">{x + 1}</p>{:else if y}{/if}\n{#each items as item (item.id)}{item}{/each}";
    expect(
        "svelte",
        text,
        &[
            ("let", Storage),
            ("#if", KeywordControl),
            (">", Operator),
            ("p", Tag),
            ("on", KeywordControl),
            ("click", TagAttribute),
            ("{", Bracket),
            ("+", Operator),
            (":else if", KeywordControl),
            ("/if", KeywordControl),
            ("#each", KeywordControl),
            ("as", KeywordOperator),
            ("id", Property),
            ("/each", KeywordControl),
        ],
    );
}

#[test]
fn xml_namespaces_declarations_and_cdata() {
    let text = "<?xml version=\"1.0\"?>\n<!DOCTYPE note [ <!ENTITY a \"b\"> ]>\n<svg:g xmlns:svg=\"http://x\" id='a1'>\n t &amp; <![CDATA[ <x>\n ]]>\n <path d=\"M0\"/></svg:g>";
    expect(
        "xml",
        text,
        &[
            ("xml", Keyword),
            ("version", TagAttribute),
            ("<!DOCTYPE", Keyword),
            ("<!ENTITY", Keyword),
            ("\"b\"", String),
            ("svg", Namespace),
            ("g", Tag),
            ("xmlns", Namespace),
            ("svg", TagAttribute),
            ("&amp;", Constant),
            ("<![CDATA[", Punctuation),
            ("<x>", String),
            ("]]>", Punctuation),
            ("path", Tag),
            ("\"M0\"", String),
            ("g", Tag),
        ],
    );
}

#[test]
fn markdown_inline_marks() {
    expect(
        "markdown",
        "Some **bold** text, *it* and __b__ and _i_ ~~s~~ `x` ``a`b`` snake_case_name \\* ***both***",
        &[
            ("**bold**", Bold),
            ("*it*", Italic),
            ("__b__", Bold),
            ("_i_", Italic),
            ("~~s~~", Strike),
            ("`x`", Code),
            ("``a`b``", Code),
            ("\\*", StringEscape),
            ("***both***", Bold),
        ],
    );
    expect(
        "markdown",
        "**bold *nested* x** *a **b** c*",
        &[("**bold", Bold), ("*nested*", Italic), ("x**", Bold), ("*a", Italic), ("**b**", Bold), ("c*", Italic)],
    );
    for plain in ["a * b * c", "2 ** 3", "**open", "_open", "snake_case_name and __init__.py_x", "a ` b"] {
        expect_none("markdown", plain, Italic);
        expect_none("markdown", plain, Code);
    }
}

#[test]
fn markdown_links_images_and_references() {
    expect(
        "markdown",
        "[link](http://x.y/(z) \"t\") ![img](a.png) [r][ref] [^1] <http://a.b> https://q.w/e?x=1, &amp;\n[ref]: http://x.y \"T\"",
        &[
            ("link", String),
            ("http://x.y/(z)", Link),
            ("\"t\"", String),
            ("img", String),
            ("a.png", Link),
            ("ref", Label),
            ("^1", Label),
            ("http://a.b", Link),
            ("https://q.w/e?x=1", Link),
            ("&amp;", Constant),
            ("ref", Label),
            ("http://x.y", Link),
            ("\"T\"", String),
        ],
    );
}

#[test]
fn markdown_fences_embed_the_language_they_name() {
    let text = "```rust\nfn main() { \"x\" }\n```\n~~~~ python title=\"x\"\n```\ndef f(): '''unclosed\n~~~~\n```nolang\n*x*\n```\nafter *it*";
    expect(
        "markdown",
        text,
        &[
            ("```rust", Code),
            ("fn", Storage),
            ("main", FunctionDef),
            ("```", Code),
            ("~~~~ python title=\"x\"", Code),
            ("def", Storage),
            ("'''unclosed", String),
            ("~~~~", Code),
            ("```nolang", Code),
            ("*x*", Code),
            ("```", Code),
            ("*it*", Italic),
        ],
    );
    expect(
        "markdown",
        "- ```js\n  let x = 1;\n  ```\n- *b*",
        &[("-", ListMarker), ("```js", Code), ("let", Storage), ("```", Code), ("-", ListMarker), ("*b*", Italic)],
    );
}

#[test]
fn markdown_blocks() {
    let text = "---\ntitle: x\n---\n- item **b**\n  * [x] nested\n    1. deep\n> quote *x* `c`\n\n    code\n\ntext\n    not code\n\n***\n| a | b |\n|---|:-:|\n| `x|y` | 2 |\n<div class=\"a\">*x*</div> <!-- c\n--> after";
    expect(
        "markdown",
        text,
        &[
            ("---", Punctuation),
            ("title", Property),
            ("---", Punctuation),
            ("-", ListMarker),
            ("**b**", Bold),
            ("* [x]", ListMarker),
            ("1.", ListMarker),
            ("> quote", Quote),
            ("*x*", Italic),
            ("`c`", Code),
            ("code", Code),
            ("not code", Text),
            ("***", Punctuation),
            ("|---|:-:|", Punctuation),
            ("`x|y`", Code),
            ("div", Tag),
            ("\"a\"", String),
            ("*x*", Italic),
            ("<!-- c", Comment),
            ("-->", Comment),
        ],
    );
}

#[test]
fn markdown_text_under_a_list_item_is_not_code() {
    let text = "- one\n\n    para *x*\n    - two\n\n        two *y*\n- three\n\ntext\n\n    code *z*";
    expect("markdown", text, &[("-", ListMarker), ("*x*", Italic), ("-", ListMarker), ("*y*", Italic), ("-", ListMarker), ("code *z*", Code)]);
}

#[test]
fn markdown_outline_is_the_headings() {
    let text = "---\ntitle: x\n---\n# Title `code` ##\nSetext\n======\nSecond *one*\n---\n\n### Deep\n#nothead\n```python\n# no\ndef f(): pass\n```\n## Last\n# ";
    assert_eq!(
        outline("markdown", text),
        ["heading Title `code` 0", "heading Setext 0", "heading Second *one* 1", "heading Deep 2", "heading Last 1"]
    );
}

#[test]
fn latex_sections_math_and_verbatim() {
    let text = "\\documentclass[12pt]{article} % c\n\\newcommand{\\foo}[1]{\\textbf{#1 x}}\n\\begin{document}\n\\section{Intro \\emph{here}} 50\\% \\label{sec:a}\n\\subsection*{Sub}\nLet $x^2 + \\alpha_1$ see \\ref{sec:a}.\n\\begin{equation}\n  E = 2 \\text{if }\n\\end{equation}\n\\begin{verbatim}\n \\section{no} $x$\n\\end{verbatim}\n\\[ 1 \\] \\verb|a\\b| \\item one\n\\end{document}";
    expect(
        "latex",
        text,
        &[
            ("\\documentclass", Keyword),
            ("article", String),
            ("% c", Comment),
            ("\\newcommand", Storage),
            ("\\foo", FunctionDef),
            ("#1", VariableParameter),
            ("\\begin", KeywordControl),
            ("document", Type),
            ("\\section", Keyword),
            ("Intro \\emph{here}", Heading),
            ("\\%", StringEscape),
            ("sec:a", Label),
            ("$", Punctuation),
            ("x", Variable),
            ("2", Number),
            ("\\alpha", Constant),
            ("$", Punctuation),
            ("equation", Type),
            ("E", Variable),
            ("\\end{equation}", KeywordControl),
            ("\\section{no} $x$", Code),
            ("\\end{verbatim}", KeywordControl),
            ("1", Number),
            ("a\\b", Code),
            ("\\item", ListMarker),
            ("\\end", KeywordControl),
        ],
    );
    assert_eq!(outline("latex", text), ["heading Intro \\emph{here} 0", "heading Sub 1"]);
}

#[test]
fn php_runs_inside_html_and_inside_scripts() {
    let text = "<p class=\"<?= $c ?>\"><?php if ($a): ?>x<?php endif; ?></p>\n<script>var a = <?php echo f($x); // c ?>; let b = 1;</script>";
    expect(
        "php",
        text,
        &[
            ("p", Tag),
            ("\"", String),
            ("<?=", Punctuation),
            ("$c", Variable),
            ("?>", Punctuation),
            ("if", KeywordControl),
            ("endif", KeywordControl),
            ("p", Tag),
            ("var", Storage),
            ("echo", Keyword),
            ("f", Function),
            ("// c", Comment),
            ("let", Storage),
            ("1", Number),
            ("script", Tag),
        ],
    );
}

#[test]
fn php_classes_strings_and_heredocs() {
    let text = "<?php\nnamespace App\\Models;\n#[Route('/x')]\nfinal class User extends Model {\n  const MAX = 3;\n  public function __construct(private int $id) {\n    $s = \"a {$this->x['b']} $y[0] \\n\";\n    return static::create(size: 3) ?? self::MAX;\n  }\n}\n$t = <<<EOT\n text $a\n EOT . 'x';\n$n = <<<'N'\nraw $a\nN;\nnew \\DateTime();";
    expect(
        "php",
        text,
        &[
            ("App\\Models", Namespace),
            ("#[Route(", Attribute),
            ("final", StorageModifier),
            ("User", TypeDef),
            ("Model", Type),
            ("MAX", Constant),
            ("__construct", FunctionDef),
            ("$id", VariableParameter),
            ("{", StringInterpolation),
            ("$this", VariableLanguage),
            ("'b'", String),
            ("}", StringInterpolation),
            ("$y[0]", StringInterpolation),
            ("\\n", StringEscape),
            ("size", VariableParameter),
            ("MAX", Constant),
            ("<<<EOT", String),
            ("$a", StringInterpolation),
            ("EOT", String),
            ("'x'", String),
            ("raw $a", String),
            ("N", String),
            ("new", KeywordOperator),
            ("\\DateTime", Type),
        ],
    );
    assert_eq!(outline("php", text), ["module App\\Models 0", "type User 0", "constant MAX 1", "method __construct 1"]);
}
