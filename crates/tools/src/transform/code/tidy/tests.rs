//! Our own layout in small: what a line becomes, and what stays because nobody can be sure.

use super::*;

const SPACES: Style = Style { tabs: false, width: 4, line: 100, path: None, projects: Vec::new() };

fn laid(code: Code, text: &str, style: &Style) -> String {
    tidy(text, code, style).unwrap_or_else(|e| panic!("{code:?} {}\n{text}", e.message(text))).trim_end().to_string()
}

/// Every text becomes the one beside it, which stays as it is.
fn check(code: Code, pairs: &[(&str, &str)]) {
    for (text, wanted) in pairs {
        assert_eq!(laid(code, text, &SPACES), *wanted, "{code:?}");
        assert_eq!(laid(code, wanted, &SPACES), *wanted, "{code:?} a second time");
    }
}

#[test]
fn operators_get_spaces_where_they_can_be_nothing_else() {
    check(
        Code::C,
        &[
            ("a=b^c;", "a = b ^ c;"),
            ("a=b?c:d;", "a = b ? c : d;"),
            ("a=b?(c):d?e:f;", "a = b ? (c) : d ? e : f;"),
            ("a=b?c?d:e:f;", "a = b ? c ? d : e : f;"),
            ("a = b ?: c;", "a = b ?: c;"),
            ("if (a)return b;", "if (a) return b;"),
            ("if (a) { b; }else c;", "if (a) { b; } else c;"),
            ("a(*b, &c, -d);", "a(*b, &c, -d);"),
            ("a[b<c];", "a[b < c];"),
            ("switch (a) {\ncase (1):b;\n}", "switch (a) {\ncase (1): b;\n}"),
        ],
    );
    check(
        Code::Cpp,
        &[
            ("a=b<c?d:e;", "a = b < c ? d : e;"),
            ("f(a<b, c>d);", "f(a<b, c>d);"),
            ("A():b::C(1) {}", "A() : b::C(1) {}"),
            ("struct alignas(8) A{\n};", "struct alignas(8) A {\n};"),
            ("for (auto a:b) c;", "for (auto a : b) c;"),
            ("A<B<C> > d=e;", "A<B<C> > d = e;"),
            ("throw\"a\";", "throw \"a\";"),
        ],
    );
    check(
        Code::CSharp,
        &[
            ("A(int b):this(b, 1) { }", "A(int b) : this(b, 1) { }"),
            ("class A<B> where B:C { }", "class A<B> where B : C { }"),
            ("void A<B>() where B:C { }", "void A<B>() where B : C { }"),
            ("class A:B { }", "class A : B { }"),
            // The author writes it so on purpose.
            ("class A: B { }", "class A: B { }"),
            ("a = from b in c where b>1 select b;", "a = from b in c where b>1 select b;"),
            ("if (a)return b;", "if (a) return b;"),
            ("if (a)throw b;", "if (a) throw b;"),
            ("int? a=b;", "int? a = b;"),
            // The text can end before the statement does, while it is written.
            ("a = b?c:", "a = b ? c :"),
        ],
    );
    check(
        Code::Java,
        &[("List<?> a=b;", "List<?> a = b;"), ("Map<?,A> b=c;", "Map<?, A> b = c;"), ("void a(){ }", "void a() { }"), ("a=b>>>1;", "a = b >>> 1;")],
    );
    check(Code::Rust, &[("if a<b {\n}", "if a < b {\n}"), ("let a:u8=b;", "let a: u8 = b;"), ("a!(b:c,d);", "a!(b:c, d);")]);
    check(Code::QSharp, &[("let a=b?c|d;", "let a = b ? c | d;")]);
}

