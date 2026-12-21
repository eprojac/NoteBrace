//! Data, configuration, build files, and the formats of tools.

use super::checks::{expect, expect_none, outline};
use crate::scope::Scope::*;

#[test]
fn json_keys_values_and_mistakes() {
    let text = "{\n  \"a b\": {\"c\": [1, -2.5e3, true, null], \"d\": {\"deep\": 1}},\n  \"e\": \"s\\n\\q\" // bad\n  , nope: 01\n}";
    expect(
        "json",
        text,
        &[
            ("\"a b\"", Property),
            ("\"c\"", Property),
            ("-2.5e3", Number),
            ("true", Constant),
            ("\"e\"", Property),
            ("\"s", String),
            ("\\n", StringEscape),
            ("\\q", Invalid),
            ("// bad", Comment),
            ("nope", Invalid),
            ("01", Invalid),
        ],
    );
    assert_eq!(outline("json", text), ["key a b 0", "key c 1", "key d 1", "key e 0"]);
}

#[test]
fn jsonc_takes_comments_and_bare_keys() {
    let text = "{ // c\n  a: 'x', /* b\n  */ \"k\": +Infinity, $x: .5, \"z\": [1,],\n}";
    expect(
        "jsonc",
        text,
        &[
            ("// c", Comment),
            ("a", Property),
            ("'x'", String),
            ("/* b", Comment),
            ("*/", Comment),
            ("\"k\"", Property),
            ("+Infinity", Number),
            ("$x", Property),
            (".5", Number),
        ],
    );
    expect_none("jsonc", text, Invalid);
    assert_eq!(outline("jsonc", text), ["key a 0", "key k 0", "key $x 0", "key z 0"]);
}

#[test]
fn toml_tables_values_and_long_strings() {
    let text = "title = \"x\\n\\q\" # c\n[package]\nname.first = 'a'\ntext = \"\"\"\nmulti \\\n x\"\"\"\ndate = 1979-05-27T07:32:00Z\n[[bin]]\ndeps = { path = \"x\", v = [1, 0xFF, # c\n  true] }\nafter = inf";
    expect(
        "toml",
        text,
        &[
            ("title", Property),
            ("\\n", StringEscape),
            ("\\q", Invalid),
            ("# c", Comment),
            ("[", Bracket),
            ("package", Heading),
            ("name.first", Property),
            ("'a'", String),
            ("\"\"\"", String),
            ("multi", String),
            ("x\"\"\"", String),
            ("1979-05-27T07:32:00Z", Constant),
            ("[[", Bracket),
            ("bin", Heading),
            ("path", Property),
            ("0xFF", Number),
            ("# c", Comment),
            ("true", Constant),
            ("after", Property),
            ("inf", Number),
        ],
    );
    assert_eq!(
        outline("toml", text),
        ["key title 0", "key package 0", "key name.first 1", "key text 1", "key date 1", "key bin 0", "key deps 1", "key after 1"]
    );
}

#[test]
fn yaml_block_scalars_end_where_the_indentation_does() {
    let text = "a:\n  - run: |\n      echo $X # no\n\n        deeper\n      x: y\n    env: &anchor\n      B: ~\nfolded: >-\n  text\nlast: 1";
    expect(
        "yaml",
        text,
        &[
            ("a", Property),
            ("-", ListMarker),
            ("run", Property),
            ("|", Operator),
            ("echo $X # no", String),
            ("deeper", String),
            ("x: y", String),
            ("env", Property),
            ("&anchor", Label),
            ("B", Property),
            ("~", Constant),
            (">-", Operator),
            ("text", String),
            ("last", Property),
            ("1", Number),
        ],
    );
}

