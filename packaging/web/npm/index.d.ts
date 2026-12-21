// The types of index.js. See README.md.

export interface Disposable {
  dispose(): void;
}

export interface LoadOptions {
  /** Where notebrace_web_bg.wasm is, when it is not beside index.js in dist/. */
  wasm?: string | URL;
  /**
   * Hears the bytes of the module as they come, on the first call. `loaded` counts them unpacked; `total` is 0
   * when the server does not say, or sends them compressed, as most do (about 20 MB unpacked, 8 MB sent).
   */
  onProgress?: (loaded: number, total: number) => void;
}

export interface EditorOptions extends LoadOptions {
  /** The text of a new tab, when no `path` is given. */
  value?: string;
  /** Its name, such as `main.rs`, which also tells its language. */
  name?: string;
  /** The language by key, such as `rust`; see `languages()`. */
  language?: string;
  /** A file of the page's files to open, such as `/project/src/main.rs`. */
  path?: string;
  /** A folder of the page's files to show in the side bar. */
  folder?: string;
  /** `"full"` (the default): menus, side bar, tabs and status bar as in the app. `"editor"`: the text alone. */
  chrome?: "full" | "editor";
  /** The text cannot be changed. */
  readOnly?: boolean;
  /** Settings as in NoteBrace's settings file, such as `{theme: "Clay Dark", minimap: false, indent_width: 2}`. */
  settings?: Record<string, unknown>;
}

export interface FileChange {
  type: "written" | "folder" | "removed";
  path: string;
}

export interface Tab {
  path: string | null;
  name: string | null;
  language: string | null;
}

export type Request =
  | { type: "open-files" }
  | { type: "open-folder"; add: boolean }
  | { type: "save-as"; path: string | null; name: string }
  | { type: "full-screen" }
  | { type: "reveal"; path: string }
  | { type: "close" };

export function preload(options?: LoadOptions): Promise<void>;
export function create(element: HTMLElement, options?: EditorOptions): Promise<Editor>;
export function format(text: string, language: string, settings?: Record<string, unknown>): Promise<string>;
export function version(): string;
export function languages(): { key: string; name: string }[];

export declare const workspace: {
  writeFile(path: string, data: string | Uint8Array | ArrayBuffer, options?: { modified?: number }): void;
  writeFiles(files: Record<string, string | Uint8Array | ArrayBuffer>, options?: { at?: string }): void;
  mkdir(path: string): void;
  remove(path: string): void;
  readFile(path: string): Uint8Array;
  readText(path: string): string;
  list(path: string): { name: string; folder: boolean }[];
  onDidChange(listener: (changes: FileChange[]) => void): Disposable;
  onError(listener: (error: unknown) => void): Disposable;
  readonly canWriteToDisk: boolean;
  openLocalFolder(options?: { largest?: number; at?: string }): Promise<string | null>;
  mount(handle: FileSystemDirectoryHandle, options?: { largest?: number; at?: string }): Promise<string>;
  mountFiles(files: FileList | File[], options?: { largest?: number; at?: string }): Promise<string>;
  download(path: string): void;
};

export declare class Editor {
  readonly element: HTMLElement;
  readonly canvas: HTMLCanvasElement;
  getValue(): string;
  setValue(text: string): void;
  getLanguage(): string;
  setLanguage(language: string): void;
  run(command: string, params?: Record<string, unknown>): unknown;
  format(): void;
  updateOptions(options: { settings?: Record<string, unknown> }): void;
  open(path: string): void;
  openFolder(path: string, options?: { add?: boolean }): void;
  saveAs(path: string): void;
  focus(): void;
  layout(): void;
  onDidChangeContent(listener: () => void): Disposable;
  onDidChangeTab(listener: (tab: Tab) => void): Disposable;
  onDidChangeTitle(listener: (title: string) => void): Disposable;
  onRequest<T extends Request["type"]>(type: T, handler: (editor: Editor, request: Extract<Request, { type: T }>) => unknown): Disposable;
  readonly crashed: string | null;
  dispose(): void;
}