/// Far more words than anybody writes in a statement: the end of it is not looked for.
#[test]
fn a_statement_without_an_end_in_sight_keeps_its_spaces() {
    let many = |word: &str, count: usize| vec![word; count].join(".");
    let long = many("a", 500);
    check(
        Code::Cpp,
        &[
            (&format!("a<{}; b=c;", many("b", 30)), &format!("a<{}; b = c;", many("b", 30))),
            (&format!("A<{long}>b;"), &format!("A<{long}>b;")),
            (&format!("{long} b{{\n}}"), &format!("{long} b{{\n}}")),
        ],
    );
    check(
        Code::CSharp,
        &[
            (&format!("a = b ? {long}:c;"), &format!("a = b ? {long}: c;")),
            (&format!("{long} ? b:c;"), &format!("{long} ? b: c;")),
            (&format!("class A<{long}>:B {{\n}}"), &format!("class A<{long}>: B {{\n}}")),
        ],
    );
}

#[test]
fn lines_that_are_lined_up_stay_so() {
    for text in [
        "int a   = 1;\nint bcd = 2;",
        "a(1,   2);\na(111, 2);",
        // With another one between them.
        "int a   = 1;\nint b;\nint bcd = 2;",
        "a\t= 1;\nbcd\t= 2;",
    ] {
        check(Code::C, &[(text, text)]);
    }
    check(Code::C, &[("int a   = 1;\nb = 2;", "int a = 1;\nb = 2;")]);
}

#[test]
fn a_comment_goes_along_with_its_code() {
    check(
        Code::C,
        &[
            ("{\n/*\n * a\n\t*/\nb;\n}", "{\n    /*\n     * a\n        */\n    b;\n}"),
            // Text that somebody has laid out on his own.
            ("{\n/*\n  a\n   b */\nc;\n}", "{\n    /*\n  a\n   b */\n    c;\n}"),
            // One that goes on below.
            ("{\na=b;  // c\n      // d\ne;\n}", "{\n    a = b; // c\n           // d\n    e;\n}"),
            ("f(a, // b\n  // c\n  d);", "f(a, // b\n  // c\n  d);"),
            ("{\nif (a)\n  // b\nc;\n}", "{\n    if (a)\n        // b\n        c;\n}"),
            ("{\n  a;\n//b;\n  c;\n}", "{\n    a;\n//b;\n    c;\n}"),
            // It belongs to the `#define`, which stays too.
            ("{\n  // a\n  #define B\nc;\n}", "{\n  // a\n  #define B\n    c;\n}"),
        ],
    );
    check(Code::CSharp, &[("{\n// a\n#region b\nc;\n}", "{\n    // a\n#region b\n    c;\n}")]);
}

