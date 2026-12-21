// NoteBrace in a web page: the editor on a canvas, the page's files it edits, and a formatter in a worker.
// See README.md here, and docs/web.md in the repository.
//
// The WebAssembly module is fetched and compiled once per page, while it downloads, and shared: by every
// editor, and by the worker that formats text for `format`, which gets the compiled module instead of
// fetching it again.

import init, * as core from "./dist/notebrace_web.js";

const WASM = new URL("./dist/notebrace_web_bg.wasm", import.meta.url);
const encoder = new TextEncoder();
const decoder = new TextDecoder();

let compiled = null; // Promise<WebAssembly.Module>
let ready = null; // Promise<void>, once the module runs on this page
let running = false;
let source = WASM;

/**
 * Starts fetching and compiling the editor, and answers when it can be used. Every later call answers the
 * same promise, so a page can call it early, such as when the pointer nears a button that opens an editor.
 * `onProgress(loaded, total)` hears the bytes as they come, unpacked; `total` is 0 when the server does not
 * say, or sends them compressed.
 */
export function preload({ wasm = WASM, onProgress } = {}) {
  if (!compiled) source = new URL(wasm, location.href);
  compiled ??= compile(source, onProgress);
  ready ??= compiled
    .then((module) => init({ module_or_path: module }))
    .then(() => {
      running = true;
    });
  return ready;
}

async function compile(url, onProgress) {
  let response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
  if (onProgress && response.body) {
    // The length is of what came over the network, which may be compressed: then it says nothing.
    const length = Number(response.headers.get("content-length")) || 0;
    const total = response.headers.has("content-encoding") ? 0 : length;
    let loaded = 0;
    const counted = new TransformStream({
      transform(chunk, stream) {
        loaded += chunk.byteLength;
        onProgress(loaded, loaded > total ? 0 : total);
        stream.enqueue(chunk);
      },
    });
    response = new Response(response.body.pipeThrough(counted), { headers: response.headers });
  }
  // Compiled while it downloads, unless the server does not say what it is.
  const wasm = (response.headers.get("content-type") ?? "").startsWith("application/wasm");
  if (wasm && WebAssembly.compileStreaming) return WebAssembly.compileStreaming(response);
  return WebAssembly.compile(await response.arrayBuffer());
}

function needsCore() {
  if (!running) throw new Error("NoteBrace is not loaded yet: await preload() or create() first");
}

/** The version of NoteBrace. */
export function version() {
  needsCore();
  return core.version();
}

/** The languages the editor knows: `[{key: "rust", name: "Rust"}, …]`. */
export function languages() {
  needsCore();
  return JSON.parse(core.languages());
}

// ---------------------------------------------------------------- the page's files

const fileListeners = new Set();
const errorListeners = new Set();
/** Folders on the disk the page was given, by the path they have in the page's files. */
const mounts = new Map();
/** Single files on the disk, saved to with Save As. */
const fileHandles = new Map();
let writing = Promise.resolve();

function bytesOf(data) {
  if (typeof data === "string") return encoder.encode(data);
  if (data instanceof Uint8Array) return data;
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  throw new TypeError("a file is a string, a Uint8Array or an ArrayBuffer");
}

function joined(...parts) {
  return ("/" + parts.join("/")).replace(/\/+/g, "/").replace(/(.)\/$/, "$1");
}

function report(error) {
  if (errorListeners.size === 0) console.warn("NoteBrace:", error);
  for (const listener of errorListeners) listener(error);
}

/**
 * The files every editor on the page sees. They live in memory, under absolute paths such as
 * `/project/src/main.rs`. An editor shows a change made here at once; what editors save comes back
 * through `onDidChange`, and goes to the disk by itself for a folder opened with `openLocalFolder`.
 */
