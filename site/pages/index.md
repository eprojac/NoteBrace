---
title: Introduction
description: NoteBrace is a small, fast editor for code and text, written in Rust. It runs on macOS, Windows and Linux, without an account, without telemetry, and without a browser inside. Try it below, in this page.
---
::: demo

It opens a file of 300 MB in less than a second, can hide passwords while others watch your screen, and lays out code
and data with one key. It is made for reading and correcting as much as for writing: the log an agent left behind,
the JSON a tool printed on one line, the `.env` file you need to open in the middle of a stream.

::: cards
- download | Install | install.html | Take the file for your system: a disk image, a package, an installer or an archive.
- window | First steps | first-steps.html | The window, the list of commands, and where everything is.
- big | Large files | large-files.html | 300 MB open in under a second, also when all of it is one line.
- lock | While others watch | secrets.html | One switch shows passwords, keys and tokens as stars.
- braces | Beautify | beautify.html | One key lays out code, JSON, and data as Python and JavaScript print it.
- settings | Settings in your own words | settings/index.html | "My eyes hurt at night" finds the dark colours.
:::

## What it does

- **Large files.** Typing, scrolling and searching keep up with the screen in a file of 300 MB. See [Large files](large-files.html).
- **Secrets stay secret.** One switch shows every value in `.env` files, and passwords, keys and tokens in other files,
  output and lists, as stars. See [While others watch](secrets.html).
- **Beautify.** One key lays out code, JSON, and what Python and JavaScript print that only looks like JSON. See [Beautify](beautify.html).
- **Long values stay short.** Hashes, keys and addresses of 127 characters or more show their beginning and their end.
  A click shows the rest, and the file keeps all of it.
- **Many carets.** Select the next or every place with the same text, put a caret on each selected line, select a block
  of columns. See [Several carets](carets.html).
- **Going places.** Files open by a few letters of their names; symbols, definitions, implementations, uses, bookmarks,
  and a way back to where you were. See [Going places](going-places.html).
- **Language servers.** When one is installed for your language, NoteBrace asks it where a name is defined. Without one
  it uses its own index of the project. See [Definitions](definitions.html).
- **Finding and replacing** with regular expressions, in the text or in all files of the project. See [Finding](finding.html).
- **Files that are not text** open as bytes: numbers, bits, the strings inside, pictures, and a map of the whole file.
  See [Bytes](bytes.html).
- **Commands.** Everything is a command: in a menu, on a key, in one list that you search, in a macro, or run from the
  terminal. See [Commands](reference/commands.html).
- **Keys you know.** NoteBrace's own keys, or the schemes of VS Code, Sublime Text and Vim. See [Key schemes](key-schemes.html).
- **Languages.** Highlighting, symbols, folding and comments for about fifty languages, a hundred and fifty snippets,
  abbreviations such as `ul>li*3` for HTML and CSS, and suggestions. See [Typing](typing.html).
- **Panes and windows.** Panes side by side or in a grid, two views of one text, a small map of it, and a side bar with
  files and their Git status. See [Panes](panes.html).
- **Changes.** Marks beside lines that differ from the last commit, with the old text on demand and a way to take a
  change back. See [Changes and Git](changes.html).
- **Builds** for twenty tools such as Cargo, Make, npm, Go and Python, with the errors beside the lines they belong
  to. See [Builds](builds.html).
- **Files.** 44 encodings and all line endings. A crash while saving does not cost you the file, and text that was
  never saved is there again after a restart. See [Files and saving](files.html).

## What is left out on purpose

- Plugins, and a store for them.
- Accounts, licence keys, and anything that asks you to buy.
- Telemetry, and checking for updates. NoteBrace does not use the network by itself.
- A terminal. Programs run as [builds](builds.html), and their output shows in a panel.
- Files for the state of a window. Its tabs come back by themselves.
- Dragging a tab into another open window. Dragged out of its window, it gets a new one.

## In a web page

The editor above is NoteBrace itself, compiled to WebAssembly: the same highlighting, Beautify, side bar and
Find in Files, without installing anything. Pages can show it too, as they would show any code editor, from
npm or from this site. See [In a web page](web.html).

## Free and open source

NoteBrace is licensed under the MIT licence or the Apache License 2.0, as you like. It began as a fork of
[WordCraft](https://github.com/storytold/wordcraft). The source, the issues and the releases are on
[GitHub](https://github.com/eprojac/NoteBrace); [Licence and credits](reference/licence.html) says what it is made of.
