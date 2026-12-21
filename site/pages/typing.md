---
title: Typing and changing text
description: Languages, snippets, suggestions, abbreviations, spelling, and the commands that change text in one go.
---
## Languages

NoteBrace has highlighting, symbols, folding and comments for about fifty languages. It knows a file's language by its
ending, and {{View > Language}} chooses another one; {{setting:language_by_ending}} keeps that for an ending.

## Suggestions and snippets

While you type, a list offers ways to finish the word: from the open texts, the symbols of the project, and the
snippets. {{Edit > Suggest Now}} opens it when you want it.

![A list of suggestions after two letters: names of the project and words of the open texts.](shot:suggestions)

- A hundred and fifty snippets come with it. Type a short word such as `for`, press Tab, and get the whole block
  ({{setting:tab_expands_snippets}}). {{Tools > New Snippet File}} starts your own.
- Abbreviations such as `ul>li*3` write HTML and CSS: {{Edit > Tags > Expand Abbreviation}}.
- In a snippet, {{keys:snippet.nextField}} goes to the next place to fill in, {{keys:snippet.previousField}} back, and
  {{keys:snippet.leave}} leaves it. {{Tools > Snippets}} lists the snippets of the language in front.
- In your own snippet file each snippet has a `trigger`, a `label` and a `body`, in which `${1:name}` is the first place
  to fill in and `$0` where the caret ends.
- Brackets and quotes close by themselves, and so do HTML tags after `</`: see the page [Typing](settings/typing.html).
  With text selected, typing a bracket or a quote puts the pair around it, and {{Edit > Tags > Put Tags Around Selection}}
  does the same with a tag.

## Spelling

{{Go > Spelling Mistakes > Spell Check}} underlines words that are not in the dictionary. English is built in; other
dictionaries go into the folder `Dictionaries` beside your settings, each as two files such as `de_DE.dic` and
`de_DE.aff`. It is off until you switch it on: {{setting:check_spelling}}.

Right-click an underlined word for corrections, to add it to your dictionary, or to pass over it until the window
closes. {{Go > Spelling Mistakes > Next Spelling Mistake}} goes from one to the next.

![Notes with three words underlined as spelling mistakes.](shot:spelling)

## Changing text in one go

| Menu | What it does |
|---|---|
| {{Edit > Change Case > Upper Case}} | upper, lower, title and inverted case, and snake_case, camelCase, kebab-case, PascalCase |
| {{Edit > Encode and Decode > Encode as Base64}} | Base64, URLs and HTML, there and back |
| {{Lines > Sort > Sort Lines}} | sort, as numbers too, reverse, shuffle, and remove repeated lines |
| {{Lines > Join Lines}} | joins the selected lines into one |
| {{Lines > Wrap Paragraph}} | breaks a long paragraph into shorter lines |
| {{Lines > Comment Lines On or Off}} | comments the lines in the language of the file |
| {{Edit > Paste an Earlier Copy}} | pastes something you copied before the last copy |
