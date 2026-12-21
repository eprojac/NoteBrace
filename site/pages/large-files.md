---
title: Large files
description: A log, a dump or a JSON file of 300 MB opens in less than a second, and typing, scrolling and searching keep up with the screen.
---
![A JSON Lines file of 300 MB and 2.76 million lines, searched for "failed".](shot:large-file)

## What changes in a large file

A file above 32 MB ({{setting:large_file_limit}}) opens without colours, line wrap, suggestions, symbols, matching
brackets, spelling and the marks of changes. Everything else works as in a small one, also hiding secrets, with one
limit that [While others watch](secrets.html#limits) tells.

## How fast it is

Measured on a MacBook Pro with an M1 Pro, with files of 300 MB: JSON Lines, JSON on 10.8 million lines, and JSON on one
line.

| What | Time |
|---|---|
| Open | 0.3 to 0.8 s |
| Type, scroll, find as you type | one or two refreshes of the screen |
| Beautify | 0.4 to 0.8 s, in the background |
| Save | 0.4 to 2 s |
| Memory | about 800 MB; about 2 GB after Beautify, with the way back |

## Limits

- Suggestions while you type stop at 5 MB already ({{setting:suggestion_file_limit}}).
- A file above 512 MB opens [as bytes](bytes.html), and Find in Files does not search it.
- When you quit with unsaved changes in a file above 64 MB, NoteBrace asks about them first instead of keeping them.