#[test]
fn yaml_plain_scalars_flow_collections_and_tags() {
    let text = "name: CI on push\n\"on\":\n  push: {branches: [main, \"x\"], a: 1}\n  url: http://x.y/z#a # c\nuses: actions/checkout@v4\nyes: no\n<<: *base\ntag: !!str \"a\\n\"\nkey with space: 'it''s'\nlist:\n- b: 1";
    expect(
        "yaml",
        text,
        &[
            ("name", Property),
            ("CI on push", String),
            ("\"on\"", Property),
            ("branches", Property),
            ("main", String),
            ("\"x\"", String),
            ("1", Number),
            ("http://x.y/z#a", String),
            ("# c", Comment),
            ("actions/checkout@v4", String),
            ("yes", Property),
            ("no", Constant),
            ("<<", Keyword),
            ("*base", Variable),
            ("!!str", Type),
            ("\\n", StringEscape),
            ("key with space", Property),
            ("''", StringEscape),
            ("b", Property),
        ],
    );
    let keys = outline("yaml", text);
    assert_eq!(&keys[..4], ["key name 0", "key on 0", "key push 1", "key url 1"]);
    assert_eq!(keys.last().map(|k| k.as_str()), Some("key b 1"));
}

#[test]
fn ini_properties_and_env_files() {
    let text =
        "; c\n[core]\nname = John ; c\npath=C\\:/x ${HOME}\nn: 42\nexport TOKEN=\"x\"\non = true\nlong = a \\\n  b = c\n[user \"x\"]\n  email = a@b";
    expect(
        "ini",
        text,
        &[
            ("; c", Comment),
            ("core", Heading),
            ("name", Property),
            ("John", String),
            ("; c", Comment),
            ("\\:", StringEscape),
            ("${HOME}", Variable),
            ("42", Number),
            ("export", Keyword),
            ("TOKEN", Property),
            ("true", Constant),
            ("b = c", String),
            ("user \"x\"", Heading),
            ("a@b", String),
        ],
    );
    assert_eq!(outline("ini", text)[..3], ["key core 0", "key name 1", "key path 1"]);
}

#[test]
fn makefile_targets_variables_and_recipes() {
    let text = "CC := gcc $(wildcard *.c) # x\nexport FOO ?= a \\\n  b\n.PHONY: all\nall: $(OBJS) | dir\n%.o: %.c\n\t@$(CC) -c $< -o $@ \"$$HOME\" \\\n\t  && echo \"done\"\n\tfor f in *.c; do echo $$f; done\nifeq ($(OS),Windows_NT)\n  X += $(call f,$(a),b)\nendif\ndefine M\n a $(1)\nendef";
    expect(
        "makefile",
        text,
        &[
            ("CC", Variable),
            (":=", Operator),
            ("$(", StringInterpolation),
            ("wildcard", Function),
            ("# x", Comment),
            ("export", StorageModifier),
            ("FOO", Variable),
            ("b", String),
            (".PHONY", Keyword),
            ("all", FunctionDef),
            ("OBJS", Variable),
            ("%.o", FunctionDef),
            ("@", Operator),
            ("CC", Variable),
            ("-c", VariableParameter),
            ("$<", VariableLanguage),
            ("$@", VariableLanguage),
            ("$$HOME", Variable),
            ("&&", Operator),
            ("echo", Function),
            ("for", KeywordControl),
            ("$$f", Variable),
            ("done", KeywordControl),
            ("ifeq", KeywordControl),
            ("+=", Operator),
            ("call", Function),
            ("endif", KeywordControl),
            ("M", Macro),
            ("endef", Keyword),
        ],
    );
    assert_eq!(outline("makefile", text), ["function all 0", "function %.o 0", "macro M 0"]);
}

#[test]
fn dockerfile_commands_go_on_after_a_comment() {
    let text = "# syntax=docker/dockerfile:1\nFROM --platform=$P rust:1.80-slim AS build\nENV A=b C=\"d $X\"\nRUN apt-get update && \\\n    # comment\n\n    apt-get install -y \"x\" $(echo 1)\nCOPY --from=build /a /b\nCMD [\"a\", \"b\"]\nRUN <<EOT\necho $X\nEOT\nCOPY <<EOF /x\nhello $X\nEOF\nEXPOSE 8080/tcp";
    expect(
        "dockerfile",
        text,
        &[
            ("# syntax=docker/dockerfile:1", DocComment),
            ("FROM", Keyword),
            ("--platform", VariableParameter),
            ("$P", Variable),
            ("rust", Type),
            ("1.80-slim", Constant),
            ("AS", Keyword),
            ("build", TypeDef),
            ("A", Variable),
            ("$X", Variable),
            ("RUN", Keyword),
            ("apt-get", Function),
            ("# comment", Comment),
            ("apt-get", Function),
            ("\"x\"", String),
            ("echo", Function),
            ("COPY", Keyword),
            ("\"a\"", String),
            ("<<EOT", String),
            ("echo", Function),
            ("EOT", String),
            ("hello", String),
            ("$X", Variable),
            ("EOF", String),
            ("8080/tcp", Number),
        ],
    );
    assert_eq!(outline("dockerfile", text), ["symbol build 0"]);
}

