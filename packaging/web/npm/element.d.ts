// The types of element.js, which defines <notebrace-editor>.
import type { Editor } from "./index.js";

export declare class NoteBraceEditorElement extends HTMLElement {
  /** The editor once it runs, else null. */
  editor: Editor | null;
  /** Starts the editor now, whatever `loading` says. */
  start(): Promise<Editor>;
  /** The text: the editor's once it runs. */
  value: string;
}

declare global {
  interface HTMLElementTagNameMap {
    "notebrace-editor": NoteBraceEditorElement;
  }
}
