//! The comparisons that nothing gets past: what may differ, and what may not.

use super::*;

fn style() -> Style {
    Style { tabs: false, width: 4, line: 100, path: None, projects: Vec::new() }
}

/// `(old, new)` pairs that say the same, and pairs that do not.
fn check(code: Code, by: Option<&str>, same: &[(&str, &str)], other: &[(&str, &str)]) {
    for (old, new) in same {
        assert_eq!(same_code(old, new, code, &style(), by), Ok(()), "{code:?} {by:?}\n{old}\n{new}");
        assert_eq!(same_code(new, old, code, &style(), by), Ok(()), "{code:?} {by:?}\n{new}\n{old}");
    }
    for (old, new) in other {
        assert!(same_code(old, new, code, &style(), by).is_err(), "{code:?} {by:?}\n{old}\n{new}");
        assert!(same_code(new, old, code, &style(), by).is_err(), "{code:?} {by:?}\n{new}\n{old}");
    }
}

#[test]
fn our_own_layout_changes_white_space_only() {
    let same = [("a  =1;\n  b", "a = 1;\nb"), ("/*\n * a\n */", "  /*\n   * a\n   */"), ("a;\n\n\n\nb", "a;\n\nb")];
    let other = [
        ("a b", "ab"),
        ("a + +b", "a ++b"),
        ("\"a b\"", "\"a  b\""),
        ("'\\t'", "'\t'"),
        ("a; // b", "a;"),
        ("a; // b c", "a; // b  c"),
        ("a // b\nc", "a // b c"),
        ("a\nb", "a b"),
        ("a, b,", "a, b"),
        ("f(a)", "f(a);"),
    ];
    for code in [Code::C, Code::Cpp, Code::CSharp, Code::Java, Code::QSharp, Code::Rust] {
        check(code, None, &same[..if code == Code::QSharp { 1 } else { 3 }], &other);
    }
    check(Code::C, None, &[], &[("#define A (b)", "#define A(b)"), ("#if a\nb", "#if a b")]);
    check(Code::Cpp, None, &[], &[("R\"(a\n b)\"", "R\"(a\nb)\""), ("a<b> >c", "a<b>>c")]);
    check(Code::CSharp, None, &[], &[("@\"a\\\" ;", "@\"a\\\";  \""), ("$\"{a }\"", "$\"{a}\"")]);
    check(Code::Java, None, &[], &[("\"\"\"\n  a\n\"\"\"", "\"\"\"\na\n\"\"\"")]);
    check(Code::Rust, None, &[], &[("r#\"a \"  b\"#", "r#\"a \" b\"#"), ("'a 'b'", "'a'b'")]);
}

