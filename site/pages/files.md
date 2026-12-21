---
title: Files and saving
description: Encodings, line endings, saving that a crash cannot spoil, and text that is kept until you save it.
---
## Encodings and line endings

NoteBrace reads and writes 44 encodings. New files are UTF-8 ({{setting:new_file_encoding}}). A file that is not
Unicode is read in the encoding its letters point to; if you choose one under {{setting:older_file_encoding}}, such a
file is read in that one instead, when nothing is lost.

- {{File > Encoding > Read Again As}} reads the file again in another encoding.
- {{File > Encoding > Save As}} writes it in another one.
- {{View > Line Endings > Unix (LF)}}, Windows (CRLF) and Old Mac (CR) change the line endings of the file.

## Saving

A crash while saving does not cost you the file. The new text is written beside it, read back and compared, and only
then put in its place, so a crash, a full disk or a pulled plug leaves either the old version or the new one.

- {{File > Save All}} saves every changed tab, and {{File > Go Back to Saved Text}} throws your changes away.
- {{setting:save_when_leaving}} saves a file when you go to another tab or program.
- {{setting:trim_lines_on_save}} and {{setting:end_with_newline_on_save}} tidy a file as it is saved.

## Text that is not saved

What you did not save is there again after a restart, also in tabs that never had a file
({{setting:keep_unsaved_text}}). Only when you changed a file above 64 MB does NoteBrace ask before it quits.

## Changes made by other programs

A file that another program changed loads again by itself, unless you have unsaved changes in it
({{setting:follow_changes_on_disk}}). With changes of your own, saving stops rather than write over the other
program's work, and {{command:file.keepMine}} (Keep This Version) keeps yours.

## Projects

A window can hold several folders: {{Project > Add Folder}}. {{Project > Save as Project File}} keeps them in a
`.notebrace-project` file, with settings and builds of their own.

- {{Project > Recent Projects and Folders}} switches to another one, and {{Project > Open Project File}} opens a saved
  one.
- {{Project > Change Project File}} opens the file itself: its `folders`, each with a `path` and maybe `hidden_folders`
  of its own, the `settings` that count in this project, and its `builds`.
