//! Snippets made to confuse: marks of comments in strings, quotes in comments, nesting, and signs with
//! two meanings. Each was once wrong or could easily become so.

use super::checks::{expect, lang, outline};
use crate::scope::Scope::{self, *};
use crate::{initial_state, lex_line};

type Case = (&'static str, &'static str, &'static [(&'static str, Scope)]);

/// The tokens have to appear in this order, and nothing may be left open at the end.
#[track_caller]
fn check_all(cases: &[Case]) {
    for (key, text, wanted) in cases {
        expect(key, text, wanted);
        let start = initial_state(lang(key));
        let mut tokens = Vec::new();
        let end = text.split('\n').fold(start.clone(), |state, line| lex_line(&state, line, &mut tokens));
        assert!(end.depth() <= start.depth(), "{key} {text:?} leaves something open");
    }
}

#[test]
fn a_slash_divides_after_a_value_and_starts_a_regex_elsewhere() {
    check_all(&[
        ("javascript", "i++ / 2; y = 4 / 2; j-- / k / l", &[("2", Number), ("4", Number), ("2", Number), ("/", Operator), ("/", Operator)]),
        ("javascript", "a; // ok\n/x'y/.test(b)", &[("// ok", Comment), ("/x'y/", StringRegex), ("test", Function)]),
        ("javascript", "x = a // c\n  / 7 / 2", &[("// c", Comment), ("/", Operator), ("7", Number), ("/", Operator), ("2", Number)]),
        ("javascript", "if (x) /re'/.exec(y); (b + c) / 2 / 1", &[("/re'/", StringRegex), ("2", Number), ("1", Number)]),
        ("javascript", "x => /[/\"]\\//g; a[0] / 2", &[("/[/\"]", StringRegex), ("2", Number)]),
        ("typescript", "let n = a! / 2; let r = /\"/", &[("2", Number), ("/\"/", StringRegex)]),
        ("ruby", "w = a[1] / 2; puts /a\"/.match(x); v = x.y / 3", &[("2", Number), ("/a\"/", StringRegex), ("3", Number)]),
        (
            "ruby",
            "if /=/n.match(x); y /= 2; t /=/o =~ u; z / 3",
            &[("/=/n", StringRegex), ("match", Function), ("2", Number), ("/=/o", StringRegex), ("3", Number)],
        ),
        (
            "javascript",
            "export default /a\"b/; c && /\"/; [/'/]; 1",
            &[("/a\"b/", StringRegex), ("/\"/", StringRegex), ("/'/", StringRegex), ("1", Number)],
        ),
        ("perl", "$n = $x / 2; $m = split /,/, $x; $l = $x{a} / 4;", &[("2", Number), ("/,/", StringRegex), ("4", Number)]),
        ("swift", "let a = x / y / z; let re = /a\"b/", &[("/", Operator), ("/a\"b/", StringRegex)]),
    ]);
}

