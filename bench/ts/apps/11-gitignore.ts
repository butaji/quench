// pre-commit: which changed files a .gitignore covers | data/ignore.json
"use sound";
import { readFileSync } from "node:fs";

interface Rule { test: RegExp; keep: boolean; source: string }
function toRule(line: string): Rule {
  const keep = line.startsWith("!"); let p = keep ? line.slice(1) : line;
  const dir = p.endsWith("/"); if (dir) p = p.slice(0, -1);
  const rooted = p.startsWith("/") || p.includes("/"); if (p.startsWith("/")) p = p.slice(1);
  const body = p.replace(/[.+^${}()|[\]\\]|\*\*\/|\*\*|\*|\?/g, t => t === "**/" ? "(?:.*/)?" : t === "**" ? ".*" : t === "*" ? "[^/]*" : t === "?" ? "[^/]" : `\\${t}`);
  return { test: new RegExp(`${rooted ? "^" : "(?:^|/)"}${body}${dir ? "/" : "(?:/|$)"}`), keep, source: line };
}
function main(file: string): void {
  const { rules, files } = JSON.parse(readFileSync(file, "utf8")) as { rules: string[]; files: string[] };
  const compiled = rules.filter(r => r && !r.startsWith("#")).map(toRule);
  let ignored = 0;
  for (const f of files) {
    let by: Rule | undefined;
    for (const r of compiled) if (r.test.test(f)) by = r;
    if (by && !by.keep) { ignored++; console.log(`${f}  (${by.source})`); }
  }
  console.log(`${ignored} of ${files.length} ignored`);
}
if (process.argv[2] === "--help") console.log("usage: gitignore FILE"); else main(process.argv[2]!);
