// flag evaluation at the edge: rules, segments and percentage rollouts | data/flags.json
"use sound";
import { readFileSync } from "node:fs";

interface User { id: string; country: string; plan: "free" | "pro" | "team"; version: number }
type Clause = { attr: keyof User; op: "in" | "gte" | "not"; values: (string | number)[] };
interface Flag { key: string; on: boolean; salt: string; rules: { when: Clause[]; rollout: number }[]; fallback: number }

function hash(s: string): number { let h = 0x811c9dc5; for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 0x01000193); } return h >>> 0; }
function holds({ attr, op, values }: Clause, u: User): boolean {
  const v = u[attr];
  switch (op) { case "in": return values.includes(v); case "not": return !values.includes(v); case "gte": return v >= values[0]; }
}
function evaluate(f: Flag, u: User): boolean {
  if (!f.on) return false;
  const rule = f.rules.find(r => r.when.every(c => holds(c, u)));
  return hash(`${f.salt}:${u.id}`) % 100 < (rule?.rollout ?? f.fallback);
}
function main(file: string): void {
  const { flags, users } = JSON.parse(readFileSync(file, "utf8")) as { flags: Flag[]; users: User[] };
  for (const f of flags) { const on = users.filter(u => evaluate(f, u)); console.log(`${f.key}: ${on.length}/${users.length} ${on.slice(0, 5).map(u => u.id).join(" ")}`); }
}
if (process.argv[2] === "--help") console.log("usage: feature-flags FILE"); else main(process.argv[2]!);