export const workspace = {
  /** Puts a file, with the folders above it. `modified` is in milliseconds since 1970. */
  writeFile(path, data, { modified = Date.now() } = {}) {
    needsCore();
    core.fs_put(path, bytesOf(data), modified);
  },

  /** Puts many files at once: `{"/p/a.rs": "…", "/p/b.json": "…"}`, or names below `at`. */
  writeFiles(files, { at = "/" } = {}) {
    for (const [name, data] of Object.entries(files)) this.writeFile(joined(at, name), data);
  },

  mkdir(path) {
    needsCore();
    core.fs_put_folder(path);
  },

  /** Takes a file or folder away, with all in it. Editors that show one of them say it is gone. */
  remove(path) {
    needsCore();
    core.fs_forget(path);
  },

  readFile(path) {
    needsCore();
    return core.fs_read(path);
  },

  readText(path) {
    return decoder.decode(this.readFile(path));
  },

  /** What is in a folder: `[{name: "src", folder: true}, …]`. */
  list(path) {
    needsCore();
    return JSON.parse(core.fs_list(path));
  },

  /**
   * Calls `listener` with what an editor wrote, made or deleted: `[{type: "written" | "folder" |
   * "removed", path}]`. Answers something to `dispose()` of.
   */
  onDidChange(listener) {
    fileListeners.add(listener);
    return { dispose: () => fileListeners.delete(listener) };
  },

  /** Calls `listener` with what went wrong while files went to or came from the disk. */
  onError(listener) {
    errorListeners.add(listener);
    return { dispose: () => errorListeners.delete(listener) };
  },

  /** Whether `openLocalFolder` can write what is saved back to the disk in this browser. */
  get canWriteToDisk() {
    return typeof window !== "undefined" && "showDirectoryPicker" in window;
  },

  /**
   * Asks the user for a folder on their disk and reads it into the page's files, at `/` and its name.
   * Answers that path. What an editor saves there is written to the disk too. Folders that `.gitignore`
   * names by their name (such as `target/` or `node_modules`) and `.git` are left out, and so are files
   * over `largest` bytes. Without the File System Access API (Firefox, Safari) it asks for files instead,
   * and what is saved stays in the page: see `download`.
   */
  async openLocalFolder({ largest = 16 << 20, at } = {}) {
    await preload();
    if (!this.canWriteToDisk) {
      const files = await pickFiles({ folder: true });
      return files.length ? this.mountFiles(files, { at, largest }) : null;
    }
    let handle;
    try {
      handle = await window.showDirectoryPicker({ mode: "readwrite" });
    } catch (error) {
      if (error.name === "AbortError") return null;
      throw error;
    }
    return this.mount(handle, { at, largest });
  },

  /** Reads a folder the page has a handle of (`FileSystemDirectoryHandle`), as `openLocalFolder` does. */
  async mount(handle, { at, largest = 16 << 20 } = {}) {
    await preload();
    const root = at ?? joined(handle.name);
    const skip = await ignoredNames(handle);
    const found = [];
    await walk(handle, root, skip, found);
    core.fs_put_folder(root);
    // Many at a time: the browser reads them while the editor puts the last ones away.
    await inBatches(found, 16, async ([path, entry]) => {
      if (entry.kind === "directory") return core.fs_put_folder(path);
      const file = await entry.getFile();
      if (file.size > largest) return;
      core.fs_put(path, new Uint8Array(await file.arrayBuffer()), file.lastModified);
    });
    mounts.set(root, handle);
    return root;
  },

  /** Reads files the page has (`FileList` of `<input type="file" webkitdirectory>`, or `File`s). Answers their folder. */
  async mountFiles(files, { at, largest = 16 << 20 } = {}) {
    await preload();
    const list = Array.from(files);
    const top = list[0]?.webkitRelativePath?.split("/")[0] || "files";
    const root = at ?? joined(top);
    core.fs_put_folder(root);
    await inBatches(list, 16, async (file) => {
      const relative = file.webkitRelativePath ? file.webkitRelativePath.split("/").slice(1).join("/") : file.name;
      if (file.size > largest || /(^|\/)(\.git|node_modules)\//.test(relative)) return;
      core.fs_put(joined(root, relative), new Uint8Array(await file.arrayBuffer()), file.lastModified);
    });
    return root;
  },

  /** Offers a file of the page's files as a download. */
  download(path) {
    const name = path.split("/").pop() || "file";
    const url = URL.createObjectURL(new Blob([this.readFile(path)]));
    const link = Object.assign(document.createElement("a"), { href: url, download: name });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  },
};

/** Names in the top `.gitignore` that stand for a whole folder or file by its name alone. */
async function ignoredNames(handle) {
  const names = new Set([".git"]);
  try {
    const text = await (await (await handle.getFileHandle(".gitignore")).getFile()).text();
    for (let line of text.split("\n")) {
      line = line.trim().replace(/^\//, "").replace(/\/$/, "");
      if (line && !line.startsWith("#") && !line.startsWith("!") && !/[*?[\]/\\]/.test(line)) names.add(line);
    }
  } catch {
    // No .gitignore.
  }
  return names;
}

async function walk(folder, path, skip, found) {
  const below = [];
  for await (const [name, entry] of folder.entries()) {
    if (skip.has(name)) continue;
    const at = joined(path, name);
    found.push([at, entry]);
    if (entry.kind === "directory") below.push(walk(entry, at, skip, found));
  }
  await Promise.all(below);
}

async function inBatches(items, size, work) {
  let next = 0;
  const one = async () => {
    while (next < items.length) await work(items[next++]);
  };
  await Promise.all(Array.from({ length: Math.min(size, items.length) }, one));
}

function pickFiles({ folder = false, multiple = true } = {}) {
  return new Promise((resolve) => {
    const input = Object.assign(document.createElement("input"), { type: "file", multiple });
    if (folder) input.webkitdirectory = true;
    input.addEventListener("change", () => resolve(Array.from(input.files ?? [])));
    input.addEventListener("cancel", () => resolve([]));
    input.click();
  });
}

/** What the editors changed: to the listeners, and to the disk for a folder that came from it. */
function takeChanges() {
  const changes = JSON.parse(core.fs_take_changes());
  if (changes.length === 0) return;
  for (const listener of fileListeners) listener(changes);
  for (const change of changes) {
    const file = fileHandles.get(change.path);
    if (file && change.type === "written") {
      writing = writing.then(() => write(file, change.path)).catch(report);
      continue;
    }
    const mount = [...mounts.keys()].find((root) => change.path === root || change.path.startsWith(root + "/"));
    if (!mount) continue;
    const parts = change.path.slice(mount.length + 1).split("/").filter(Boolean);
    // In order, one after the other, as they were made.
    writing = writing.then(() => toDisk(mounts.get(mount), parts, change)).catch(report);
  }
}

async function toDisk(root, parts, change) {
  const name = parts.pop();
  let folder = root;
  for (const part of parts) folder = await folder.getDirectoryHandle(part, { create: true });
  if (change.type === "removed") return folder.removeEntry(name, { recursive: true });
  if (change.type === "folder") return folder.getDirectoryHandle(name, { create: true });
  return write(await folder.getFileHandle(name, { create: true }), change.path);
}

async function write(file, path) {
  const writable = await file.createWritable();
  await writable.write(core.fs_read(path));
  await writable.close();
}

// ---------------------------------------------------------------- formatting in a worker

let worker = null;
let asked = 0;
const waiting = new Map();

function formatter(module) {
  if (worker) return worker;
  const url = new URL("./worker.js", import.meta.url);
  // A worker has to come from the page's own site; one that imports the module may come from elsewhere.
  worker =
    url.origin === location.origin
      ? new Worker(url, { type: "module" })
      : new Worker(URL.createObjectURL(new Blob([`import ${JSON.stringify(url.href)};`], { type: "text/javascript" })), { type: "module" });
  worker.addEventListener("message", ({ data }) => {
    const job = waiting.get(data.id);
    waiting.delete(data.id);
    if (data.error === undefined) job?.resolve(data.text);
    else job?.reject(new Error(data.error));
  });
  worker.addEventListener("error", (event) => {
    // It is started again for the next text.
    for (const job of waiting.values()) job.reject(new Error(event.message || "the formatter stopped"));
    waiting.clear();
    worker?.terminate();
    worker = null;
  });
  try {
    worker.postMessage({ module });
  } catch {
    // A browser that cannot hand a compiled module to a worker: it fetches the file itself.
    worker.postMessage({ wasm: source.href });
  }
  return worker;
}

/**
 * Lays out `text` as Beautify does in the editor, in a worker, so the page goes on meanwhile.
 * `language` is a key such as `json`, `rust` or `typescript`, or a file name such as `main.py`.
 * `settings` are the editor's, such as `{indent_width: 2}`. Answers the text, or fails with what is wrong
 * with it.
 */
export async function format(text, language, settings = {}) {
  preload();
  const module = await compiled;
  let job;
  try {
    job = formatter(module);
  } catch {
    // A page whose rules allow no workers: here, then.
    await ready;
    return core.format(text, language, JSON.stringify(settings));
  }
  const id = ++asked;
  return new Promise((resolve, reject) => {
    waiting.set(id, { resolve, reject });
    job.postMessage({ id, text, language, settings });
  });
}

// ---------------------------------------------------------------- editors

/** What the page does by itself when an editor asks for it; `Editor.onRequest` replaces one. */
const DEFAULTS = {
  "open-files": async (editor) => {
    const files = await pickFiles();
    if (files.length === 0) return;
    const root = await workspace.mountFiles(files, { at: "/opened" });
    for (const file of files) editor.open(joined(root, file.name));
  },
  "open-folder": async (editor, { add }) => {
    const path = await workspace.openLocalFolder();
    if (path) editor.openFolder(path, { add });
  },
  "save-as": async (editor, { path, name }) => {
    const mount = path && [...mounts.keys()].find((root) => path.startsWith(root + "/"));
    if (mount) {
      // Beside the file, on the disk it came from.
      const chosen = prompt("Save as", path);
      if (chosen) editor.saveAs(chosen.startsWith("/") ? chosen : path.slice(0, path.lastIndexOf("/") + 1) + chosen);
      return;
    }
    if ("showSaveFilePicker" in window) {
      let handle;
      try {
        handle = await window.showSaveFilePicker({ suggestedName: name });
      } catch (error) {
        if (error.name === "AbortError") return;
        throw error;
      }
      const at = joined("/saved", handle.name);
      fileHandles.set(at, handle);
      editor.saveAs(at);
      return;
    }
    const at = joined("/saved", prompt("Save as", name) || "");
    if (at === "/saved") return;
    editor.saveAs(at);
    workspace.download(at);
  },
  "full-screen": (editor) => {
    if (document.fullscreenElement) document.exitFullscreen();
    else editor.element.requestFullscreen?.();
  },
};

/**
 * Starts an editor in `element`, which it fills: give the element a size. Answers the `Editor` once its
 * text is there.
 *
 * Options: `value` and `name` (a new text and its name, such as `main.rs`), or `path` (a file of the
 * page's files) and `folder` (one for the side bar); `language` (a key such as `rust`); `chrome`:
 * `"editor"` for the text alone, `"full"` for menus, side bar, tabs and status bar as in the app;
 * `readOnly`; `settings` as in NoteBrace's settings file, such as `{theme: "Clay Dark", minimap: false}`.
 */
export async function create(element, options = {}) {
  await preload(options);
  const canvas = document.createElement("canvas");
  canvas.style.cssText = "display:block;width:100%;height:100%;outline:none;touch-action:none";
  element.append(canvas);
  const editor = new Editor(element, canvas);
  const { wasm, onProgress, ...rest } = options;
  try {
    await editor._start(rest);
  } catch (error) {
    canvas.remove();
    throw error;
  }
  return editor;
}

export class Editor {
  #core = new core.WebEditor();
  #listeners = { change: new Set(), tab: new Set(), title: new Set() };
  #requests = new Map();
  #disposed = false;

  constructor(element, canvas) {
    /** The element the editor is in. */
    this.element = element;
    /** The canvas it draws on. */
    this.canvas = canvas;
  }

  async _start(options) {
    await this.#core.start(this.canvas, JSON.stringify(options), (json) => this.#heard(JSON.parse(json)));
  }

  #heard(events) {
    for (const event of events) {
      switch (event.type) {
        case "change":
          this.#listeners.change.forEach((listener) => listener());
          break;
        case "tab":
          this.#listeners.tab.forEach((listener) => listener(event));
          break;
        case "title":
          this.#listeners.title.forEach((listener) => listener(event.title));
          break;
        case "files":
          takeChanges();
          break;
        default: {
          const handler = this.#requests.get(event.type) ?? DEFAULTS[event.type];
          Promise.resolve(handler?.(this, event)).catch(report);
        }
      }
    }
  }

  /** The text in front. */
  getValue() {
    return this.#core.value();
  }

  /** Replaces the text in front, as one step that Undo takes back. */
  setValue(text) {
    this.#core.set_value(text);
  }

  /** The key of the language of the text in front, such as `rust`. */
  getLanguage() {
    return this.#core.language();
  }

  setLanguage(language) {
    this.run("view.language", { language });
  }

  /** Runs one of NoteBrace's commands, as a key or a menu does: `run("text.beautify")`. Answers its result. */
  run(command, params = {}) {
    return JSON.parse(this.#core.run(command, JSON.stringify(params)));
  }

  /** Lays out the selection, or else the whole text: Beautify. */
  format() {
    this.run("text.beautify");
  }

  /** Changes settings of this editor, such as `{settings: {minimap: false, text_size: 15}}`. */
  updateOptions({ settings = {} } = {}) {
    this.#core.set_settings(JSON.stringify(settings));
  }

  /** Opens a file of the page's files in a tab. */
  open(path) {
    this.#core.open(path);
  }

  /** Shows a folder of the page's files in the side bar; with `add`, beside the others. */
  openFolder(path, { add = false } = {}) {
    this.#core.open_folder(path, add);
  }

  /** Saves the text in front as a file of the page's files. */
  saveAs(path) {
    this.#core.save_as(path);
  }

  focus() {
    this.canvas.focus();
    this.#core.focus();
  }

  /** Nothing to do: the canvas follows the size of its element by itself. Here for pages made for Monaco. */
  layout() {}

  /** Calls `listener` after the text in front changed. */
  onDidChangeContent(listener) {
    return this.#on("change", listener);
  }

  /** Calls `listener` with `{path, name, language}` when another tab comes to the front. */
  onDidChangeTab(listener) {
    return this.#on("tab", listener);
  }

  /** Calls `listener` with the title the window of the app would have, such as `main.rs — project`. */
  onDidChangeTitle(listener) {
    return this.#on("title", listener);
  }

  /**
   * Answers what the editor asks of the page in place of what the page does by itself: `open-files`,
   * `open-folder` (`{add}`), `save-as` (`{path, name}`), `full-screen`, `reveal` (`{path}`) or `close`.
   */
  onRequest(type, handler) {
    this.#requests.set(type, handler);
    return { dispose: () => this.#requests.get(type) === handler && this.#requests.delete(type) };
  }

  #on(kind, listener) {
    this.#listeners[kind].add(listener);
    return { dispose: () => this.#listeners[kind].delete(listener) };
  }

  /** The message of an error in the editor that stopped it, if one did. */
  get crashed() {
    return this.#core.crashed() ?? null;
  }

  /** Stops the editor and takes its canvas away. */
  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#core.destroy();
    this.#core.free();
    this.canvas.remove();
  }
}