#[test]
fn templates_in_templates_find_their_way_out() {
    check_all(&[
        (
            "javascript",
            "`a ${b + `c ${d + `e ${f({ g: \"}\" })} h`} i`} j`; 1",
            &[("`a", String), ("`c", String), ("`e", String), ("\"}\"", String), ("h`", String), ("i`", String), ("j`", String), ("1", Number)],
        ),
        ("javascript", "`${/}/.test(x)}`; 1", &[("/}/", StringRegex), ("`", String), ("1", Number)]),
        (
            "python",
            "f\"{x!r:>{w}} {'#'} {{no}} {d['k']}\" # c",
            &[("f\"", String), ("{", StringInterpolation), ("'#'", String), ("{{", StringEscape), ("'k'", String), ("# c", Comment)],
        ),
        ("python", "f'{f\"{f'{1 + 1}'}\"}' # c", &[("1", Number), ("1", Number), ("# c", Comment)]),
        (
            "python",
            "f\"\"\"\n{x:{'>'}10} a {\n  y + 1\n} \"q\"\n\"\"\"; 1",
            &[("'>'", String), ("1", Number), ("\"q\"", String), ("\"\"\"", String), ("1", Number)],
        ),
        (
            "kotlin",
            "\"a $b ${c.d(\"x ${e} }\")} \\$no\" // c",
            &[("$b", StringInterpolation), ("\"x", String), ("\\$", StringEscape), ("// c", Comment)],
        ),
        (
            "swift",
            "\"a \\(b + \"c \\(d)\") e\"; #\"raw \\n \\#(x) \"q\" \"#; 1",
            &[("\\(", StringInterpolation), ("\\#(", StringInterpolation), ("1", Number)],
        ),
        (
            "csharp",
            "$\"x {{z}} {(b ? \"c\" : \"d\")} {f($\"n{m}\")}\"; 1",
            &[("{{", StringEscape), ("\"c\"", String), ("\"d\"", String), ("1", Number)],
        ),
        ("ruby", "\"x #{y + \"z #{w}\"} # no\" # c", &[("\"x", String), ("\"z", String), ("# no\"", String), ("# c", Comment)]),
        ("elixir", "\"a #{y <> \"n #{z}\"} # no\" # c", &[("\"a", String), ("\"n", String), ("# no\"", String), ("# c", Comment)]),
        ("dart", "'a ${c.d('x ${e}')} \\$'; r'raw \\'; 1", &[("'x", String), ("\\$", StringEscape), ("r'raw \\'", String), ("1", Number)]),
        ("scala", "s\"a ${c.d(\"x\")} $$\"; 1", &[("\"x\"", String), ("1", Number)]),
        (
            "shell",
            "a=\"x ${c:-\"d\"} $(echo \"n $(ls)\")\" # c",
            &[("\"d\"", String), ("echo", Function), ("\"n", String), ("ls", Function), ("\"", String), ("# c", Comment)],
        ),
        ("powershell", "\"x $($c.d + \"n\") `\"\" # c", &[("\"n\"", String), ("`\"", StringEscape), ("# c", Comment)]),
        ("hcl", "a = \"b ${c ? \"d\" : \"${e}\"} $${no}\" # c", &[("\"d\"", String), ("$${", StringEscape), ("# c", Comment)]),
    ]);
}

#[test]
fn comments_nest_only_where_the_language_says_so() {
    check_all(&[
        ("rust", "/* a /* b */ \"c */ fn x() {}", &[("/* a /* b */ \"c */", Comment), ("fn", Storage)]),
        ("swift", "/* a /* b */ c */ let", &[("/* a /* b */ c */", Comment), ("let", Storage)]),
        ("haskell", "{- a {- b -} c -} 1 --> 2\n--- c", &[("{- a {- b -} c -}", Comment), ("2", Number), ("--- c", Comment)]),
        ("c", "/* a /* b */ int x;", &[("/* a /* b */", Comment), ("int", Type)]),
        ("java", "/* a /* b */ int x;", &[("/* a /* b */", Comment), ("int", Type)]),
        ("javascript", "/* a /* b */ let x", &[("/* a /* b */", Comment), ("let", Storage)]),
        ("lua", "--[==[ x ]] y ]==] local", &[("--[==[ x ]] y ]==]", Comment), ("local", Storage)]),
        ("rust", "\"/* no */ // no\"; /* c */ 'x'; '\"'; 1", &[("\"/* no */ // no\"", String), ("/* c */", Comment), ("1", Number)]),
    ]);
}

#[test]
fn unfinished_strings_end_where_the_language_ends_them() {
    check_all(&[
        ("javascript", "let a = 'open\nlet b", &[("'open", String), ("let", Storage)]),
        ("c", "char *u = \"open\n;int x;", &[("\"open", String), ("int", Type)]),
        ("java", "String t = \"open\n;int a;", &[("\"open", String), ("int", Type)]),
        ("python", "a = \"open # no\nb = 1", &[("\"open # no", String), ("1", Number)]),
        ("go", "u := \"open\nvar x", &[("\"open", String), ("var", Storage)]),
        ("css", "a { b: \"open\nc: d }", &[("b", Property), ("\"open", String), ("c", Constant)]),
        ("toml", "a = \"open\nb = 1", &[("\"open", String), ("b", Property)]),
        ("json", "[\"open\n, 1]", &[("\"open", String), ("1", Number)]),
        ("rust", "let w = \"multi\nline // still\"; 1", &[("\"multi", String), ("line // still\"", String), ("1", Number)]),
    ]);
}