#[test]
fn cmake_commands_references_and_brackets() {
    let text = "project(Foo VERSION 1.2 LANGUAGES CXX) # c\nif(NOT WIN32 AND ${X} STREQUAL \"a ${b}\")\n  add_library(foo STATIC a.cpp $<TARGET_FILE:x>)\nendif()\n#[[ block\n]] set(X ON CACHE BOOL \"x\")\nfunction(my_fn a b)\nendfunction()\nset(Y [=[ raw ${x} ]=])";
    expect(
        "cmake",
        text,
        &[
            ("project", Function),
            ("Foo", TypeDef),
            ("VERSION", Keyword),
            ("1.2", Number),
            ("# c", Comment),
            ("if", KeywordControl),
            ("NOT", KeywordOperator),
            ("${", StringInterpolation),
            ("X", Variable),
            ("STREQUAL", KeywordOperator),
            ("b", Variable),
            ("foo", TypeDef),
            ("STATIC", Keyword),
            ("TARGET_FILE", Function),
            ("#[[ block", Comment),
            ("]]", Comment),
            ("ON", Constant),
            ("function", Storage),
            ("my_fn", FunctionDef),
            ("a", VariableParameter),
            ("[=[ raw ${x} ]=]", String),
        ],
    );
    assert_eq!(outline("cmake", text), ["symbol Foo 0", "symbol foo 0", "function my_fn 0"]);
}

#[test]
fn diff_lines_by_their_first_character() {
    let text = "diff --git a/x.rs b/src/x.rs\nindex 123..456 100644\n--- a/x.rs\n+++ b/src/x.rs\n@@ -1,2 +1,3 @@ fn main() {\n ctx\n-old\n+new\n--- dashes\n\\ No newline at end of file\n--- a/y.rs\n+++ b/y.rs\n@@ -1 +1 @@\n-a";
    expect(
        "diff",
        text,
        &[
            ("diff --git a/x.rs b/src/x.rs", Heading),
            ("--- a/x.rs", Heading),
            ("+++ b/src/x.rs", Heading),
            ("@@ -1,2 +1,3 @@", Changed),
            ("ctx", Text),
            ("-old", Deleted),
            ("+new", Inserted),
            ("--- dashes", Deleted),
            ("\\ No newline at end of file", Comment),
            ("--- a/y.rs", Heading),
            ("@@ -1 +1 @@", Changed),
            ("-a", Deleted),
        ],
    );
    assert_eq!(outline("diff", text), ["symbol src/x.rs 0"]);
}

#[test]
fn git_commit_subject_trailers_and_the_diff_below() {
    let text = "\nfeat(ui)!: add `x` #12\n\nBody https://x.y/z.\nSigned-off-by: A <a@b.c>\n# On branch main\n#\tmodified:   x.rs\n# ------------------------ >8 ------------------------\n# Do not\ndiff --git a/x b/x\n+new";
    expect(
        "git-commit",
        text,
        &[
            ("feat", Keyword),
            ("ui", Namespace),
            ("add", Heading),
            ("`x`", Code),
            ("#12", Constant),
            ("https://x.y/z", Link),
            ("Signed-off-by", Property),
            ("<a@b.c>", Link),
            ("main", Constant),
            ("modified:", Changed),
            ("+new", Inserted),
        ],
    );
}

