// git commit-msg hook: checks messages against Conventional Commits | data/commits.txt
import { readFileSync } from "node:fs";

type Severity = "error" | "warning";
interface Problem { line: number; rule: string; severity: Severity }
const TYPES = ["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert"] as const;
type CommitType = (typeof TYPES)[number];

function lint(message: string, line: number): Problem[] {
  const found: Problem[] = [];
  const add = (rule: string, severity: Severity = "error"): void => { found.push({ line, rule, severity }); };
  const m = /^(\w+)(\(([\w\-\/]+)\))?(!)?: (.*)$/.exec(message);
  if (!m) { add("header-format"); return found; }
  const [, type, , scope, , subject] = m;
  if (!TYPES.includes(type as CommitType)) add("type-enum");
  if (scope !== undefined && scope !== scope.toLowerCase()) add("scope-case");
  if (subject.endsWith(".")) add("subject-full-stop");
  if (/^[A-Z]/.test(subject)) add("subject-case", "warning");
  if (message.length > 72) add("header-max-length");
  return found;
}

function main(file: string): void {
  const messages = readFileSync(file, "utf8").trim().split("\n");
  const problems = messages.flatMap((m, i) => lint(m, i + 1));
  for (const p of problems) console.log(`${p.line}: ${p.severity} ${p.rule}`);
  console.log(`${messages.length} commits, ${problems.length} problems`);
}
if (process.argv[2] === "--help") console.log("usage: commit-lint FILE"); else main(process.argv[2]);
