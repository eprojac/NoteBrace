---
title: Beautify
description: One key lays out code, JSON, and data as Python and JavaScript print it. In data only white space changes, and in code nothing that changes what it says.
---
{{Edit > Beautify}} lays out the selected lines, or the whole text when nothing is selected, and can be undone in one
step. Code is never laid out by itself.

## Data on one line

JSON, JSON Lines, and data as Python and JavaScript print it, such as `{'a': None, 'b': (1, 2)}` or
`{ a: undefined, b: Map(1) {...} }`. Only white space changes, so Python data stays Python data.

When data on one line is opened or pasted, NoteBrace offers to lay it out:

![JSON on one line, and the offer at the bottom right to lay it out.](shot:beautify-offer)

![The same JSON after Beautify, over many lines.](shot:beautify-json)

![What Python printed, with None, True, a tuple and a set: laid out and still Python.](shot:beautify-printed)

{{setting:beautify_data}} makes it do so at once, or never ask. {{Edit > Minify JSON}} takes the white space out again.
A file changes only when you save it.

## Code

It knows HTML, CSS, SCSS, Less, JavaScript, TypeScript, XML, Python, C, C++, C#, Java, Q#, Rust and JSON.

![JavaScript written on a few long lines…](shot:beautify-code-before)

![…and the same code after Beautify.](shot:beautify-code)

- For C, C++, C# and Java it uses `clang-format`, and for Rust `rustfmt`, if you have them installed. Their settings
  files in your project count.
- Without them, and for Q#, NoteBrace does it itself: it puts the lines and the spaces right, and does not move
  anything to another line.
- Tabs or spaces stay as they are in the file. The longest line is the first of {{setting:column_guides}} when that is 40 or
  more, else 100.

> [!NOTE]
> After it the code is compared with the code before. If it would say something else, or if there is a mistake in it,
> the text stays as it is and a message says why, with the line and the column when it can name them.

In a [large file](large-files.html), Beautify lays out JSON and other data in the background: 0.4 to 0.8 s for 300 MB.
Code longer than 10 MB is not laid out.
