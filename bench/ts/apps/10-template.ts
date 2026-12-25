// mailer: renders a Mustache-style template with an order | data/order-mail.json
"use sound";
import { readFileSync } from "node:fs";

type Context = Readonly<Record<string, unknown>>;
type Part = { kind: "text"; text: string } | { kind: "var"; name: string; raw: boolean } | { kind: "section"; name: string; not: boolean; parts: Part[] };

function compile(src: string): Part[] {
  const root: Part[] = [], stack: { name: string; parts: Part[] }[] = [{ name: "", parts: root }];
  const tag = /\{\{([#^\/&]?)\s*([\w.]+)\s*\}\}/g;
  let last = 0, m: RegExpExecArray | null;
  while ((m = tag.exec(src))) {
    const parts = stack[stack.length - 1].parts;
    if (m.index > last) parts.push({ kind: "text", text: src.slice(last, m.index) });
    last = tag.lastIndex;
    const sigil = m[1]!, name = m[2]!;
    if (sigil === "#" || sigil === "^") { const inner: Part[] = []; parts.push({ kind: "section", name, not: sigil === "^", parts: inner }); stack.push({ name, parts: inner }); }
    else if (sigil === "/") { if (stack.pop()!.name !== name) throw new Error(`unclosed section before ${name}`); }
    else parts.push({ kind: "var", name, raw: sigil === "&" });
  }
  root.push({ kind: "text", text: src.slice(last) });
  return root;
}
const ENTITIES: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" };
const context = (v: unknown): Context | undefined => typeof v === "object" && v !== null ? v : undefined;
function lookup(stack: Context[], name: string): unknown {
  const path = name.split("."), head = path[0]!;
  for (let i = stack.length - 1; i >= 0; i--) if (head in stack[i]!) return path.reduce<unknown>((v, k) => context(v)?.[k], stack[i]!);
  return "";
}
function render(parts: Part[], stack: Context[]): string {
  return parts.map(p => {
    if (p.kind === "text") return p.text;
    const v = lookup(stack, p.name);
    if (p.kind === "var") return p.raw ? String(v) : String(v).replace(/[&<>"]/g, c => (ENTITIES[c]!));
    const items: readonly unknown[] = Array.isArray(v) ? v : v ? [v] : [];
    if (p.not) return items.length ? "" : render(p.parts, stack);
    return items.map(x => { const inner = context(x); return render(p.parts, inner ? [...stack, inner] : stack); }).join("");
  }).join("");
}
function main(file: string): void {
  const { template, orders } = JSON.parse(readFileSync(file, "utf8")) as { template: string; orders: Context[] };
  const parts = compile(template);
  for (const o of orders) console.log(render(parts, [o]));
}
if (process.argv[2] === "--help") console.log("usage: template FILE"); else main(process.argv[2]!);
