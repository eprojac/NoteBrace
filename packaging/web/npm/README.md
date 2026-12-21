# NoteBrace for web pages

[NoteBrace](https://github.com/eprojac/NoteBrace) is a small, fast code editor written in Rust. This package is the
same editor compiled to WebAssembly, for web pages: highlighting for about fifty languages, Beautify for code and
data, a side bar with the project's files, the list of files, Find and Replace in Files, several carets, panes, the
four key schemes, one of them with modes. It draws on a `<canvas>`.

Try it on the first page of the [manual](https://eprojac.github.io/NoteBrace/index.html).

```sh
npm install notebrace
```

Or without npm, from the manual's site, which allows other sites to load it:

```js
import { create } from "https://eprojac.github.io/NoteBrace/editor/index.js";
```

## An editor

```js
import { create } from "notebrace";

const editor = await create(document.getElementById("editor"), {
  value: "def greet(name):\n    return 'hello ' + name\n",
  name: "greet.py",
  chrome: "editor",
  settings: { theme: "Clay Dark", indent_width: 4 },
});

editor.onDidChangeContent(() => save(editor.getValue()));
```

`create(element, options)` fills `element`, which needs a size, and answers the editor once its text is there. Its
canvas follows the size of the element by itself.

| Option | |
|---|---|
| `value`, `name` | The text of a new tab, and its name, which also tells the language. |
| `language` | The language by its key, such as `rust`; `languages()` lists them. |
| `path`, `folder` | A file of the page's files to open, and a folder to show in the side bar (see below). |
| `chrome` | `"full"` (the default): menus, side bar, tabs and status bar as in the app. `"editor"`: the text alone. |
| `readOnly` | The text cannot be changed. |
| `settings` | As in NoteBrace's settings file: `theme`, `text_size`, `indent_width`, `minimap`, `wrap_lines`, `key_scheme`… |
| `wasm` | Where `notebrace_web_bg.wasm` is, when it is not in `dist/` beside `index.js`. |

### The editor

| | |
|---|---|
| `getValue()`, `setValue(text)` | The text in front. `setValue` is one step that Undo takes back. |
| `getLanguage()`, `setLanguage(key)` | Its language. |
| `format()` | Beautify: lays out the selection, or else the whole text. |
| `run(command, params)` | Runs any of NoteBrace's [commands](https://eprojac.github.io/NoteBrace/reference/commands.html), as a key or a menu does: `run("find.set", {pattern: "todo"})`. Answers its result. |
| `updateOptions({settings})` | Changes settings of this editor. |
| `open(path)`, `openFolder(path, {add})`, `saveAs(path)` | Files of the page's files. |
| `focus()`, `dispose()` | |
| `onDidChangeContent(f)` | `f()` after the text in front changed. |
| `onDidChangeTab(f)` | `f({path, name, language})` when another tab comes to the front. |
| `onDidChangeTitle(f)` | `f(title)`, such as `main.rs — project`. |
| `onRequest(type, f)` | Answers what the editor asks of the page in place of what the page does by itself; see below. |
| `crashed` | The message of an error that stopped the editor, or `null`. |

Each `on…` answers something to `dispose()` of.

Some commands need the page: **Open**, **Open Folder**, **Save As** and **Full Screen**. By themselves they ask for
files with the browser's own dialogs; `onRequest("open-files" | "open-folder" | "save-as" | "full-screen" |
"reveal" | "close", (editor, request) => …)` does something else instead.

## The page's files

The editors on a page share one set of files, which live in memory under absolute paths such as
`/project/src/main.rs`. The page puts them there; an editor shows a change at once, the way the app shows a file that
another program changed.

```js
import { create, preload, workspace } from "notebrace";

await preload();
workspace.writeFiles({ "src/main.rs": "fn main() {}\n", "Cargo.toml": "[package]\nname = \"demo\"\n" }, { at: "/demo" });
workspace.onDidChange((changes) => console.log(changes)); // [{type: "written", path: "/demo/src/main.rs"}]

const editor = await create(element, { folder: "/demo", path: "/demo/src/main.rs" });
```

| | |
|---|---|
| `writeFile(path, data, {modified})`, `writeFiles(files, {at})` | Puts files, with the folders above them. `data` is a string or bytes. |
| `readFile(path)`, `readText(path)`, `list(path)` | |
| `mkdir(path)`, `remove(path)` | `remove` takes a folder with all that is in it. |
| `onDidChange(f)` | `f([{type, path}])` with what an editor wrote (`written`), made (`folder`) or deleted (`removed`). |
| `openLocalFolder()` | Asks the user for a folder of their computer and reads it in. Answers its path. |
| `mount(handle)`, `mountFiles(files)` | The same for a `FileSystemDirectoryHandle` or for `File`s the page has. |
| `canWriteToDisk` | Whether what is saved in such a folder goes back to the disk. |
| `download(path)` | Offers a file as a download. |
| `onError(f)` | Hears what went wrong while writing to the disk. |

With the File System Access API (Chrome, Edge) what an editor saves in a folder of the computer is written back to it.
Elsewhere the folder is read, and what is saved stays in the page. Folders that the folder's top `.gitignore` names
by their name, such as `target/` or `node_modules`, and `.git`, are not read.

## Beautify without an editor

```js
import { format } from "notebrace";

const pretty = await format('{"a":1,"b":[1,2]}', "json", { indent_width: 2 });
```

`format(text, language, settings)` lays out text as Beautify does, in a worker, so the page goes on meanwhile.
`language` is a key or a file name such as `main.py`. It fails with the reason when the text cannot be read, or the
language cannot be laid out. HTML, CSS, SCSS, Less, JavaScript, TypeScript, XML, Python and JSON are laid out fully;
C, C++, C#, Java, Q# and Rust get NoteBrace's own layout of spaces and lines.

## An element

```html
<script type="module" src="https://eprojac.github.io/NoteBrace/editor/element.js"></script>

<notebrace-editor name="query.sql" style="height: 240px">
  <script type="text/plain">
    select name, count(*) from orders group by name;
  </script>
</notebrace-editor>
```

`<notebrace-editor>` (from `notebrace/element`) shows its text at once, and starts the editor when the element comes
near the screen. The text inside the `<script type="text/plain">` needs no escaping. Attributes: `name`, `language`,
`path`, `folder`, `chrome` (`editor` unless named), `theme`, `read-only`, `settings` (JSON) and `loading`: `lazy`
(the default), `eager`, or `click` for pages read on slow connections. Its `editor` is the editor once it runs, and
it sends `ready` then.

## Loading

The module is about 20 MB, 8 MB compressed, as GitHub Pages and most servers send it. `preload()` fetches and
compiles it while it downloads, once for the page; every editor and the worker of `format` share the compiled
module. Call it early, such as when the pointer nears a button that opens an editor:

```html
<link rel="modulepreload" href="/node_modules/notebrace/index.js">
<link rel="preload" href="/node_modules/notebrace/dist/notebrace_web_bg.wasm" as="fetch" crossorigin>
```

```js
preload({ onProgress: (loaded, total) => bar.update(loaded, total) });
```

`loaded` counts the bytes after the browser unpacked them. `total` is 0 when the server sends them compressed, as
GitHub Pages and most servers do: then count against the size of `dist/notebrace_web_bg.wasm`, about 20 MB.

A server should send `.wasm` files as `application/wasm`, or the module is compiled only after it has all come.
With a bundler, keep `dist/` beside `index.js`, or pass the module's address as `wasm`.

## What a browser cannot do

All of NoteBrace runs on the page's thread, except `format`. It runs no programs: no builds, no language servers, no
Git, no clang-format or rustfmt. Settings and the session last as long as the page.

## Licence

MIT or Apache-2.0, as you like. The module contains the code of others, under their licences: `dist/licences/`.
