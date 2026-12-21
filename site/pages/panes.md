---
title: Panes and windows
description: Panes side by side or in a grid, two views of one text, a small map of it, and a side bar with the files of the project.
---
![Two panes side by side: steps.rs with its minimap at the left, main.rs at the right.](shot:panes)

## Panes

{{View > Panes > Two Side by Side}} splits the window. The menu {{View > Panes}} has one, two or three side by side or
stacked, two by two, and four side by side.

- {{View > Panes > Next Pane}} and {{View > Panes > Previous Pane}} go from one pane to the next.
- {{View > Panes > Move Tab to Next Pane}} takes the tab in front along.
- {{View > Second View Beside}} shows the same text twice, scrolled to two places.
- Hold Command on a Mac, or Ctrl elsewhere, and click a tab, in the tab bar or among the open tabs of the side bar, to
  show it beside the tab in front, in the same pane. Click it that way again to take it away.
- The panes you do not type in are dimmed: {{setting:dim_other_groups}}.

## Around the text

- {{View > Minimap}}: a small picture of the whole file at the right edge. Click it to go there.
- {{View > Side Bar}}: the open files and the folders of the project.
- {{View > Output Panel}}: what a build printed.
- {{View > Focus Mode}} and {{View > Full Screen}} give the text more room.
- {{View > Folds > Fold Here}} folds a block; {{View > Folds > Fold Everything}} folds all.

## Windows

{{File > New Window}} opens another window, and `notebrace --new-window src` opens a folder in one. A tab dragged out of
its window gets a new window of its own.
