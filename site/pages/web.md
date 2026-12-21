---
title: In a web page
description: NoteBrace also runs in a browser, compiled to WebAssembly. Try it on the first page of this manual, or put it into pages of your own, as you would any code editor.
---
The editor on the [first page](index.html) is not a picture or a copy: it is NoteBrace, built for the browser from
the same source as the app. It highlights about fifty languages, lays out code and data with Beautify, has the side
bar, the list of files and Find in Files, several carets, and the [key schemes](key-schemes.html), the
[modes](modal.html) too.

## What works in a browser

- **Highlighting, symbols and folding** for the same languages as the app, and its snippets and suggestions.
- **Beautify** for HTML, CSS, SCSS, Less, JavaScript, TypeScript, XML, Python and JSON, and data as programs print
  it. C, C++, C#, Java, Q# and Rust get NoteBrace's own layout of spaces and lines: a page cannot run clang-format
  or rustfmt.
- **Files and folders.** The side bar, the list of files, Find and Replace in Files, and the index of symbols.
- **Several carets, panes, the minimap, settings and colour schemes.** Settings changed in the page last until
  it is closed.

What needs programs or the computer itself is not there: builds, language servers, Git status, opening files from
the system's file manager, and more than one window.

## Your own files

The example on the first page lives in the page: nothing goes to a server, and closing the page forgets it.
**Open a folder of yours** reads a folder of your computer into the page.

- In Chrome, Edge and other browsers with the File System Access API, the browser asks whether the page may edit
  the folder. What you save goes back into it.
- In Firefox and Safari the page reads the folder, and what you save stays in the page.

Folders that the folder's `.gitignore` names, such as `target/` and `node_modules`, and `.git` are not read.

## In pages of your own

Pages can show NoteBrace as they show other code editors. It comes as the npm package `notebrace`, or straight from
this site:

```js
import { create } from "https://eprojac.github.io/NoteBrace/editor/index.js";

const editor = await create(document.getElementById("editor"), {
  value: "fn main() {\n    println!(\"hello\");\n}\n",
  name: "main.rs",
  chrome: "editor",
});
editor.onDidChangeContent(() => console.log(editor.getValue()));
```

Or as an element of the page, which shows its text at once and starts the editor when it comes into view:

```html
<script type="module" src="https://eprojac.github.io/NoteBrace/editor/element.js"></script>
<notebrace-editor name="query.sql" style="height: 240px">
  <script type="text/plain">select name from users where active;</script>
</notebrace-editor>
```

The page decides which files the editors see, writes them in, and hears what they save. Beautify also works without
an editor, in a worker of its own: `await format(text, "json")`. The whole API is in the
[package's README](repo:packaging/web/npm/README.md); how it is built is in [docs/web.md](repo:docs/web.md).

## Size and speed

The editor is one WebAssembly module of about 8 MB to download. The browser compiles it while it comes, once for
the page: every editor on the page and the worker of `format` share it. Pages that show code before anybody edits
it can use the element, which waits until it is near the screen.

In a browser all of NoteBrace runs on one thread, which also draws the page: Find in Files through a project of 500
files takes about a fifth of a second.
