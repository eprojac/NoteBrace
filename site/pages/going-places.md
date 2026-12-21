---
title: Going places
description: Open a file by a few letters of its name, jump to a symbol, a line or a bookmark, and come back to where you were.
---
## Open by name

{{Go > Open by Name}} opens a file by a part of its name. The letters do not have to stand together: `stp` finds
`steps.rs` and `start.py`.

![Open by Name with three letters typed.](shot:by-name)

Add to the letters:

| You type | It goes to |
|---|---|
| `:120` | line 120 of the file |
| `@name` | a function or heading |
| `#word` | a place where the text has the word |
| `view:40` | line 40 of the best match for "view" |

Hold Command on a Mac, or Ctrl elsewhere, while you click a file in the side bar or
an entry of a list, and it opens beside the text you have.

## Symbols

- {{Go > Symbol in This File}} lists the functions, types and headings of the text in front.
- {{Go > Symbol in Project}} lists those of all files of the project, which NoteBrace reads in the background.

![Symbol in Project with two letters typed: functions and keys of several files.](shot:symbols)

## Definitions

{{Go > Definition}} goes to where the word at the caret is defined, and {{Go > Back}} to where you were.
{{Go > Where It Is Used}} lists the places in the project's code where the name stands as a whole word. With a language
server, {{Go > Implementation}} works too. [Definitions](definitions.html) says how.

## Lines, offsets and brackets

- {{Go > Line}} goes to a line. In a file shown [as bytes](bytes.html), {{Go > Offset}} goes to a byte by its number,
  such as `1234` or `0x4D2`.
- {{Go > Matching Bracket}} goes to the partner of the bracket at the caret.
- {{Go > Header or Source}} switches between a C or C++ header and its source.
- {{Go > Text in This File}} lists the places with a word.

## Bookmarks and the mark

- {{Go > Bookmarks and Mark > Bookmark On or Off}} marks a line, {{Go > Bookmarks and Mark > Next Bookmark}} and
  {{Go > Bookmarks and Mark > Previous Bookmark}} go from one to the next.
- {{Go > Bookmarks and Mark > Carets at All Bookmarks}} puts a caret on each of them.
- The mark is one place you drop with {{Go > Bookmarks and Mark > Drop Mark Here}}: select up to it, delete up to it,
  or change places with it.
- A click in the narrow strip left of the line numbers sets or removes a bookmark, and a click on the numbers selects
  lines.

## Tabs

{{Go > Tabs > Next Tab}} and {{Go > Tabs > Previous Tab}} go through the tabs; {{Go > Tabs > Tab 1}} to
{{Go > Tabs > Last Tab}} go to one.

- {{row:The tab used last, the other way round}} goes to the tab you used before, in the order you used them.
- {{File > Reopen Last Closed Tab}} brings back the last one you closed.
- A right click on a tab closes the others, those to its right or those without changes, or moves it to a new pane or
  window. Drag a tab onto another pane to move it there.
