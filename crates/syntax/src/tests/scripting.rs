//! Scripting and functional languages, the shell, and SQL.

use super::checks::{expect, expect_none, outline};
use crate::scope::Scope::*;

#[test]
fn python_formatted_strings_hold_code_to_any_depth() {
    let text = "print(f\"{a!r:>{width}} {{no}} {d['k']} {x if y else 'z'}\\n\", file=err)";
    expect(
        "python",
        text,
        &[
            ("print", Function),
            ("f\"", String),
            ("{", StringInterpolation),
            ("!r:>", StringEscape),
            ("{", StringInterpolation),
            ("{{", StringEscape),
            ("no", String),
            ("}}", StringEscape),
            ("{", StringInterpolation),
            ("'k'", String),
            ("}", StringInterpolation),
            ("if", KeywordControl),
            ("'z'", String),
            ("\\n", StringEscape),
            ("\"", String),
            ("file", VariableParameter),
        ],
    );
}

#[test]
fn python_raw_byte_and_triple_quoted_strings() {
    expect("python", "a = r'\\d+\\'' rb\"x\" b'\\x00' + 1", &[("r'\\d+\\''", String), ("rb\"x\"", String), ("\\x00", StringEscape), ("1", Number)]);
    expect(
        "python",
        "s = f'''a {\n  b + 1\n} c'''\nd = 2",
        &[("f'''a", String), ("{", StringInterpolation), ("1", Number), ("}", StringInterpolation), ("c'''", String), ("2", Number)],
    );
    expect("python", "a = 'open\nb = 1", &[("'open", String), ("1", Number)]);
}

#[test]
fn python_docstrings_are_documentation_and_other_strings_are_not() {
    let text = "\"\"\"Module.\"\"\"\ndef f():\n    r'''Doc\n    end'''\n    g(\n        \"\"\"text\"\"\",\n        \"\"\"more\"\"\")\n    x = \"\"\"\n    no\"\"\"\n";
    expect(
        "python",
        text,
        &[
            ("\"\"\"Module.\"\"\"", DocComment),
            ("r'''Doc", DocComment),
            ("end'''", DocComment),
            ("\"\"\"text\"\"\"", String),
            ("\"\"\"more\"\"\"", String),
            ("\"\"\"", String),
            ("no\"\"\"", String),
        ],
    );
}

#[test]
fn python_definitions_decorators_and_soft_keywords() {
    let text = "import os.path as p\nfrom .a.b import (c, E)\nMAX_SIZE: int = 0x_FF + 1_000.5e-3j\n@app.route(\"/x\", methods=[\"GET\"])\nasync def fetch(self, a: int = 3, *args: str, **kw) -> dict[str, int]:\n    return None\nclass Foo(Base, metaclass=Meta):\n    def ιμα(self): ...\n    match command:\n        case Point(x=0): pass\n    match = re.match(lambda x, y=2: x)\n    type X = int";
    expect(
        "python",
        text,
        &[
            ("import", Keyword),
            ("os.path", Namespace),
            (".a.b", Namespace),
            ("MAX_SIZE", Constant),
            ("int", Type),
            ("0x_FF", Number),
            ("1_000.5e-3j", Number),
            ("@app.route", Attribute),
            ("methods", VariableParameter),
            ("async", StorageModifier),
            ("fetch", FunctionDef),
            ("self", VariableLanguage),
            ("a", VariableParameter),
            ("int", Type),
            ("kw", VariableParameter),
            ("dict", Type),
            ("None", Constant),
            ("Foo", TypeDef),
            ("Base", Type),
            ("ιμα", FunctionDef),
            ("match", KeywordControl),
            ("case", KeywordControl),
            ("match", Function),
            ("lambda", Storage),
            ("type", Storage),
            ("X", TypeDef),
        ],
    );
    assert_eq!(outline("python", text), ["constant MAX_SIZE 0", "function fetch 0", "type Foo 0", "method ιμα 1", "type X 1"]);
}

#[test]
fn ruby_heredocs_start_on_the_next_line_in_order() {
    let text = "sql = <<~SQL.strip, <<-'RAW'\n  SELECT #{a}\nSQL\n  raw #{no}\n  RAW\nx = 1";
    expect(
        "ruby",
        text,
        &[
            ("<<~SQL", String),
            ("strip", Function),
            ("<<-'RAW'", String),
            ("SELECT", String),
            ("#{", StringInterpolation),
            ("SQL", String),
            ("raw #{no}", String),
            ("RAW", String),
            ("1", Number),
        ],
    );
}

