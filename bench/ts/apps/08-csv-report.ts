// finance export: sales CSV to a summary by region | data/sales.csv
"use sound";
import { readFileSync } from "node:fs";

type Row = ReadonlyMap<string, string>;
function parseCsv(text: string): Row[] {
  const rows: string[][] = [[]]; let cell = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) { if (c !== '"') cell += c; else if (text[i + 1] === '"') { cell += '"'; i++; } else quoted = false; }
    else if (c === '"') quoted = true;
    else if (c === ",") { rows[rows.length - 1]!.push(cell); cell = ""; }
    else if (c === "\n") { rows[rows.length - 1]!.push(cell); cell = ""; rows.push([]); }
    else cell += c;
  }
  const [head, ...body] = rows.filter(r => r.length > 1);
  return body.map(r => new Map(head.map((h, i) => [h, r[i]!])));
}
interface Total { orders: number; units: number; cents: number }
function main(file: string): void {
  const by = new Map<string, Total>();
  for (const r of parseCsv(readFileSync(file, "utf8"))) {
    const region = r.get("region")!, units = +r.get("units")!, t = by.get(region) ?? { orders: 0, units: 0, cents: 0 };
    t.orders++; t.units += units; t.cents += units * Math.round(+r.get("price")! * 100);
    by.set(region, t);
  }
  console.log("region      orders  units      revenue");
  for (const [region, t] of [...by].sort((a, b) => b[1].cents - a[1].cents))
    console.log(`${region.padEnd(12)}${String(t.orders).padStart(6)}${String(t.units).padStart(7)}${(t.cents / 100).toFixed(2).padStart(13)}`);
}
if (process.argv[2] === "--help") console.log("usage: csv-report FILE"); else main(process.argv[2]!);
