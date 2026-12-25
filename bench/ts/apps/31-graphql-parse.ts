// persisted queries: parses GraphQL, prints it minified and measures depth | data/query.graphql
"use sound";
import { readFileSync } from "node:fs";

interface Field { alias?: string; name: string; args: string; fields: Field[]; on?: string }
class Parser {
  private readonly toks: string[]; private i = 0;
  constructor(src: string) { this.toks = src.replace(/#.*/g, "").match(/\.\.\.|"[^"]*"|[\w$@]+|[{}()\[\]:!=]/g) ?? []; }
  private take(want?: string): string { const t = this.toks[this.i++]!; if (want && t !== want) throw new Error(`expected ${want}, got ${t}`); return t; }
  private peek(): string { return this.toks[this.i] ?? ""; }
  private args(): string {
    if (this.peek() !== "(") return "";
    let out = "", depth = 0, last = "";
    do { const t = this.take(); if (t === "(") depth++; if (t === ")") depth--; if (/^[\w$"]/.test(t) && /[\w"\]\}]$/.test(last)) out += ","; out += t; last = t; } while (depth);
    return out;
  }
  private set(): Field[] {
    const out: Field[] = []; this.take("{");
    while (this.peek() !== "}") {
      if (this.peek() === "...") { this.take(); if (this.peek() === "on") { this.take(); const on = this.take(); out.push({ name: "", on, args: "", fields: this.set() }); } else out.push({ name: `...${this.take()}`, args: "", fields: [] }); continue; }
      let name = this.take(), alias: string | undefined;
      if (this.peek() === ":") { this.take(); alias = name; name = this.take(); }
      const args = this.args(); out.push({ alias, name, args, fields: this.peek() === "{" ? this.set() : [] });
    }
    this.take("}"); return out;
  }
  document(): { head: string; fields: Field[] }[] {
    const out: { head: string; fields: Field[] }[] = [];
    while (this.i < this.toks.length) { let head = ""; while (this.peek() !== "{") { if (this.peek() === "(") head += this.args(); else head += (head ? " " : "") + this.take(); } out.push({ head, fields: this.set() }); }
    return out;
  }
}
const show = (fs: Field[]): string => fs.length ? `{${fs.map(f => (f.on ? `...on ${f.on}` : `${f.alias ? `${f.alias}:` : ""}${f.name}${f.args}`) + show(f.fields)).join(" ")}}` : "";
const depth = (fs: Field[]): number => fs.reduce((d, f) => Math.max(d, (f.on ? 0 : 1) + depth(f.fields)), 0);
const count = (fs: Field[]): number => fs.reduce((n, f) => n + 1 + count(f.fields), 0);
if (process.argv[2] === "--help") console.log("usage: graphql-parse FILE"); else for (const d of new Parser(readFileSync(process.argv[2]!, "utf8")).document()) console.log(`${d.head}${show(d.fields)}\n  depth ${depth(d.fields)}, fields ${count(d.fields)}`);