#[test]
fn a_program_changes_little_more() {
    check(
        Code::Rust,
        Some("rustfmt"),
        &[
            ("use b;\nuse a::{d, c};\nfn f() {}", "use a::{c, d};\nuse b;\n\nfn f() {}"),
            ("f(\n  a,\n  b,\n);", "f(a, b);"),
            ("a::<b::<c> >()", "a::<b::<c>>()"),
            // Written without spaces, the end of a type and `=` read as `>=`.
            ("let a:Vec<u8>=b;", "let a: Vec<u8> = b;"),
            ("let a:Vec<Vec<u8>>=b;", "let a: Vec<Vec<u8>> = b;"),
            ("f(a,); g((a, b,));", "f(a);\ng((a, b));"),
            (
                "mod b;\npub(crate) use a::{d::{e, c}, b as x,};\nuse std::*;",
                "use std::*;\npub(crate) use a::{\n    b as x,\n    d::{c, e},\n};\nmod b;",
            ),
            ("#[cfg(a)]\n#[b]\nuse d;\nuse c;", "use c;\n#[cfg(a)]\n#[b]\nuse d;"),
            ("match a { B => { c } D => e }", "match a {\n    B => c,\n    D => e,\n}"),
            ("match a { | B | C => d }", "match a {\n    B | C => d,\n}"),
            ("a(|b| { c });", "a(|b| c);"),
            ("let a = ((b + c));", "let a = (b + c);"),
            ("fn a() -> () { b }", "fn a() {\n    b\n}"),
            ("extern \"C\" fn a() {}", "extern fn a() {}"),
            ("#[derive(A)]\n#[derive(B)]\nstruct C;", "#[derive(A, B)]\nstruct C;"),
            ("fn a() { if b { return c(d); } e; }", "fn a() {\n    if b {\n        return c(d)\n    }\n    e;\n}"),
            ("a.0.1", "a.0 .1"),
            ("// b\nuse b;\n// a\nuse a;", "// a\nuse a;\n// b\nuse b;"),
        ],
        &[
            ("f(a, b);", "f(b, a);"),
            ("(a,)", "(a)"),
            ("(f(a, b),)", "(f(a, b))"),
            ("f(); // a", "f();"),
            ("f(\"a  b\");", "f(\"a b\");"),
            ("a - -b", "a - b"),
            ("fn f() { a; }", "fn f() { a }"),
            // The block gives back nothing, not `a`.
            ("fn f() { return { a; } }", "fn f() { return { a } }"),
            ("fn f() { (b; c(d)); }", "fn f() { (b; c(d)) }"),
            ("match a { B => c(d); }", "match a { B => c(d) }"),
            ("{ |a| b }", "{ a | b }"),
            ("{ |a| b; }", "{ a | b; }"),
            ("a(|b| { c });", "a(|b| { c"),
            ("use a::{b::{c}, d};", "use a::{b, c::{d}};"),
            ("use a::{b as c, d};", "use a::{b, d as c};"),
            // The names went to other modules.
            ("use a::{b::{c}, d::{e}};", "use a::{b::{e}, d::{c}};"),
            ("#[a]\nuse b;\nuse c;", "use b;\n#[a]\nuse c;"),
            ("#[a\nuse b;", "use b;"),
            ("#[a(B)]\n#[derive(C)]\nstruct D;", "#[a(B, C)]\nstruct D;"),
            ("f((a), (b))", "f(a), (b)"),
            ("mod a;", "mod a {}"),
        ],
    );
    let same = [("a(b,\n  c);", "a(b, c);"), ("x=1;//y", "x = 1; // y"), ("/*a\n\n  b*/ c;", "/*a\nb*/\nc;"), ("//", "//  ")];
    let other = [
        ("int *a, b;", "int *a; b;"),
        ("a = -b;", "a = b;"),
        ("f(1);", "f(2);"),
        ("if (a) b;", "if (a) { b; }"),
        ("/* a */ b;", "b;"),
        ("a; /// b", "a; // b"),
        ("f(\"a\" \"b\");", "f(\"ab\");"),
        ("import b;\nimport a;", "import a;\nimport b;"),
    ];
    for code in [Code::C, Code::Cpp, Code::CSharp, Code::Java] {
        check(code, Some("clang-format"), &same, &other);
    }
    let same = [
        ("#define  A(b)  \\\n  c(b) // d\ne", "#define A(b) c(b) // d\n\ne"),
        ("#  include  <a/b.h>\nc;", "#include <a/b.h>\nc;"),
        ("#if 0\n  a  'b\n#endif\nc;", "#if 0\na 'b\n#endif\nc;"),
    ];
    let other = [
        ("#define A (b)\nc;", "#define A(b)\nc;"),
        ("#define A b\nc;", "#define A b c;"),
        ("#define A b // c", "#define A b"),
        ("#define A 'b", "#define A 'c"),
        ("#include <a>\n#include <b>", "#include <b>\n#include <a>"),
        ("#if 0\na;\n#endif", "#if 0\nb;\n#endif"),
        ("#if 0\na;\n#endif", "#if 1\na;\n#endif"),
    ];
    for code in [Code::C, Code::Cpp] {
        check(code, Some("clang-format"), &same, &other);
    }
}