#[test]
fn every_statement_goes_where_the_one_around_it_says() {
    check(
        Code::C,
        &[
            ("if (a)\nb;\nelse\nc;", "if (a)\n    b;\nelse\n    c;"),
            ("do\na();\nwhile (b);\nc;", "do\n    a();\nwhile (b);\nc;"),
            ("{\nif (a\n  && b) {\nc;\n}\n}", "{\n    if (a\n      && b) {\n        c;\n    }\n}"),
            ("f(\n  a\n);", "f(\n  a\n);"),
            ("{\n  a;\nout:\n  b;\n}", "{\n    a;\nout:\n    b;\n}"),
            ("{\n    a;\n  out:\n    b;\n}", "{\n    a;\nout:\n    b;\n}"),
            ("{\n  a;\n  b;\n  out:\n  c;\n}", "{\n    a;\n    b;\n    out:\n    c;\n}"),
            ("switch (a) {\ncase 1:\n{\nb;\n}\ndefault:\nc;\n}", "switch (a) {\ncase 1:\n{\n    b;\n}\ndefault:\n    c;\n}"),
            ("switch (a) {\n  case b ? 1 : 2:\nc;\n}", "switch (a) {\n    case b ? 1 : 2:\n        c;\n}"),
            ("a b[] = {\n 1, 2,\n-3, 4\n};", "a b[] = {\n    1, 2,\n   -3, 4\n};"),
        ],
    );
    // The brackets of a block can stand further in than its head.
    let deep = "void a()\n{\n    if (b)\n        {\n            c;\n        }\n    while (d)\n        {\n            e;\n        }\n}";
    check(Code::C, &[(deep, deep)]);
    check(
        Code::Cpp,
        &[
            ("extern \"C\" {\nint a;\n}", "extern \"C\" {\nint a;\n}"),
            ("namespace a {\n  int b;\n  int c;\n}", "namespace a {\n    int b;\n    int c;\n}"),
            ("class A {\npublic:\n  // b\n  int c;\n};", "class A {\npublic:\n    // b\n    int c;\n};"),
            ("try {\na;\n}\ncatch (b) {\nc;\n}", "try {\n    a;\n}\ncatch (b) {\n    c;\n}"),
            ("template <class A>\nvoid b();", "template <class A>\nvoid b();"),
        ],
    );
    check(
        Code::CSharp,
        &[
            ("a = b switch\n{\n1 => c,\n  _ => d\n};", "a = b switch\n{\n    1 => c,\n    _ => d\n};"),
            ("a = new B\n{\nC = 1,\nD = 2\n};", "a = new B\n{\n    C = 1,\n    D = 2\n};"),
        ],
    );
    check(
        Code::Java,
        &[
            ("class A {\n@b.c.D(1)\n  void e() {\n  }\n}", "class A {\n    @b.c.D(1)\n    void e() {\n    }\n}"),
            ("@interface A {\nint b();\n}", "@interface A {\n    int b();\n}"),
            ("a\n  .b(c -> {\n    d;\n  })\n  .e();", "a\n  .b(c -> {\n      d;\n  })\n  .e();"),
            ("{\n    a(b,\n      c -> { d; });\n}", "{\n    a(b,\n      c -> { d; });\n}"),
        ],
    );
    check(Code::QSharp, &[("if (a)\n{\nb();\n}\nelse\n{\nc();\n}", "if (a)\n{\n    b();\n}\nelse\n{\n    c();\n}")]);
}

/// The parts of an `#if` are read as if only one of them were there. Where that cannot be, the lines keep
/// their place.
#[test]
fn conditions_do_not_confuse_the_brackets() {
    check(
        Code::C,
        &[
            ("#if A\nif (a) {\n#else\nif (b) {\n#endif\nc;\n}", "#if A\nif (a) {\n#else\nif (b) {\n#endif\n    c;\n}"),
            ("#if A\n  }\n#endif\n   a=b;", "#if A\n  }\n#endif\n   a = b;"),
            ("#if A\n  a=b<f(1;\n#endif", "#if A\n  a = b < f(1;\n#endif"),
            // Without an `#if` they mean nothing.
            ("{\n#else\na;\n#endif\nb;\n}", "{\n#else\n    a;\n#endif\n    b;\n}"),
            // The head ends with the first part that closes it, and the other part keeps its lines.
            (
                "if (a\n#if X\n    || b)\n  c;\n#else\n    || d)\n    e;\n#endif\nf;",
                "if (a\n#if X\n    || b)\n    c;\n#else\n    || d)\n    e;\n#endif\nf;",
            ),
        ],
    );
    check(Code::Cpp, &[("#if A\n  a=b<f(1;\n#endif", "#if A\n  a = b<f(1;\n#endif")]);
}

#[test]
fn tabs_stand_for_eight_columns_where_that_fits_better() {
    let two = Style { width: 2, ..SPACES };
    let text = "{\n  if (a)\n    if (b)\n      if (c)\n\td;\n}";
    assert_eq!(laid(Code::C, text, &two), text);
    assert_eq!(laid(Code::C, "{\n\ta;\n\tif (b)\n\t\tc;\n}", &two), "{\n  a;\n  if (b)\n    c;\n}");
    let tabs = Style { tabs: true, ..SPACES };
    assert_eq!(laid(Code::C, "{\n  a(b,\n    c);\n}", &tabs), "{\n\ta(b,\n\t  c);\n}");
}

#[test]
fn brackets_in_each_other_have_an_end() {
    let text = "{".repeat(600) + &"}".repeat(600);
    assert_eq!(tidy(&text, Code::C, &SPACES), Err(Trouble::at(500, "the brackets are nested too deeply")));
}
