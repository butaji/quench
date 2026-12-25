// package tool: the highest published version that satisfies each range | data/semver.json
"use sound";
import { readFileSync } from "node:fs";

type Version = readonly [major: number, minor: number, patch: number];
type Test = (v: Version) => boolean;
const parse = (s: string): Version => s.split(".").map(Number) as unknown as Version;
const compare = (a: Version, b: Version): number => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];

function comparator(text: string): Test {
  const m = /^(\^|~|>=|<=|>|<|=)?(\d+)\.(\d+)\.(\d+)$/.exec(text)!;
  const low: Version = [+m[2]!, +m[3]!, +m[4]!];
  switch (m[1]!) {
    case "^": { const high: Version = low[0] ? [low[0] + 1, 0, 0] : low[1] ? [0, low[1] + 1, 0] : [0, 0, low[2] + 1]; return v => compare(v, low) >= 0 && compare(v, high) < 0; }
    case "~": return v => compare(v, low) >= 0 && compare(v, [low[0], low[1] + 1, 0]) < 0;
    case ">=": return v => compare(v, low) >= 0;
    case "<=": return v => compare(v, low) <= 0;
    case ">": return v => compare(v, low) > 0;
    case "<": return v => compare(v, low) < 0;
    default: return v => compare(v, low) === 0;
  }
}
const range = (text: string): Test => {
  const any = text.split(" || ").map(part => part.split(" ").map(comparator));
  return v => any.some(all => all.every(t => t(v)));
};
interface Input { packages: Record<string, string[]>; wants: Record<string, string> }
function main(file: string): void {
  const { packages, wants } = JSON.parse(readFileSync(file, "utf8")) as Input;
  for (const [name, want] of Object.entries(wants)) {
    const ok = range(want);
    const best = (packages[name]!).map(parse).filter(ok).sort(compare).pop();
    console.log(`${name}@${want} -> ${best ? best.join(".") : "none"}`);
  }
}
if (process.argv[2] === "--help") console.log("usage: semver-resolve FILE"); else main(process.argv[2]!);