#[test]
fn raw_strings_and_here_documents_end_at_their_own_mark() {
    check_all(&[
        (
            "rust",
            "r#\"quote \" and \"#; r##\"a \"# b\"##; br\"\\\"; r#type",
            &[("r#\"quote \" and \"#", String), ("r##\"a \"# b\"##", String), ("br\"\\\"", String)],
        ),
        ("cpp", "R\"x(a )\" \" )x\"; int", &[("R\"x(a )\" \" )x\"", String), ("int", Type)]),
        ("csharp", "@\"c:\\dir\\\"; $\"{a}\"; int", &[("@\"c:\\dir\\\"", String), ("int", Type)]),
        ("r", "r\"(raw \"q\" \\)\"; R\"---(a)--)---\"; 1", &[("r\"(raw \"q\" \\)\"", String), ("R\"---(a)--)---\"", String), ("1", Number)]),
        (
            "shell",
            "cat <<A <<'B' | grep x\none $a\nA\ntwo $b\nB\nls",
            &[("grep", Function), ("$a", Variable), ("A", String), ("two $b", String), ("B", String), ("ls", Function)],
        ),
        (
            "ruby",
            "a.b %[\n  c #{d} [e]\n]; f %{ g }; h = i % 2",
            &[("%[", String), ("#{", StringInterpolation), ("[e]", String), ("%{ g }", String), ("2", Number)],
        ),
        (
            "shell",
            "x=`case $a in b) c;; esac`; y=1 # z",
            &[("case", KeywordControl), ("c", Function), ("esac", KeywordControl), ("y", Variable), ("# z", Comment)],
        ),
        ("shell", "cat <<'E N'\n$a\nE N\nls", &[("$a", String), ("E N", String), ("ls", Function)]),
        (
            "ruby",
            "a = <<~X + f(<<-'B')\n  t #{y}\n  X\n  #{no}\n  B\n1",
            &[("#{", StringInterpolation), ("X", String), ("#{no}", String), ("B", String), ("1", Number)],
        ),
        ("perl", "print <<\"E\" . <<'R', 1;\n$x\nE\n$no\nR\n2", &[("1", Number), ("$x", StringInterpolation), ("$no", String), ("2", Number)]),
        ("php", "<?php $x = <<<EOT\n  t $y \"q\"\n  EOT . 'a'; ?>", &[("$y", StringInterpolation), ("\"q\"", String), ("'a'", String)]),
        (
            "sql",
            "create function f() returns int as $b$ begin return 'x'; end $b$; select 1",
            &[("f", FunctionDef), ("$b$", String), ("begin", KeywordControl), ("$b$", String), ("select", Keyword)],
        ),
    ]);
}

#[test]
fn a_backslash_ends_a_string_of_standard_sql_but_escapes_in_mysql() {
    check_all(&[
        ("sql", "x LIKE '%a\\' AND y = 2", &[("'%a\\'", String), ("AND", KeywordOperator), ("2", Number)]),
        (
            "sql",
            "x LIKE 'a\\_b' ESCAPE '\\' AND y = 'c'",
            &[("ESCAPE", KeywordOperator), ("'\\'", String), ("AND", KeywordOperator), ("'c'", String)],
        ),
        ("sql", "select 'it\\'s', 2", &[("\\'", StringEscape), ("s'", String), ("2", Number)]),
    ]);
}

