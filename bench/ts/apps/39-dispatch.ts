// ride dispatch: nearest free drivers by haversine distance | data/drivers.json
"use sound";
import { readFileSync } from "node:fs";

type Point = { lat: number; lon: number };
interface Driver extends Point { id: string; free: boolean; rating: number }
const rad = (d: number): number => (d * Math.PI) / 180;
function km(a: Point, b: Point): number { const x = Math.sin(rad(b.lat - a.lat) / 2) ** 2 + Math.cos(rad(a.lat)) * Math.cos(rad(b.lat)) * Math.sin(rad(b.lon - a.lon) / 2) ** 2; return 2 * 6371 * Math.asin(Math.sqrt(x)); }
function main(file: string): void {
  const { drivers, rides } = JSON.parse(readFileSync(file, "utf8")) as { drivers: Driver[]; rides: ({ id: string } & Point)[] };
  const free = new Set(drivers.filter(d => d.free));
  for (const r of rides) {
    let best: Driver | null = null, cost = Infinity;
    for (const d of free) { const c = km(d, r) + (5 - d.rating) * 0.4; if (c < cost) { cost = c; best = d; } }
    if (best) { free.delete(best); console.log(`${r.id} -> ${best.id} ${km(best, r).toFixed(2)} km, ${Math.ceil((km(best, r) / 24) * 60)} min`); } else console.log(`${r.id} -> no driver`);
  }
}
if (process.argv[2] === "--help") console.log("usage: dispatch FILE"); else main(process.argv[2]!);
