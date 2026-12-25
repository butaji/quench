// sheet export: evaluates formulas with references and ranges | data/sheet.json
"use sound";
import { readFileSync } from "node:fs";

type Cell = number | string;
class Sheet {
  private readonly done = new Map<string, Cell>(); private readonly busy = new Set<string>();
  constructor(private readonly cells: Record<string, Cell>) {}
  get(at: string): Cell {
    const hit = this.done.get(at); if (hit !== undefined) return hit;
    if (this.busy.has(at)) return "#CYCLE";
    this.busy.add(at);
    const raw = Object.hasOwn(this.cells, at) ? (this.cells[at]!) : 0, v = typeof raw === "string" && raw.startsWith("=") ? this.formula(raw.slice(1)) : raw;
    this.busy.delete(at); this.done.set(at, v); return v;
  }
  private formula(src: string): Cell {
    const toks = src.match(/[A-Z]+\d+(?::[A-Z]+\d+)?|[A-Z]+|\d+\.?\d*|[-+*\/(),<>]/g) ?? []; let i = 0;
    const range = (r: string): Cell[] => {
      const ends = r.split(":"), a = ends[0]!, b = ends[1]!, out: Cell[] = [];
      for (let c = a.charCodeAt(0); c <= b.charCodeAt(0); c++) for (let n = Number(a.slice(1)); n <= Number(b.slice(1)); n++) out.push(this.get(String.fromCharCode(c) + n));
      return out;
    };
    const FNS: Record<string, (xs: number[]) => number> = { SUM: xs => xs.reduce((a, b) => a + b, 0), AVG: xs => xs.reduce((a, b) => a + b, 0) / xs.length, MAX: xs => Math.max(...xs), MIN: xs => Math.min(...xs), IF: xs => xs[0]! ? xs[1]! : xs[2]!, ROUND: xs => Math.round(xs[0]! * 10 ** xs[1]!) / 10 ** xs[1]! };
    const atom = (): number => {
      const t = toks[i++]!;
      if (t === "(") { const v = less(); i++; return v; }
      if (t === "-") return -atom();
      if (Object.hasOwn(FNS, t)) { const xs: number[] = []; i++; while (toks[i] !== ")") { if (toks[i] === ",") i++; else if (toks[i]!.includes(":")) xs.push(...range(toks[i++]!).map(Number)); else xs.push(less()); } i++; return (FNS[t]!)(xs); }
      if (/^[A-Z]/.test(t)) { const v = this.get(t); if (typeof v === "string") throw new Error(v.startsWith("#") ? v : "#VALUE"); return v; }
      return Number(t);
    };
    const mul = (): number => { let v = atom(); while (toks[i] === "*" || toks[i] === "/") v = toks[i++] === "*" ? v * atom() : v / atom(); return v; };
    const add = (): number => { let v = mul(); while (toks[i] === "+" || toks[i] === "-") v = toks[i++] === "+" ? v + mul() : v - mul(); return v; };
    const less = (): number => { const v = add(); if (toks[i] === "<") { i++; return v < add() ? 1 : 0; } if (toks[i] === ">") { i++; return v > add() ? 1 : 0; } return v; };
    try { return less(); } catch (e) { return (e as Error).message; }
  }
}
function main(file: string): void { const cells = JSON.parse(readFileSync(file, "utf8")) as Record<string, Cell>, s = new Sheet(cells); for (const [k, cell] of Object.entries(cells)) if (String(cell).startsWith("=")) console.log(`${k} ${cell} -> ${s.get(k)}`); }
if (process.argv[2] === "--help") console.log("usage: spreadsheet FILE"); else main(process.argv[2]!);
