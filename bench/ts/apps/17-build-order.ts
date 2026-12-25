// monorepo task runner: packages in build waves, and cycles | data/workspace.json
"use sound";
import { readFileSync } from "node:fs";

type Graph = ReadonlyMap<string, readonly string[]>;
function waves(g: Graph): { waves: string[][]; stuck: string[] } {
  const left = new Map([...g].map(([k, ds]) => [k, ds.length] as const)), users = new Map<string, string[]>();
  for (const [k, ds] of g) for (const d of ds) (users.get(d) ?? users.set(d, []).get(d)!).push(k);
  const out: string[][] = [];
  let ready = [...left].filter(([, n]) => n === 0).map(([k]) => k);
  while (ready.length) {
    out.push(ready.sort());
    const next: string[] = [];
    for (const k of ready) { left.delete(k); for (const u of users.get(k) ?? []) { const n = left.get(u)! - 1; left.set(u, n); if (n === 0) next.push(u); } }
    ready = next;
  }
  return { waves: out, stuck: [...left.keys()].sort() };
}
function affected(g: Graph, changed: string[]): string[] {
  const seen = new Set(changed);
  for (let grew = true; grew;) { grew = false; for (const [k, ds] of g) if (!seen.has(k) && ds.some(d => seen.has(d))) { seen.add(k); grew = true; } }
  return [...seen].sort();
}
function main(file: string): void {
  const { packages, changed } = JSON.parse(readFileSync(file, "utf8")) as { packages: Record<string, string[]>; changed: string[] };
  const g: Graph = new Map(Object.entries(packages)), r = waves(g);
  r.waves.forEach((w, i) => console.log(`wave ${i + 1}: ${w.join(" ")}`));
  if (r.stuck.length) console.log(`cycle among: ${r.stuck.join(" ")}`);
  console.log(`affected: ${affected(g, changed).join(" ")}`);
}
if (process.argv[2] === "--help") console.log("usage: build-order FILE"); else main(process.argv[2]!);
