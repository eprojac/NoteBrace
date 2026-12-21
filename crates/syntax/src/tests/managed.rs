//! Languages of the JVM and .NET, and Dart.

use super::checks::{expect, outline};
use crate::scope::Scope::*;

#[test]
fn java_members_calls_and_annotations() {
    let text = "package a.b;\nimport java.util.List;\n@Entity(name = make(\"x\"))\npublic class Shop<T extends Item> implements Store {\n  private static final int MAX = 1_000;\n  @Override\n  public <R> List<R> find(final String key, int... n) throws IOException {\n    if (n == null) return new ArrayList<>();\n    return items.stream().map(x -> x.name()).toList();\n  }\n  Shop() { this(1); }\n}\nenum Color { RED(1), BLUE; }\nrecord Point(int x, int y) {}\nString s = \"\"\"\n  a \"b\" \\n\n  \"\"\";";
    expect(
        "java",
        text,
        &[
            ("package", Keyword),
            ("a", Namespace),
            ("List", Type),
            ("@Entity", Attribute),
            ("make", Function),
            ("Shop", TypeDef),
            ("extends", StorageModifier),
            ("Item", Type),
            ("implements", StorageModifier),
            ("MAX", Constant),
            ("1_000", Number),
            ("@Override", Attribute),
            ("find", FunctionDef),
            ("key", VariableParameter),
            ("n", VariableParameter),
            ("throws", StorageModifier),
            ("if", KeywordControl),
            ("null", Constant),
            ("new", KeywordOperator),
            ("stream", Function),
            ("x", VariableParameter),
            ("Shop", FunctionDef),
            ("this", VariableLanguage),
            ("RED", Constant),
            ("Point", TypeDef),
            ("a \"b\"", String),
            ("\\n", StringEscape),
            ("\"\"\"", String),
        ],
    );
    assert_eq!(outline("java", text), ["type Shop 0", "constant MAX 1", "method find 1", "method Shop 1", "type Color 0", "type Point 0"]);
}

#[test]
fn csharp_strings_properties_and_attributes() {
    let text = "using System.Linq;\nnamespace Acme.Core;\n[Serializable]\npublic record struct Point(int X, int Y);\npublic class Cart : Base, ICart\n{\n    public string Name { get; private set; } = \"\";\n    public int Count => items.Count(x => x.Ok);\n    public async Task<int> SaveAsync(CancellationToken token = default)\n    {\n        var p = @\"C:\\dir \"\"x\"\"\";\n        var s = $\"{Name,10:N2} and {{no}} {(ok ? \"a\" : \"b\")}\";\n        var r = \"\"\"raw \"x\" \"\"\";\n        return await Run<int>(p);\n    }\n}";
    expect(
        "csharp",
        text,
        &[
            ("using", Keyword),
            ("System", Namespace),
            ("Acme.Core", Namespace),
            ("[Serializable]", Attribute),
            ("Point", TypeDef),
            ("X", VariableParameter),
            ("Cart", TypeDef),
            ("ICart", Type),
            ("string", Type),
            ("Name", Property),
            ("get", Keyword),
            ("set", Keyword),
            ("Count", Property),
            ("Count", Function),
            ("SaveAsync", FunctionDef),
            ("token", VariableParameter),
            ("@\"C:\\dir", String),
            ("\"\"", StringEscape),
            ("x", String),
            ("\"\"", StringEscape),
            ("$\"", String),
            ("{", StringInterpolation),
            ("Name", Type),
            (":N2", StringEscape),
            ("}", StringInterpolation),
            ("{{", StringEscape),
            ("\"a\"", String),
            ("\"\"\"raw \"x\" \"\"\"", String),
            ("await", KeywordControl),
            ("Run", Function),
        ],
    );
    assert_eq!(outline("csharp", text), ["module Acme.Core 0", "type Point 0", "type Cart 0", "method SaveAsync 1"]);
}

