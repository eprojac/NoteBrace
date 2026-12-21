//! What real tools print, and the places that are found in it. `/w` is the working folder.

use std::path::Path;

use notebrace_tools::build;

/// `path:line:column message` of every problem.
fn found(name: &str, output: &str) -> Vec<String> {
    let system = build::builtin().iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name}"));
    let problems = build::problems(system, output, Path::new("/w"));
    let path = |p: &build::Problem| p.path.display().to_string().replace(std::path::MAIN_SEPARATOR, "/");
    problems.iter().map(|p| format!("{}:{}:{} {}", path(p), p.line, p.column, p.message)).collect()
}

fn check(name: &str, output: &str, expected: &[&str]) {
    assert_eq!(found(name, output), expected, "{name}:\n{output}");
}

#[test]
fn cargo() {
    check(
        "Cargo",
        "   Compiling app v0.1.0 (/w)
error[E0433]: failed to resolve: use of undeclared type `Foo`
 --> src/lib.rs:1:9
  |
1 | pub use Foo;
  |         ^^^ use of undeclared type `Foo`

error: unexpected closing delimiter: `}`
  --> src/my file.rs:10:1
   |
10 | }
   | ^ unexpected closing delimiter

For more information about this error, try `rustc --explain E0433`.
error: could not compile `app` (lib) due to 2 previous errors
",
        &[
            "/w/src/lib.rs:1:9 error[E0433]: failed to resolve: use of undeclared type `Foo`",
            "/w/src/my file.rs:10:1 error: unexpected closing delimiter: `}`",
        ],
    );
    check(
        "Cargo",
        "error: invalid table header\n --> Cargo.toml:3:1\n  |\n3 | [dependencies\n  | ^\n",
        &["/w/Cargo.toml:3:1 error: invalid table header"],
    );
    check(
        "Cargo",
        "
running 2 tests
test a ... FAILED

---- a stdout ----

thread 'a' (41599578) panicked at src/lib.rs:3:21:
index out of bounds: the len is 0 but the index is 3
stack backtrace:
   0: __rustc::rust_begin_unwind
             at /rustc/59807616e1fa2540724bfbac14d7976d7e4a3860/library/std/src/panicking.rs:689:5
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
",
        &["/w/src/lib.rs:3:21 index out of bounds: the len is 0 but the index is 3"],
    );
    check(
        "Cargo",
        "thread 'main' panicked at 'no luck', src/main.rs:2:5\nthread 'main' panicked at /rustc/5980/library/core/src/option.rs:1:2:\nx\n",
        &["/w/src/main.rs:2:5 'no luck'"],
    );
}

