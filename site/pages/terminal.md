---
title: From the terminal
description: Open files, folders and what a program prints, wait until a file is closed, or run a command in the window in front.
---
```sh
notebrace file.rs:120           # a file at a line; file.rs:120:8 for a column too
notebrace .                     # a folder
git diff | notebrace -          # what a program prints
notebrace --wait notes.txt      # returns when the file is closed
notebrace --new-window src      # in a window of its own
notebrace --add ../shared       # one more folder in the window in front
notebrace --command lines.sort  # runs a command in the window in front
```

If your shell does not know `notebrace`, [Install](install.html#command) says where it is.

## An editor for Git and for agents

`--wait` makes it an editor for other programs, such as Git or an agent in your terminal:

```sh
git config --global core.editor "notebrace --wait"
export EDITOR="notebrace --wait"
```

## Commands with arguments

`--command` runs any [command](reference/commands.html), with its arguments as a JSON object:

```sh
notebrace --command go.line '{"line": 120}'
```

[The command line](reference/command-line.html) lists every option.