#[test]
fn a_quote_may_be_a_lifetime_a_digit_separator_or_a_prime() {
    check_all(&[
        (
            "rust",
            "impl<'a> F<'a> for &'a str { } let c: char = 'a'; 'x: loop { break 'x; } '\\''",
            &[("'a", Label), ("'a", Label), ("'a", Label), ("'a'", String), ("loop", KeywordControl), ("'", String)],
        ),
        ("cpp", "int i = 1'000'000; char c = 'x';", &[("1'000'000", Number), ("'x'", String)]),
        ("haskell", "f' x' = 'a' : g' \"b\"", &[("f'", FunctionDef), ("'a'", String), ("\"b\"", String)]),
        ("html", "<p>it's</p><b c='d'>", &[("p", Tag), ("b", Tag), ("'d'", String)]),
    ]);
}

#[test]
fn angle_brackets_compare_or_hold_types() {
    check_all(&[
        ("rust", "a < b && c > d; Vec::<Vec<u8>>::new()", &[("<", Operator), (">", Operator), ("Vec", Type), ("u8", Type), ("new", Function)]),
        ("typescript", "if (a < b && c > (d)) {} f<string>(x)", &[("<", Operator), (">", Operator), ("string", Type)]),
        (
            "tsx",
            "const g = <T,>(x: T) => <Foo<T> a={x}>{x < 1}</Foo>; 1",
            &[("Foo", Tag), ("T", Type), ("a", TagAttribute), ("1", Number), ("Foo", Tag), ("1", Number)],
        ),
        (
            "jsx",
            "<a b={() => c > d}>e > f {g ? <b>it's</b> : \"}\"} // text</a>; 1",
            &[("a", Tag), ("b", TagAttribute), ("b", Tag), ("\"}\"", String), ("a", Tag), ("1", Number)],
        ),
        ("java", "Map<String, List<? extends T>> m; if (a < b && c > d) { }", &[("Map", Type), ("List", Type), ("<", Operator), (">", Operator)]),
    ]);
}

#[test]
fn macros_in_place_of_a_semicolon_end_the_value_before_them() {
    let text = "ITEM(A) = {\n    ONE(A, b),\n} ITEM_END(A)\n\nLIST(B) =\n    TWO(B)\nLIST_END(B)\n\nint f(int x) {\n  return x;\n}";
    assert_eq!(outline("c", text), ["function f 0"]);
    check_all(&[("c", text, &[("ITEM_END", Macro), ("LIST_END", Macro), ("f", FunctionDef), ("x", VariableParameter)])]);
}

#[test]
fn every_part_of_an_if_begins_with_what_was_open_before() {
    check_all(&[
        (
            "c",
            "#if A\nvoid f() {\n#else\nvoid g() {\n#endif\n}\nint h;",
            &[("f", FunctionDef), ("#else", KeywordControl), ("g", FunctionDef), ("#endif", KeywordControl), ("int", Type)],
        ),
        ("c", "#if 0 // note\nit's \" /*\n#else\nint ok;\n#endif\nint x;", &[("it's \" /*", Comment), ("int", Type), ("int", Type)]),
        ("csharp", "#if X\nvoid A() {\n#else\nvoid B() {\n#endif\n}", &[("A", FunctionDef), ("B", FunctionDef)]),
    ]);
    let closed = "#ifdef X\nextern \"C\" {\n#endif\nint a(void);\n#if defined(X)\n}\n#else\n#define Y\n#endif\nint b(void) { return 1; }";
    assert_eq!(outline("c", closed), ["function a 0", "macro Y 0", "function b 0"]);
    let off = "#if 0\nint c( {\n#else\nint c(void) {\n#endif\n}\nint d(void) { return 1; }";
    assert_eq!(outline("c", off), ["function c 0", "function d 0"]);
    let text = "#if A\nvoid f() {\n#else\nvoid g() {\n#endif\n}\nint h(void) { return 0; }";
    assert_eq!(outline("c", text), ["function f 0", "function g 0", "function h 0"]);
    let nested = "struct S {\n#if A\n  int a() {\n#if B\n  }\n#else\n  }\n#endif\n#endif\n};\nvoid z() {}";
    assert_eq!(outline("cpp", nested), ["type S 0", "method a 1", "function z 0"]);
}