/// The settings of a project can ask clang-format for an order of the lines that bring names in, for texts
/// and comments in lines that are not too long, and for the name of a `namespace` behind its end.
#[test]
fn a_program_with_settings_of_the_project_may_do_a_little_more() {
    let same = |old: &str, new: &str, code: Code| same::by_program(old, new, code, "clang-format", true).is_ok();
    for (code, old, new) in [
        (Code::C, "#include <b>\n#include <a>\nint c;", "#include <a>\n#include <b>\n\nint c;"),
        (Code::C, "// one two\n// three\na;", "// one\n// two three\na;"),
        (Code::C, "f(\"a b\");", "f(\"a \"\n  \"b\");"),
        (Code::Cpp, "f(L\"a b\");", "f(L\"a \"\n  \"b\");"),
        (Code::Cpp, "namespace a {\nb;\n}", "namespace a {\nb;\n} // namespace a"),
        (Code::Java, "f(\"a b\" + c);", "f(\"a \"\n  + \"b\" + c);"),
        (Code::Java, "import b;\nimport a;\nimport a;\nclass C {}", "import a;\nimport b;\n\nclass C {}"),
        (Code::CSharp, "using B;\nusing A;\nclass C {}", "using A;\nusing B;\n\nclass C {}"),
    ] {
        assert!(same(old, new, code) && same(new, old, code), "{code:?}\n{old}\n{new}");
    }
    for (code, old, new) in [
        (Code::C, "#include <b>\n#include <a>\nint c;", "#include <a>\nint c;"),
        (Code::C, "#include <a>\nint c;\n#include <b>", "int c;\n#include <a>\n#include <b>"),
        (Code::C, "// one two\na;", "// one\na;"),
        (Code::C, "f(\"a b\");", "f(\"a\"\n  \"b\");"),
        (Code::C, "f(\"a\" \"b\");", "f(\"a\", \"b\");"),
        (Code::Cpp, "#define A B\n#define C D", "#define C D\n#define A B"),
        (Code::Java, "f(\"a\" + b);", "f(\"a\" b);"),
        (Code::Java, "import b;\nimport a;", "import a;"),
        (Code::CSharp, "{ using (a) b; using (c) d; }", "{ using (c) d; using (a) b; }"),
        (Code::CSharp, "using var a = b(); using var c = d();", "using var c = d(); using var a = b();"),
    ] {
        assert!(!same(old, new, code) && !same(new, old, code), "{code:?}\n{old}\n{new}");
    }
}

#[test]
fn a_script_keeps_its_meaning() {
    check(
        Code::JavaScript,
        None,
        &[
            ("a = 'b'", "a = \"b\";"),
            ("a = 'it\\'s'", "a = \"it's\""),
            ("x => x", "(x) => x"),
            ("[1, 2,]", "[\n  1,\n  2\n]"),
            ("new A", "new A()"),
            ("if (a) b; else c", "if (a) b\nelse c"),
            ("{ a: ((b)) }", "{ a: b }"),
            ("a && (b && c) || d", "a && b && c || d"),
            ("a = [1.50, 0.5E+10, 1.0, 0x1F]", "a = [1.5, .5e10, 1, 0X1f]"),
            ("#!/usr/bin/env node\na", "#!/usr/bin/env node\n\na;"),
            // Two files were put together, each with the mark of its byte order.
            ("a;\n\u{feff}b", "a;\nb"),
            ("a = '\u{e9}\u{1f600}', b", "(a = \"\u{e9}\u{1f600}\"), b"),
        ],
        &[
            ("return_\na", "return_(a)"),
            ("function f() { return\na }", "function f() { return a }"),
            ("a\n(b)", "a;\n(b)"),
            ("(a + b) * c", "a + b * c"),
            ("(a, b)", "a"),
            ("`a ${b} `", "`a ${b}`"),
            ("'a  b'", "'a b'"),
            ("'\\x41'", "'A'"),
            ("/a b/g", "/a  b/g"),
            ("[1, , 2]", "[1, 2]"),
            ("[, ]", "[]"),
            ("a /* b */", "a"),
            ("a ++ + b", "a + ++b"),
            ("{ 'use strict' }", "{ }"),
            ("let a", "var a"),
            ("a = 1.50", "a = 1.05"),
            ("a = 15e1", "a = 15e2"),
            ("a && (b || c)", "a && b || c"),
            ("a; // b", "a; // c"),
            ("#!/usr/bin/env node\na", "a"),
            ("('\u{e9}' + a) * b", "'\u{e9}' + a * b"),
        ],
    );
    check(
        Code::Tsx,
        None,
        &[
            ("<a>b {' '}\n  c</a>", "<a>b  c</a>"),
            ("type A = | 'b' | 'c'", "type A = 'b' | 'c'"),
            ("type A = | 'b'", "type A = 'b'"),
            ("type A = { b: c; d: (e) }", "type A = {\n  b: c,\n  d: e,\n}"),
            ("<a b='c' />", "<a b=\"c\"/>"),
            ("<a b={'c'} />", "<a b=\"c\" />"),
            ("<a>{b} {c}</a>", "<a>\n  {b} {c}\n</a>"),
            ("<a>{b}{' '}</a>", "<a>{b} </a>"),
        ],
        &[
            ("<a>b <c/></a>", "<a>b<c/></a>"),
            ("<a> b</a>", "<a>\n  b</a>"),
            ("a as b", "a"),
            ("<a b='c  d' />", "<a b='c d' />"),
            ("<a>{b} {c}</a>", "<a>{b}{c}</a>"),
            ("<a>{'b'}</a>", "<a>b</a>"),
            ("type A = (B | C)[]", "type A = B | C[]"),
        ],
    );
}

