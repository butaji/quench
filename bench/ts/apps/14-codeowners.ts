// CI step: the reviewers a pull request needs | data/codeowners.json
"use sound";
import { readFileSync } from "node:fs";

interface Entry { pattern: string; owners: string[] }
const parse = (text: string): Entry[] => text.split("\n").map(l => l.replace(/#.*/, "").trim()).filter(l => l !== "").map(l => { const words = l.split(/\s+/); return { pattern: words[0]!, owners: words.slice(1) }; });
function covers(pattern: string, path: string): boolean {
  if (pattern === "*") return true;
  if (pattern.startsWith("*.")) return path.endsWith(pattern.slice(1));
  const p = pattern.startsWith("/") ? pattern.slice(1) : pattern;
  return p.endsWith("/") ? (pattern.startsWith("/") ? path.startsWith(p) : `/${path}`.includes(`/${p}`)) : path === p || path.startsWith(`${p}/`);
}
function main(file: string): void {
  const { codeowners, changed } = JSON.parse(readFileSync(file, "utf8")) as { codeowners: string; changed: string[] };
  const entries = parse(codeowners), needs = new Map<string, string[]>();
  for (const path of changed) {
    const last = entries.findLast(e => covers(e.pattern, path));
    for (const o of last?.owners ?? ["(nobody)"]) needs.set(o, [...(needs.get(o) ?? []), path]);
  }
  for (const [owner, paths] of [...needs].sort(([a], [b]) => (a < b ? -1 : 1))) console.log(`${owner}: ${paths.length} (${paths.slice(0, 2).join(", ")}${paths.length > 2 ? ", ..." : ""})`);
}
if (process.argv[2] === "--help") console.log("usage: codeowners FILE"); else main(process.argv[2]!);
