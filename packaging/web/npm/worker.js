// The worker of `format` in index.js: NoteBrace's formatters, off the page's thread. It gets the module that
// the page compiled already, or else the address to fetch it from.

import init, { format } from "./dist/notebrace_web.js";

let start;
const ready = new Promise((resolve) => (start = resolve));

self.addEventListener("message", async ({ data }) => {
  if (data.module || data.wasm) {
    start(init({ module_or_path: data.module ?? data.wasm }));
    return;
  }
  const { id, text, language, settings } = data;
  try {
    await ready;
    self.postMessage({ id, text: format(text, language, JSON.stringify(settings ?? {})) });
  } catch (error) {
    self.postMessage({ id, error: String(error?.message ?? error) });
  }
});