#[test]
fn a_style_sheet_keeps_its_meaning() {
    let same = [
        ("a[b *= 'c']{}", "a[b*='c'] {}"),
        ("a{b:c}", "a {\n  b: c;\n}"),
        ("a>b,c{d:'e'}", "a > b,\nc {\n  d: \"e\";\n}"),
        ("a{b:.5}", "a { b: 0.5 }"),
        ("a{b:-0.50px 10px 0}", "a { b: -.5px 10px 0.0 }"),
        (".a\\:b{}", ".a\\:b {\n}"),
    ];
    let other = [
        ("a .b{}", "a.b{}"),
        ("a :hover{}", "a:hover{}"),
        ("a{b:c d}", "a{b:cd}"),
        ("a{b:calc(1px + 2px)}", "a{b:calc(1px +2px)}"),
        ("a{b:calc(1px - (2px - 3px))}", "a{b:calc(1px - 2px - 3px)}"),
        ("a{b:'c  d'}", "a{b:'c d'}"),
        ("a{b:url(c d)}", "a{b:url(c  d)}"),
        ("a{b:c;d:e}", "a{d:e;b:c}"),
        ("a{/* b */}", "a{}"),
        (".A{}", ".a{}"),
        ("a{b:c!important}", "a{b:c}"),
        ("a{b:010}", "a{b:10}"),
        ("a{b:1.5px}", "a{b:15px}"),
        (".a\\:b{}", ".a:b{}"),
        ("a{}", "a{}b{}"),
        ("a{}", "a{}}"),
        ("a{b:'c'}", "a{b:'c}"),
        ("a{b:'c'}", "a{b:'c\n'}"),
        ("a{}/* b */", "a{}/* b"),
    ];
    for code in [Code::Css, Code::Scss, Code::Less] {
        check(code, None, &same, &other);
    }
    check(Code::Scss, None, &[("$a:1;", "$a: 1;")], &[("a{b:$a -$b}", "a{b:$a - $b}"), ("a{// b\n}", "a{}")]);
}

#[test]
fn python_keeps_its_blocks() {
    check(
        Code::Python,
        None,
        &[
            ("if a:\n  b\n  c", "if a:\n    b\n    c\n"),
            ("a = 'b'", "a = \"b\""),
            ("f(a,\n  b)", "f(a, b)"),
            ("a = (b)", "a = b"),
            ("a = 'b' 'c'", "a = 'bc'"),
            ("a; b", "a\nb"),
            ("del (a, b)", "del a, b"),
        ],
        &[
            ("if a:\n  b\nc", "if a:\n  b\n  c"),
            ("a = (b,)", "a = (b)"),
            ("a = 'b  c'", "a = 'b c'"),
            ("a # b", "a"),
            ("a - (b - c)", "a - b - c"),
            ("a = rb'\\x00'", "a = b'\\x00'"),
            ("f'{a!r}'", "f'{a}'"),
            ("f'{a = }'", "f'{a=}'"),
        ],
    );
}

