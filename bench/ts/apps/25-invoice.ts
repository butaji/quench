// billing job: invoices with tax, discounts and rounding in cents | data/invoices.json
"use sound";
import { readFileSync } from "node:fs";

enum TaxKind { Standard = "S", Reduced = "R", Zero = "Z" }
interface Item { sku: string; qty: number; cents: number; tax: TaxKind }
interface Invoice { id: string; currency: string; discount?: { percent?: number; cents?: number }; items: Item[] }
const RATE: Record<TaxKind, number> = { [TaxKind.Standard]: 0.21, [TaxKind.Reduced]: 0.1, [TaxKind.Zero]: 0 };
const half = (x: number): number => { const f = Math.floor(x); return x - f === 0.5 ? f + (f % 2) : Math.round(x); };
const money = (c: number, currency: string): string => `${c < 0 ? "-" : ""}${Math.floor(Math.abs(c) / 100).toString().replace(/\B(?=(\d{3})+$)/g, ",")}.${String(Math.abs(c) % 100).padStart(2, "0")} ${currency}`;

function total(inv: Invoice): { net: number; off: number; tax: Map<TaxKind, number>; gross: number } {
  const net = inv.items.reduce((s, i) => s + i.qty * i.cents, 0), d = inv.discount;
  const off = d ? (d.percent !== undefined ? half((net * d.percent) / 100) : Math.min(d.cents ?? 0, net)) : 0;
  const base = new Map<TaxKind, number>();
  for (const i of inv.items) base.set(i.tax, (base.get(i.tax) ?? 0) + i.qty * i.cents);
  const tax = new Map([...base].map(([k, c]) => [k, half((c - (off * c) / net) * RATE[k])] as [TaxKind, number]));
  return { net, off, tax, gross: net - off + [...tax.values()].reduce((a, b) => a + b, 0) };
}
function main(file: string): void {
  for (const inv of JSON.parse(readFileSync(file, "utf8")) as Invoice[]) {
    const t = total(inv);
    console.log(`${inv.id}: net ${money(t.net, inv.currency)}, off ${money(t.off, inv.currency)}, tax ${[...t.tax].map(([k, c]) => `${k}=${c}`).join(" ")}, due ${money(t.gross, inv.currency)}`);
  }
}
if (process.argv[2] === "--help") console.log("usage: invoice FILE"); else main(process.argv[2]!);