#[test]
fn a_script_ends_at_its_closing_tag_wherever_that_stands() {
    check_all(&[
        (
            "html",
            "<script>a = \"</scr\" + \"ipt>\"; b = \"x</script><b>y</b>",
            &[("\"</scr\"", String), ("\"x", String), ("script", Tag), ("b", Tag)],
        ),
        ("html", "<script>\n/* open </script><u>z</u>", &[("/* open", Comment), ("script", Tag), ("u", Tag)]),
        ("html", "<script>/<\\/script>/ ; '<!-- x'</script\n><i>", &[("'<!-- x'", String), ("script", Tag), ("i", Tag)]),
        (
            "html",
            "<div style=\"color: red\" onclick=\"go('a', 1)\">t</div>",
            &[("style", TagAttribute), ("color", Property), ("red", Constant), ("go", Function), ("'a'", String), ("1", Number), ("div", Tag)],
        ),
        ("html", "<div style='a: \"b\"; c: d'>x</div>", &[("a", Property), ("\"b\"", String), ("c", Property), ("div", Tag)]),
        (
            "html",
            "<textarea><b>&amp;</b></textarea><title>a <b</title><b>",
            &[("textarea", Tag), ("&amp;", Constant), ("textarea", Tag), ("title", Tag), ("title", Tag), ("b", Tag)],
        ),
        ("html", "<!-->a<!--->b<!-- > -- -->c<i>", &[("<!-->", Comment), ("<!--->", Comment), ("<!-- > -- -->", Comment), ("i", Tag)]),
        ("vue", "<p :a=\"b > `x${1}`\">{{ c / 2 }} d</p>", &[(":a", KeywordControl), ("`x", String), ("1", Number), ("2", Number), ("p", Tag)]),
        (
            "svelte",
            "{#await f('x') then y}<p a={() => '}'}>{z}</p>{/await}",
            &[
                ("#await", KeywordControl),
                ("f", Function),
                ("'x'", String),
                ("then", KeywordControl),
                ("'}'", String),
                ("p", Tag),
                ("/await", KeywordControl),
            ],
        ),
    ]);
}

#[test]
fn php_steps_in_and_out_of_everything() {
    check_all(&[
        (
            "php",
            "<b class=\"<?= $x ?>\">it's</b><?php if ($a): ?><i><?php endif; /* ?> */ ?></i>",
            &[
                ("class", TagAttribute),
                ("$x", Variable),
                ("\"", String),
                ("b", Tag),
                ("if", KeywordControl),
                ("i", Tag),
                ("/* ?> */", Comment),
                ("i", Tag),
            ],
        ),
        (
            "php",
            "<script>a = \"<?= $x ?>\" / 2; // <?php echo 1 ?> still</script><b>",
            &[("$x", Variable), ("2", Number), ("echo", Keyword), ("still", Comment), ("script", Tag), ("b", Tag)],
        ),
        ("php", "<?php // c ?><b><?php # d ?><i>", &[("// c", Comment), ("b", Tag), ("# d", Comment), ("i", Tag)]),
        ("php", "<script>a = \"x</script><i><?= $x ?>", &[("\"x", String), ("script", Tag), ("i", Tag), ("$x", Variable)]),
        (
            "php",
            "<?php use function F\\g; enum S: string { case A = 'a'; } #[At(\"]\")] $x = $a / 2 ?>",
            &[("function", Storage), ("F\\g", Namespace), ("S", TypeDef), ("A", Constant), ("\"]\"", String), ("2", Number)],
        ),
    ]);
}

