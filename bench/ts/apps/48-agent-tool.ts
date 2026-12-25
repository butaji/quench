// AI agent: validates model tool calls and runs them in process | data/tool-calls.json
"use sound";
import { readFileSync } from "node:fs";

type Param = "string" | "number" | "string[]";
type Args = Readonly<Record<string, unknown>>;
interface Tool { params: Record<string, Param>; optional?: string[]; run(args: Args): Promise<unknown> }
interface Call { id: string; name: string; arguments: string }
const is: Record<Param, (v: unknown) => boolean> = { string: v => typeof v === "string", number: v => typeof v === "number", "string[]": v => Array.isArray(v) && v.every(x => typeof x === "string") };
const notes = new Map<string, string>();
const METERS: ReadonlyMap<string, number> = new Map([["m", 1], ["km", 1000], ["mi", 1609.344], ["ft", 0.3048]]);
const TOOLS = new Map<string, Tool>([
  ["convert", { params: { value: "number", from: "string", to: "string" }, async run(a) { const from = METERS.get(String(a.from)), to = METERS.get(String(a.to)); if (from === undefined || to === undefined) throw new Error("unknown unit"); return Number(((Number(a.value) * from) / to).toFixed(4)); } }],
  ["remember", { params: { key: "string", text: "string" }, async run(a) { notes.set(String(a.key), String(a.text)); return { stored: notes.size }; } }],
  ["recall", { params: { query: "string", limit: "number" }, optional: ["limit"], async run(a) { const query = String(a.query); return [...notes].filter(([k, v]) => k.includes(query) || v.includes(query)).slice(0, Number(a.limit ?? 5)).map(([k]) => k); } }],
  ["rank", { params: { items: "string[]", query: "string" }, async run(a) { const q = String(a.query).split(" "), items = Array.isArray(a.items) ? a.items.map(String) : []; return items.sort((x, y) => q.filter(w => y.includes(w)).length - q.filter(w => x.includes(w)).length); } }],
]);
async function invoke(c: Call): Promise<{ id: string; ok: boolean; content: unknown }> {
  const tool = TOOLS.get(c.name); if (!tool) return { id: c.id, ok: false, content: `no tool ${c.name}` };
  try {
    const args = JSON.parse(c.arguments) as Args;
    for (const [k, t] of Object.entries(tool.params)) if (args[k] === undefined ? !tool.optional?.includes(k) : !is[t](args[k])) throw new TypeError(`${k} must be ${t}`);
    return { id: c.id, ok: true, content: await tool.run(args) };
  } catch (e) { return { id: c.id, ok: false, content: e instanceof SyntaxError ? "arguments are not JSON" : (e as Error).message }; }
}
async function main(file: string): Promise<void> { for (const turn of JSON.parse(readFileSync(file, "utf8")) as Call[][]) for (const r of await Promise.all(turn.map(invoke))) console.log(JSON.stringify(r)); }
if (process.argv[2] === "--help") console.log("usage: agent-tool FILE"); else main(process.argv[2]!);
