// CI step: reads a Kubernetes manifest (YAML) and checks policy | data/deploy.yaml
"use sound";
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
      if (/^[\w.\/-]+:(\s|$)/.test(rest)) { const i = at.i; lines[i]! = { indent: indent + 2, text: rest }; xs.push(block(lines, at, indent + 2)); }
      else { xs.push(scalar(rest)); at.i++; }
    }
    return xs;
  }
  const o: { [k: string]: Node } = {};
  while (at.i < lines.length && lines[at.i].indent === indent && !lines[at.i].text.startsWith("- ")) {
    const { text } = lines[at.i++], colon = text.indexOf(":"), rest = text.slice(colon + 1).trim();
    const next = lines[at.i];
    const key = text.slice(0, colon);
    o[key]! = rest === "" && next && (next.indent > indent || (next.indent === indent && next.text.startsWith("- "))) ? block(lines, at, next.indent) : scalar(rest);
  }
  return o;
}
const parse = (doc: string): Node => {
  const lines = doc.split("\n").filter(l => l.trim() && !l.trim().startsWith("#")).map(l => ({ indent: l.length - l.trimStart().length, text: l.trim() }));
  return lines.length ? block(lines, { i: 0 }, 0) : null;
};
function at(n: Node | undefined, ...path: string[]): Node | undefined {
  for (const k of path) n = typeof n === "object" && n !== null && !Array.isArray(n) && Object.hasOwn(n, k) ? (n[k]!) : undefined;
  return n;
}
function* check(doc: Node): Generator<string> {
  if (at(doc, "kind") !== "Deployment") return;
  const replicas = at(doc, "spec", "replicas"), containers = at(doc, "spec", "template", "spec", "containers");
  if (typeof replicas === "number" && replicas < 2) yield "needs at least 2 replicas";
  for (const c of Array.isArray(containers) ? containers : []) {
    const name = String(at(c, "name"));
    if (!/:(?!latest$)[\w.-]+$/.test(String(at(c, "image")))) yield `${name}: image is not pinned`;
    if (!at(c, "resources", "limits")) yield `${name}: no resource limits`;
    if (!at(c, "readinessProbe")) yield `${name}: no readiness probe`;
    if (at(c, "securityContext", "privileged")) yield `${name}: privileged`;
  }
}
function main(file: string): void {
  for (const doc of readFileSync(file, "utf8").split(/^---$/m).map(parse).filter(Boolean)) {
    const found = [...check(doc)];
    console.log(`${String(at(doc, "kind"))}/${String(at(doc, "metadata", "name"))}: ${found.length ? found.join("; ") : "ok"}`);
  }
}
if (process.argv[2] === "--help") console.log("usage: k8s-lint FILE"); else main(process.argv[2]!);
