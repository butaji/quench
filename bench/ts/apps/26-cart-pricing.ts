// checkout: promotions applied to carts | data/carts.json
"use sound";
import { readFileSync } from "node:fs";

interface Line { sku: string; qty: number; price: number; tags: string[] }
type Promo =
  | { kind: "bogo"; sku: string }
  | { kind: "percent"; tag: string; off: number }
  | { kind: "tier"; steps: { over: number; off: number }[] }
  | { kind: "ship"; over: number; fee: number };
const sum = (xs: number[]): number => xs.reduce((a, b) => a + b, 0);

function saves(p: Promo, lines: Line[]): number {
  switch (p.kind) {
    case "bogo": return sum(lines.filter(l => l.sku === p.sku).map(l => Math.floor(l.qty / 2) * l.price));
    case "percent": return Math.round(sum(lines.filter(l => l.tags.includes(p.tag)).map(l => l.qty * l.price)) * p.off / 100);
    case "tier": { const t = sum(lines.map(l => l.qty * l.price)); return [...p.steps].reverse().find(s => t >= s.over)?.off ?? 0; }
    case "ship": return sum(lines.map(l => l.qty * l.price)) >= p.over ? 0 : -p.fee;
  }
}
function main(file: string): void {
  const { promos, carts } = JSON.parse(readFileSync(file, "utf8")) as { promos: Promo[]; carts: Record<string, Line[]> };
  for (const [id, lines] of Object.entries(carts)) {
    const list = sum(lines.map(l => l.qty * l.price)), used = promos.map(p => [p.kind, saves(p, lines)] as const).filter(([, s]) => s !== 0);
    console.log(`${id}: ${list} -> ${list - sum(used.map(([, s]) => s))} [${used.map(([k, s]) => `${k} ${s}`).join(", ")}]`);
  }
}
if (process.argv[2] === "--help") console.log("usage: cart-pricing FILE"); else main(process.argv[2]!);