#[test]
fn a_page_keeps_what_is_seen() {
    check(
        Code::Html,
        None,
        &[
            ("<div><p>a</p></div>", "<div>\n  <p>\n    a\n  </p>\n</div>"),
            ("<a b='c'>d</a>", "<a b=\"c\">d</a>"),
            ("<p>a\nb</p>", "<p>a b</p>"),
            ("<br>", "<br />"),
            ("<a class='b  c'>d</a>", "<a class='b c'>d</a>"),
            ("<style>a{b:c}</style>", "<style>\n  a { b: c; }\n</style>"),
            ("<style lang='scss'>a{b{c:d}} // e</style>", "<style lang='scss'>\n  a { b { c: d; } } // e\n</style>"),
            ("<style lang='less'>@a:b;</style>", "<style lang='less'>\n  @a: b;\n</style>"),
            ("<style lang='less'>a{b:c} // don't</style>", "<style lang='less'>\n  a { b: c; } // don't\n</style>"),
            ("<script lang='ts'>let a:b</script>", "<script lang='ts'>\n  let a: b;\n</script>"),
            ("<script lang='tsx'>a = <b/> as c</script>", "<script lang='tsx'>\n  a = (<b />) as c;\n</script>"),
            ("<script type='text/html'>\n a\n  b</script>", "<script type='text/html'>\n  a\n  b\n</script>"),
            ("<title> a\n b</title>", "<title>a b</title>"),
            ("<input accept='a,b'>", "<input accept='a, b'>"),
            ("<svg><g/></svg>", "<svg>\n  <g />\n</svg>"),
            ("a<button>b</button> c", "a<button>\n  b\n</button> c"),
        ],
        &[
            ("<b>a</b><i>b</i>", "<b>a</b> <i>b</i>"),
            ("<b>a</b> <i>b</i>", "<b>a</b><i>b</i>"),
            ("<b>a</b>", "<b> a</b>x"),
            ("<pre>a\n b</pre>", "<pre>a\nb</pre>"),
            ("<textarea> a</textarea>", "<textarea>a</textarea>"),
            ("<a b='c  d'>e</a>", "<a b='c d'>e</a>"),
            ("<a b c>d</a>", "<a b>d</a>"),
            ("<p>a<!-- b --></p>", "<p>a</p>"),
            ("<script>a('b  c')</script>", "<script>a('b c')</script>"),
            ("a &lt; b", "a < b"),
            ("a<button>b</button> c", "a <button>b</button> c"),
            ("a<button>b</button> c", "a<button>b</button>c"),
            ("<?php a(\"b  c\"); ?>", "<?php a(\"b c\"); ?>"),
            ("<% // a\nb() %>", "<% // a b() %>"),
            ("<a b=\"{{ c  }}\">d</a>", "<a b=\"{{ c }}\">d</a>"),
            ("<i>{% if a %}</i>", "<i>{% if\na %}</i>"),
            ("<p>a</p>", "<p>a</p><p>b</p>"),
            ("<p>a", "<p>a<!-- "),
            ("<style>a{b:c}</style>", "<style>a{b:d}</style>"),
            ("<script>a</script>", "<script type='b'>a</script>"),
            ("<script type='text/html'>a  b</script>", "<script type='text/html'>a b</script>"),
            ("<xmp>a  b</xmp>", "<xmp>a b</xmp>"),
            ("<svg><a/></svg>", "<svg><a></svg>"),
        ],
    );
    check(
        Code::Xml,
        None,
        &[("<a><b/><c/></a>", "<a>\n  <b/>\n  <c/>\n</a>"), ("<a  b='c'/>", "<a b='c'/>")],
        &[
            ("<a> <b/>c</a>", "<a><b/>c</a>"),
            ("<a> b</a>", "<a>b</a>"),
            ("<a> </a>", "<a></a>"),
            ("<a b='c'/>", "<a b=\"c\"/>"),
            ("<a b='c  d'/>", "<a b='c d'/>"),
            ("<a/>", "<a></a>"),
            ("<a><![CDATA[ b ]]></a>", "<a><![CDATA[b]]></a>"),
            ("<svg><a/><b/></svg>", "<svg><a/> <b/></svg>"),
            ("<resources><a><b>c</b><i>d</i></a></resources>", "<resources><a><b>c</b>\n<i>d</i></a></resources>"),
            ("<a b='c'/>", "<a b='c' d/>"),
            ("<a/>", "<a/><b/>"),
            ("<a/>", "<a/>b"),
            ("<a><!-- b --></a>", "<a></a>"),
            ("<!DOCTYPE a [ <!-- > --> <!ENTITY b 'c>'> ]><a/>", "<!DOCTYPE a><a/>"),
        ],
    );
}

