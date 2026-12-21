---
title: Opening files with it
description: NoteBrace is offered for code, configuration and text files under Open With. Which of them open in it on a double click is up to you.
---
NoteBrace is offered for code, configuration and text files under Open With in the Finder, and in the same menu of file
managers on Linux and Windows: also for `.env`, `Makefile`, `Dockerfile` and others that have no ending. With the
`.zip` for Windows that begins only when you choose a kind of file in the settings.

## Choosing what opens on a double click

The settings page [File Types](settings/types.html) decides which kinds of file open in NoteBrace on a double click:
one kind at a time, or endings that you type in.

![The page File Types: a row for each kind of file, with its endings and who opens it now.](shot:settings-types)

- **macOS** asks you once for each type. This needs macOS 12 or newer and NoteBrace in the Applications folder. Files
  without an ending, such as `.env`, open with a right click only, because to macOS they are all one type.
- **Windows** leaves the last word to its own settings, and NoteBrace opens the right page there.
- **Linux** needs the command `xdg-mime`, which nearly every desktop has.

On macOS and Linux a kind that you give back goes to the app that had it before.
