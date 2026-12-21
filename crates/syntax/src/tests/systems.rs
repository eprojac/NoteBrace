//! Rust, the C family, Go, Zig and Swift.

use super::checks::{expect, expect_none, outline};
use crate::scope::Scope::*;

#[test]
fn rust_tells_definitions_from_calls() {
    expect(
        "rust",
        "pub fn run<'a>(name: &'a str) -> Result<u32, Error> { std::mem::take(x); s.len; vec![1_0u8, 0xFF] }",
        &[
            ("pub", StorageModifier),
            ("fn", Storage),
            ("run", FunctionDef),
            ("'a", Label),
            ("name", VariableParameter),
            ("str", Type),
            ("Result", Type),
            ("std", Namespace),
            ("take", Function),
            ("len", Property),
            ("vec", Macro),
            ("1_0u8", Number),
            ("0xFF", Number),
        ],
    );
}

#[test]
fn rust_strings_and_chars() {
    expect(
        "rust",
        r##"let s = r#"a "quoted" \n"#; b"\x00"; let c = '\''; let d = 'é'; "x {name:?} {{ \u{1F600}""##,
        &[
            (r##"r#"a "quoted" \n"#"##, String),
            ("b\"", String),
            (r"\x00", StringEscape),
            (r"\'", StringEscape),
            ("'é'", String),
            ("{name:?}", StringInterpolation),
            ("{{", StringEscape),
            (r"\u{1F600}", StringEscape),
        ],
    );
    // A raw string goes on over lines until its own number of hashes.
    expect("rust", "r##\"a\n\"# b\n\"## fn", &[("r##\"a", String), ("\"# b", String), ("\"##", String), ("fn", Storage)]);
}

#[test]
fn rust_block_comments_nest() {
    expect("rust", "/* a /* b */ c */ let", &[("/* a /* b */ c */", Comment), ("let", Storage)]);
    expect(
        "rust",
        "/** doc\n*/ fn x() {} //// plain\n//! doc",
        &[("/** doc", DocComment), ("*/", DocComment), ("x", FunctionDef), ("//// plain", Comment), ("//! doc", DocComment)],
    );
    expect_none("rust", "/**/ fn x() {}", DocComment);
}

#[test]
fn rust_attributes_hold_brackets_and_strings() {
    expect("rust", "#[cfg(feature = \"a]\", any[b])]\nstruct S;", &[("\"a]\"", String), ("struct", Storage), ("S", TypeDef)]);
}

#[test]
fn rust_outline() {
    let text = "struct A;\nimpl<T> Show for A<T> {\n    const N: usize = 1;\n    fn go(&self) {}\n}\nmod m { fn inner() {} }\nconst fn k() {}\nmacro_rules! twice { () => {} }";
    assert_eq!(
        outline("rust", text),
        ["type A 0", "type Show for A<T> 0", "constant N 1", "method go 1", "module m 0", "function inner 1", "function k 0", "macro twice 0"]
    );
}

#[test]
fn c_functions_types_and_the_preprocessor() {
    let text = "#include <stdio.h> // io\n#define MAX(a, b) ((a) > (b) ? (a) : (b))\nstatic int helper(const char *name, size_t len);\ntypedef struct point { int x, y; } point_t;\nenum color { RED = 1, GREEN };\nint main(int argc, char **argv) {\n  struct point p = { .x = 1 };\n  printf(\"%-5s %d%%\\n\", argv[0], p.y->z);\nout:\n  goto out;\n  return 0x1fUL + 'a' + 1.5e3f;\n}\nstatic int helper(const char *name, size_t len) { return 0; }";
    expect(
        "c",
        text,
        &[
            ("#include", KeywordControl),
            ("<stdio.h>", String),
            ("// io", Comment),
            ("#define", KeywordControl),
            ("MAX", Macro),
            ("a", VariableParameter),
            ("helper", FunctionDef),
            ("name", VariableParameter),
            ("size_t", Type),
            ("point", TypeDef),
            ("x", Property),
            ("point_t", TypeDef),
            ("color", TypeDef),
            ("RED", Constant),
            ("main", FunctionDef),
            ("argv", VariableParameter),
            ("printf", Function),
            ("%-5s", StringEscape),
            ("%d%%\\n", StringEscape),
            ("z", Property),
            ("out", Label),
            ("goto", KeywordControl),
            ("out", Label),
            ("0x1fUL", Number),
            ("1.5e3f", Number),
        ],
    );
    assert_eq!(outline("c", text), ["macro MAX 0", "type point 0", "type point_t 0", "type color 0", "function main 0", "function helper 0"]);
}

#[test]
fn c_declarations_are_listed_when_nothing_defines_them() {
    assert_eq!(outline("c", "int open_file(const char *path);\nvoid close_file(int);"), ["function open_file 0", "function close_file 0"]);
}

#[test]
fn c_disabled_code_is_a_comment() {
    expect(
        "c",
        "#if 0\nint a;\n#if X\n#endif\nint b;\n#else\nint c;\n#endif",
        &[("int a;", Comment), ("int b;", Comment), ("#else", KeywordControl), ("int", Type), ("#endif", KeywordControl)],
    );
}

#[test]
fn c_lines_that_end_in_a_backslash_go_on() {
    expect("c", "#define A \"x\\\ny\" + 1\nint z;\n// note \\\nstill\nint", &[("y\"", String), ("int", Type), ("still", Comment), ("int", Type)]);
}

#[test]
fn cpp_classes_templates_and_raw_strings() {
    let text = "namespace app::core {\ntemplate <typename T, class U = std::vector<T>>\nclass Box final : public Base<T> {\npublic:\n  explicit Box(int n) : size_(n), data_{nullptr} { reset(); }\n  ~Box();\n  bool operator==(const Box& o) const;\n  virtual void draw(Canvas& c) const override = 0;\nprivate:\n  int size_ = 0;\n};\nint Box::area(int w) { auto s = R\"x(a )\" b)x\"; return static_cast<int>(w); }\nenum class Kind : uint8_t { A, B };\n}";
    expect(
        "cpp",
        text,
        &[
            ("app::core", Namespace),
            ("template", Storage),
            ("typename", Storage),
            ("Box", TypeDef),
            ("final", StorageModifier),
            ("public", StorageModifier),
            ("Base", Type),
            ("public", StorageModifier),
            ("Box", FunctionDef),
            ("n", VariableParameter),
            ("size_", Property),
            ("data_", Property),
            ("reset", Function),
            ("~Box", FunctionDef),
            ("operator", Storage),
            ("==", FunctionDef),
            ("draw", FunctionDef),
            ("override", StorageModifier),
            ("size_", Property),
            ("Box::", Namespace),
            ("area", FunctionDef),
            ("R\"x(a )\" b)x\"", String),
            ("static_cast", KeywordOperator),
            ("Kind", TypeDef),
            ("A", Constant),
        ],
    );
    assert_eq!(
        outline("cpp", text),
        [
            "module app::core 0",
            "type Box 1",
            "method Box 2",
            "method ~Box 2",
            "method operator== 2",
            "method draw 2",
            "method Box::area 1",
            "type Kind 1"
        ]
    );
}

#[test]
fn objective_c_messages_and_methods() {
    let text = "#import \"A.h\"\n@interface Dog : Animal <Pet>\n@property (nonatomic, strong) NSString *name;\n- (void)bark:(int)times loudly:(BOOL)yes;\n@end\n@implementation Dog\n- (void)bark:(int)times loudly:(BOOL)yes {\n  [self say:@\"wow\" times:@(3)];\n}\n@end";
    expect(
        "objective-c",
        text,
        &[
            ("\"A.h\"", String),
            ("@interface", Storage),
            ("Dog", TypeDef),
            ("Animal", Type),
            ("@property", Storage),
            ("nonatomic", StorageModifier),
            ("bark", FunctionDef),
            ("times", VariableParameter),
            ("loudly", FunctionDef),
            ("@end", Keyword),
            ("self", VariableLanguage),
            ("say", Function),
            ("@\"wow\"", String),
            ("times", Function),
        ],
    );
    assert_eq!(outline("objective-c", text), ["type Dog 0", "method bark 0", "type Dog 0", "method bark 0"]);
}

#[test]
fn go_receivers_groups_and_strings() {
    let text = "package main\n\nimport \"fmt\"\n\nconst (\n\tA = iota\n\tB\n)\n\ntype Point struct {\n\tX, Y int `json:\"x\"`\n}\n\nfunc (p *Point) Move(dx, dy int, f func(int) error) (string, error) {\n\tp.X += dx\n\tfmt.Printf(\"%d\\n\", p.X)\n\tfor i := range 10 { go run[int](i) }\n\treturn `raw\n\\n`, nil\n}\n\nfunc Map[T any](xs []T) {}";
    expect(
        "go",
        text,
        &[
            ("package", Keyword),
            ("main", Namespace),
            ("A", Constant),
            ("iota", Constant),
            ("Point", TypeDef),
            ("int", Type),
            ("p", VariableParameter),
            ("Point", Type),
            ("Move", FunctionDef),
            ("dx", VariableParameter),
            ("dy", VariableParameter),
            ("func", Storage),
            ("error", Type),
            ("Printf", Function),
            ("%d\\n", StringEscape),
            ("range", KeywordControl),
            ("run", Function),
            ("`raw", String),
            ("\\n`", String),
            ("nil", Constant),
            ("Map", FunctionDef),
        ],
    );
    assert_eq!(outline("go", text), ["constant A 0", "constant B 0", "type Point 0", "method Move 0", "function Map 0"]);
}

#[test]
fn zig_definitions() {
    let text = "const std = @import(\"std\");\npub const Point = struct {\n    x: f32,\n    pub fn len(self: *const Point) f32 { return @sqrt(self.x); }\n};\ntest \"adds\" {\n    const s =\n        \\\\line \"one\"\n    ;\n}";
    expect(
        "zig",
        text,
        &[
            ("@import", Function),
            ("Point", TypeDef),
            ("len", FunctionDef),
            ("self", VariableParameter),
            ("@sqrt", Function),
            ("\"adds\"", String),
            ("\\\\line \"one\"", String),
            (";", Punctuation),
        ],
    );
    assert_eq!(outline("zig", text), ["type Point 0", "method len 1", "function adds 0"]);
}

#[test]
fn swift_interpolation_and_raw_strings() {
    let text = "import Foundation\n@objc final class Dog: Animal {\n  init(name: String) { super.init() }\n  func bark(at who: Person, _ n: Int = 2) -> String {\n    let s = \"a \\(who.name(\"x\")) b\"\n    return #\"raw \\n \\#(n) \"quoted\" \"#\n  }\n}\n/* a /* b */ c */ struct S {}";
    expect(
        "swift",
        text,
        &[
            ("Foundation", Namespace),
            ("@objc", Attribute),
            ("final", StorageModifier),
            ("Dog", TypeDef),
            ("init", FunctionDef),
            ("name", VariableParameter),
            ("bark", FunctionDef),
            ("at", VariableParameter),
            ("who", VariableParameter),
            ("\"a", String),
            ("\\(", StringInterpolation),
            ("name", Function),
            ("\"x\"", String),
            (")", StringInterpolation),
            ("b\"", String),
            ("#\"raw \\n", String),
            ("\\#(", StringInterpolation),
            ("\"quoted\" \"#", String),
            ("S", TypeDef),
        ],
    );
    assert_eq!(outline("swift", text), ["type Dog 0", "method init 1", "method bark 1", "type S 0"]);
}