/// Where a formatter would do damage, its message leads there.
#[test]
fn the_first_place_that_would_change_is_told() {
    for (code, old, new, wanted) in [
        (Code::Python, "def a():\n  b\n  c", "def a():\n  b\n  d", "c"),
        (Code::Python, "class A:\n  def b(self):\n    c\n  d", "class A:\n  def b(self):\n    e\n  d", "c\n  d"),
        (Code::Python, "if a:\n  b\nc", "if a:\n  d\nc", "if a:"),
        (Code::JavaScript, "a;\nb(c)", "a;\nb(d)", "c)"),
        (Code::JavaScript, "a;\nb * (c + d)", "a;\nb * c + d", "b * (c"),
        (Code::Css, "a { b: c }\nd { e: f }", "a { b: c }\nd { e: g }", "f }"),
        (Code::Html, "<p>a</p>\n<p>b</p>", "<p>a</p>\n<p>c</p>", "b</p>"),
        (Code::Html, "<p>a</p>\n<p>b</p>", "<p>a</p>", "<p>b"),
        (Code::Xml, "<a>\n<b/>\n<c/></a>", "<a>\n<b/>\n<d/></a>", "<c/>"),
        (Code::CSharp, "a;\nb();", "a;\nb;", "();"),
    ] {
        let trouble = same_code(old, new, code, &style(), None).unwrap_err();
        assert_eq!(trouble.at, old.find(wanted), "{code:?}\n{old}\n{new}\n{trouble:?}");
    }
    let by_program = |new| same_code("use a;\nb(c); // d", new, Code::Rust, &style(), Some("rustfmt")).unwrap_err();
    assert_eq!(by_program("use a;\nb(e); // d"), Trouble::at(9, "rustfmt would change more than the layout here"));
    assert_eq!([by_program("use a;\nb(c);").at, by_program("use a;\nb(c); // e").at], [Some(13); 2]);
}

/// A library can have a fault that only shows when it goes over its own work.
#[test]
fn the_layout_is_repeated_until_it_rests() {
    let round = |text: &str, lay: &dyn Fn(&str) -> Result<String, Trouble>| {
        settle(text, |text| lay(text).map(|text| Laid { text, by: None })).map(|laid| laid.text).map_err(|e| e.message(text))
    };
    assert_eq!(round("a    b", &|text| Ok(text.replace("  ", " "))).unwrap(), "a b");
    let endless = |text: &str| Ok(if text == "a b" { "a\nb" } else { "a b" }.to_string());
    assert_eq!(round("a b", &endless).unwrap_err(), "the formatter changes its mind about this text again and again");
    let own_work = |text: &str| if text == "a" { Ok("(a".to_string()) } else { Err(Trouble::at(0, "this bracket is never closed")) };
    assert_eq!(round("a", &own_work).unwrap_err(), "the formatter cannot read its own work on this text");
    assert_eq!(round("b", &own_work).unwrap_err(), "line 1, column 1: this bracket is never closed");
}

#[test]
fn messages_name_the_place() {
    let message = |text: &str, code: Code| format(text, code, &style()).map(|l| l.text).map_err(|e| e.message(text));
    for (text, code, wanted) in [
        ("a {\n  b: c;\n", Code::Css, "line 1, column 3: this bracket is never closed"),
        ("a(\n\u{e9} ]", Code::QSharp, "line 1, column 2: this bracket is closed by another kind of bracket"),
        ("<a>\n<b>\n</a>", Code::Xml, "line 2, column 1: the b element is never closed"),
        ("x = \"a", Code::QSharp, "line 1, column 5: this text never ends"),
        ("a {}\n// b", Code::Css, "line 2, column 1: CSS rule is expected"),
        ("a { b: 'c\n}", Code::Css, "line 1, column 8: this text never ends"),
        ("a {}\n/* b", Code::Scss, "line 2, column 1: this comment never ends"),
        ("<a>< b</a>", Code::Xml, "line 1, column 4: a tag cannot begin like this"),
        ("<a b/>", Code::Xml, "line 1, column 1: there is something in this tag that is no attribute"),
        ("<a/></b>", Code::Xml, "line 1, column 5: there is no open b element to close"),
        ("<a>\n<b>", Code::Xml, "line 2, column 1: the b element is never closed"),
        ("<!DOCTYPE a [ <!ENTITY b 'c>'> ", Code::Xml, "line 1, column 1: this declaration never ends"),
        ("a = \"b\" /* c", Code::Java, "line 1, column 9: this comment never ends"),
        ("a = $\"b {c} d;", Code::CSharp, "line 1, column 5: this text never ends"),
    ] {
        assert_eq!(message(text, code).unwrap_err(), wanted, "{text}");
    }
    for (text, code, line) in [("let a = 1\nlet a = \n)", Code::JavaScript, 3), ("if a:\n  b\n c", Code::Python, 3), ("<p>\n<b", Code::Html, 2)] {
        let message = message(text, code).unwrap_err();
        assert!(message.starts_with(&format!("line {line}, column ")) && !message.ends_with('.'), "{message}");
    }
}

