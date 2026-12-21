// <notebrace-editor>: an editor in the HTML of a page, started when it comes near the screen.
//
//   <script type="module" src="https://…/notebrace/element.js"></script>
//   <notebrace-editor name="main.rs" style="height: 320px">
//     <script type="text/plain">fn main() { println!("hello"); }</script>
//   </notebrace-editor>
//
// Until then, and while the editor loads, the text shows as it is. The text is the content of a
// `<script type="text/plain">` inside, which needs no escaping, or else the element's own text.
//
// Attributes: `name`, `language`, `path`, `folder`, `chrome` ("editor" unless named), `theme`,
// `read-only`, `settings` (JSON), and `loading`: "lazy" (near the screen, the default), "eager" (at
// once) or "click" (when it is clicked, for pages read on slow connections).

import { create, preload } from "./index.js";

const STYLE = `
:host { display: block; position: relative; height: 300px; overflow: hidden; contain: strict; }
pre { margin: 0; padding: 4px 8px 4px 56px; height: 100%; box-sizing: border-box; overflow: auto;
  font: 13px/1.5 ui-monospace, "JetBrains Mono", SFMono-Regular, Menlo, Consolas, monospace; white-space: pre; tab-size: 4; }
.editor { position: absolute; inset: 0; opacity: 0; transition: opacity .2s; }
.editor.shown { opacity: 1; }
button { position: absolute; inset: auto 12px 12px auto; font: inherit; padding: 6px 12px; cursor: pointer; }
.failed { position: absolute; inset: auto 12px 12px 12px; color: #c0392b; font: 13px system-ui, sans-serif; }
`;

export class NoteBraceEditorElement extends HTMLElement {
  /** The `Editor` once it runs, else null. */
  editor = null;
  #shadow = this.attachShadow({ mode: "open" });
  #text = "";
  #observer = null;
  #starting = null;

  connectedCallback() {
    if (this.editor || this.#starting || this.#shadow.firstChild) return;
    const raw = this.querySelector('script[type="text/plain"]');
    this.#text = dedent(raw ? raw.textContent : this.textContent);
    const style = document.createElement("style");
    style.textContent = STYLE;
    const placeholder = document.createElement("pre");
    placeholder.textContent = this.#text;
    this.#shadow.append(style, placeholder);
    const loading = this.getAttribute("loading") ?? "lazy";
    if (loading === "eager") {
      this.start();
    } else if (loading === "click") {
      const button = document.createElement("button");
      button.textContent = "Edit";
      button.addEventListener("click", () => {
        button.remove();
        this.start();
      });
      this.#shadow.append(button);
    } else {
      this.#observer = new IntersectionObserver((seen) => seen.some((s) => s.isIntersecting) && this.start(), { rootMargin: "300px" });
      this.#observer.observe(this);
    }
  }

  disconnectedCallback() {
    this.#observer?.disconnect();
    this.#observer = null;
  }

  /** Starts the editor now. Answers it. */
  start() {
    this.#observer?.disconnect();
    this.#observer = null;
    this.#starting ??= this.#start();
    return this.#starting;
  }

  async #start() {
    const box = document.createElement("div");
    box.className = "editor";
    this.#shadow.append(box);
    const settings = { ...JSON.parse(this.getAttribute("settings") || "{}") };
    if (this.hasAttribute("theme")) settings.theme = this.getAttribute("theme");
    const options = {
      chrome: this.getAttribute("chrome") ?? "editor",
      readOnly: this.hasAttribute("read-only"),
      settings,
    };
    for (const name of ["name", "language", "path", "folder"]) if (this.hasAttribute(name)) options[name] = this.getAttribute(name);
    if (!options.path) options.value = this.#text;
    try {
      await preload();
      this.editor = await create(box, options);
    } catch (error) {
      const failed = document.createElement("p");
      failed.className = "failed";
      failed.textContent = `The editor could not start: ${error.message ?? error}`;
      this.#shadow.append(failed);
      throw error;
    }
    // The text was there all along; now it can be changed.
    requestAnimationFrame(() => {
      box.classList.add("shown");
      box.addEventListener("transitionend", () => this.#shadow.querySelector("pre")?.remove(), { once: true });
    });
    this.dispatchEvent(new CustomEvent("ready", { detail: this.editor }));
    return this.editor;
  }

  /** The text: the editor's once it runs. */
  get value() {
    return this.editor ? this.editor.getValue() : this.#text;
  }

  set value(text) {
    if (this.editor) this.editor.setValue(text);
    else {
      this.#text = text;
      const placeholder = this.#shadow.querySelector("pre");
      if (placeholder) placeholder.textContent = text;
    }
  }
}

/** Takes away the indentation that all lines have, and the empty first and last lines. */
function dedent(text) {
  const lines = text.replace(/^\s*\n/, "").replace(/\n\s*$/, "").split("\n");
  const indent = Math.min(...lines.filter((line) => line.trim()).map((line) => line.match(/^[ \t]*/)[0].length));
  return lines.map((line) => line.slice(Number.isFinite(indent) ? indent : 0)).join("\n") + "\n";
}

if (!customElements.get("notebrace-editor")) customElements.define("notebrace-editor", NoteBraceEditorElement);
