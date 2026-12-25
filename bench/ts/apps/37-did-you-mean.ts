// CLI helper: suggestions for mistyped commands | data/typos.json
"use sound";
import { readFileSync } from "node:fs";

function distance(a: string, b: string): number {
  let two: number[] = [], one = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1; let v = Math.min(one[j]! + 1, row[j - 1]! + 1, one[j - 1]! + cost);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) v = Math.min(v, two[j - 2]! + 1);
      row.push(v);
    }
    two = one; one = row;
  }
  return one[b.length]!;
}
function main(file: string): void {
  const { commands, typed } = JSON.parse(readFileSync(file, "utf8")) as { commands: string[]; typed: string[] };
  for (const t of typed) { const near = commands.map(c => [c, distance(t, c)] as const).filter(([, d]) => d <= Math.max(1, Math.floor(t.length / 3))).sort((a, b) => a[1] - b[1]); console.log(`${t}: ${near.length ? `did you mean ${near.slice(0, 2).map(([c]) => c).join(" or ")}?` : "unknown command"}`); }
}
if (process.argv[2] === "--help") console.log("usage: did-you-mean FILE"); else main(process.argv[2]!);
