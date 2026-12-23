// AI agent: validates model tool calls and runs them in process | data/tool-calls.json
import { readFileSync } from "node:fs";

type Param = "string" | "number" | "string[]";
interface Tool<A = any> { params: Record<string, Param>; optional?: string[]; run(args: A): Promise<unknown> }
interface Call { id: string; name: string; arguments: string }
const is: Record<Param, (v: unknown) => boolean> = { string: v => typeof v === "string", number: v => typeof v === "number", "string[]": v => Array.isArray(v) && v.every(x => typeof x === "string") };
const notes = new Map<string, string>();
const TOOLS: Record<string, Tool> = {
  convert: { params: { value: "number", from: "string", to: "string" }, async run({ value, from, to }: { value: number; from: string; to: string }) { const M: Record<string, number> = { m: 1, km: 1000, mi: 1609.344, ft: 0.3048 }; if (!(from in M) || !(to in M)) throw new Error("unknown unit"); return Number(((value * M[from]) / M[to]).toFixed(4)); } },
  remember: { params: { key: "string", text: "string" }, async run({ key, text }) { notes.set(key, text); return { stored: notes.size }; } },
  recall: { params: { query: "string", limit: "number" }, optional: ["limit"], async run({ query, limit = 5 }) { return [...notes].filter(([k, v]) => k.includes(query) || v.includes(query)).slice(0, limit).map(([k]) => k); } },
  rank: { params: { items: "string[]", query: "string" }, async run({ items, query }: { items: string[]; query: string }) { const q = query.split(" "); return [...items].sort((a, b) => q.filter(w => b.includes(w)).length - q.filter(w => a.includes(w)).length); } },
};
async function invoke(c: Call): Promise<{ id: string; ok: boolean; content: unknown }> {
  const tool = Object.hasOwn(TOOLS, c.name) ? TOOLS[c.name] : undefined; if (!tool) return { id: c.id, ok: false, content: `no tool ${c.name}` };
  try {
    const args = JSON.parse(c.arguments) as Record<string, unknown>;
    for (const [k, t] of Object.entries(tool.params)) if (args[k] === undefined ? !tool.optional?.includes(k) : !is[t](args[k])) throw new TypeError(`${k} must be ${t}`);
    return { id: c.id, ok: true, content: await tool.run(args) };
  } catch (e) { return { id: c.id, ok: false, content: e instanceof SyntaxError ? "arguments are not JSON" : (e as Error).message }; }
}
async function main(file: string): Promise<void> { for (const turn of JSON.parse(readFileSync(file, "utf8")) as Call[][]) for (const r of await Promise.all(turn.map(invoke))) console.log(JSON.stringify(r)); }
if (process.argv[2] === "--help") console.log("usage: agent-tool FILE"); else main(process.argv[2]);
