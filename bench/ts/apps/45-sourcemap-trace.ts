// error tracker: maps minified stack frames back to sources | data/bundle.map.json
"use sound";
import { readFileSync } from "node:fs";

interface SourceMap { sources: string[]; names: string[]; mappings: string }
interface Segment { col: number; source: number; line: number; column: number; name: number }
const DIGITS = new Map([..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"].map((c, i) => [c, i] as const));
function vlq(s: string): number[] {
  const out: number[] = []; let value = 0, shift = 0;
  for (const c of s) { const d = DIGITS.get(c)!; value |= (d & 31) << shift; if (d & 32) shift += 5; else { out.push(value & 1 ? -(value >> 1) : value >> 1); value = shift = 0; } }
  return out;
}
function decode(map: SourceMap): Segment[][] {
  let source = 0, line = 0, column = 0, name = 0;
  return map.mappings.split(";").map(l => { let col = 0; return l === "" ? [] : l.split(",").map(s => { const [c, a = 0, b = 0, d = 0, n] = vlq(s); col += c; source += a; line += b; column += d; if (n !== undefined) name += n; return { col, source, line, column, name: n === undefined ? -1 : name }; }); });
}
function find(segs: Segment[], col: number): Segment | undefined { let lo = 0, hi = segs.length; while (lo < hi) { const mid = (lo + hi) >> 1; if (segs[mid].col <= col) lo = mid + 1; else hi = mid; } return segs[lo - 1]; }
function main(file: string): void {
  const { map, frames } = JSON.parse(readFileSync(file, "utf8")) as { map: SourceMap; frames: [number, number][] }, lines = decode(map);
  for (const [l, c] of frames) { const s = find(lines[l - 1] ?? [], c); console.log(s ? `at ${s.name < 0 ? "<anonymous>" : map.names[s.name]} (${map.sources[s.source]}:${s.line + 1}:${s.column})` : `at unknown (${l}:${c})`); }
}
if (process.argv[2] === "--help") console.log("usage: sourcemap-trace FILE"); else main(process.argv[2]!);