#[test]
fn fences_in_quotes_and_lists_show_their_language() {
    check_all(&[
        (
            "markdown",
            "> ```python\n> def f():\n>     return \"x\n> ```\n> after *em*",
            &[("```python", Code), (">", Quote), ("def", Storage), (">", Quote), ("\"x", String), ("```", Code), ("*em*", Italic)],
        ),
        ("markdown", "> ```c\n> /* open\ntext *em*", &[("/* open", Comment), ("*em*", Italic)]),
        ("markdown", "> ```c\n> /* open\n\n> *em*", &[("/* open", Comment), (">", Quote), ("*em*", Italic)]),
        ("markdown", ">> ~~~\n>> a *b*\n>> ~~~\n>> *c*\n\n", &[("a *b*", Code), ("*c*", Italic)]),
        ("markdown", "````md\n```js\nlet b;\n```\n````\n*c*", &[("let", Storage), ("````", Code), ("*c*", Italic)]),
        ("markdown", "```sh\ncat <<EOF\n```\n*x*", &[("cat", Function), ("```", Code), ("*x*", Italic)]),
        ("markdown", "a 2 * 3 * 4 snake_case_x _x_y_ \\*no\\*\n", &[("_x_y_", Italic), ("\\*", StringEscape)]),
        ("markdown", "[^1]: note *em*\n", &[("^1", Label), ("*em*", Italic)]),
    ]);
}

#[test]
fn yaml_blocks_end_with_their_indentation() {
    check_all(&[
        (
            "yaml",
            "a: |\n  b: no # no\n    \"x\n\n  - no\nc: 1",
            &[("a", Property), ("b: no # no", String), ("\"x", String), ("- no", String), ("c", Property), ("1", Number)],
        ),
        (
            "yaml",
            "- a: |\n    x: y\n  b: >-  # c\n    z\n- |\n  t: u\n- c",
            &[("x: y", String), ("b", Property), ("# c", Comment), ("z", String), ("t: u", String), ("-", ListMarker)],
        ),
        (
            "yaml",
            "a: http://x:80/b#c # d\n\"e: f\": 'it''s # no'",
            &[("http://x:80/b#c", String), ("# d", Comment), ("\"e: f\"", Property), ("''", StringEscape)],
        ),
        ("yaml", "? a b\n: c\nd: {e: [f, 1], g: \"h, i\"}", &[("a b", Property), ("c", String), ("e", Property), ("1", Number), ("g", Property)]),
    ]);
}

#[test]
fn braces_in_strings_make_no_selector() {
    check_all(&[
        (
            "css",
            ".a { content: \"{ ; }\"; b: 'x' } c[d=\"{\"] { e: f }",
            &[("content", Property), ("\"{ ; }\"", String), ("b", Property), ("c", Tag), ("\"{\"", String), ("e", Property)],
        ),
        ("css", "a { background: url(a;b.png) no-repeat; } b:hover { }", &[("a;b.png", String), ("b", Tag), (":hover", Attribute)]),
        (
            "scss",
            ".a { #{$n}-x: 1; &-b { c: d } &:hover { e: \"#{$f} }\" } }",
            &[("$n", Variable), ("&-b", VariableLanguage), ("c", Property), ("e", Property), ("$f", Variable)],
        ),
        (
            "less",
            ".a { @{n}-x: 1; b-@{n}: 2; .m(1; 2); @media (x: y) { c: d } }",
            &[("n", Variable), ("-x", Property), ("b-", Property), (".m", Function), ("@media", KeywordControl), ("c", Property)],
        ),
    ]);
    assert_eq!(outline("css", ".a { content: \"{ ; }\" }\nc[d=\"{\"] { }"), ["selector .a 0", "selector c[d=\"{\"] 0"]);
    assert_eq!(outline("less", ".a { @{n}-x: 1; .b-@{n} { c: d } }"), ["selector .a 0", "selector .b-@{n} 1"]);
}