#[test]
fn c_and_cpp_compilers() {
    let gcc = "In file included from /w/inc/b.h:1,
                 from main.c:1:
/w/inc/a.h:2:1: error: unknown type name 'foo'
    2 | foo x;
      | ^~~
main.c: In function 'main':
main.c:3:12: error: 'x' undeclared (first use in this function)
    3 |     return x;
      |            ^
main.c:3:12: note: each undeclared identifier is reported only once for each function it appears in
main.c:4:9: warning: unused variable 'y' [-Wunused-variable]
/usr/bin/ld: /tmp/cc1.o: in function `main':
main.c:(.text+0x9): undefined reference to `foo'
collect2: error: ld returned 1 exit status
";
    let expected = [
        "/w/inc/a.h:2:1 error: unknown type name 'foo'",
        "/w/main.c:3:12 error: 'x' undeclared (first use in this function)",
        "/w/main.c:4:9 warning: unused variable 'y' [-Wunused-variable]",
    ];
    check("C, single file", gcc, &expected);
    check("Make", gcc, &expected);
    check("CMake", gcc, &expected);
    check(
        "C++, single file",
        "In file included from a b.cpp:1:
./a.h:1:9: error: unknown type name 'x'
    1 | int bad(x y);
      |         ^
a b.cpp:2:35: error: no matching member function for call to 'push_back'
/usr/include/c++/v1/vector.h:455:60: note: candidate function not viable: no known conversion
fatal error: too many errors emitted, stopping now [-ferror-limit=]
2 errors generated.
",
        &["/w/a.h:1:9 error: unknown type name 'x'", "/w/a b.cpp:2:35 error: no matching member function for call to 'push_back'"],
    );
    check(
        "Make",
        "make: Entering directory '/w/my lib'
cc -c a.c
a.c:1:1: error: one
make[1]: Entering directory '/w/my lib/sub'
a.c:1:1: error: two
make[1]: Leaving directory '/w/my lib/sub'
a.c:2:1: error: three
make: *** [Makefile:3: all] Error 1
",
        &["/w/my lib/a.c:1:1 error: one", "/w/my lib/sub/a.c:1:1 error: two", "/w/my lib/a.c:2:1 error: three"],
    );
    check(
        "CMake",
        "CMake Deprecation Warning at CMakeLists.txt:1 (cmake_minimum_required):
  Compatibility with CMake < 3.10 will be removed.

ninja: Entering directory `build'
../src/a.c:3:5: error: no
",
        &["/w/CMakeLists.txt:1:1 Compatibility with CMake < 3.10 will be removed.", "/w/src/a.c:3:5 error: no"],
    );
}

#[test]
fn python() {
    check(
        "Python",
        "done: yes
/w/grp.py:5: UserWarning: loud
  warnings.warn(\"loud\")
  + Exception Group Traceback (most recent call last):
  |   File \"/w/grp.py\", line 7, in <module>
  |     f()
  |     ~^^
  |   File \"/w/grp.py\", line 3, in f
  |     raise ExceptionGroup(\"two\", [ValueError(\"one\"), KeyError(\"k\")])
  | ExceptionGroup: two (2 sub-exceptions)
  +-+---------------- 1 ----------------
    | ValueError: one
    +---------------- 2 ----------------
    | KeyError: 'k'
    +------------------------------------
",
        &[
            "/w/grp.py:5:1 UserWarning: loud",
            "/w/grp.py:7:1 ExceptionGroup: two (2 sub-exceptions)",
            "/w/grp.py:3:1 ExceptionGroup: two (2 sub-exceptions)",
        ],
    );
    check(
        "Python",
        "FE
======================================================================
ERROR: test_b (test_a.T.test_b) (i=1)
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"<frozen runpy>\", line 198, in _run_module_as_main
  File \"/w/ut/test_a.py\", line 7, in test_b
    raise RuntimeError(\"x\")
RuntimeError: x

======================================================================
FAIL: test_a (test_a.T.test_a)
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"/w/ut/test_a.py\", line 4, in test_a
    self.assertEqual(1, 2)
    ~~~~~~~~~~~~~~~~^^^^^^
AssertionError: 1 != 2

----------------------------------------------------------------------
Ran 2 tests in 0.000s

FAILED (failures=1, errors=1)
",
        &["/w/ut/test_a.py:7:1 RuntimeError: x", "/w/ut/test_a.py:4:1 AssertionError: 1 != 2"],
    );
    check(
        "Python",
        "Sorry: IndentationError: expected an indented block after 'if' statement on line 1 (ind.py, line 2)",
        &["/w/ind.py:2:1 IndentationError: expected an indented block after 'if' statement on line 1"],
    );
    // Recursion: the same frame is listed once. A printed stack does not get the message of something later.
    let frame = "  File \"/w/a.py\", line 3, in f\n    return f()\n";
    check(
        "Python",
        &format!("Traceback (most recent call last):\n{}RecursionError: too deep\n", frame.repeat(3)),
        &["/w/a.py:3:1 RecursionError: too deep"],
    );
    check("Python", &format!("{frame}and then\nresult: 5\n"), &["/w/a.py:3:1 File \"/w/a.py\", line 3, in f"]);
}

#[test]
fn typescript_and_packages() {
    let tsc = "src/a.ts(3,5): error TS2322: Type 'string' is not assignable to type 'number'.
src/x (old)/b.tsx(10,17): error TS2741: Property 'id' is missing in type '{}'.
  'id' is declared here.
error TS18003: No inputs were found in config file.
";
    let expected = [
        "/w/src/a.ts:3:5 error TS2322: Type 'string' is not assignable to type 'number'.",
        "/w/src/x (old)/b.tsx:10:17 error TS2741: Property 'id' is missing in type '{}'.",
    ];
    check("TypeScript", tsc, &expected);
    check("npm", tsc, &expected);
    check(
        "npm",
        "> app@1.0.0 test
> jest

  ● adds

    expect(received).toBe(expected)

      at Object.<anonymous> (src/a.test.js:5:20)
      at processTicksAndRejections (node:internal/process/task_queues:105:5)

src/b.js (3:9): \"x\" is not exported by \"src/c.js\", imported by \"src/b.js\".
✘ [ERROR] Could not resolve \"x\"

    src/d.js:1:7:
      1 │ import \"x\"
        ╵        ~~~
/w/e.js:3
throw new Error('e');
^

Error: e
    at Object.<anonymous> (/w/e.js:3:7)
",
        &[
            "/w/src/a.test.js:5:20 at Object.<anonymous> (src/a.test.js:5:20)",
            "/w/src/b.js:3:9 \"x\" is not exported by \"src/c.js\", imported by \"src/b.js\".",
            "/w/src/d.js:1:7 Could not resolve \"x\"",
            "/w/e.js:3:1 Error: e",
            "/w/e.js:3:7 Error: e",
        ],
    );
}

#[test]
fn node() {
    check(
        "Node",
        "Trace: here
    at f (/w/t.js:1:1)
other output
more
/w/app/(group)/page.js:3
throw new TypeError('x');
^

TypeError: x
    at async f (/w/app/(group)/page.js:3:11)
    at async Promise.all (index 0)
    at eval (eval at <anonymous> (/w/a.js:1:1), <anonymous>:1:1)
    at new Foo (/w/a.js:4:2)
    at Module._compile (node:internal/modules/cjs/loader:1554:14)
    at node:internal/main/run_main_module:36:49 {
  code: 'X'
}

Node.js v26.0.0
file:///w/my%20dir/m.mjs:7
  x = = 1
      ^

SyntaxError: Unexpected token '='
    at async file:///w/my%20dir/m.mjs:7:1
",
        &[
            "/w/t.js:1:1 at f (/w/t.js:1:1)",
            "/w/app/(group)/page.js:3:1 TypeError: x",
            "/w/app/(group)/page.js:3:11 TypeError: x",
            "/w/a.js:4:2 TypeError: x",
            "/w/my dir/m.mjs:7:1 SyntaxError: Unexpected token '='",
        ],
    );
}

#[test]
fn go() {
    check(
        "Go",
        "# example.com/app
./main.go:7:2: undefined: foo
main.go:3:8: package foo is not in std (/usr/local/go/src/foo)
vet: ./a b.go:1:2: expected 'package'
--- FAIL: TestX (0.00s)
    x_test.go:12: got 1, want 2
FAIL
",
        &[
            "/w/main.go:7:2 undefined: foo",
            "/w/main.go:3:8 package foo is not in std (/usr/local/go/src/foo)",
            "/w/a b.go:1:2 expected 'package'",
            "/w/x_test.go:12:1 got 1, want 2",
        ],
    );
    check(
        "Go",
        "panic: runtime error: index out of range [5] with length 3

goroutine 1 [running]:
main.f(...)
\t/w/main.go:5
main.main()
\t/w/main.go:9 +0x1c
created by main.run in goroutine 1
\t/w/run.go:20 +0x5d
exit status 2
",
        &[
            "/w/main.go:5:1 panic: runtime error: index out of range [5] with length 3",
            "/w/main.go:9:1 panic: runtime error: index out of range [5] with length 3",
            "/w/run.go:20:1 panic: runtime error: index out of range [5] with length 3",
        ],
    );
}

#[test]
fn java_and_dotnet() {
    check(
        "Java, single file",
        "A.java:3: error: ';' expected
        int x = 1
                 ^
1 error
Exception in thread \"main\" java.lang.IllegalStateException: no
\tat java.base/java.util.ArrayList.get(ArrayList.java:427)
\tat A.lambda$main$0(A.java:8)
\tat A.main(A.java:4)
Caused by: java.lang.NullPointerException
\tat A.main(A.java:5)
\t... 3 more
",
        &[
            "/w/A.java:3:1 error: ';' expected",
            "/w/A.java:8:1 java.lang.IllegalStateException: no",
            "/w/A.java:4:1 java.lang.IllegalStateException: no",
            "/w/A.java:5:1 java.lang.NullPointerException",
        ],
    );
    // `dotnet build` prints everything again at its end.
    let twice = "/w/P.cs(3,5): error CS0103: The name 'x' does not exist [/w/P.csproj]\n".repeat(2);
    check(
        ".NET",
        &format!("{twice}Unhandled exception. System.Exception: no\n   at P.Main(String[] args) in /w/P.cs:line 5\n"),
        &["/w/P.cs:3:5 error CS0103: The name 'x' does not exist", "/w/P.cs:5:1 System.Exception: no"],
    );
}

#[test]
fn scripts_and_swift() {
    check(
        "Ruby",
        "r.rb:2:in `f': x (RuntimeError)\n\tfrom r.rb:5:in `g'\ns.rb:1: syntax error, unexpected end-of-input\n",
        &["/w/r.rb:2:1 x (RuntimeError)", "/w/r.rb:5:1 in `g'", "/w/s.rb:1:1 syntax error, unexpected end-of-input"],
    );
    check(
        "Shell script",
        "a\nb.sh: line 2: foo: command not found\nb.sh: line 4: syntax error: unexpected end of file from `if' command on line 3",
        &["/w/b.sh:2:1 foo: command not found", "/w/b.sh:4:1 syntax error: unexpected end of file from `if' command on line 3"],
    );
    check(
        "Swift",
        "s.swift:1:14: error: cannot convert value\n1 | let x: Int = \"a\"\n  |              `- error: cannot convert value\n",
        &["/w/s.swift:1:14 error: cannot convert value"],
    );
}
