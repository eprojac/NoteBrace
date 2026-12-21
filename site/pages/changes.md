---
title: Changes and Git
description: Marks beside the lines that differ from the last commit, the old text on demand, and a way to take a change back.
---
In a folder kept with Git, NoteBrace marks the lines that differ from the last commit, beside their numbers
({{setting:change_marks}}). The side bar gives new, changed and conflicting files a colour ({{setting:git_colors}}), and
the status bar names the branch.

![A changed function: the old lines shown in red above the new ones, and marks beside every changed line.](shot:changes)

## Going through changes

- {{Go > Changes > Next Change}} and {{Go > Changes > Previous Change}} go from one change to the next.
- {{Go > Changes > Show or Hide the Old Text}} shows what the lines were, right above them. A click on the mark beside a
  changed line does the same.
- {{Go > Changes > Revert Change}} takes the change at the caret back.
- {{Go > Changes > Show Unsaved Changes}} compares the text with the file as it is saved. While
  [Hide secrets](secrets.html) is on, it hides what the file hides.
