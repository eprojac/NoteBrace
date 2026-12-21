---
title: First steps
description: The parts of the window, the one list with every command, and the help that comes with the app.
---
## The window

![A window on a project: open tabs and the folders at the left, the text in the middle, the status bar at the bottom.](shot:overview)

- **The side bar** at the left lists the open tabs, then the folders of the project. New, changed and conflicting files
  get a colour from Git. {{View > Side Bar}} shows and hides it. Right-click a folder there for New File, New Folder,
  Find in Folder, Rename and Move to Trash (a top folder of the project has Take Out of Project instead of the last
  two), and a file for Open to the Side, Rename, Duplicate and Move to Trash. F2 renames what is chosen in the side
  bar, and Delete (Command-Delete on a Mac) moves it to the Trash, the Recycle Bin on Windows, after asking.
- **The tabs** above the text are the open files. A single click in the side bar only previews a file; a double click
  keeps it as a tab. See {{setting:click_previews_file}}.
- **The status bar** at the bottom says where the caret is, how the file is indented and which language it is in; it
  can also show the encoding and the line breaks; the page [Window](settings/window.html) of the settings chooses.
  Click the language, the indentation, the encoding or the line breaks there to change them, and the place of the
  caret to go to a line.

Open a folder with {{File > Open Folder}}, or with `notebrace .` in a terminal. Open a file of it by a few letters of
its name with {{Go > Open by Name}}.

## Everything is a command

Every menu entry and every key runs a command, and **one list holds nearly all of them**: {{Tools > All Commands}}. Type a few
letters of what you want and press Enter.

![The list of commands, searched with a few letters.](shot:commands)

The same commands run on a key, in a macro, or from a terminal: `notebrace --command text.upper`.
[Commands](reference/commands.html) lists all of them with their keys.

- {{Tools > Record Macro}} records what you type and the commands that change the text or move the caret, until you
  choose it again. {{Tools > Play Macro}} does all of it once more, and {{Tools > Save Macro}} keeps it under a name in
  `User/macros/`.
- {{Settings > Own Entries in the Command List}} opens `User/palette.json`, where a command with its arguments gets a
  name of its own, such as `{"title": "Wide Tabs", "run": "view.indentation", "with": {"width": 8}}`. It then
  shows in the list of commands.

The keys are few, so that one can know them. Whatever has none is in the menus or in the list of commands, and your
own key file can give it one: see [Key schemes](key-schemes.html).

## Help inside the app

- {{Help > NoteBrace Help}} opens a page like this one, with the keys you have now.
- {{Help > List of Keys}} shows every key of your key scheme on one page.

## When you come back

Text you have not saved is kept when you quit, and is there again when you come back. Only when you changed a file
above 64 MB does NoteBrace ask before it quits. See {{setting:keep_unsaved_text}} and {{setting:reopen_last_files}}.