#[test]
fn kotlin_templates_and_definitions() {
    let text = "package a.b\n\n@Serializable\ndata class User(val name: String, var age: Int = 3) : Base(), I {\n  companion object { const val MAX = 10 }\n  fun List<Int>.total(scale: Double): Int = sumOf { it * 2 }\n  override fun toString() = \"$name is ${if (age > 1) \"old ${age}\" else \"new\"}\\n\"\n}\nfun main() { loop@ for (i in 1..3) { break@loop } }\nval t = \"\"\"a \"b\" $x\"\"\"";
    expect(
        "kotlin",
        text,
        &[
            ("package", Keyword),
            ("a", Namespace),
            ("@Serializable", Attribute),
            ("data", StorageModifier),
            ("class", Storage),
            ("User", TypeDef),
            ("name", VariableParameter),
            ("String", Type),
            ("MAX", Constant),
            ("fun", Storage),
            ("total", FunctionDef),
            ("scale", VariableParameter),
            ("it", VariableLanguage),
            ("toString", FunctionDef),
            ("$name", StringInterpolation),
            ("${", StringInterpolation),
            ("if", KeywordControl),
            ("\"old", String),
            ("${", StringInterpolation),
            ("}", StringInterpolation),
            ("\\n", StringEscape),
            ("main", FunctionDef),
            ("loop@", Label),
            ("@loop", Label),
            ("\"\"\"a \"b\"", String),
            ("$x", StringInterpolation),
        ],
    );
    assert_eq!(outline("kotlin", text), ["type User 0", "constant MAX 1", "method total 1", "method toString 1", "function main 0"]);
}

#[test]
fn scala_interpolators_and_nested_comments() {
    let text = "package a\nobject Main extends App {\n  def add[A](x: Int, y: A)(implicit z: Z): Int = s\"$x and ${y.f(\"q\")} $$\".length\n  val MAX = 3\n  x match { case Some(v) => v }\n}\n/* /* */ */ case class P(a: Int)";
    expect(
        "scala",
        text,
        &[
            ("object", Storage),
            ("Main", TypeDef),
            ("extends", StorageModifier),
            ("add", FunctionDef),
            ("x", VariableParameter),
            ("Int", Type),
            ("z", VariableParameter),
            ("$x", StringInterpolation),
            ("${", StringInterpolation),
            ("f", Function),
            ("$$", StringEscape),
            ("match", KeywordControl),
            ("P", TypeDef),
        ],
    );
    assert_eq!(outline("scala", text), ["type Main 0", "method add 1", "constant MAX 1", "type P 0"]);
}

#[test]
fn dart_functions_and_strings() {
    let text = "import 'dart:io' show File;\nclass A extends B with C {\n  final int x;\n  const A(this.x, {required String name});\n  @override\n  Widget build(BuildContext context) {\n    if (x > 1) { print('a $x ${x + 1} \\n'); }\n    return Text(r'raw $no');\n  }\n  int get size => 3;\n}\nvoid main() async { run(); }";
    expect(
        "dart",
        text,
        &[
            ("import", Keyword),
            ("'dart:io'", String),
            ("A", TypeDef),
            ("extends", StorageModifier),
            ("x", VariableParameter),
            ("@override", Attribute),
            ("build", FunctionDef),
            ("context", VariableParameter),
            ("if", KeywordControl),
            ("print", Function),
            ("$x", StringInterpolation),
            ("${", StringInterpolation),
            ("\\n", StringEscape),
            ("r'raw $no'", String),
            ("main", FunctionDef),
            ("run", Function),
        ],
    );
    assert_eq!(outline("dart", text), ["type A 0", "method A 1", "method build 1", "function main 0"]);
}

#[test]
fn qsharp_operations_types_and_strings() {
    let text = "namespace Acme.Chance {\n    open Microsoft.Quantum.Intrinsic;\n    @EntryPoint()\n    operation Toss(count : Int) : Result[] is Adj {\n        use q = Qubit();\n        within { H(q); } apply { Message($\"{count} \\n\"); }\n        return M(q) == One ? [] | 0x1F; // done\n    }\n    function Id<'T>(x : 'T) : 'T { return x; }\n    newtype Pair = (Int, Double);\n}";
    expect(
        "qsharp",
        text,
        &[
            ("namespace", Storage),
            ("Acme.Chance", Namespace),
            ("open", Keyword),
            ("Quantum", Namespace),
            ("@EntryPoint", Attribute),
            ("Toss", FunctionDef),
            ("Int", Type),
            ("is", StorageModifier),
            ("use", Storage),
            ("within", KeywordControl),
            ("H", Function),
            ("\\n", StringEscape),
            ("One", Constant),
            ("0x1F", Number),
            ("// done", Comment),
            ("'T", Type),
            ("Pair", TypeDef),
        ],
    );
    assert_eq!(outline("qsharp", text), ["module Acme.Chance 0", "function Toss 1", "function Id 1", "type Pair 1"]);
}
