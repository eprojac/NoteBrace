# Contributing to NoteBrace

Reports, ideas and changes are welcome. For anything bigger than a repair, open an issue first, so that
nobody does work twice or in vain. Report a security problem in private: [SECURITY.md](SECURITY.md) says how.

## Building and testing

[docs/building.md](docs/building.md) lists what each system needs. With that in place:

```sh
cargo run -p notebrace                                    # run it
cargo test --workspace                                    # on Linux with "xvfb-run -a -s -noreset" in front
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
packaging/check-names.sh
```

A change that touches files, time, threads or programs also builds for web pages, which have none of their own
([docs/web.md](docs/web.md)). GitHub checks that too:

```sh
rustup target add wasm32-unknown-unknown
cargo clippy -p notebrace-web --target wasm32-unknown-unknown -- -D warnings
```

To try a build without touching your own settings, give it another folder for them:

```sh
NOTEBRACE_HOME=/tmp/notebrace-try cargo run -p notebrace
```

GitHub runs the same tests and lints on macOS, Linux and Windows for every pull request. It also looks whether the
tests run every line of the code, and names the lines they do not. To see them before, with
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) installed:

```sh
cargo llvm-cov --workspace --lcov --output-path target/lines.lcov
packaging/coverage.py --list target/lines.lcov            # it also names the lines for other systems
```

A function that no test may run, because the system would ask whoever is at the screen, has the line
`// Not run by the tests: <why>` above it. Its lines are not counted, and the check names them every time.
Tests that change what the system knows about NoteBrace, such as the Windows registry, run only where
`NOTEBRACE_FRESH_COMPUTER=1` says that the computer is made for this one run, as on GitHub.

## Own work only

Everything in NoteBrace is made for it, or comes under a licence that allows it and is named in
[NOTICE](NOTICE). **Nothing may be copied or imitated from another editor**: no code, files, icons,
colour schemes, texts, settings files or names. Also not translated, rearranged or written from memory.
Common ideas, such as several carets or a list of commands, belong to everybody; how NoteBrace does, shows
and names them is its own.

Keys are another matter. People who know VS Code, Sublime Text or Vim asked for the keys they are used to, so there is
a key scheme for each. Which key does what in an editor is a fact about it. `crates/config/data/keys` has these facts
in words and in an order of our own, and nothing in it is taken from the files or the manual of that editor.
The keys of NoteBrace's own scheme are those that several programs have in common, and for the rest its own.

Texts, comments, tests and file names do not mention other editors. Only a key scheme may say whose keys it has.
`packaging/check-names.sh` lists the places for that. It looks for the best known names, for Cyrillic letters and
flags (write them as `\u{...}` where a test needs one), and for personal data such as e-mail addresses and home
folders.

A change that takes code, data or pictures from elsewhere says where they are from and under which licence,
and adds them to `NOTICE` and [THIRD-PARTY.md](THIRD-PARTY.md). `deny.toml` lists the licences that packages
may have.

## Where things are

| Folder | What |
|---|---|
| `crates/text`, `syntax`, `search`, `tools`, `files`, `bytes`, `config` | the parts; they do not know each other |
| `crates/kinds` | which kinds of files there are, and who opens them on each system |
| `crates/meaning` | the search of the settings by what words mean |
| `crates/servers` | talking to language servers |
| `crates/engine` | documents, views, projects, and all commands; needs no screen |
| `crates/ui` | the window, drawn with egui |
| `apps/notebrace` | the app, `notebrace-app` |
| `apps/notebrace-cli` | the command `notebrace` |
| `crates/config/data` | the default settings, keys and colour schemes, and the pages of the settings window |
| `crates/syntax/languages` | one file for each language; its README explains the format |
| `crates/tools/assets/snippets` | the snippets |
| `crates/engine/help.md` | the help in the app. A menu entry in bold, such as `**Go > Definition**`, gets its keys when the help is shown, and of `{Command\|Ctrl}` a Mac shows the first |
| `docker`, `packaging` | packages for Linux, Windows and macOS |

[docs/architecture.md](docs/architecture.md) has the rules and the interfaces between the crates. The ones
that matter most:

- The parts do not depend on each other, and nothing below `crates/ui` knows about a window.
- Everything a user can do is a command with an id that stays. Menus, keys, the list of commands, the
  command line and the control channel run the same ones.
- Positions are byte offsets in UTF-8. Text in memory has `\n` at the end of a line, whatever the file has.
- No `unsafe`. Outside tests nothing panics because of a file, a setting or a key: no `unwrap`, `expect` or
  indexing that could fail.
- Slow work runs on a thread, reports through a channel and stops when nobody wants it any more.

When the tests run, `docs/commands.md` is compared with the keys, the settings and the commands, and the names in
`docs/architecture.md` with the code. Change them together. `docs/keys.md` is written from the key files:
`NOTEBRACE_WRITE_DOCS=1 cargo test -p notebrace-engine --test keys` does that. Every default key belongs to a
row of `crates/engine/src/shortcuts.rs`, and no scheme may have more than a hundred rows.

## Style

- Simple code and short functions. No part that only might be needed one day.
- A comment says why, in plain English. The code says what.
- What the user reads is plain British English: short sentences, no jargon, and a message says what to do.
- A change of behaviour comes with a test that fails without it, and every line is run by a test. A test says
  something about what a person or a caller sees; one that only runs lines helps nobody. A line that no test can reach
  is mostly a line that can go.

## Licence of contributions

Unless you say otherwise, whatever you contribute to NoteBrace is licensed under both the
[MIT licence](LICENSE-MIT) and the [Apache License 2.0](LICENSE-APACHE), without further terms.