#[test]
fn ruby_tells_a_regex_from_a_division() {
    expect("ruby", "a / b / 2", &[("/", Operator), ("/", Operator), ("2", Number)]);
    expect("ruby", "x = t =~ /a(\\d+)\\/#{b}/i", &[("/a(", StringRegex), ("\\d", StringEscape), ("#{", StringInterpolation), ("/i", StringRegex)]);
    expect("ruby", "split /,/", &[("/,/", StringRegex)]);
}

#[test]
fn ruby_percent_literals_symbols_and_blocks() {
    let text = "y = %w[a b [c] d] + %i(x y)\nh = { a: 1, :d => 3 }\nz = c ? :yes : no\n[1].each do |v, w|\n  s.add!(v) unless s.empty?\nend\n=begin\nold\n=end\nputs \"#{m.map { |i| \"#{i}\" }}\"";
    expect(
        "ruby",
        text,
        &[
            ("%w[a b [c] d]", String),
            ("%i(x y)", String),
            ("a", Property),
            (":d", Constant),
            (":yes", Constant),
            ("each", Function),
            ("do", KeywordControl),
            ("v", VariableParameter),
            ("add!", Function),
            ("unless", KeywordControl),
            ("empty?", Function),
            ("=begin", Comment),
            ("old", Comment),
            ("=end", Comment),
            ("#{", StringInterpolation),
            ("i", VariableParameter),
            ("\"", String),
        ],
    );
}

#[test]
fn ruby_outline_nests_by_indentation() {
    let text = "module Acme\n  class Shop < Base::Store\n    MAX = 10\n    def self.build(name: 'x', *rest)\n    end\n    def ==(other) = other.id == id\n    def empty? = true\n  end\nend\ndef free\nend";
    assert_eq!(
        outline("ruby", text),
        ["module Acme 0", "type Shop 1", "constant MAX 2", "method build 2", "method == 2", "method empty? 2", "function free 0"]
    );
}

#[test]
fn lua_long_brackets_close_at_their_own_level() {
    expect("lua", "--[==[ long\n]] ]==] x = 1", &[("--[==[ long", Comment), ("]] ]==]", Comment), ("1", Number)]);
    expect("lua", "s = [[a\nb]] .. 'x\\n'", &[("[[a", String), ("b]]", String), ("..", Punctuation), ("\\n", StringEscape)]);
    let text = "function M.sub:go(a, ...)\n  self.x = nil\n  print \"hi\"\nend\nM.f = function(x) return x ~= 3 end\nlocal function loc() end";
    expect(
        "lua",
        text,
        &[
            ("function", Storage),
            ("go", FunctionDef),
            ("a", VariableParameter),
            ("self", VariableLanguage),
            ("x", Property),
            ("nil", Constant),
            ("print", Function),
            ("~=", Operator),
        ],
    );
    assert_eq!(outline("lua", text), ["function M.sub:go 0", "function f 0", "function loc 0"]);
}

#[test]
fn shell_heredocs_two_on_a_line_and_with_tabs() {
    let text = "cat <<-'RAW' ; cat <<B > \"$f\"\n\traw $no\n\tRAW\nsecond $yes $(date +%s) \\$x\nB\necho done";
    expect(
        "shell",
        text,
        &[
            ("cat", Function),
            ("'RAW'", String),
            ("cat", Function),
            ("B", String),
            (">", Operator),
            ("$f", Variable),
            ("raw $no", String),
            ("RAW", String),
            ("second", String),
            ("$yes", Variable),
            ("$(", StringInterpolation),
            ("date", Function),
            (")", StringInterpolation),
            ("\\$", StringEscape),
            ("B", String),
            ("echo", Function),
        ],
    );
}

#[test]
fn shell_words_are_keywords_only_where_a_command_starts() {
    let text = "for f in *.txt; do\n  if [[ -f $f && $f =~ ^(a|b)\\.txt$ ]]; then echo if then done; fi\ndone";
    expect(
        "shell",
        text,
        &[
            ("for", KeywordControl),
            ("f", Variable),
            ("in", KeywordControl),
            ("do", KeywordControl),
            ("if", KeywordControl),
            ("[[", Bracket),
            ("-f", KeywordOperator),
            ("^(a|b)", StringRegex),
            ("\\.", StringEscape),
            ("]]", Bracket),
            ("then", KeywordControl),
            ("echo", Function),
            (";", Operator),
            ("fi", KeywordControl),
            ("done", KeywordControl),
        ],
    );
    expect_none("shell", "echo if then done", KeywordControl);
    expect("shell", "make -j8 all \\\n  for x", &[("make", Function), ("-j8", VariableParameter), ("for", Text)]);
}