#[test]
fn the_code_of_a_server_is_never_touched() {
    for code in ["<?php a( 1 ) ;\n\n\n // b", "<?php a( 1 );\n // b\n?>", "<%= a(  \"b  c\" )\n%>", "{% if a  %}b{% endif  %}", "{{ a|b:'c  d' }}"] {
        let text = format!("<div><p>a</p></div>\n{code}\n");
        let laid = format(&text, Code::Html, &style()).unwrap().text;
        assert_eq!(laid, format!("<div><p>a</p></div>\n{code}\n"));
        let inside = format(&format!("<ul><li>{code}</li></ul>"), Code::Html, &style());
        assert!(inside.map_or(!code.ends_with(['>', '}']), |l| l.text.contains(code)), "{code}");
    }
}

#[test]
fn only_the_lines_that_are_asked_for_change() {
    let part = |text: &str, code: Code, lines: &[&str]| {
        let ranges: Vec<_> = lines.iter().map(|l| text.find(l).map(|at| at..at + l.len()).unwrap()).collect();
        format_lines(text, code, &style(), &ranges).map(|l| l.text).map_err(|e| e.message(text))
    };
    let text = "a  = 1\nif b:\n  c( 2 )\n  d( 3 )\ne( 4,\n  5 )\n";
    assert_eq!(part(text, Code::Python, &["5"]).unwrap(), "a  = 1\nif b:\n  c( 2 )\n  d( 3 )\ne(4, 5)\n");
    assert_eq!(part(text, Code::Python, &["a", "e"]).unwrap(), "a = 1\nif b:\n  c( 2 )\n  d( 3 )\ne(4, 5)\n");
    // Four spaces do not fit to the two of the line above.
    assert_eq!(part(text, Code::Python, &["d"]).unwrap_err(), "these lines cannot be laid out without the ones around them");
    assert_eq!(part(text, Code::Python, &["c", "d"]).unwrap(), "a  = 1\nif b:\n    c(2)\n    d(3)\ne( 4,\n  5 )\n");
    let windows = "a{b:c}\r\nd{e:f}\r\n";
    assert_eq!(part(windows, Code::Css, &["d{"]).unwrap(), "a{b:c}\r\nd { e: f; }\r\n");
}

/// Code in a page is laid out by the rules of its own language. What begins inside of a text keeps its
/// place, and an empty line stays empty.
#[test]
fn code_in_a_page_is_laid_out_in_its_own_language() {
    for (page, wanted) in [
        ("<style lang=\"scss\">a{b{c:d}}</style>", "<style lang=\"scss\">\na {\n    b {\n        c: d;\n    }\n}\n</style>"),
        ("<style lang=\"less\">@a:b;</style>", "<style lang=\"less\">\n@a: b;\n</style>"),
        ("<script lang=\"jsx\">a=<b>c</b></script>", "<script lang=\"jsx\">\na = <b>c</b>\n</script>"),
        ("<script lang=\"ts\">let a:b</script>", "<script lang=\"ts\">\nlet a: b;\n</script>"),
        ("<script type=\"module\" lang=\"ts\">let a:b</script>", "<script type=\"module\" lang=\"ts\">\nlet a: b;\n</script>"),
        ("<script lang=\"tsx\">a=<b>c</b> as d</script>", "<script lang=\"tsx\">\na = (<b>c</b>) as d\n</script>"),
        ("<div><script>a=`b\nc`;\n\nd()</script></div>", "<div>\n    <script>\n    a = `b\nc`;\n\n    d();\n    </script>\n</div>"),
    ] {
        assert_eq!(format(page, Code::Html, &style()).map(|l| l.text), Ok(wanted.to_string()), "{page}");
    }
}

