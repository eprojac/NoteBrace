//! CSS, SCSS and Less.

use super::checks::{expect, outline};
use crate::scope::Scope::*;

#[test]
fn css_selectors_declarations_and_values() {
    let text = "@charset \"utf-8\";\n:root { --main: #06c; }\na:hover, .b > #c[href^=\"x\"]::before,\nul li:nth-child(2n+1) {\n  color: var(--main, rgba(0, 0, 0, .5)) !important;\n  margin: -1px 10% calc(100% - 2rem);\n  background: url(x.png) no-repeat /* c */\n}\nh1{font:12px/1.5 \"A B\",serif}";
    expect(
        "css",
        text,
        &[
            ("@charset", Keyword),
            ("\"utf-8\"", String),
            (":root", Attribute),
            ("--main", Variable),
            ("#06c", Constant),
            ("a", Tag),
            (":hover", Attribute),
            (".b", TagAttribute),
            (">", Operator),
            ("#c", Constant),
            ("href", TagAttribute),
            ("\"x\"", String),
            ("::before", Attribute),
            ("ul", Tag),
            ("2n", Number),
            ("color", Property),
            ("var", Function),
            ("--main", Variable),
            ("rgba", Function),
            (".5", Number),
            ("!important", Keyword),
            ("-1px", Number),
            ("10%", Number),
            ("-", Operator),
            ("2rem", Number),
            ("x.png", String),
            ("no-repeat", Constant),
            ("/* c */", Comment),
            ("h1", Tag),
            ("font", Property),
            ("12px", Number),
            ("serif", Constant),
        ],
    );
}

#[test]
fn css_outline_lists_selectors_inside_of_media_queries() {
    let text = "a, b {\n  color: red;\n}\n@media screen and (max-width: 600px) {\n  .a:hover > p { x: y }\n}\n@keyframes spin { from { top: 0 } 50% { top: 1px } }\n/* .no {} */\nul li {";
    assert_eq!(outline("css", text), ["selector a, b 0", "selector .a:hover > p 0", "symbol spin 0", "selector ul li 0"]);
    expect(
        "css",
        text,
        &[
            ("@media", KeywordControl),
            ("and", KeywordOperator),
            ("max-width", Property),
            ("spin", FunctionDef),
            ("from", KeywordOperator),
            ("50%", Number),
        ],
    );
}

#[test]
fn scss_variables_mixins_and_nesting() {
    let text = "@use \"sass:math\" as m;\n$pad: 10px !default; // c\n@mixin box($w, $h: 2px) { width: $w; }\n.card {\n  &:hover { color: red; }\n  #{$x}-top: 1px;\n  .#{$n} & { @include box(1px); }\n  @if $a == b and not $c { width: math.div($pad, 2) + 1; }\n  a:hover { b: c }\n}\n%base { x: \"a #{$b}\" }";
    expect(
        "scss",
        text,
        &[
            ("@use", Keyword),
            ("$pad", Variable),
            ("10px", Number),
            ("!default", Keyword),
            ("// c", Comment),
            ("@mixin", Keyword),
            ("box", FunctionDef),
            ("width", Property),
            ("$w", Variable),
            (".card", TagAttribute),
            ("&", VariableLanguage),
            (":hover", Attribute),
            ("color", Property),
            ("#{", StringInterpolation),
            ("$x", Variable),
            ("-top", Property),
            ("1px", Number),
            ("@include", Keyword),
            ("box", Function),
            ("@if", KeywordControl),
            ("and", KeywordOperator),
            ("math", Namespace),
            ("div", Function),
            ("a", Tag),
            ("%base", TagAttribute),
            ("$b", Variable),
        ],
    );
    assert_eq!(
        outline("scss", text),
        ["function box 0", "selector .card 0", "selector &:hover 1", "selector .#{$n} & 1", "selector a:hover 1", "selector %base 0"]
    );
}

#[test]
fn less_mixins_guards_and_variables() {
    let text = "@color: #fff;\n.mixin(@a; @b: 2px) when (@a > 1) { width: @a }\n.card { .mixin(1px; 2px); .b; color: fade(@color, 50%);\n  .@{name}-x { a: ~\"x @{y}\"; } // c\n  &-b:hover { c: 1 !important }\n}";
    expect(
        "less",
        text,
        &[
            ("@color", Variable),
            ("#fff", Constant),
            (".mixin", FunctionDef),
            ("@a", VariableParameter),
            ("2px", Number),
            ("when", KeywordOperator),
            ("width", Property),
            ("@a", Variable),
            (".card", TagAttribute),
            (".mixin", Function),
            ("2px", Number),
            (".b", TagAttribute),
            ("color", Property),
            ("fade", Function),
            ("@{", StringInterpolation),
            ("name", Variable),
            ("a", Property),
            ("y", Variable),
            ("// c", Comment),
            (":hover", Attribute),
            ("!important", Keyword),
        ],
    );
    assert_eq!(outline("less", text), ["function .mixin 0", "selector .card 0", "selector .@{name}-x 1", "selector &-b:hover 1"]);
}
