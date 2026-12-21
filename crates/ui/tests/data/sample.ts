import { readFile } from "node:fs/promises";

/** One entry of the list. */
export interface Entry {
  id: number;
  title: string;
  tags?: string[];
}

const LIMIT = 50;

export class Catalogue {
  private entries = new Map<number, Entry>();

  constructor(private readonly path: string) {}

  async load(): Promise<void> {
    const text = await readFile(this.path, "utf8");
    for (const line of text.split("\n")) {
      if (line.trim() === "") continue;
      const entry = JSON.parse(line) as Entry;
      this.entries.set(entry.id, entry);
    }
  }

  find(query: string): Entry[] {
    const wanted = query.toLowerCase();
    return [...this.entries.values()]
      .filter((e) => e.title.toLowerCase().includes(wanted))
      .slice(0, LIMIT);
  }
}

// Show what was found, with `${count}` in a template.
export function report(found: Entry[]): string {
  const count = found.length;
  return `Found ${count} ${count === 1 ? "entry" : "entries"}`;
}