#[test]
fn found_in_files_paths_numbers_and_matches() {
    let text = "\"needle\" in src: 4 matches in 2 of 214 files (match case)\n\n/p/a.rs  (2)\n    1 | one: 2\n    2 > needle: \"x\" // 3\n      ⋯\n   17 |\n123456 >";
    expect(
        "found-in-files",
        text,
        &[
            ("\"needle\"", String),
            ("in src:", Comment),
            ("4", Number),
            ("matches in", Comment),
            ("214", Number),
            ("/p/a.rs", Heading),
            ("(2)", Number),
            ("1", Number),
            ("|", Punctuation),
            ("2", Number),
            (">", Operator),
            ("⋯", Punctuation),
            ("17", Number),
            ("123456", Number),
            (">", Operator),
        ],
    );
    expect("found-in-files", "    2 > fn main() {}", &[("2", Number), (">", Operator), ("fn", Text), ("main", Text)]);
    expect("found-in-files", "\"a\": looking…", &[("\"a\"", String), (": looking…", Comment)]);
    assert_eq!(outline("found-in-files", text), ["symbol /p/a.rs 0"]);
}

#[test]
fn graphql_schemas_and_queries() {
    let text = "\"\"\"Doc\"\"\"\ntype User implements Node & X @key(fields: \"id\") {\n  posts(first: Int = 10): [Post!]! @deprecated\n}\nenum Color { RED }\nquery Get($id: ID!) {\n  user(id: $id) { ...Frag ... on Admin { role } }\n}";
    expect(
        "graphql",
        text,
        &[
            ("\"\"\"Doc\"\"\"", DocComment),
            ("type", Storage),
            ("User", TypeDef),
            ("implements", Keyword),
            ("Node", Type),
            ("@key", Attribute),
            ("\"id\"", String),
            ("posts", Property),
            ("first", VariableParameter),
            ("Int", Type),
            ("10", Number),
            ("Post", Type),
            ("@deprecated", Attribute),
            ("RED", Constant),
            ("Get", FunctionDef),
            ("$id", Variable),
            ("Frag", Function),
            ("on", Keyword),
            ("Admin", Type),
            ("role", Property),
        ],
    );
    assert_eq!(outline("graphql", text), ["type User 0", "type Color 0", "function Get 0"]);
}

#[test]
fn protobuf_messages_fields_and_services() {
    let text = "syntax = \"proto3\";\npackage a.b.v1;\n/** doc */\nmessage Item {\n  optional string name = 1 [deprecated = true]; // c\n  map<string, a.b.Item> m = 3;\n  enum E { E_ZERO = 0; }\n  reserved 5 to 10;\n}\nservice Shop { rpc Get(GetReq) returns (stream Item) {} }";
    expect(
        "protobuf",
        text,
        &[
            ("syntax", Keyword),
            ("a.b.v1", Namespace),
            ("/** doc */", DocComment),
            ("message", Storage),
            ("Item", TypeDef),
            ("optional", StorageModifier),
            ("string", Type),
            ("name", Property),
            ("1", Number),
            ("true", Constant),
            ("// c", Comment),
            ("map", Type),
            ("m", Property),
            ("E_ZERO", Property),
            ("reserved", Keyword),
            ("Shop", TypeDef),
            ("Get", FunctionDef),
            ("GetReq", Type),
            ("returns", Keyword),
        ],
    );
    assert_eq!(outline("protobuf", text), ["module a.b.v1 0", "type Item 0", "type E 1", "type Shop 0", "method Get 1"]);
}

#[test]
fn hcl_blocks_templates_and_heredocs() {
    let text = "terraform {\n  required_version = \"~> 1\"\n}\nresource \"aws_instance\" \"web\" {\n  count = var.n > 1 ? 2 : 0 // c\n  tags = { Name = \"x-${var.name}-$${no}\" }\n  user = <<-EOT\n    hi ${upper(local.x)} %{ if a }x%{ endif }\n  EOT\n  type = list(string)\n}";
    expect(
        "hcl",
        text,
        &[
            ("terraform", Keyword),
            ("required_version", Property),
            ("resource", Keyword),
            ("\"aws_instance\"", String),
            ("count", Property),
            ("var", VariableLanguage),
            ("n", Property),
            ("2", Number),
            ("// c", Comment),
            ("Name", Property),
            ("${", StringInterpolation),
            ("name", Property),
            ("}", StringInterpolation),
            ("$${", StringEscape),
            ("<<-EOT", String),
            ("hi", String),
            ("upper", Function),
            ("if", KeywordControl),
            ("EOT", String),
            ("list", Type),
            ("string", Type),
        ],
    );
    assert_eq!(outline("hcl", text), ["type terraform 0", "type resource \"aws_instance\" \"web\" 0"]);
}