#[test]
fn words_that_are_only_sometimes_keywords() {
    check_all(&[
        (
            "javascript",
            "switch (x) { default: a() }\nb = { default: 1, class: 2, of: 3 }; c.if",
            &[("default", KeywordControl), ("default", Property), ("class", Property), ("if", Property)],
        ),
        ("python", "match x:\n    case [A(), _] | None: pass", &[("match", KeywordControl), ("case", KeywordControl), ("None", Constant)]),
        ("python", "match = 1; match[0] = 2; case = match.group(1); type = 3", &[("match", Text), ("case", Text), ("type", Text)]),
        (
            "typescript",
            "type = 5; type A = void; let is = x.type",
            &[("5", Number), ("type", Storage), ("A", TypeDef), ("void", Type), ("type", Property)],
        ),
        ("makefile", "ifdef X\nelse ifeq ($(A),b)\nendif", &[("ifdef", KeywordControl), ("else ifeq", KeywordControl), ("endif", KeywordControl)]),
        ("powershell", "switch ($x) { 1 { } default { } }", &[("switch", KeywordControl), ("default", KeywordControl)]),
        (
            "lua",
            "local x <const> = 1; goto done; ::done::",
            &[("const", StorageModifier), ("goto", KeywordControl), ("done", Label), ("::done::", Label)],
        ),
        ("perl", "print $$; $$x; kill 9, $$", &[("$$", VariableLanguage), ("$$x", Variable), ("9", Number), ("$$", VariableLanguage)]),
        (
            "shell",
            "echo if then; in=1; case x in a|b) ls ;; esac",
            &[("echo", Function), ("in", Variable), ("case", KeywordControl), ("ls", Function), ("esac", KeywordControl)],
        ),
        ("ini", "[a] ; c\nk = C:\\a;b ; d", &[("a", Heading), ("; c", Comment), ("C:\\a;b", String), ("; d", Comment)]),
    ]);
}

/// `kind name depth`, as `outline` gives them.
const OUTLINES: &[(&str, &str, &[&str])] = &[
    // What comes after a definition is not inside of it.
    ("rust", "type Al = u8;\nextern \"C\" { fn ffi(); }\nconst _: () = ();", &["type Al 0", "function ffi 0"]),
    (
        "javascript",
        "const MAX = 1;\nif (x) { function p() {} }\nfunction q() { function r() {} }",
        &["constant MAX 0", "function p 0", "function q 0", "function r 1"],
    ),
    (
        "python",
        "MAX = 1\nif X:\n    def f(): pass\nclass A:\n    if X:\n        def g(self): pass",
        &["constant MAX 0", "function f 0", "type A 0", "method g 1"],
    ),
    (
        "javascript",
        "const o = { key: { deep() {} }, go: function () {} };\nF.prototype.o = function () {};",
        &["function deep 0", "function go 0", "function o 0"],
    ),
    // Scala 3 closes with the indentation, Scala 2 with braces.
    (
        "scala",
        "class Foo:\n  def bar =\n    1\n  def baz = 2\nobject B { def c = 1 }\ndef d = 3",
        &["type Foo 0", "method bar 1", "method baz 1", "type B 0", "method c 1", "function d 0"],
    ),
    // One entry for all clauses of a function.
    ("erlang", "-module(x).\nf(0) -> 1;\nf(N) -> f(N - 1).\ng() -> ok.", &["module x 0", "function f 0", "function g 0"]),
    ("elixir", "defmodule M do\n  def f(0), do: 1\n  def f(n), do: n\n  def a <> b, do: 1\nend", &["module M 0", "function f 1", "function <> 1"]),
    (
        "haskell",
        "main :: IO ()\nmain = print 1\nhelper x\n  | x = 2\ninstance Show a => Show (Box a) where\nmakeLenses ''Foo",
        &["function main 0", "function helper 0", "type Show (Box a) 0"],
    ),
    // C++ has many ways to look like a function.
    (
        "cpp",
        "Foo::Foo(int a)\n    : a_(a)\n    , b_(1)\n{\n}\nclass A final : public B\n{\n    void f() const;\n};",
        &["method Foo::Foo 0", "type A 0", "method f 1"],
    ),
    ("zig", "test \"adds\" { }\nfn a() void {}", &["function adds 0", "function a 0"]),
];

#[test]
fn outlines_of_code_with_unusual_shapes() {
    for (key, text, wanted) in OUTLINES {
        assert_eq!(outline(key, text), *wanted, "{key} {text}");
    }
}
