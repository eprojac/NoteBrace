# NoteBrace

![NoteBrace with a project open, on a system in dark mode](docs/screenshot.png)

A small, fast editor for code and text, written in Rust. It opens a file of 300 MB in less than a second, can
hide passwords while others watch your screen, and lays out code and data with one key. It runs on macOS,
Linux and Windows, without an account, without telemetry, and without a browser inside.

It is made for reading and correcting as much as for writing: the log an agent left behind, the JSON a tool
printed on one line, the `.env` file you need to open in the middle of a stream.

The [manual](https://eprojac.github.io/NoteBrace/) describes every feature and setting, with pictures, and finds what
you look for in your own words. Its source is in [site/](site/). Its first page has the editor itself, built for web
pages, to try without installing it. See [In a web page](#in-a-web-page).

## What it does

- **Large files.** Typing, scrolling and searching keep up with the screen in a file of 300 MB, also when all of
  it is one line. See [Large files](#large-files).
- **Secrets stay secret.** One switch shows every value in `.env` files, and passwords, keys and tokens in other
  files, output and lists, as stars. See [While others watch](#while-others-watch).
- **Beautify.** One key lays out code, JSON, and what Python and JavaScript print that only looks like JSON. See
  [Beautify](#beautify).
- **Long values stay short.** Hashes, keys and addresses of 127 characters or more show their beginning and
  their end. A click shows the rest, and the file keeps all of it.
- **Many carets.** Select the next or every place with the same text, put a caret on each selected line or on the
  line above or below, select a block of columns. Undo works for selections too.
- **Going places.** Files open by a few letters of their names, with `:120` for a line, `@name` for a symbol
  and `#word` for text. Symbols of the file and of the project, definitions, implementations and uses, bookmarks,
  and a way back to where you were.
- **Language servers.** When one is installed for your language, NoteBrace asks it where a name is defined and
  implemented. Without one it uses its own index of the project.
- **Finding and replacing** with regular expressions, in the text or in all files of the project. The results
  open as a text whose lines lead to the places, and say how many files were not searched and why.
- **Files that are not text** open as bytes: numbers, bits, the strings inside, pictures, and a map of the whole
  file.
- **Commands.** Everything is a command: in a menu, on a key, in one list that you search, in a macro, or run from
  the terminal.
- **Keys you know.** NoteBrace's own keys, those of VS Code or Sublime Text for what NoteBrace does too, or Vim:
  its modes, motions, operators, text objects, registers, macros and command line, which do what its version 9.1
  does in more than 5,000 compared cases. [docs/keys.md](docs/keys.md) has them on one page. The names belong to
  their owners, and NoteBrace is not connected with them.
- **Languages.** Highlighting, symbols, folding and comments for about fifty languages, a hundred and fifty
  snippets, abbreviations such as `ul>li*3` for HTML and CSS, and suggestions from open texts, symbols and
  snippets.
- **Panes and windows.** Panes side by side or in a grid, several tabs shown at once, two views of one text, a small
  map of it, and a side bar with files and their Git status.
- **Changes.** Marks beside lines that differ from the last commit, with the old text on demand and a way to take a
  change back.
- **Builds** for twenty tools such as Cargo, Make, npm, Go and Python, with the errors beside the lines they
  belong to, and your own ones.
- **Files.** 44 encodings and all line endings. A crash while saving does not cost you the file, and text that was
  never saved is there again after a restart.
- **Settings you can search in your own words.** "My eyes hurt at night" finds the dark colours.

## Install

Take the file for your system from the [releases](https://github.com/eprojac/NoteBrace/releases).

| System | File |
|---|---|
| macOS 11 or newer, Apple silicon | `NoteBrace-<version>.dmg`: open it and drag NoteBrace onto Applications; or `NoteBrace-<version>-macos-arm64.zip` to run it from any folder without installing |
| Ubuntu 22.04 or newer, Debian 12 or newer | `notebrace_<version>_amd64.deb`: `sudo apt install ./notebrace_<version>_amd64.deb` |
| Other Linux with glibc 2.35 or newer, or without an administrator | `notebrace-<version>-linux-x86_64.tar.gz`: unpack it and run `./install.sh` in its folder |
| Windows 10 or newer, 64 bits (x64) | `NoteBrace-<version>-windows-x64-setup.exe`, or the `.zip` to run it without installing |

The app for macOS is signed and checked by Apple. The installer for Windows is not signed, so Windows warns before
it runs: choose More info, then Run anyway. Every release lists the SHA-256 sums of its files.

For other systems and processors build it yourself: [docs/building.md](docs/building.md).

The command `notebrace` opens files [from a terminal](#in-the-terminal). Where it is:

| Installed from | The command |
|---|---|
| `.dmg`, or the `.zip` for macOS | is inside the app; the two lines below make it known to your shell, with the folder of the app in place of `/Applications` |
| `.deb` | works at once |
| `.tar.gz` | is in `~/.local/bin`, which has to be in your `PATH`; many systems see to that when you log in again |
| `-setup.exe` | works in every terminal you open from then on |
| `.zip` for Windows | is `notebrace.exe` in the unpacked folder; add that folder to your `PATH` yourself |

```sh
sudo mkdir -p /usr/local/bin
sudo ln -s /Applications/NoteBrace.app/Contents/Resources/bin/notebrace /usr/local/bin/notebrace
```

To remove NoteBrace:

| Installed from | What to do |
|---|---|
| `.dmg`, or the `.zip` for macOS | move the app to the Trash, and `sudo rm /usr/local/bin/notebrace` if you made that link |
| `.deb` | `sudo apt remove notebrace` |
| `.tar.gz` | `./install.sh --remove` in the unpacked folder |
| `-setup.exe` | Apps in the settings of Windows |
| `.zip` for Windows | delete the folder; if you chose file types, run `notebrace-app.exe --unregister-file-kinds` in it first |

Your own settings stay in the folder named under [Settings](#settings).

## Opening files with it

NoteBrace is offered for code, configuration and text files under Open With in the Finder, and in the same menu of
file managers on Linux and Windows: also for `.env`, `Makefile`, `Dockerfile` and others that have no ending.
With the `.zip` for Windows that begins only when you choose a kind of file in the settings, as described next.

Which of them open in NoteBrace on a double click is decided in its settings, on the page File Types: one kind at a
time, or endings that you type in.

- **macOS** asks you once for each type. This needs macOS 12 or newer and NoteBrace in the Applications folder. Files
  without an ending, such as `.env`, open with a right click only, because to macOS they are all one type.
- **Windows** leaves the last word to its own settings, and NoteBrace opens the right page there.
- **Linux** needs the command `xdg-mime`, which nearly every desktop has.

On macOS and Linux a kind that you give back goes to the app that had it before.

## While others watch

Settings > Secrets and Long Values > "Hide secrets" is for streams, calls and shared screens. While it
is on:

- every value in `.env` files and others made for logins, such as `.env.local`, `.envrc`, `.npmrc`, `.netrc` and
  `.pgpass`, and in copies of them such as `.env.bak`, shows as stars, whatever its name is, also in lines that are
  commented out. A file named after the one secret it keeps, such as `db_password.txt`, is all stars;
- in other files stars stand for the values that belong to names such as `password`, `api_key` or `token`, also when
  they are on the lines below, for the cells under a head such as `password` in a table of a text, a `.csv` file or
  the output of a database, for what a Kubernetes secret keeps, for passwords in addresses, commands and calls such
  as `new PDO(…)`, for private keys, and for tokens with a well-known beginning;
- what the `.env` files of your project call a password, a key or a token, or what looks like one, shows as stars
  wherever it turns up: in the output of builds, in results, lists, titles and messages. Short values and everyday
  words such as `postgres` do not, as they would hide half of the text. Show Unsaved Changes hides what the file
  hides;
- it is always eight stars, and the caret passes them as one sign, so they do not tell how long a secret is;
- the files keep their values, and copying and saving work as always. A project cannot switch the stars off.

It looks for what is commonly secret. It cannot know every secret, so look at a file once before you show it. In a
[large file](#large-files) and in a line of more than 1 MB it only reads about 16 KB before the text that shows: a
value that goes on for longer than that, or a list with the name of the secret far above, may show there.

Files that may hold secrets, and large texts, cannot be shown as bytes while this is on.

## Beautify

Edit > Beautify (⌥⌘J, or Alt+Shift+J) lays out the selected lines or the whole text.

- **JSON, JSON Lines, and data as Python and JavaScript print it**, such as `{'a': None, 'b': (1, 2)}` or
  `{ a: undefined, b: Map(1) {...} }`. Only white space changes, so Python data stays Python data. Edit > Minify
  JSON takes the white space out again.
- **Code** in HTML, CSS, JavaScript, TypeScript, XML, Python, C, C++, C#, Java, Q# and Rust. NoteBrace compares the code
  before and after, and leaves it alone if anything but its layout would change. For C, C++, C# and Java it uses your
  `clang-format`, for Rust your `rustfmt`. Without them, and for Q#, it corrects indentation, spaces and empty lines, and
  moves nothing to another line.

What cannot be read is left as it is, and the status bar names the line and the column. When data on one line is
opened or pasted, NoteBrace offers to lay it out; the setting `beautify_data` makes it do so at once or never ask. A
file changes only when you save it.

## Large files

A file above 32 MB (the setting `large_file_limit`) opens without colours, line wrap, suggestions, symbols, matching
brackets, spelling and the marks of changes. Everything else works as in a small one, also hiding secrets, with
one limit that is told [above](#while-others-watch). Measured on an M1 Pro with
files of 300 MB (JSON Lines, JSON on 10.8 million lines, JSON on one line):

| What | Time |
|---|---|
| Open | 0.3 to 0.8 s |
| Type, scroll, find as you type | one or two refreshes of the screen |
| Beautify | 0.4 to 0.8 s, in the background |
| Save | 0.4 to 2 s |
| Memory | about 800 MB; about 2 GB after Beautify, with the way back |

Suggestions while you type stop at 5 MB already (`suggestion_file_limit`). A file above 512 MB opens as bytes, and
Find in Files does not search it.

## In the terminal

```sh
notebrace file.rs:120           # a file at a line; file.rs:120:8 for a column too
notebrace .                     # a folder
git diff | notebrace -          # what a program prints
notebrace --wait notes.txt      # returns when the file is closed
notebrace --new-window src      # in a window of its own
notebrace --add ../shared       # one more folder in the window in front
notebrace --command lines.sort  # runs a command in the window in front
```

`--wait` makes it an editor for other programs, such as Git or an agent in your terminal:
`git config --global core.editor "notebrace --wait"`, or `export EDITOR="notebrace --wait"`.

`notebrace --help` lists all options. [docs/commands.md](docs/commands.md) has every command with its key and
arguments.

## Settings

![The settings window, with a search in plain words](docs/settings.png)

Settings > Settings (⌘, on a Mac) has a page for each topic and a search that understands what you mean. The model
behind the search is small, is part of the app, and never sends anything anywhere.

Settings > Key Scheme gives you the keys you know from another editor. The schemes are short, so that one can know
them; everything else is in the menus and in the list of commands, and you can give it a key in your own key file.

The same settings are files, for those who like that better. Everything NoteBrace keeps is in one folder:

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/NoteBrace` |
| Windows | `%APPDATA%\NoteBrace` |
| Linux | `$XDG_CONFIG_HOME/notebrace`, usually `~/.config/notebrace` |

The environment variable `NOTEBRACE_HOME` names another one. Inside it:

| Path | What |
|---|---|
| `User/settings.json` | your settings |
| `User/keys-mac.json`, `User/keys-windows-linux.json` | your keys |
| `User/languages/rust.json` | settings for one language |
| `User/snippets/`, `User/schemes/`, `User/builds/`, `User/macros/` | your own ones of each |
| `User/palette.json` | your own entries in the list of commands |
| `User/Dictionaries/` | dictionaries for more languages than English, each as two files such as `de_DE.dic` and `de_DE.aff` |
| `Session/` | open windows and text that is not saved |
| `Logs/` | what went wrong, for a report |

What is in `User` is JSON, but for the dictionaries; comments and commas at the end are allowed. A change counts as
soon as the file is saved. A project can be kept in a `.notebrace-project` file with its folders, settings and builds.

## In a web page

The editor also compiles to WebAssembly and runs in a browser: highlighting, Beautify, the side bar with the files of
a project, Find in Files, several carets, panes, and the key schemes, those of VS Code, Sublime Text and Vim too. Pages show it with the npm package
`notebrace`, as they would show other code editors:

```js
import { create } from "notebrace";

const editor = await create(document.getElementById("editor"), { value: "{\"a\":1}", name: "data.json" });
await editor.format();
```

or with an element, which shows its text at once and starts the editor when it comes near the screen:

```html
<script type="module" src="https://eprojac.github.io/NoteBrace/editor/element.js"></script>
<notebrace-editor name="query.sql" style="height: 240px">select 1;</notebrace-editor>
```

In Chrome and Edge it opens a folder of the computer and saves into it. A page runs no programs, so there are no
builds, language servers or Git there. [packaging/web/npm/README.md](packaging/web/npm/README.md) has what pages can
call, and [docs/web.md](docs/web.md) how it is made.

## Building it

It needs [Rust](https://rustup.rs) 1.95 or newer, and on Linux a few libraries that
[docs/building.md](docs/building.md) lists. In the folder of the source:

```sh
cargo run -p notebrace
```

Docker makes and tests the packages for Linux and Windows, on any system:

```sh
docker/build.sh linux      # a .deb and an archive, in dist/linux
docker/build.sh windows    # an installer and a .zip, in dist/windows
docker/build.sh try        # installs and uses the Linux packages on Ubuntu and Debian
```

[docs/building.md](docs/building.md) has what each system needs, the tests, and the app and disk image for macOS.

## The code

| Folder | Job |
|---|---|
| `crates/text` | the text, selections, changes and undo |
| `crates/syntax` | languages, highlighting, symbols |
| `crates/search` | finding by a few letters, find and replace, the index of files |
| `crates/meaning` | the search that understands words, with its model |
| `crates/tools` | snippets, builds, Git, differences between texts, layout of code and data |
| `crates/files` | encodings, safe writing, watching files, what is kept between runs |
| `crates/memory` | the files of a web page, which has no disk |
| `crates/bytes` | files that are not text |
| `crates/kinds` | which files NoteBrace opens, and who a double click gives them to |
| `crates/servers` | language servers |
| `crates/config` | settings, keys, colour schemes |
| `crates/engine` | a window's documents, views, panes and project, and all commands; needs no screen |
| `crates/ui` | the window, drawn with egui |
| `apps/notebrace`, `apps/notebrace-cli` | the app, and the command `notebrace` |
| `apps/notebrace-web`, `packaging/web` | the editor in web pages, and its npm package |

The parts above `crates/engine` in this table do not depend on each other, and nothing below `crates/ui` knows about
a window. The rules and the interfaces are in [docs/architecture.md](docs/architecture.md).

Changes are welcome: [CONTRIBUTING.md](CONTRIBUTING.md). [SECURITY.md](SECURITY.md) says how to
report a problem with security in private.

## What is left out on purpose

- Plugins, and a store for them.
- Accounts, licence keys, and anything that asks you to buy.
- Telemetry, and checking for updates. NoteBrace does not use the network by itself.
- A terminal. Programs run as builds, and their output shows in a panel.
- Files for the state of a window. Its tabs come back by themselves.
- Dragging a tab into another open window. Dragged out of its window, it gets a new one.
- Keeping the changes in a file above 64 MB when you quit without saving; NoteBrace asks about them first.

## Licence

NoteBrace is licensed under the MIT licence ([LICENSE-MIT](LICENSE-MIT)) or the Apache License 2.0
([LICENSE-APACHE](LICENSE-APACHE)), as you like. This includes the documentation, the app icon and the screenshots.

The fonts in `assets/fonts` are not under these licences but under the SIL Open Font License 1.1, whose texts lie
beside them. NoteBrace began as a fork of [WordCraft](https://github.com/storytold/wordcraft). That and what else it
is made of is in [NOTICE](NOTICE) and [THIRD-PARTY.md](THIRD-PARTY.md).

Unless you say otherwise, whatever you contribute to NoteBrace is licensed under both licences as above, without
further terms.
