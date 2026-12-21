---
title: Finding and replacing
description: Find with regular expressions in the text in front or in every file of the project. The results open as a text whose lines lead to the places.
---
## In the text in front

{{Find > Find}} and {{Find > Replace}} work in the text in front. The switches beside the field choose regular
expressions, capitals, whole words, keeping the capitals when replacing, going round at the end, and looking only in
the selection.

![Find with a regular expression: failed|timeout, its places marked in a log.](shot:find)

With regular expressions on, the replacement can use what the brackets caught: `$1` or `\1`, `${name}`, and `$0` for
the whole match. `\U` and `\L` turn what follows into capitals or small letters until `\E`, and `\n` and `\t` are a
line break and a tab.

- {{Find > Find Next}} and {{Find > Find Previous}} go from one place to the next; {{Find > Select All Matches}} gives
  each a caret.
- {{Find > Find While Typing}} opens a field of one line and goes to the first place while you type; Enter stays there
  and closes it.
- {{Find > Use Selection for Find}} looks for the selected text.
- {{setting:find_starts_with_selection}} and {{setting:find_inside_selected_lines}} change what the panel starts with.

## In all files of the project

{{Find > Find in Files}} looks in all files of the project. The results are a text: double-click a line to go to its
place, or step from one to the next with {{Find > Next Place Found}}.

![Find in Files: the word steps in the Rust files of src, as a text with the places.](shot:find-in-files)

`Look in` takes folders and patterns: `src, *.rs, -tests` looks in `src` at Rust files outside `tests`. `@project`,
`@tabs` and `@this` stand for the project, the open texts and the text in front.

> [!NOTE]
> Files above 512 MB, files that are not text and those that [Project and Search](settings/project.html) names are not
> searched. The results say how many there were, and why. Hidden folders, such as `node_modules`, are passed over.

## Replacing in files

Type the new text into the field Replace of the {{Find > Find in Files}} panel and press its Replace button: it searches
again, shows the places, and asks before it changes all of them at once. Open files change in their tabs and stay
unsaved; the others are written. The switch Show the lines around puts the lines before and after
each place into the results.
