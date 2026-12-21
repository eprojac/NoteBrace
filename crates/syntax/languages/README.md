# Language files

Every `*.toml` file in this folder is one language; the file name without `.toml` is its key. To add a
language, write the file and list it in `src/bundled.rs`. `src/definition.rs` is the same format as Rust
types, and the tests in `src/tests/` fail with a message when a file refers to something that is not there.

A file has two parts with a line `#---` between them. The first part is read for all languages when the
editor starts, so it is short. The second, the grammar, is read when the language is first used.

## Above the line: the language

| Field | Meaning |
|---|---|
| `name` | Shown to the user |
| `aliases` | Other names, for code fences and settings |
| `extensions` | Without the dot, in lower case |
| `file_names` | Whole file names; one `*` may stand for anything (`Dockerfile.*`) |
| `interpreters` | Programs on a `#!` line, without a version |
| `first_line` | Regex on the first line, for files that nothing else identifies |
| `line_comment`, `block_comment` | `"//"`, `["/*", "*/"]` |
| `brackets` | Pairs: `["{}", "[]", "()"]` |
| `indent` | `increase` and `decrease` are regexes on a line; `brackets = true` indents inside of brackets |
| `default_indent` | `{ tabs = false, width = 4 }`, when the file itself does not tell |
| `fold_headings` | Sections fold from heading to heading instead of by indentation |
| `hidden` | Not offered as a language: a part for `extends`, or a variant that other grammars embed |
| `counts_as` | For a hidden grammar: the language whose comment signs count for such text |

## Below the line: the grammar

A grammar is a set of contexts. The lexer keeps a stack of them, goes through a line from left to right,
and at every place asks the rules of the top context in their order. The first rule that matches there
gives the text a scope and may change the stack. Text that no rule takes has the scope of the context.
The stack at the end of a line is where the next line begins; nothing else is remembered, and a rule
never sees more than its own line.

```toml
#---
symbols = { nesting = "brackets" }

[vars]
ident = '[A-Za-z_][A-Za-z0-9_]*'

[lists]
control = "if else while return"

[contexts.main]
rules = [
  { match = '//', scope = "comment", push = "comment" },
  { match = '"', scope = "string", push = "string" },
  { words = "control", scope = "keyword-control" },
  { match = 'fn\s+(@{ident})', captures = { 1 = "function-def" }, symbol = { 1 = "function" } },
  { chars = "(){}", scope = "bracket" },
]

[contexts.comment]
scope = "comment"
eol = "close"

[contexts.string]
scope = "string"
rules = [{ match = '"', scope = "string", pop = true }, { match = '\\.', scope = "string-escape" }]
```

### The grammar as a whole

| Field | Meaning |
|---|---|
| `extends` | Grammars to start from, merged in this order |
| `initial` | The stack a file begins with, outermost first; `["main"]` if not given |
| `embedded` | The same for a piece of this language inside another one |
| `ignore_case` | Lists and letters in regexes match in any case |
| `word_start`, `word_continue`, `word_suffix` | Characters that may also start, continue, or (once) end an identifier |
| `word_break` | Characters that end a word although they are letters, digits or `_` |
| `reset_value` | Every line begins without a value before it, see below |
| `keep_value` | A rule that does not mention `value` leaves it as it is |
| `symbols` | `nesting` is how deep a symbol is in the outline: by `brackets`, `indent`, `layout` (brackets, and indentation where none is open), `heading`, `sections` or `flat`; `max_depth` leaves out deeper ones |
| `vars` | Pieces of regexes: `@{name}`. A literal `@{` is written `@\{` |
| `lists` | Words separated by spaces. `"+name"` adds to the list of an extended grammar. A word in any list is whole while it is typed: Enter after it does not take a longer suggestion. `common` is for well-known names that no rule colours, such as `print` |

### Contexts

| Field | Meaning |
|---|---|
| `scope` | Of the text no rule takes |
| `rules` | In an extending grammar these replace the inherited ones |
| `before`, `after` | Rules put in front of, or behind, the inherited ones |
| `eol` | At the end of the line: `stay` (the default), `pop` if nothing is open inside, `close` together with what is open inside; `pop-unless-escaped` and `close-unless-escaped` go on after a backslash |
| `otherwise` | At a character that no rule takes: `"pop"`, or the context to go to instead |
| `until` | A regex, or `"closer"`: ends this context whatever is open inside (`</script>`) |
| `interrupt` | With `until`: put this context on top instead of ending this one |
| `dedent` | Ends at the first line that is not indented more than the one that opened it; the opener needs `carry = "indent"` |

### Rules

A rule looks for exactly one thing:

| Field | Matches |
|---|---|
| `match` | A regex, at least one character long |
| `words` | An identifier in one of these lists |
| `ident` | An identifier: `any`, `type` (`Name`), `constant` (`NAME`), `capital` (either), `posix-type` (`name_t`) |
| `chars` | A run of these characters; a single one if the rule changes the stack |
| `closer` | The text the context was opened with: `here` (anywhere), `line` (alone on a line), `indented-line`, `line-start`, `fence` (at least as many of one character); `opener` is its mirror image, for brackets that nest |
| `include` | Whatever the rules of another context match |

if these hold:

| Field | Meaning |
|---|---|
| `after`, `not_after` | One of these texts is right before it |
| `next`, `not_next` | One of these texts follows, spaces aside; `"$"` is the end of the line |
| `followed_by`, `not_followed_by` | A regex on what follows directly |
| `at_line_start` | Only white space is before it |
| `after_value` | The last token was, or was not, a value |

and then does this:

| Field | Meaning |
|---|---|
| `scope`, `captures` | For the whole match, and for groups of the regex. The names are those of `Scope` |
| `symbol` | An entry of the outline, for the match or for groups: `function`, `method`, `type`, `module`, `constant`, `variable`, `macro`, `selector`, `key`, `tag`, `other`; `declaration` counts only if the file does not define the name; `clause` is a function, listed once for all its clauses; `section`, `heading-1` to `heading-6`, `underline-1` and `underline-2` (the line above is the heading) |
| `value` | Whether this is a value, such as a number or a closing bracket. A `/` after one divides, elsewhere it may start a regex. Identifiers that no rule takes are values, other matches are not unless they say so |
| `peek` | Do everything but leave the text to the next rule |
| `pop` | `true`, or how many contexts |
| `push`, `set` | A context or a list of them; `set` ends the present one first. `"css:main"` and `"css:"` are in another language, `"$1"` is the language named by that group |
| `push_next_line` | Pushed at the end of the line, for here-documents |
| `carry` | What the pushed context remembers: a text with groups (`"$1"`, and `"$~1"` for the mirror image of a bracket), `"indent"`, or `"same"` for what this context remembers |
| `branch` | `open` at `#if`, `next` at `#else`, `close` at `#endif`: every part begins with the contexts that were open before the first, and the first part that opens or closes something decides what is open after the last |

### Good to know

- Regexes see bytes. A character outside ASCII is a run of bytes `\x80` to `\xff`, so `[^"]` is safe, and
  a name that may have accents is `[A-Za-z_\x80-\xff]`. Tokens are always cut at whole characters.
- There is no look-ahead or look-behind inside a regex; use `followed_by` and `after`.
- A regex sees about 2 KB at a time. A long string or comment is therefore a context, not one regex.
- In a TOML literal string an apostrophe is written `\x27`.
- `cargo run -p notebrace-syntax --example tokens -- FILE` shows what a file becomes.