#[test]
fn shell_cases_functions_tests_and_expansions() {
    let text = "case \"$1\" in\n  -h|--help) usage; exit 1 ;;\n  *.c) echo c ;;\nesac\ngreet() {\n  local x=1 y\n  return 0\n}\nfunction other { :; }\n[ \"$x\" -eq 3 ] && ((i++))\necho ${arr[@]} ${#a} ${x//a/b} $((1 + 2*x)) `date` # c";
    expect(
        "shell",
        text,
        &[
            ("case", KeywordControl),
            ("$1", Variable),
            ("in", KeywordControl),
            ("-h", String),
            ("--help", String),
            ("usage", Function),
            ("exit", KeywordControl),
            (";;", Operator),
            ("esac", KeywordControl),
            ("greet", FunctionDef),
            ("local", Storage),
            ("x", Variable),
            ("other", FunctionDef),
            ("-eq", KeywordOperator),
            ("3", Number),
            ("((", Bracket),
            ("++", Operator),
            ("))", Bracket),
            ("${", StringInterpolation),
            ("arr", Variable),
            ("//", Operator),
            ("$((", StringInterpolation),
            ("))", StringInterpolation),
            ("date", Function),
            ("# c", Comment),
        ],
    );
    assert_eq!(outline("shell", text), ["function greet 0", "function other 0"]);
}

#[test]
fn perl_quotes_with_any_delimiter() {
    let text = "our @l = qw(a b (c) d);\nif ($x =~ m/^a\\/(\\d+)$/ && $y !~ /b/i) { s/foo/bar$1/g; tr{a-z}{A-Z}; }\n$x = $h{key} / 2 / $y;\n$h{s} = q{a {b} c};";
    expect(
        "perl",
        text,
        &[
            ("@l", Variable),
            ("qw(a b (c) d)", String),
            ("m/^a", StringRegex),
            ("\\/", StringEscape),
            ("+)$/", StringRegex),
            ("/b/i", StringRegex),
            ("s/foo/", StringRegex),
            ("bar", String),
            ("$1", StringInterpolation),
            ("/g", StringRegex),
            ("tr{a-z}", StringRegex),
            ("{A-Z", String),
            ("key", Property),
            ("/", Operator),
            ("/", Operator),
            ("s", Property),
            ("q{a {b} c}", String),
        ],
    );
}

#[test]
fn perl_documentation_heredocs_and_the_end_of_the_program() {
    let text = "use strict;\npackage My::Mod;\n=pod\n\nText $x\n\n=cut\nsub new { my ($class, %args) = @_; }\nprint <<\"END\", <<'RAW';\nHello $x\nEND\nraw $x\nRAW\nMy::Mod->new;\n__END__\nanything $x";
    expect(
        "perl",
        text,
        &[
            ("use", Keyword),
            ("strict", Namespace),
            ("My::Mod", Namespace),
            ("=pod", Comment),
            ("Text $x", Comment),
            ("=cut", Comment),
            ("new", FunctionDef),
            ("%args", Variable),
            ("<<\"END\"", String),
            ("Hello", String),
            ("$x", StringInterpolation),
            ("END", String),
            ("raw $x", String),
            ("new", Function),
            ("__END__", Comment),
            ("anything $x", Comment),
        ],
    );
    assert_eq!(outline("perl", text), ["module My::Mod 0", "function new 0"]);
}

#[test]
fn r_functions_raw_strings_and_operators() {
    let text = "#' Title\nadd.two <- function(x, y = c(1, 2L), ...) {\n  if (is.null(x)) NA else x %in% y\n  stats::lm(y ~ x, data = df$name)\n}\nr\"(raw \\n)\" ; \"a\\n\"";
    expect(
        "r",
        text,
        &[
            ("#' Title", DocComment),
            ("add.two", FunctionDef),
            ("function", Storage),
            ("x", VariableParameter),
            ("2L", Number),
            ("is.null", Function),
            ("NA", Constant),
            ("%in%", KeywordOperator),
            ("stats", Namespace),
            ("data", VariableParameter),
            ("name", Property),
            ("r\"(raw \\n)\"", String),
            ("\\n", StringEscape),
        ],
    );
    assert_eq!(outline("r", text), ["function add.two 0"]);
}

