// sheet export: evaluates formulas with references and ranges | data/sheet.json
import { readFileSync } from "node:fs";

type Cell = number | string;
class Sheet {
  private readonly done = new Map<string, Cell>(); private readonly busy = new Set<string>();
  constructor(private readonly cells: Record<string, Cell>) {}
  get(at: string): Cell {
    const hit = this.done.get(at); if (hit !== undefined) return hit;
    if (this.busy.has(at)) return "#CYCLE";
    this.busy.add(at);
    const raw = this.cells[at] ?? 0, v = typeof raw === "string" && raw.startsWith("=") ? this.formula(raw.slice(1)) : raw;
    this.busy.delete(at); this.done.set(at, v); return v;
  }
  private formula(src: string): Cell {
    const toks = src.match(/[A-Z]+\d+(?::[A-Z]+\d+)?|[A-Z]+|\d+\.?\d*|[-+*\/(),<>]/g) ?? []; let i = 0;
    const range = (r: string): Cell[] => {
      const [a, b] = r.split(":").map(x => [x.charCodeAt(0), Number(x.slice(1))]), out: Cell[] = [];
      for (let c = a[0]; c <= b[0]; c++) for (let n = a[1]; n <= b[1]; n++) out.push(this.get(String.fromCharCode(c) + n));
      return out;
    };
    const FNS: Record<string, (xs: number[]) => number> = { SUM: xs => xs.reduce((a, b) => a + b, 0), AVG: xs => xs.reduce((a, b) => a + b, 0) / xs.length, MAX: xs => Math.max(...xs), MIN: xs => Math.min(...xs), IF: ([c, a, b]) => (c ? a : b), ROUND: ([x, n]) => Math.round(x * 10 ** n) / 10 ** n };
    const atom = (): number => {
      const t = toks[i++];
      if (t === "(") { const v = less(); i++; return v; }
      if (t === "-") return -atom();
      if (t in FNS) { const xs: number[] = []; i++; while (toks[i] !== ")") { if (toks[i] === ",") i++; else if (toks[i].includes(":")) xs.push(...(range(toks[i++]) as number[])); else xs.push(less()); } i++; return FNS[t](xs); }
      if (/^[A-Z]/.test(t)) { const v = this.get(t); if (typeof v === "string") throw new Error(v.startsWith("#") ? v : "#VALUE"); return v; }
      return Number(t);
    };
    const mul = (): number => { let v = atom(); while (toks[i] === "*" || toks[i] === "/") v = toks[i++] === "*" ? v * atom() : v / atom(); return v; };
    const add = (): number => { let v = mul(); while (toks[i] === "+" || toks[i] === "-") v = toks[i++] === "+" ? v + mul() : v - mul(); return v; };
    const less = (): number => { const v = add(); if (toks[i] === "<") { i++; return v < add() ? 1 : 0; } if (toks[i] === ">") { i++; return v > add() ? 1 : 0; } return v; };
    try { return less(); } catch (e) { return (e as Error).message; }
  }
}
function main(file: string): void { const cells = JSON.parse(readFileSync(file, "utf8")), s = new Sheet(cells); for (const k of Object.keys(cells)) if (String(cells[k]).startsWith("=")) console.log(`${k} ${cells[k]} -> ${s.get(k)}`); }
if (process.argv[2] === "--help") console.log("usage: spreadsheet FILE"); else main(process.argv[2]);
