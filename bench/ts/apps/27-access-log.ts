// ops one-liner: status codes, slow paths and percentiles of an access log | data/access.log
"use sound";
import { readFileSync } from "node:fs";

interface Hit { path: string; status: number; ms: number }
function parse(line: string): Hit | null {
  const open = line.indexOf('"'), shut = line.indexOf('"', open + 1);
  if (open < 0 || shut < 0) return null;
  const url = line.slice(open + 1, shut).split(" ")[1]!, [status, , ms] = line.slice(shut + 2).split(" ");
  const q = url.indexOf("?");
  return { path: q < 0 ? url : url.slice(0, q), status: +status!, ms: +ms! };
}
const percentile = (sorted: number[], p: number): number => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))]!;
function main(file: string): void {
  const hits = readFileSync(file, "utf8").split("\n").map(parse).filter((h): h is Hit => h !== null);
  const codes = new Map<string, number>(), paths = new Map<string, number[]>();
  for (const h of hits) {
    const c = `${Math.floor(h.status / 100)}xx`; codes.set(c, (codes.get(c) ?? 0) + 1);
    const p = paths.get(h.path); if (p) p.push(h.ms); else paths.set(h.path, [h.ms]);
  }
  console.log([...codes].sort().map(([c, n]) => `${c}=${n}`).join(" "));
  for (const [path, ms] of [...paths].sort((a, b) => b[1].length - a[1].length).slice(0, 5)) { ms.sort((a, b) => a - b); console.log(`${path} n=${ms.length} p50=${percentile(ms, 0.5)} p95=${percentile(ms, 0.95)}`); }
}
if (process.argv[2] === "--help") console.log("usage: access-log FILE"); else main(process.argv[2]!);