#[test]
fn powershell_here_strings_attributes_and_classes() {
    let text = "function Get-Thing {\n  [CmdletBinding()]\n  param([Parameter(Mandatory = $true)][string]$Name)\n  if ($x -eq 'it''s' -and -not $null) { Write-Host -Object $x }\n  $s = @\"\nhere $x\n\"@\n}\n<# c\n#>\nclass Foo : Bar { [void] Run() { $this.A = 10kb } }";
    expect(
        "powershell",
        text,
        &[
            ("Get-Thing", FunctionDef),
            ("[CmdletBinding()]", Attribute),
            ("param", Keyword),
            ("$true", Constant),
            ("[string]", Type),
            ("$Name", Variable),
            ("-eq", KeywordOperator),
            ("''", StringEscape),
            ("-and", KeywordOperator),
            ("Write-Host", Function),
            ("-Object", VariableParameter),
            ("@\"", String),
            ("$x", StringInterpolation),
            ("\"@", String),
            ("<# c", Comment),
            ("Foo", TypeDef),
            ("Bar", Type),
            ("Run", FunctionDef),
            ("$this", VariableLanguage),
            ("10kb", Number),
        ],
    );
    assert_eq!(outline("powershell", text), ["function Get-Thing 0", "type Foo 0", "method Run 1"]);
}

#[test]
fn sql_statements_in_any_case() {
    let text = "-- c\nCREATE TABLE IF NOT EXISTS public.\"users\" (\n  id serial PRIMARY KEY,\n  name varchar(20) NOT NULL DEFAULT 'it''s'\n);\ncreate or replace function f(a int) returns int as $$\nbegin\n  return a + 1;\nend;\n$$ language plpgsql;\nSELECT u.id, count(*) AS n FROM users u WHERE u.name LIKE 'a%' AND x = :p /* a /* b */ c */;\nINSERT INTO t (a) VALUES (1);";
    expect(
        "sql",
        text,
        &[
            ("-- c", Comment),
            ("CREATE", Keyword),
            ("public.\"users\"", TypeDef),
            ("serial", Type),
            ("PRIMARY", Keyword),
            ("varchar", Type),
            ("NOT", KeywordOperator),
            ("NULL", Constant),
            ("''", StringEscape),
            ("function", Keyword),
            ("f", FunctionDef),
            ("$$", String),
            ("begin", KeywordControl),
            ("$$", String),
            ("SELECT", Keyword),
            ("id", Property),
            ("count", Function),
            ("LIKE", KeywordOperator),
            (":p", VariableParameter),
            ("/* a /* b */ c */", Comment),
            ("INSERT", Keyword),
            ("t", Text),
            ("VALUES", Keyword),
        ],
    );
    assert_eq!(outline("sql", text), ["type public.\"users\" 0", "function f 0"]);
}

#[test]
fn elixir_sigils_atoms_and_documentation() {
    let text = "defmodule My.App do\n  @moduledoc \"\"\"\n  Doc\n  \"\"\"\n  def add(a, b) when is_integer(a), do: a + b\n  defp go!(m), do: IO.puts(\"hi #{n <> \"x\"}\\n\")\n  def run do\n    x = ~r/a(\\d+)/iu |> Regex.run(\"a\")\n    {:ok, ?a, 'c', ~w(a b)a, &(&1 + 0x1F)}\n  end\nend";
    expect(
        "elixir",
        text,
        &[
            ("defmodule", Storage),
            ("My.App", TypeDef),
            ("do", KeywordControl),
            ("@moduledoc", Attribute),
            ("\"\"\"", DocComment),
            ("Doc", DocComment),
            ("add", FunctionDef),
            ("when", KeywordControl),
            ("do:", Property),
            ("go!", FunctionDef),
            ("IO", Type),
            ("puts", Function),
            ("#{", StringInterpolation),
            ("\"x\"", String),
            ("}", StringInterpolation),
            ("~r/a(", StringRegex),
            ("\\d", StringEscape),
            ("+)/iu", StringRegex),
            (":ok", Constant),
            ("?a", Constant),
            ("'c'", String),
            ("~w(a b)", String),
            ("&1", VariableLanguage),
            ("0x1F", Number),
        ],
    );
    assert_eq!(outline("elixir", text), ["module My.App 0", "function add 1", "function go! 1", "function run 1"]);
}

