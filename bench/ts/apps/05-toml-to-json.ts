// config step: a project's TOML as JSON | data/project.toml
"use sound";
import { readFileSync } from "node:fs";

type Value = string | number | boolean | Value[] | Table;
interface Table { [key: string]: Value }

class Reader {
  private pos = 0;
  constructor(private readonly text: string) {}
  private skip(): void { while (this.text[this.pos] === " " || this.text[this.pos] === "\n") this.pos++; }
  value(): Value {
    this.skip();
    const c = this.text[this.pos];
    if (c === '"') { const end = this.text.indexOf('"', this.pos + 1), s = this.text.slice(this.pos + 1, end); this.pos = end + 1; return s; }
    if (c === "[") return this.list("]", () => this.value());
    if (c === "{") {
      const t: Table = {};
      this.list("}", () => { const eq = this.text.indexOf("=", this.pos), k = this.text.slice(this.pos, eq).trim(); this.pos = eq + 1; t[k]! = this.value(); return true; });
      return t;
    }
    const m = /^[^,\]\}\n]+/.exec(this.text.slice(this.pos))![0].trim();
    this.pos += m.length;
    return m === "true" ? true : m === "false" ? false : Number(m.replace(/_/g, ""));
  }
  private list(end: string, item: () => Value): Value[] {
    const xs: Value[] = []; this.pos++;
    for (;;) {
      this.skip();
      if (this.text[this.pos] === end) { this.pos++; return xs; }
      xs.push(item()); this.skip();
      if (this.text[this.pos] === ",") this.pos++;
    }
  }
}
function descend(root: Table, path: string[]): Table {
  return path.reduce<Table>((t, k) => {
    const had = Object.hasOwn(t, k) ? (t[k]!) : undefined, next = Array.isArray(had) ? had[had.length - 1] : had;
    if (typeof next === "object" && !Array.isArray(next)) return next;
    if (next !== undefined) throw new Error(`${k} is not a table`);
    const made: Table = {}; t[k]! = made; return made;
  }, root);
}
function parse(text: string): Table {
  const root: Table = {}; let at = root;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    if (line.startsWith("[[")) {
      const path = line.slice(2, -2).split("."), last = path.pop()!, parent = descend(root, path);
      at = {}; const list = Object.hasOwn(parent, last) ? (parent[last]!) : [];
      if (!Array.isArray(list)) throw new Error(`${last} is not a list`);
      list.push(at); parent[last]! = list;
    } else if (line.startsWith("[")) at = descend(root, line.slice(1, -1).split("."));
    else { const eq = line.indexOf("="); const key = line.slice(0, eq).trim(); at[key]! = new Reader(line.slice(eq + 1)).value(); }
  }
  return root;
}
if (process.argv[2] === "--help") console.log("usage: toml-to-json FILE"); else console.log(JSON.stringify(parse(readFileSync(process.argv[2]!, "utf8")), null, 2));