/// Whether a list that goes over several lines ends in a comma is done as the file does it in most places.
/// Commas behind the last argument of a call are newer than those in a list, so they count only by themselves.
#[test]
fn a_script_keeps_its_habit_of_commas_at_the_end() {
    let narrow = Style { line: 40, ..style() };
    let long = |open: &str, close: &str| format!("{open}\n    argument_number_three,\n    argument_number_four{close}");
    for (text, wanted) in [
        (
            "call(\n    argument_number_one,\n    argument_number_two,\n);\nother(argument_number_three, argument_number_four);",
            long("other(", ",\n);"),
        ),
        ("a = [\n    argument_number_one,\n    argument_number_two\n];\nb = [argument_number_three, argument_number_four];", long("b = [", "\n];")),
        (
            "a = [\n    argument_number_one,\n    argument_number_two,\n];\nother(argument_number_three, argument_number_four);",
            long("other(", "\n);"),
        ),
    ] {
        let first = &text[..=text.rfind('\n').unwrap()];
        assert_eq!(format(text, Code::JavaScript, &narrow).map(|l| l.text), Ok(format!("{first}{wanted}")), "{text}");
    }
}

/// The library writes the names of tags with small letters, which those of SVG are not.
#[test]
fn the_names_of_tags_keep_their_letters() {
    for (sheet, wanted) in [("svg linearGradient{a:b}", "svg linearGradient { a: b; }"), ("LI{a:b}", "LI { a: b; }")] {
        assert_eq!(format(sheet, Code::Css, &style()).map(|l| l.text), Ok(wanted.to_string()));
    }
}

/// Every element of XML begins a line, but for a comment behind one. The attributes stay in the lines they
/// have, the first one where it is.
#[test]
fn xml_keeps_comments_behind_elements_and_attributes_in_their_lines() {
    for (text, wanted) in [
        ("<a><b/> <!-- c --></a>", "<a>\n    <b/> <!-- c -->\n</a>"),
        ("<a><b/><!-- c --></a>", "<a>\n    <b/><!-- c -->\n</a>"),
        // The lines of a comment move with its first one, and an empty one stays empty.
        ("<a>\n<!-- b\n\n   c -->\n</a>", "<a>\n    <!-- b\n\n       c -->\n</a>"),
        ("<a b=\"1\"\n c=\"2\"/>", "<a b=\"1\"\n   c=\"2\"/>"),
        ("<a\n b=\"1\"\n c=\"2\"\n/>", "<a\n    b=\"1\"\n    c=\"2\"\n/>"),
        ("<a b=\"1\"\n   c=\"2\"\n>d</a>", "<a b=\"1\"\n   c=\"2\"\n>d</a>"),
    ] {
        assert_eq!(format(text, Code::Xml, &style()).map(|l| l.text), Ok(wanted.to_string()), "{text}");
    }
}

/// A program that the user has installed only gets to change the layout. The pretend ones here read the text
/// from their input, as the real ones do.
#[cfg(unix)]
#[test]
fn what_a_program_makes_is_taken_only_when_it_says_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let text = "int  a;\n";
    let lay = |n: usize, script: &str| {
        let bin = dir.path().join(n.to_string());
        std::fs::create_dir(&bin).unwrap();
        crate::util::write_script(&bin.join("clang-format"), &format!("#!/bin/sh\n{script}\n"));
        let path = std::env::join_paths([bin.as_path(), std::path::Path::new("/usr/bin"), std::path::Path::new("/bin")]).unwrap();
        once(text, Code::C, &style(), &path).map(|laid| (laid.text, laid.by)).map_err(|e| e.message(text))
    };
    assert_eq!(lay(0, "exec tr -s ' '"), Ok(("int a;\n".to_string(), Some("clang-format"))));
    assert_eq!(lay(1, "exec sed s/a/b/"), Err("line 1, column 6: clang-format would change more than the layout here".to_string()));
    assert_eq!(lay(2, "echo '<stdin>:1:5: error: unknown type' >&2; exit 1"), Err("line 1, column 5: clang-format cannot read this".to_string()));
}