#[test]
fn erlang_attributes_atoms_and_variables() {
    let text = "-module(shop).\n-record(item, {name :: string()}).\n-define(MAX, 16#FF).\nadd(A, B) when A > 0 ->\n    io:format(\"x ~p~n\", [A]),\n    case B of 'hello world' -> ?MAX; _ -> #item{name = $a} end. % c";
    expect(
        "erlang",
        text,
        &[
            ("-module", Keyword),
            ("shop", Namespace),
            ("item", TypeDef),
            ("MAX", Macro),
            ("16#FF", Number),
            ("add", FunctionDef),
            ("A", Variable),
            ("when", KeywordControl),
            ("io", Namespace),
            ("format", Function),
            ("~p~n", StringEscape),
            ("case", KeywordControl),
            ("'hello world'", Constant),
            ("?MAX", Macro),
            ("#item", Type),
            ("$a", String),
            ("% c", Comment),
        ],
    );
    assert_eq!(outline("erlang", text), ["module shop 0", "type item 0", "macro MAX 0", "function add 0"]);
}

#[test]
fn haskell_nested_comments_signatures_and_types() {
    let text = "{-# LANGUAGE GADTs #-}\nmodule Data.Shop (Item(..)) where\nimport qualified Data.Map as M\n-- | Doc\ndata Item a = Item { price' :: !Int } deriving (Show)\nclass (Eq a) => Container f a where\n  empty :: f a\ntotal :: [Item a] -> Int\ntotal xs = sum $ map f xs {- a {- b -} c -} + 1\n  where f x = x `div` 2; c = 'a'; y = x |-> z\nmain = M.lookup x m";
    expect(
        "haskell",
        text,
        &[
            ("{-# LANGUAGE GADTs #-}", Attribute),
            ("Data.Shop", Namespace),
            ("qualified", Keyword),
            ("Data.Map", Namespace),
            ("-- | Doc", DocComment),
            ("Item", TypeDef),
            ("Int", Type),
            ("deriving", Keyword),
            ("Eq", Type),
            ("=>", Operator),
            ("Container", TypeDef),
            ("empty", FunctionDef),
            ("total", FunctionDef),
            ("{- a {- b -} c -}", Comment),
            ("1", Number),
            ("`div`", Operator),
            ("'a'", String),
            ("|->", Operator),
            ("main", FunctionDef),
            ("M.", Namespace),
            ("lookup", Function),
        ],
    );
    assert_eq!(
        outline("haskell", text),
        ["module Data.Shop 0", "type Item 0", "type Container 0", "method empty 1", "function total 0", "function main 0"]
    );
}

#[test]
fn shell_patterns_with_escaped_quotes_in_an_expansion() {
    expect("shell", "a=\"${b%%[\\\\\\'\\\"]*}\"\necho c", &[("a", Variable), ("echo", Function)]);
    expect("shell", "echo ${list[$i]} ${#all[@]}", &[("list", Variable), ("[", Bracket), ("$i", Variable), ("#all", Variable)]);
}

#[test]
fn ruby_regexes_at_the_end_and_the_start_of_a_line() {
    expect("ruby", "AB = /\n  ^a # b\n/x\nc = 1", &[("AB", Constant), ("/x", StringRegex), ("c", Text), ("1", Number)]);
    expect("ruby", "b = all.map(&:to_s)\n/\n ^a\n/x\nclass C\nend", &[("class", Storage), ("C", TypeDef)]);
    expect(
        "ruby",
        "a.split(/=/, 2)\nb = c / 2 / d\n[:`, 1]",
        &[("/=/", StringRegex), ("/", Operator), ("2", Number), (":`", Constant), ("1", Number)],
    );
}

#[test]
fn perl_regexes_over_lines_and_shifts_by_a_function() {
    expect("perl", "$a =~ /^(\n  a | b # or\n)/x;\nmy $b;", &[("my", Storage), ("$b", Variable)]);
    expect("perl", "$n |= (1<<index($f, $_)) for split //, $on;\nmy $c;", &[("split", Function), ("my", Storage), ("$c", Variable)]);
    expect("perl", "print $fh <<\"EOF\";\n/* a */\nEOF\nmy $d;", &[("/* a */", String), ("my", Storage), ("$d", Variable)]);
}
