# NoteBrace in web pages

The editor compiles to WebAssembly for `wasm32-unknown-unknown`, and runs in a browser on a `<canvas>`, from the
same crates as the app. It is the live demo on the first page of the [manual](https://eprojac.github.io/NoteBrace/),
and an npm package, `notebrace`, that pages use to show it, as they would show other code editors. What pages call
is in the package's [README](../packaging/web/npm/README.md); this file says how it is made.

## The parts

| Where | What |
|---|---|
| `apps/notebrace-web` | The host around `notebrace_ui::Ui` in a page, as `apps/notebrace` is on a desktop: `WebEditor`, which eframe runs on a canvas, and the functions of the page's files and of `format`, through `wasm-bindgen`. |
| `crates/memory` | The files of a page: a tree in memory, behind one lock, shared by all editors of the page. |
| `packaging/web/build.sh` | Builds the module and its JavaScript into `packaging/web/npm/dist`, with the licence texts. |
| `packaging/web/npm` | The package: `index.js` (`create`, `workspace`, `format`, `preload`), `element.js` (`<notebrace-editor>`), `worker.js`, and their types. |
| `site/assets/demo.js`, `site/demo` | The demo on the manual's first page, and the example it opens. `site/make.py --editor packaging/web/npm` puts the package into the site as `editor/`. |

## What a browser does not have

`wasm32-unknown-unknown` has a standard library whose file system, clock, threads and processes answer
"unsupported", or panic. The crates are written for both, by `cfg(target_family = "wasm")` at the few places
that touch them; the code for desktops stays as it is, and so do its tests.

- **Files.** `notebrace_files` reads, writes, stamps and lists through `notebrace_memory` in a page (`load.rs`,
  `save.rs`, `stamp.rs`, `fs.rs`), and so do the walk of the project and Find in Files in `notebrace_search`. Code
  elsewhere that only asks whether a file is there, or lists a folder, uses `notebrace_files::fs`, which is the
  standard library on a desktop. The settings, the session and everything else of the editor's own live in the
  page's files too, under `/notebrace`; they last as long as the page.
- **Watching files.** There is no thread to watch with. `Memory` keeps a list of what the page changed
  (`put`, `put_folder`, `forget`), and `Watcher::poll` reads what is new in it: the session takes it as it takes a
  change on a disk. What an editor changes goes the other way, as `take_changes`, which the package hands to the
  page and, for a folder of the computer, to the disk.
- **Clock.** `web-time` stands in for `std::time::Instant` and `SystemTime`; on a desktop it is the standard
  library's. Times of files stay `std::time::SystemTime`.
- **Threads.** A page has one. Work that a desktop does in the background runs at once
  (`notebrace_engine::jobs::background`, the index of files, Find in Files, the byte view, pictures), and its
  result is picked up as it would be from a thread. The formatters, which a desktop gives a thread with a stack of
  512 MB, run on the page's stack: 32 MB, set in `.cargo/config.toml`, and code nested deeper than 200 levels is
  refused there. The browser has its own limit as well: `STACK_GUARD` runs the formatter so that running out of it
  ends only that formatting, with the message that the text is nested too deeply.
- **Programs.** None run: no builds, language servers, Git, clang-format or rustfmt. `notebrace_kinds`, the
  servers and Git say so where they would start one. C, C++, C#, Java, Q# and Rust get NoteBrace's own layout of
  spaces and lines.
- **Fonts of the system.** The fonts that come with NoteBrace only.

## Loading, threads and workers

The package follows what [modern-monaco](https://github.com/esm-dev/modern-monaco) does to load Monaco faster and
keep the page free, where it fits an editor that is one WebAssembly module:

| modern-monaco | Here |
|---|---|
| Loads the editor's parts in parallel, by dynamic `import()`. | One module, about 20 MB and 8 MB compressed. `preload()` compiles it with `WebAssembly.compileStreaming` while it downloads, once per page, and every editor and the worker share the compiled `WebAssembly.Module`. Pages can preload it with `<link rel="preload">`. |
| `<monaco-editor>` shows the code at once and starts Monaco later. | `<notebrace-editor>` shows its text at once, starts when it comes within 300 px of the screen (`loading="lazy"`), at once, or on a click; the editor fades in over the text. The demo does the same with a picture, and waits for a click where the browser asks to save data. |
| Language services in Web Workers. | `format()` runs in a module worker that gets the compiled module instead of fetching it again, so laying out a long text does not stop the page. A worker that fails is started anew; a page whose rules forbid workers formats on its own thread. |
| A file system for the workspace in the page. | The page's files, in Rust (`notebrace_memory`), shared by the editors; a folder of the computer is read with the File System Access API, in parallel, 16 files at a time, and written back in order. |

What was looked at and left:

- **Threads for WebAssembly.** They need a build of the standard library with atomics (Rust nightly) and pages sent
  with `Cross-Origin-Opener-Policy` and `Cross-Origin-Embedder-Policy`, which GitHub Pages cannot send, and which
  would keep other sites' pages from using the package as it is. Without them the editor runs on the page's
  thread.
- **Find in Files and the index in a worker.** A worker has a module of its own, with its own memory: it would need
  a copy of every file, kept in step, and the search in `notebrace_search` hands its results through closures
  (`Marks`, `Older`) that cannot cross to a worker. In a page they take a fifth of a second for the 543 files (8 MB)
  of NoteBrace's own `crates/`, measured in Chrome on an M-series Mac; larger projects stop the page for longer.
- **Beautify inside the editor in the worker.** The editor lays out text by the command `text.beautify`, which keeps
  carets and undo in one step; handing it to the worker would need the command to wait for an answer. `format()`
  is the way for long texts, and code nested deeper than the stack is refused as said above.
- **Splitting the module**, such as the formatters into one of their own, loaded when Beautify is first used.
  The engine calls them directly; it would be a change of its own.

## Building

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.129 --locked   # the version in Cargo.lock
packaging/web/build.sh                                      # into packaging/web/npm/dist
python3 site/make.py site/out --editor packaging/web/npm    # the manual with the demo, in site/out
```

`build.sh` uses the profile `web` of `Cargo.toml` (small before fast), takes the names of functions out
(`KEEP_NAMES=1` keeps them, for crash reports in the console, 7 MB more), and gives `package.json` the version of
`Cargo.toml` when that changed. `PROFILE=release` builds faster and larger. Serve the folder with any web server; the
module has to come as `application/wasm` to be compiled while it downloads.

The Manual workflow builds it for every change of the code and puts the manual with the demo on GitHub Pages. CI
runs Clippy for the web build and checks the JavaScript.

## Testing

The code for desktops has its tests as before, and `crates/memory` has its own. What only a page compiles is
checked by Clippy for `wasm32-unknown-unknown`, and in a browser: `create`, typing and saving, Beautify and
`format`, Find in Files, the list of files, a change by the page reaching an open editor, and writing back to a
folder (through the browser's private file system, which needs no dialog).

## Publishing

The package is not on npm yet. With an npm account that may publish `notebrace`:

```sh
packaging/web/build.sh
cd packaging/web/npm && npm publish
```

Until then pages can load it from the manual's site, as the README says.
