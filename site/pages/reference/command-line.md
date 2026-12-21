---
title: The command line
description: The command notebrace opens files, folders and what a program prints in NoteBrace, and runs commands in the window in front.
---
```text
notebrace: open files in NoteBrace

Usage: notebrace [options] [file[:line[:column]] | folder | -]...
       notebrace --command ID [ARGUMENTS]

  -                  open what arrives on standard input as a new text
  -w, --wait         return when the files are closed
  -n, --new-window   open them in a window of their own
  -a, --add          add folders to the window in front
  --command ID JSON  run a command in the window in front, with arguments as a JSON object
  --                 everything after it is a name, even when it starts with a dash
  --version          print the version
  -h, --help         print this
```

[From the terminal](terminal.html) shows what it is good for, and [Install](install.html#command) where the command is
on each system.

## The app beside it

The command looks for the app beside itself, so keep the two in one folder when you build them yourself. On a Mac,
the app the command is inside, or a `NoteBrace.app` beside it, comes first, then the installed
`/Applications/NoteBrace.app`, and only then a plain `notebrace-app` beside the command. The environment variable
`NOTEBRACE_APP` names another app, and goes before all of these.

## Environment variables

| Variable | What |
|---|---|
| `NOTEBRACE_HOME` | another folder for the settings and everything else NoteBrace keeps |
| `NOTEBRACE_APP` | the app that the command `notebrace` starts |
