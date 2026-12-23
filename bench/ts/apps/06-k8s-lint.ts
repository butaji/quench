// CI step: reads a Kubernetes manifest (YAML) and checks policy | data/deploy.yaml
import { readFileSync } from "node:fs";

type Node = string | number | boolean | null | Node[] | { [k: string]: Node };
type Line = { indent: number; text: string };

function scalar(s: string): Node {
  if (s === "" || s === "null" || s === "~") return null;
  if (s === "true" || s === "false") return s === "true";
  if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s);
  return /^["'].*["']$/.test(s) ? s.slice(1, -1) : s;
}
function block(lines: Line[], at: { i: number }, indent: number): Node {
  if (lines[at.i].text.startsWith("- ")) {
    const xs: Node[] = [];
    while (at.i < lines.length && lines[at.i].indent === indent && lines[at.i].text.startsWith("- ")) {
      const rest = lines[at.i].text.slice(2);
      if (/^[\w.\/-]+:(\s|$)/.test(rest)) { lines[at.i] = { indent: indent + 2, text: rest }; xs.push(block(lines, at, indent + 2)); }
      else { xs.push(scalar(rest)); at.i++; }
    }
    return xs;
  }
  const o: { [k: string]: Node } = {};
  while (at.i < lines.length && lines[at.i].indent === indent && !lines[at.i].text.startsWith("- ")) {
    const { text } = lines[at.i++], colon = text.indexOf(":"), rest = text.slice(colon + 1).trim();
    const next = lines[at.i];
    o[text.slice(0, colon)] = rest === "" && next && (next.indent > indent || (next.indent === indent && next.text.startsWith("- "))) ? block(lines, at, next.indent) : scalar(rest);
  }
  return o;
}
const parse = (doc: string): any => {
  const lines = doc.split("\n").filter(l => l.trim() && !l.trim().startsWith("#")).map(l => ({ indent: l.length - l.trimStart().length, text: l.trim() }));
  return lines.length ? block(lines, { i: 0 }, 0) : null;
};
function* check(doc: any): Generator<string> {
  if (doc.kind !== "Deployment") return;
  const spec = doc.spec.template.spec;
  if (doc.spec.replicas < 2) yield "needs at least 2 replicas";
  for (const c of spec.containers) {
    if (!/:(?!latest$)[\w.-]+$/.test(c.image)) yield `${c.name}: image is not pinned`;
    if (!c.resources?.limits) yield `${c.name}: no resource limits`;
    if (!c.readinessProbe) yield `${c.name}: no readiness probe`;
    if (c.securityContext?.privileged) yield `${c.name}: privileged`;
  }
}
function main(file: string): void {
  for (const doc of readFileSync(file, "utf8").split(/^---$/m).map(parse).filter(Boolean)) {
    const found = [...check(doc)];
    console.log(`${doc.kind}/${doc.metadata.name}: ${found.length ? found.join("; ") : "ok"}`);
  }
}
if (process.argv[2] === "--help") console.log("usage: k8s-lint FILE"); else main(process.argv[2]);
