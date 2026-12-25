// accounting: double-entry postings and a trial balance | data/ledger.json
"use sound";
import { readFileSync } from "node:fs";

type Side = "debit" | "credit";
interface Entry { account: string; side: Side; cents: number }
interface Transaction { id: string; date: string; entries: Entry[] }
abstract class Rule { abstract readonly name: string; abstract broken(t: Transaction): boolean; }
class Balanced extends Rule { readonly name = "unbalanced"; override broken(t: Transaction): boolean { return t.entries.reduce((s, e) => s + (e.side === "debit" ? e.cents : -e.cents), 0) !== 0; } }
class Positive extends Rule { readonly name = "amount"; override broken(t: Transaction): boolean { return t.entries.some(e => !Number.isInteger(e.cents) || e.cents <= 0); } }
const RULES: Rule[] = [new Balanced(), new Positive()];
function main(file: string): void {
  const balance = new Map<string, number>(); let ok = 0;
  for (const t of JSON.parse(readFileSync(file, "utf8")) as Transaction[]) {
    const bad = RULES.filter(r => r.broken(t));
    if (bad.length) { console.log(`${t.id} ${t.date}: ${bad.map(r => r.name).join(", ")}`); continue; }
    ok++; for (const e of t.entries) balance.set(e.account, (balance.get(e.account) ?? 0) + (e.side === "debit" ? e.cents : -e.cents));
  }
  for (const [a, c] of [...balance].sort(([a], [b]) => a.localeCompare(b))) console.log(`${a.padEnd(24)}${(Math.abs(c) / 100).toFixed(2).padStart(12)} ${c >= 0 ? "Dr" : "Cr"}`);
  console.log(`${ok} posted, sum ${[...balance.values()].reduce((a, b) => a + b, 0)}`);
}
if (process.argv[2] === "--help") console.log("usage: ledger FILE"); else main(process.argv[2]!);
