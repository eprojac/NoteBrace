---
title: The settings window
description: A page for each topic, and a search that understands what you mean. The same settings are plain files too.
---
{{Settings > Settings}} has a page for each topic and a search that understands what you mean: "my eyes hurt at night"
finds the dark colours, "make the text bigger" the text size. The model behind it is small, is part of the app, and
never sends anything anywhere. The search of this manual works the same way.

![The settings searched with "my eyes hurt at night": the colour mode comes first.](shot:settings-search)

Each page of the window has a page here, with every setting, its name in the file, its default, and the words it is
found by:

::: cards
- settings | Appearance | settings/look.html | Colours, colour schemes, and the size of everything around the text.
- type | Text and Caret | settings/text.html | The font, its size, and the caret you type with.
- lock | Secrets and Long Values | settings/secrets.html | Stars while others watch, and long values made short.
- keys | Keys | settings/keys.html | The key scheme, and your own keys.
- file | Files and Saving | settings/files.html | Encodings, line breaks, and what is kept between two starts.
- git | Git and Builds | settings/code.html | Marks of changes, language servers, and builds.
:::

## Settings as files

The same settings are files, for those who like that better. {{Settings > Settings as Text}} shows the defaults on the
left and your own file on the right. {{Settings > Settings for This Language}} gives the language of the file in front
settings of its own, such as its indentation.

What is in `User` is JSON, but for the dictionaries; comments and commas at the end are allowed. A change counts as
soon as the file is saved.

## The folder {#folder}

Everything NoteBrace keeps is in one folder. {{Settings > Open Settings Folder}} shows it.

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

## Projects

A project can be kept in a `.notebrace-project` file with its folders, settings and builds. A project or a language
can have values of its own; the most specific one counts. A project cannot switch off [Hide secrets](secrets.html), and
it cannot start a language server.
