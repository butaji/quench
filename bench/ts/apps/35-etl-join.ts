// nightly ETL: joins orders with customers and writes JSON lines | data/orders.json data/customers.json
"use sound";
import { readFileSync } from "node:fs";

interface Customer { id: number; name: string; tier: string; joined: string }
interface Order { id: number; customer: number; at: string; lines: { sku: string; qty: number; cents: number }[] }
const indexBy = <T, K extends keyof T>(xs: T[], key: K): Map<T[K], T> => new Map(xs.map(x => [x[key], x]));
function main(orders: string, customers: string): void {
  const people = indexBy(JSON.parse(readFileSync(customers, "utf8")) as Customer[], "id"); let orphans = 0;
  const rows = (JSON.parse(readFileSync(orders, "utf8")) as Order[]).flatMap(o => {
    const c = people.get(o.customer); if (!c) { orphans++; return []; }
    return [{ order: o.id, month: o.at.slice(0, 7), customer: c.name, tier: c.tier, total: o.lines.reduce((s, l) => s + l.qty * l.cents, 0), skus: [...new Set(o.lines.map(l => l.sku))].sort() }];
  });
  for (const r of rows.sort((a, b) => b.total - a.total).slice(0, 10)) console.log(JSON.stringify(r));
  console.log(`${rows.length} rows, ${orphans} orphans`);
}
if (process.argv[2] === "--help") console.log("usage: etl-join ORDERS CUSTOMERS"); else main(process.argv[2]!, process.argv[3]!);
