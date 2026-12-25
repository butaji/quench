// release step: groups commits into a Markdown changelog and picks the next version | data/commits.txt
"use sound";
import { readFileSync } from "node:fs";

interface Commit { type: string; scope?: string; breaking: boolean; subject: string }
const TITLES: Record<string, string> = { feat: "Features", fix: "Bug Fixes", perf: "Performance" };

function parse(line: string): Commit | null {
  const m = line.match(/^(\w+)(?:\(([^)]+)\))?(!?): (.+)$/);
  return m && { type: m[1]!, scope: m[2], breaking: m[3] === "!", subject: m[4]! };
}
function bump([major, minor, patch]: [number, number, number], commits: Commit[]): string {
  if (commits.some(c => c.breaking)) return `${major + 1}.0.0`;
  return commits.some(c => c.type === "feat") ? `${major}.${minor + 1}.0` : `${major}.${minor}.${patch + 1}`;
}
function main(file: string): void {
  const commits = readFileSync(file, "utf8").split("\n").map(parse).filter((c): c is Commit => c !== null);
  const out: string[] = [`## ${bump([2, 4, 1], commits)}`];
  const breaking = commits.filter(c => c.breaking);
  if (breaking.length) out.push("", "### BREAKING CHANGES", ...breaking.map(c => `* ${c.subject}`));
  for (const [type, title] of Object.entries(TITLES)) {
    const own = commits.filter(c => c.type === type);
    if (own.length) out.push("", `### ${title}`, ...own.map(c => `* ${c.scope ? `**${c.scope}:** ` : ""}${c.subject}`));
  }
  console.log(out.join("\n"));
}
if (process.argv[2] === "--help") console.log("usage: changelog FILE"); else main(process.argv[2]!);
