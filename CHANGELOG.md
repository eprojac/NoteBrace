# Changes

What is new for people who use NoteBrace, newest version first. Versions are numbered as
`major.minor.patch`; before 1.0 settings, keys and files may still change from one minor version to the next.

## 0.1.1 (unreleased)

- The editor in web pages, compiled to WebAssembly: highlighting, Beautify, the files of a project in the side bar,
  Find in Files, several carets, panes, and the key schemes, those of VS Code, Sublime Text and Vim too. Try it on the first page of the
  [manual](https://eprojac.github.io/NoteBrace/). The npm package `notebrace` puts it into other pages, as an editor
  of their own or as a `<notebrace-editor>` element, and lays out text without one. In Chrome and Edge it opens a
  folder of the computer and saves into it. A page runs no programs: no builds, language servers or Git there.

- An ordinary Windows launch requests a high-performance graphics adapter; the request does not force a particular GPU.
- On Windows, NoteBrace retries once with OpenGL if DirectX fails to present the window during startup.
- The Windows package smoke test checks that both the installer and portable builds restore unsaved text after relaunch.

## 0.1.0, 2026-12-21

The first version. What it can do:

- Many carets: the next or every place with the same text, one on each line of a selection, above or below, a
  block of columns.
- Opening files by a few letters of their names, with a line, a symbol or a text to go to; symbols of the file
  and of the project, definitions and uses, bookmarks.
- Go to Definition and Go to Implementation with the language servers that are installed, and with its own index
  of the project where there is none.
- Finding and replacing with regular expressions, in one text or in all files of a project. The results say how
  many files were not searched and why.
- One list of all commands, macros, and a command line, `notebrace`, that opens files and runs commands.
- Four key schemes of at most a hundred rows to learn each: its own, and those of VS Code, Sublime Text and Vim. The
  first two have the keys for what NoteBrace does too. The third has modes, motions, operators, text objects,
  registers, macros and a command line, which do what its version 9.1 does in more than 5,000 compared cases. On
  Windows and Linux Shift+Delete cuts too. The names belong to their owners, and NoteBrace is not connected with
  them.
- Highlighting, symbols, folding and comments for about fifty languages, a hundred and fifty snippets, short
  forms for HTML and CSS, and suggestions from open texts, symbols and snippets.
- Laying out JSON, JSON Lines, data as Python and JavaScript print it, and code in HTML, CSS, JavaScript,
  TypeScript, XML, Python, C, C++, C#, Java, Q# and Rust.
- Files of several hundred megabytes, and files that are not text: as numbers, bits, strings, a picture or a map.
- Stars in place of passwords, keys, tokens and all values in `.env` files for those who show their screen, also in
  the output of builds, the results of a search, unsaved changes, lists and titles. Values of 127 characters or more
  are shown short.
- Panes side by side or in a grid, several windows, a map of the text, a side bar with files and their Git
  status, marks beside changed lines.
- Builds for twenty tools, with the errors beside the lines they belong to.
- 44 encodings, all line endings, and text that was never saved is there again after a restart.
- 19 colour schemes, light and dark as the system is set, and spelling for English.
- A window for all settings that is searched in your own words, and a page there that makes NoteBrace the app for the
  kinds of files you choose.
- Packages for macOS, Ubuntu, Debian, other Linux and Windows.

Known limits: no plugins, no terminal inside the window (builds and their output only), language servers only for
definitions and implementations, and no check for updates. The app for macOS is for Apple silicon. The version for
Windows is tested on GitHub's computers and under Wine, and has not been used much by people yet.
