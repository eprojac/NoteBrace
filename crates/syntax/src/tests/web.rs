use super::checks::{expect, expect_none, outline};
use crate::scope::Scope::*;

#[test]
fn javascript_tells_a_regex_from_a_division() {
    expect("javascript", "x = a / b / c", &[("/", Operator), ("/", Operator)]);
    expect_none("javascript", "x = a / b / c; y = (a) / 2 / f[1] / 3", StringRegex);
    expect(
        "javascript",
        r"return /[/\]]+\d/gi.test(s)",
        &[("/[/", StringRegex), (r"\]", StringEscape), (r"]+", StringRegex), (r"\d", StringEscape), ("/gi", StringRegex), ("test", Function)],
    );
    // The value may be on the line above.
    expect_none("javascript", "const r = total\n  / count / 2", StringRegex);
}

#[test]
fn javascript_templates_nest() {
    expect(
        "javascript",
        "`a ${b + `c ${ {d: 1}.d } e`} f`; g()",
        &[
            ("`a", String),
            ("${", StringInterpolation),
            ("`c", String),
            ("${", StringInterpolation),
            ("d", Property),
            ("}", StringInterpolation),
            ("e`", String),
            ("}", StringInterpolation),
            ("f`", String),
            ("g", Function),
        ],
    );
}

#[test]
fn javascript_definitions() {
    let text = "export async function* load(a, {b, c: d} = {}, ...rest) {}\nconst pick = (x) => x;\nclass A extends B.C {\n  #p = 1;\n  static async get(id) { return this.#p(id); }\n  on = () => {\n    call();\n  }\n}\nconst MAX_SIZE = 3;";
    expect(
        "javascript",
        text,
        &[
            ("load", FunctionDef),
            ("a", VariableParameter),
            ("b", VariableParameter),
            ("c", Property),
            ("rest", VariableParameter),
            ("pick", FunctionDef),
            ("x", VariableParameter),
            ("A", TypeDef),
            ("extends", StorageModifier),
            ("#p", Property),
            ("get", FunctionDef),
            ("this", VariableLanguage),
            ("call", Function),
        ],
    );
    assert_eq!(outline("javascript", text), ["function load 0", "function pick 0", "type A 0", "method get 1", "method on 1", "constant MAX_SIZE 0"]);
}

#[test]
fn jsx_tags_and_comparisons() {
    expect(
        "jsx",
        "const A = () => <Foo.Bar id=\"x\" {...p} on={() => a < b}>text & <br/> {list.map(i => <li>{i}</li>)}</Foo.Bar>;\nlet y = 1;",
        &[
            ("A", FunctionDef),
            ("Foo.Bar", Tag),
            ("id", TagAttribute),
            ("\"x\"", String),
            ("on", TagAttribute),
            ("<", Operator),
            ("br", Tag),
            ("map", Function),
            ("li", Tag),
            ("li", Tag),
            ("Foo.Bar", Tag),
            ("let", Storage),
            ("1", Number),
        ],
    );
}

#[test]
fn typescript_types() {
    let text = "interface Shape<T> extends Base { area(x: number): T; name?: string }\ntype Id = string | number;\nenum Color { Red = 1, Green }\nnamespace A.B { export function f<T extends Id>(this: Window, a: Map<string, T> = new Map(), b?: T): void {} }\nconst x = y as Id; foo<string>(x);\nabstract class P { constructor(private readonly q: string) { super(); } }";
    expect(
        "typescript",
        text,
        &[
            ("interface", Storage),
            ("Shape", TypeDef),
            ("area", FunctionDef),
            ("x", VariableParameter),
            ("number", Type),
            ("name", Property),
            ("string", Type),
            ("Id", TypeDef),
            ("Color", TypeDef),
            ("Red", Constant),
            ("A.B", Namespace),
            ("f", FunctionDef),
            ("extends", KeywordOperator),
            ("a", VariableParameter),
            ("Map", Type),
            ("string", Type),
            ("new", KeywordOperator),
            ("b", VariableParameter),
            ("void", Type),
            ("as", KeywordOperator),
            ("foo", Function),
            ("abstract", StorageModifier),
            ("P", TypeDef),
            ("constructor", FunctionDef),
            ("private", StorageModifier),
            ("q", VariableParameter),
            ("super", VariableLanguage),
        ],
    );
    assert_eq!(
        outline("typescript", text),
        ["type Shape 0", "method area 1", "type Id 0", "type Color 0", "module A.B 0", "function f 1", "type P 0", "method constructor 1"]
    );
}

#[test]
fn tsx_generic_arrows_are_not_tags() {
    expect("tsx", "const f = <T,>(x: T) => <b>{x}</b>;", &[("T", Type), ("b", Tag), ("b", Tag)]);
}

#[test]
fn an_ambient_module_without_a_body_ends_with_its_name() {
    let text = "declare module \"a/b\"\nexport const c = 1;\nfunction d() {}";
    expect("typescript", text, &[("declare", StorageModifier), ("module", Storage), ("\"a/b\"", String), ("export", Keyword), ("const", Storage)]);
    assert_eq!(outline("typescript", text), ["module a/b 0", "function d 0"]);
}

#[test]
fn a_regex_longer_than_the_lexer_looks_ahead() {
    let text = format!("var a = /[`{}]/;\nlet b;", "\\u0123-\\u0345".repeat(1000));
    expect("javascript", &text, &[("var", Storage), ("let", Storage), (";", Punctuation)]);
}
